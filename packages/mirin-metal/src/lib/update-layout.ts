/** The release contains only the files the standalone builder produces, in
 * fixed order. No downloaded filenames, archive metadata or shell commands. */
import { constants } from "node:fs";
import { type FileHandle, mkdir, open, readdir } from "node:fs/promises";
import { dirname, join } from "node:path";

export interface BundleBytes {
  size: number;
  sha256: string;
  sizes: number[];
}

const macFiles = [
  "Contents/MacOS/app",
  "Contents/MacOS/mirin-metal-host",
  "Contents/Info.plist",
  "Contents/_CodeSignature/CodeResources",
];
const linuxFiles = ["app", "mirin-metal-host"];
const limit = 2 * 1024 ** 3;

export function bundleFiles(platform: string): readonly string[] {
  if (platform === "darwin") return macFiles;
  if (platform === "linux") return linuxFiles;
  throw new Error("Whole application updates require macOS or Linux");
}

export function validSizes(sizes: unknown, total: number, platform: string): sizes is number[] {
  return (
    Array.isArray(sizes) &&
    sizes.length === bundleFiles(platform).length &&
    sizes.every(
      (n: unknown, i) =>
        typeof n === "number" &&
        Number.isSafeInteger(n) &&
        n > 0 &&
        n <= (i < 2 ? limit : 1024 ** 2),
    ) &&
    sizes.reduce((sum, n) => sum + n, 0) === total &&
    total <= limit
  );
}

/** Reject extra resources and symlinks instead of leaving anything behind.
 * A Linux desktop entry names the installed path, so it stays local. */
export async function inspectLayout(root: string, id: string): Promise<void> {
  const files = [...bundleFiles(process.platform)];
  if (process.platform === "linux") files.push(`${id}.desktop`);
  const expected = new Set(files);
  for (const file of files) {
    for (let parent = dirname(file); parent !== "."; parent = dirname(parent)) expected.add(parent);
  }
  async function check(dir: string): Promise<void> {
    const entries = await readdir(join(root, dir), { withFileTypes: true });
    for (const entry of entries) {
      const path = join(dir, entry.name);
      if (!expected.delete(path) || (files.includes(path) ? !entry.isFile() : !entry.isDirectory()))
        throw new Error("Unexpected application file or link");
      if (entry.isDirectory()) await check(path);
    }
  }
  await check("");
  if (expected.size) throw new Error("Incomplete application layout");
}

async function writeChunk(file: FileHandle, bytes: Uint8Array): Promise<void> {
  let offset = 0;
  while (offset < bytes.length) {
    const { bytesWritten } = await file.write(bytes.subarray(offset));
    if (!bytesWritten) throw new Error("Incomplete application write");
    offset += bytesWritten;
  }
}

async function reading(path: string): Promise<FileHandle> {
  const file = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    if (!(await file.stat()).isFile()) throw new Error("Expected a regular release file");
    return file;
  } catch (error) {
    await file.close();
    throw error;
  }
}

async function transfer(
  input: FileHandle,
  output: FileHandle | undefined,
  length: number,
  digest: Bun.CryptoHasher,
): Promise<void> {
  const buffer = new Uint8Array(256 * 1024);
  let remaining = length;
  while (remaining > 0) {
    const { bytesRead } = await input.read(buffer, 0, Math.min(remaining, buffer.length), null);
    if (!bytesRead) throw new Error("Incomplete application release");
    const bytes = buffer.subarray(0, bytesRead);
    digest.update(bytes);
    if (output) await writeChunk(output, bytes);
    remaining -= bytesRead;
  }
}

async function linuxExecutable(input: FileHandle): Promise<void> {
  const header = Buffer.alloc(20);
  const { bytesRead } = await input.read(header, 0, header.length, 0);
  // ELF64, little endian. e_machine is EM_AARCH64 (183) or EM_X86_64 (62).
  const machine = process.arch === "arm64" ? 183 : process.arch === "x64" ? 62 : undefined;
  if (
    bytesRead !== header.length ||
    header.readUInt32BE() !== 0x7f454c46 ||
    header[4] !== 2 ||
    header[5] !== 1 ||
    header.readUInt16LE(18) !== machine
  )
    throw new Error("Expected a native 64-bit Linux executable");
}

export async function measureBundle(root: string, output?: FileHandle): Promise<BundleBytes> {
  const digest = new Bun.CryptoHasher("sha256");
  const sizes: number[] = [];
  let size = 0;
  for (const name of bundleFiles(process.platform)) {
    const input = await reading(join(root, name));
    try {
      const info = await input.stat();
      if (sizes.length < 2 && (!(info.mode & 0o100) || (info.mode & 0o6022) !== 0))
        throw new Error("Expected executable driver and host");
      if (process.platform === "linux") await linuxExecutable(input);
      size += info.size;
      if (size > limit) throw new Error("Application exceeds 2 GiB");
      sizes.push(info.size);
      await transfer(input, output, info.size, digest);
    } finally {
      await input.close();
    }
  }
  if (!validSizes(sizes, size, process.platform)) throw new Error("Invalid application file sizes");
  return { size, sizes, sha256: digest.digest("hex") };
}

export async function unpackBundle(
  source: string,
  root: string,
  release: BundleBytes,
): Promise<void> {
  if (!validSizes(release.sizes, release.size, process.platform))
    throw new Error("Invalid bundle lengths");
  const digest = new Bun.CryptoHasher("sha256");
  const input = await reading(source);
  try {
    if ((await input.stat()).size !== release.size) throw new Error("Unexpected update length");
    for (const [index, name] of bundleFiles(process.platform).entries()) {
      const path = join(root, name);
      await mkdir(dirname(path), { recursive: true, mode: 0o755 });
      const output = await open(path, "wx", index < 2 ? 0o755 : 0o644);
      try {
        await transfer(input, output, release.sizes[index] ?? 0, digest);
        await output.sync();
      } finally {
        await output.close();
      }
    }
    if (digest.digest("hex") !== release.sha256)
      throw new Error("Application update verification failed");
  } finally {
    await input.close();
  }
}
