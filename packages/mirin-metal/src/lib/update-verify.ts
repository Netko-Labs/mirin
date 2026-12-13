import { constants } from "node:fs";
import { type FileHandle, open } from "node:fs/promises";

/** Stream a bounded file, optionally copying only the bytes actually hashed. */
export async function verify(
  path: string,
  sha256: string,
  size?: number,
  copy?: FileHandle,
): Promise<void> {
  const input = await open(
    path,
    constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0),
  );
  try {
    const info = await input.stat();
    const limit = size ?? info.size;
    if (!info.isFile() || info.size !== limit || limit < 1)
      throw new Error("Expected a regular update file of the signed size");
    const hash = new Bun.CryptoHasher("sha256");
    const buffer = new Uint8Array(128 * 1024);
    let total = 0;
    for (;;) {
      const { bytesRead } = await input.read(buffer, 0, buffer.length, null);
      if (!bytesRead) break;
      total += bytesRead;
      if (total > limit) throw new Error("Update changed while reading");
      const chunk = buffer.subarray(0, bytesRead);
      hash.update(chunk);
      if (copy) {
        let offset = 0;
        while (offset < bytesRead) {
          const { bytesWritten } = await copy.write(chunk.subarray(offset));
          if (!bytesWritten) throw new Error("Could not copy driver");
          offset += bytesWritten;
        }
      }
    }
    if (total !== limit || hash.digest("hex") !== sha256)
      throw new Error("Installed host or update does not match the signed release");
  } finally {
    await input.close();
  }
}
