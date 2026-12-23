/** Bounded HTTPS downloads that never expose unverified bytes. */
import { type FileHandle, open, rename, rm } from "node:fs/promises";

export type Download = (
  url: string,
  options: RequestInit & { decompress: false },
) => Promise<Response>;

/** `offset` asks for only the bytes from there on, out of a larger file. */
export interface Source {
  url: string;
  offset?: number;
}

export interface Remote extends Source {
  size: number;
  sha256: string;
}

export interface Part {
  path: string;
  size: number;
  sha256: string;
}

interface Limits {
  size: number;
  timeout: number;
}

const REDIRECTS = 5;

export function updateUrl(value: unknown): string {
  if (typeof value !== "string" || !/^https:\/\/[^/]/i.test(value) || /[\s\\#]/.test(value)) {
    throw new Error("Expected an HTTPS update URL");
  }
  const url = new URL(value);
  if (url.username || url.password) throw new Error("Update URLs cannot contain credentials");
  return url.href;
}

/** Each hop is checked like the first address. What arrives is verified by its digest. */
async function follow(
  download: Download,
  url: string,
  options: Parameters<Download>[1],
): Promise<Response> {
  let next = url;
  for (let hop = 0; hop <= REDIRECTS; hop++) {
    const response = await download(next, options);
    if (![301, 302, 303, 307, 308].includes(response.status)) return response;
    await response.body?.cancel();
    next = updateUrl(new URL(response.headers.get("location") ?? "", next).href);
  }
  throw new Error("Too many update redirects");
}

function checkResponse(response: Response, limit: number, offset?: number): number | null {
  const length = response.headers.get("content-length");
  const encoding = response.headers.get("content-encoding");
  const range = response.headers.get("content-range");
  if (offset !== undefined && response.status === 200)
    throw new Error("The update server does not support partial downloads");
  if (
    response.status !== (offset === undefined ? 200 : 206) ||
    (encoding !== null && encoding !== "identity") ||
    (length !== null && (!/^\d+$/.test(length) || Number(length) > limit)) ||
    (offset !== undefined && !range?.startsWith(`bytes ${offset}-${offset + limit - 1}/`))
  )
    throw new Error(`Unexpected update response (${response.status})`);
  return length === null ? null : Number(length);
}

/** Enforce the limit on the stream even if Content-Length is absent or false. */
export async function readUpdate(
  download: Download,
  { url, offset }: Source,
  { size: limit, timeout }: Limits,
  consume: (bytes: Uint8Array) => void | Promise<void>,
): Promise<number> {
  const response = await follow(download, url, {
    credentials: "omit",
    redirect: "manual",
    decompress: false,
    headers: {
      "accept-encoding": "identity",
      ...(offset === undefined ? {} : { range: `bytes=${offset}-${offset + limit - 1}` }),
    },
    signal: AbortSignal.timeout(timeout),
  });
  if (!response.body) throw new Error(`Empty update response (${response.status})`);
  const reader = response.body.getReader();
  let count = 0;
  try {
    const length = checkResponse(response, limit, offset);
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      count += value.byteLength;
      if (count > limit) throw new Error("Update exceeds size limit");
      await consume(value);
    }
    if (length !== null && count !== length) throw new Error("Incomplete update");
    return count;
  } finally {
    await reader.cancel().catch(() => {});
  }
}

/** Two minutes, plus the time the file takes at 50 KB/s. */
const patience = (size: number): number => 120_000 + Math.ceil(size / 50);

class Writing {
  readonly #digest = new Bun.CryptoHasher("sha256");
  #room: number;

  private constructor(
    private readonly part: Part,
    private readonly partial: string,
    private readonly file: FileHandle,
  ) {
    this.#room = part.size;
  }

  static async open(part: Part): Promise<Writing> {
    const partial = `${part.path}.${crypto.randomUUID()}.part`;
    return new Writing(part, partial, await open(partial, "wx", 0o600));
  }

  get isFull(): boolean {
    return this.#room === 0;
  }

  /** Returns the bytes that belong to the next part. */
  async write(bytes: Uint8Array): Promise<Uint8Array> {
    const own = bytes.subarray(0, this.#room);
    this.#digest.update(own);
    this.#room -= own.byteLength;
    let offset = 0;
    while (offset < own.byteLength) {
      const { bytesWritten } = await this.file.write(own.subarray(offset));
      if (!bytesWritten) throw new Error("Failed to write update");
      offset += bytesWritten;
    }
    return bytes.subarray(own.byteLength);
  }

  async finish(): Promise<void> {
    if (!this.isFull || this.#digest.digest("hex") !== this.part.sha256)
      throw new Error("Update verification failed");
    await this.file.sync();
    await this.file.close();
    await rename(this.partial, this.part.path);
  }

  async discard(): Promise<void> {
    await this.file.close().catch(() => {});
    await rm(this.partial, { force: true });
  }
}

/** One request for parts that follow each other. Each appears at its path only
 * once its size and digest match the signed ones, so a cut keeps the earlier ones. */
export async function downloadParts(
  download: Download,
  source: Source,
  parts: readonly Part[],
  received: (bytes: number) => void,
): Promise<void> {
  const size = parts.reduce((sum, part) => sum + part.size, 0);
  const queue = [...parts];
  let writing: Writing | undefined;
  try {
    const limits = { size, timeout: patience(size) };
    const count = await readUpdate(download, source, limits, async (bytes) => {
      received(bytes.byteLength);
      let rest = bytes;
      while (rest.byteLength > 0) {
        const part = writing ? undefined : queue.shift();
        if (part) writing = await Writing.open(part);
        if (!writing) throw new Error("Update exceeds size limit");
        rest = await writing.write(rest);
        if (!writing.isFull) continue;
        await writing.finish();
        writing = undefined;
      }
    });
    if (count !== size) throw new Error("Incomplete update");
  } catch (error) {
    await writing?.discard();
    throw error;
  }
}

export const downloadTo = (
  download: Download,
  { size, sha256, ...source }: Remote,
  path: string,
  received: (bytes: number) => void,
): Promise<void> => downloadParts(download, source, [{ path, size, sha256 }], received);
