/** Bounded HTTPS downloads that never expose unverified bytes. */
import { open, rename, rm } from "node:fs/promises";

export type Download = (
  url: string,
  options: RequestInit & { decompress: false },
) => Promise<Response>;

export interface Remote {
  url: string;
  size: number;
  sha256: string;
}

export function updateUrl(value: unknown): string {
  if (typeof value !== "string" || !/^https:\/\/[^/]/i.test(value) || /[\s\\#]/.test(value)) {
    throw new Error("Expected an HTTPS update URL");
  }
  const url = new URL(value);
  if (url.username || url.password) throw new Error("Update URLs cannot contain credentials");
  return url.href;
}

/** Enforce the limit on the stream even if Content-Length is absent or false. */
export async function readUpdate(
  download: Download,
  url: string,
  limit: number,
  timeout: number,
  consume: (bytes: Uint8Array) => void | Promise<void>,
): Promise<number> {
  const response = await download(url, {
    credentials: "omit",
    redirect: "error",
    decompress: false,
    headers: { "accept-encoding": "identity" },
    signal: AbortSignal.timeout(timeout),
  });
  if (!response.body) throw new Error("Empty update response");
  const reader = response.body.getReader();
  let count = 0;
  try {
    const length = response.headers.get("content-length");
    const encoding = response.headers.get("content-encoding");
    if (
      response.redirected ||
      response.status !== 200 ||
      (encoding !== null && encoding !== "identity") ||
      (length !== null && (!/^\d+$/.test(length) || Number(length) > limit))
    ) {
      throw new Error("Unexpected update response");
    }
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      count += value.byteLength;
      if (count > limit) throw new Error("Update exceeds size limit");
      await consume(value);
    }
    if (length !== null && count !== Number(length)) throw new Error("Incomplete update");
    return count;
  } finally {
    await reader.cancel().catch(() => {});
  }
}

/** Two minutes, plus the time the file takes at 50 KB/s. */
const patience = (size: number): number => 120_000 + Math.ceil(size / 50);

/** `path` appears only once its size and digest match the signed ones. */
export async function downloadTo(
  download: Download,
  { url, size, sha256 }: Remote,
  path: string,
  received: (bytes: number) => void,
): Promise<void> {
  const partial = `${path}.${crypto.randomUUID()}.part`;
  const digest = new Bun.CryptoHasher("sha256");
  const file = await open(partial, "wx", 0o600);
  try {
    try {
      const count = await readUpdate(download, url, size, patience(size), async (bytes) => {
        digest.update(bytes);
        let offset = 0;
        while (offset < bytes.byteLength) {
          const { bytesWritten } = await file.write(bytes.subarray(offset));
          if (!bytesWritten) throw new Error("Failed to write update");
          offset += bytesWritten;
        }
        received(bytes.byteLength);
      });
      if (count !== size || digest.digest("hex") !== sha256) {
        throw new Error("Update verification failed");
      }
      await file.sync();
    } finally {
      await file.close();
    }
    await rename(partial, path);
  } catch (error) {
    await rm(partial, { force: true });
    throw error;
  }
}
