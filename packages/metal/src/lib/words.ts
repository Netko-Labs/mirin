/** What a `<Text>` says, as the list of strings its node holds. */

import type { RawTextInstance, TextInstance } from "./instances.ts";
import { putByte, putCount, putString, putText } from "./line.ts";
import { isDrawn, isOwnText } from "./own-text.ts";

/**
 * A text's strings, to keep: its own (`own-text.ts`), or its nodes'. A list
 * is copied, for the app may change it before it is compared.
 */
export function saidBy(node: TextInstance): unknown {
  const { children } = node.props;
  if (typeof children !== "object" || children === null) return children;
  if (Array.isArray(children) && isOwnText(children)) return children.slice();
  return node.children
    .filter((child): child is RawTextInstance => child.kind === "raw")
    .map((child) => child.text);
}

/** `said` (`saidBy`) goes into the line, without the list's brackets. */
export function putWords(said: unknown): void {
  if (!Array.isArray(said)) {
    if (isDrawn(said)) putWord(said);
    return;
  }
  let isFirst = true;
  for (let index = 0; index < said.length; index += 1) {
    const word: unknown = said[index];
    if (!isDrawn(word)) continue;
    if (!isFirst) putByte(COMMA);
    isFirst = false;
    putWord(word);
  }
}

function putWord(word: string | number | bigint): void {
  if (typeof word === "string") {
    putString(word);
  } else if (typeof word === "number" && Number.isInteger(word) && word >= 0 && word < 1e9) {
    putByte(QUOTE);
    putCount(word);
    putByte(QUOTE);
  } else {
    putText(`"${word}"`);
  }
}

const COMMA = 44;
const QUOTE = 34;
