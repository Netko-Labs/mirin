/**
 * The line being written to the host, as the bytes that go down the pipe.
 * A page that comes back is a megabyte and a half in some fifty thousand
 * pieces: added up as a string it was a tree of ropes, flattened, copied
 * once for its newline and once more as UTF-8, all of it for the collector
 * to take away. Written in place it is one buffer, used again for the next.
 *
 * Commits never interleave and no app code runs while a line is written, so
 * one buffer serves every root.
 */

import { wireJson } from "./wire.ts";

/** Most lines are a patch of a few hundred bytes. */
const FIRST_ROOM = 1 << 14;
/** A buffer larger than this is not kept for the next line. */
const KEPT_ROOM = 1 << 22;
/** Up to this many characters a loop beats a call into the runtime. */
const SHORT = 24;

let bytes = Buffer.allocUnsafeSlow(FIRST_ROOM);
let room = FIRST_ROOM;
let at = 0;

function makeRoom(more: number): void {
  let next = room;
  while (at + more > next) next *= 2;
  const larger = Buffer.allocUnsafeSlow(next);
  larger.set(bytes.subarray(0, at));
  bytes = larger;
  room = next;
}

/** Begin a line; what was written of one not sent is dropped. */
export function startLine(): void {
  at = 0;
}

/** Where the line has got to, for `rewindLine`. */
export function lineLength(): number {
  return at;
}

/** Drop what was written since `length`. */
export function rewindLine(length: number): void {
  at = length;
}

/** The line and its newline. The bytes are the next line's as soon as one starts. */
export function finishLine(): Uint8Array {
  if (at === room) makeRoom(1);
  bytes[at] = NEWLINE;
  const line = bytes.subarray(0, at + 1);
  if (room > KEPT_ROOM) dropLine();
  return line;
}

/** Let the buffer go (a large one is a page's worth of memory held for nothing). */
export function dropLine(): void {
  at = 0;
  if (room === FIRST_ROOM) return;
  bytes = Buffer.allocUnsafeSlow(FIRST_ROOM);
  room = FIRST_ROOM;
}

/** Any text, as it is. */
export function putText(text: string): void {
  const count = text.length;
  // UTF-8 takes at most three bytes for each UTF-16 unit.
  if (at + count * 3 > room) makeRoom(count * 3);
  if (count > SHORT) {
    at += bytes.write(text, at);
    return;
  }
  for (let index = 0; index < count; index += 1) {
    const unit = text.charCodeAt(index);
    if (unit > 126) {
      at += bytes.write(text, at);
      return;
    }
    bytes[at + index] = unit;
  }
  at += count;
}

/** Bytes written before (`textBlock`). */
export function putBlock(block: Uint8Array): void {
  const count = block.length;
  if (at + count > room) makeRoom(count);
  bytes.set(block, at);
  at += count;
}

/** `text` as bytes to put again and again. */
export function textBlock(text: string): Uint8Array {
  return Buffer.from(text);
}

/** A whole number from 0, such as an id. */
export function putCount(count: number): void {
  if (at + 20 > room) makeRoom(20);
  if (count > 0x7fffffff) {
    putText(String(count));
    return;
  }
  let left = count | 0;
  let end = at + 1;
  for (let more = left; more > 9; more = (more / 10) | 0) end += 1;
  at = end;
  do {
    const tenth = (left / 10) | 0;
    end -= 1;
    bytes[end] = ZERO + left - tenth * 10;
    left = tenth;
  } while (left > 0);
}

/** A text as a JSON string. */
export function putString(text: string): void {
  const count = text.length;
  if (count > SHORT) {
    putText(PLAIN.test(text) ? `"${text}"` : (wireJson(text) ?? '""'));
    return;
  }
  if (at + count + 2 > room) makeRoom(count + 2);
  const start = at + 1;
  for (let index = 0; index < count; index += 1) {
    const unit = text.charCodeAt(index);
    // Anything JSON escapes, or UTF-8 takes more than a byte for.
    if (unit < 32 || unit > 126 || unit === QUOTE || unit === BACKSLASH) {
      putText(wireJson(text) ?? '""');
      return;
    }
    bytes[start + index] = unit;
  }
  bytes[at] = QUOTE;
  bytes[start + count] = QUOTE;
  at = start + count + 1;
}

/** Text JSON writes as it is, between quotes. */
export const PLAIN = /^[ !#-[\]-~]*$/;

const NEWLINE = 10;
const QUOTE = 34;
const ZERO = 48;
const BACKSLASH = 92;

/** One ASCII character, by its code. */
export function putByte(code: number): void {
  if (at === room) makeRoom(1);
  bytes[at] = code;
  at += 1;
}
