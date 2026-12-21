/** A live draft outlasts React renders and can survive a native window exit. */
import type { DesktopServices, HostExit } from "../src/index.ts";
import { type Document, loadDocument, saveDocument } from "./editor-file.ts";

// Bound both the number of small edits and the cost of large pastes.
const MAX_STEPS = 100;
const MAX_UNITS = 2 * 1024 * 1024;

class History {
  readonly #snapshots: string[] = [];
  #units = 0;

  get available(): boolean {
    return this.#snapshots.length > 0;
  }

  push(text: string): void {
    this.#snapshots.push(text);
    this.#units += text.length;
    while (this.#snapshots.length > MAX_STEPS || this.#units > MAX_UNITS) {
      this.#units -= this.#snapshots.shift()?.length ?? 0;
    }
  }

  pop(): string | undefined {
    const text = this.#snapshots.pop();
    this.#units -= text?.length ?? 0;
    return text;
  }
}

export class EditorDraft {
  #path: string | undefined;
  #saved: string;
  #text: string;
  #revision = 0;
  readonly #past = new History();
  #future = new History();

  constructor({ path, text }: Document) {
    this.#path = path;
    this.#saved = text;
    this.#text = text;
  }

  get path(): string | undefined {
    return this.#path;
  }

  get text(): string {
    return this.#text;
  }

  get dirty(): boolean {
    return this.#text !== this.#saved;
  }

  get canUndo(): boolean {
    return this.#past.available;
  }

  get canRedo(): boolean {
    return this.#future.available;
  }

  get revision(): number {
    return this.#revision;
  }

  edit(text: string): void {
    if (text === this.#text) return;
    this.#past.push(this.#text);
    this.#future = new History();
    this.#text = text;
    this.#revision++;
  }

  step(direction: "undo" | "redo"): void {
    const undo = direction === "undo";
    const previous = (undo ? this.#past : this.#future).pop();
    if (previous === undefined) return;
    (undo ? this.#future : this.#past).push(this.#text);
    this.#text = previous;
    this.#revision++;
  }

  async save(path: string): Promise<void> {
    const written = this.#text;
    await saveDocument(path, written, path === this.#path ? this.#saved : undefined);
    this.#path = path;
    this.#saved = written;
    this.#revision++;
  }

  async revert(desktop: Pick<DesktopServices, "confirm">): Promise<string> {
    const revision = this.#revision;
    if (
      !(await desktop.confirm(
        this.#path ? "Reload the file from disk?" : "Reset this draft?",
        "This replaces the current text. Use Undo to restore it.",
      ))
    )
      return "Revert cancelled";
    const changed = "Draft changed. Revert cancelled.";
    if (revision !== this.#revision) return changed;
    const text = this.#path ? (await loadDocument(this.#path)).text : this.#saved;
    if (revision !== this.#revision) return changed;
    this.edit(text);
    this.#saved = text;
    return "Reverted";
  }

  /** Copy only the current text and baseline. Never keep a failed host or a pending save alive. */
  recover({ code, signal }: HostExit): EditorDraft | undefined {
    if (!this.dirty || (signal === null && code === 0)) return;
    const draft = new EditorDraft({ path: this.#path, text: this.#saved });
    draft.edit(this.#text);
    return draft;
  }
}
