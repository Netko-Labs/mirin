/**
 * Typeahead: letters typed in quick succession jump to the next item whose
 * label starts with them (UI SDK's `createTypeahead`). Pure; `useRoving`
 * keeps the buffer.
 */

export interface TypeaheadItem {
  key: string;
  label: string;
  disabled?: boolean;
}

/** How long a pause clears what was typed. */
export const TYPEAHEAD_RESET_MS = 600;

export interface Buffer {
  text: string;
  at: number;
}

/** The buffer after one more character at time `now`. */
export function typed(buffer: Buffer, char: string, now: number): Buffer {
  const fresh = now - buffer.at > TYPEAHEAD_RESET_MS;
  return { text: (fresh ? "" : buffer.text) + char.toLowerCase(), at: now };
}

/**
 * The item to move to: the first enabled one after `from` whose label starts
 * with `text`, wrapping around. A buffer of one repeated letter cycles
 * through the items starting with it, as menus do.
 */
export function match(
  items: readonly TypeaheadItem[],
  text: string,
  from: string | null,
): string | null {
  if (!text) return null;
  const repeated = [...text].every((char) => char === text[0]);
  const query = repeated ? (text[0] ?? "") : text;
  const start = from === null ? -1 : items.findIndex((item) => item.key === from);
  // A longer query may match the current item itself; one letter moves on.
  const offset = repeated ? 1 : 0;
  for (let step = 0; step < items.length; step += 1) {
    const item = items[(start + offset + step + items.length) % items.length];
    if (item && !item.disabled && item.label.toLowerCase().startsWith(query)) return item.key;
  }
  return null;
}

/** A key that types a character into the buffer: one printable character, no ⌃/⌥/❖. */
export function isTypeaheadKey(event: {
  key: string;
  text?: string;
  ctrl: boolean;
  alt: boolean;
  meta: boolean;
}): boolean {
  if (event.ctrl || event.alt || event.meta) return false;
  const text = event.text ?? event.key;
  return text.length === 1 && text.trim() !== "";
}
