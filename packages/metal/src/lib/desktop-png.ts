/** Bounds for a still PNG accepted by the desktop transport. */
export const MAX_PNG = 8 * 1024 * 1024;

// Check PNG framing, dimensions and chunk checksums on both sides of the
// request. The native host also decodes all rows before copying or returning it.
export function isPNG(bytes: Uint8Array): boolean {
  if (bytes.length < 57 || bytes.length > MAX_PNG) return false;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (view.getUint32(0) !== 0x89504e47 || view.getUint32(4) !== 0x0d0a1a0a) return false;
  const width = view.getUint32(16);
  const height = view.getUint32(20);
  if (!width || !height || width > 8192 || height > 8192 || width * height > 16_777_216)
    return false;
  let pixels = false;
  for (let offset = 8; offset + 12 <= bytes.length; ) {
    const length = view.getUint32(offset);
    const kind = view.getUint32(offset + 4);
    const end = offset + 8 + length;
    if (end + 4 > bytes.length) return false;
    if (Bun.hash.crc32(bytes.subarray(offset + 4, end)) !== view.getUint32(end)) return false;
    if (offset === 8 && (kind !== 0x49484452 || length !== 13)) return false; // IHDR
    if (offset !== 8 && kind === 0x49484452) return false;
    if (kind === 0x6163544c) return false; // acTL (animated PNG)
    if (kind === 0x49444154 && length) pixels = true; // IDAT
    if (kind === 0x49454e44) return pixels && !length && end + 4 === bytes.length; // IEND
    offset = end + 4;
  }
  return false;
}
