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

let bytes = new Uint8Array(FIRST_ROOM);
/** The same bytes, to write a text to and four at a time. */
let texts = Buffer.from(bytes.buffer);
let words = new DataView(bytes.buffer);
let room = FIRST_ROOM;
let at = 0;

function take(next: Uint8Array<ArrayBuffer>): void {
  bytes = next;
  texts = Buffer.from(next.buffer);
  words = new DataView(next.buffer);
  room = next.length | 0;
}

function makeRoom(more: number): void {
  let next = room;
  while (at + more > next) next *= 2;
  const larger = new Uint8Array(next);
  larger.set(bytes.subarray(0, at));
  take(larger);
}

/** Text the loops leave to the runtime; there is room for it. */
function encode(text: string): void {
  // A whole number to the ahead-of-time compiler too, which keeps `at` one.
  at = (at + texts.write(text, at)) | 0;
}

/** Begin a line; what was written of one not sent is dropped. */
export function startLine(): void {
  at = 0;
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
  if (room > FIRST_ROOM) take(new Uint8Array(FIRST_ROOM));
}

/** Any text, as it is. */
export function putText(text: string): void {
  const count = text.length;
  // UTF-8 takes at most three bytes for each UTF-16 unit.
  if (at + count * 3 > room) makeRoom(count * 3);
  if (count > SHORT) {
    encode(text);
    return;
  }
  for (let index = 0; index < count; index += 1) {
    const unit = text.charCodeAt(index);
    if (unit > 126) {
      encode(text);
      return;
    }
    bytes[at + index] = unit;
  }
  at = (at + count) | 0;
}

/** Bytes written before (`textBlock`). */
export function putBlock(block: Uint8Array): void {
  const count = block.length | 0;
  if (at + count > room) makeRoom(count);
  bytes.set(block, at);
  at = (at + count) | 0;
}

/** `text` as bytes to put again and again. */
export function textBlock(text: string): Uint8Array {
  return new Uint8Array(Buffer.from(text));
}

/**
 * The start of a node, up to its id: thirty bytes that every node has.
 * Written four at a time they cost a quarter of a call to copy them.
 */
export class Opening {
  private readonly at0: number;
  private readonly at4: number;
  private readonly at8: number;
  private readonly at12: number;
  private readonly at16: number;
  private readonly at20: number;
  private readonly at24: number;
  private readonly at28: number;

  constructor(type: "view" | "text") {
    const from = new DataView(textBlock(`{"type":"${type}","props":{"id":"`).buffer);
    this.at0 = from.getUint32(0);
    this.at4 = from.getUint32(4);
    this.at8 = from.getUint32(8);
    this.at12 = from.getUint32(12);
    this.at16 = from.getUint32(16);
    this.at20 = from.getUint32(20);
    this.at24 = from.getUint32(24);
    this.at28 = from.getUint16(28);
  }

  put(): void {
    if (at + 30 > room) makeRoom(30);
    words.setUint32(at, this.at0);
    words.setUint32(at + 4, this.at4);
    words.setUint32(at + 8, this.at8);
    words.setUint32(at + 12, this.at12);
    words.setUint32(at + 16, this.at16);
    words.setUint32(at + 20, this.at20);
    words.setUint32(at + 24, this.at24);
    words.setUint16(at + 28, this.at28);
    at = (at + 30) | 0;
  }
}

const ZERO = 48;
/** The digits of 0 to 99, two bytes each, as one number. */
const PAIRS = new Int32Array(100);
for (let pair = 0; pair < 100; pair += 1) {
  PAIRS[pair] = ((ZERO + ((pair / 10) | 0)) << 8) + ZERO + (pair % 10);
}

/** The four digits of a number under 10000, as the word that writes them. */
function fourDigits(number: number): number {
  // A division by 100, by a multiplication that is right up to 43698.
  const hundreds = (number * 5243) >>> 19;
  return ((PAIRS[hundreds] as number) << 16) | (PAIRS[number - hundreds * 100] as number);
}

/** The digits before the last four of the count last put, first digit first: ids that follow each other share them. */
let high = 0;
let highWord = 0;
let highPlaces = 0;

/** A whole number from 0, such as an id. */
export function putCount(count: number): void {
  if (at + 20 > room) makeRoom(20);
  if (count >= 1e8) {
    putText(String(count));
    return;
  }
  const over = (count / 10000) | 0;
  if (over !== high) {
    high = over;
    highPlaces = over === 0 ? 0 : placesOf(over);
    highWord = fourDigits(over) << ((4 - highPlaces) * 8);
  }
  const low = (count - over * 10000) | 0;
  if (over === 0) {
    const places = placesOf(low);
    words.setUint32(at, fourDigits(low) << ((4 - places) * 8));
    at = (at + places) | 0;
    return;
  }
  words.setUint32(at, highWord);
  at = (at + highPlaces) | 0;
  words.setUint32(at, fourDigits(low));
  at = (at + 4) | 0;
}

function placesOf(number: number): number {
  if (number < 10) return 1;
  if (number < 100) return 2;
  return number < 1000 ? 3 : 4;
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
  at = (start + count + 1) | 0;
}

/** Text JSON writes as it is, between quotes. */
export const PLAIN = /^[ !#-[\]-~]*$/;

const NEWLINE = 10;
const QUOTE = 34;
const BACKSLASH = 92;

/** The end of a list and of what it is in: `]}`. */
export function putEnd(): void {
  if (at + 2 > room) makeRoom(2);
  bytes[at] = 93;
  bytes[at + 1] = 125;
  at = (at + 2) | 0;
}

/** One ASCII character, by its code. */
export function putByte(code: number): void {
  if (at === room) makeRoom(1);
  bytes[at] = code;
  at = (at + 1) | 0;
}
