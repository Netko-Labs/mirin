import { expect, test } from "bun:test";
import { mkdtemp, readdir, rm, unlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { EditorDraft } from "../demo/editor-draft.ts";
import { loadDocument } from "../demo/editor-file.ts";

test("undo and redo are bounded, independent and reset on a new edit", () => {
  const draft = new EditorDraft({ text: "" });
  for (let i = 1; i <= 120; i++) draft.edit(String(i));
  for (let i = 0; i < 101; i++) draft.step("undo");
  expect(draft.text).toBe("20");
  expect(draft.canUndo).toBe(false);
  draft.step("redo");
  expect(draft.text).toBe("21");
  draft.edit("other");
  expect(draft.canRedo).toBe(false);
  draft.step("undo");
  expect(draft.text).toBe("21");

  const big = new EditorDraft({ text: "a".repeat(1024 * 1024) });
  big.edit("b".repeat(1024 * 1024));
  big.edit("c".repeat(1024 * 1024));
  big.edit("short");
  big.step("undo");
  big.step("undo");
  expect(big.text.at(0)).toBe("b");
  expect(big.canUndo).toBe(false);
});

test("Revert requires approval for the current revision and can be undone", async () => {
  const draft = new EditorDraft({ text: "initial" });
  draft.edit("draft");
  await draft.revert({ confirm: async () => false });
  expect(draft.text).toBe("draft");
  const reply = Promise.withResolvers<boolean>();
  const pending = draft.revert({ confirm: () => reply.promise });
  draft.edit("newer");
  draft.step("undo");
  reply.resolve(true);
  expect(await pending).toContain("changed");
  expect(draft.text).toBe("draft");
  await draft.revert({ confirm: async () => true });
  expect(draft.text).toBe("initial");
  expect(draft.dirty).toBe(false);
  draft.step("undo");
  expect(draft.dirty).toBe(true);
  expect(draft.text).toBe("draft");
});

test("a stale window cannot save over edits or resurrect a deleted file", async () => {
  const dir = await mkdtemp(join(tmpdir(), "mirin-conflict-"));
  try {
    const path = join(dir, "file.txt");
    await Bun.write(path, "initial");
    const first = new EditorDraft(await loadDocument(path));
    const second = new EditorDraft(await loadDocument(path));
    first.edit("first");
    const writing = first.save(path);
    first.edit("typed during save");
    await writing;
    expect(first.dirty).toBe(true);
    expect(await Bun.file(path).text()).toBe("first");
    second.edit("second");
    await expect(second.save(path)).rejects.toThrow("changed on disk");
    expect(await Bun.file(path).text()).toBe("first");
    expect(second.dirty).toBe(true);
    await second.revert({ confirm: async () => true });
    expect(second.text).toBe("first");
    expect(second.dirty).toBe(false);
    await unlink(path);
    await expect(first.save(path)).rejects.toThrow("changed on disk");
    expect(await readdir(dir)).toEqual([]);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test("recovery only copies dirty drafts after abnormal exits and preserves their original baseline", () => {
  const draft = new EditorDraft({ text: "original" });
  const failure = { code: 42, signal: null };
  expect(draft.recover(failure)).toBeUndefined();
  draft.edit("unfinished");
  expect(draft.recover({ code: 0, signal: null })).toBeUndefined();
  const copy = draft.recover(failure);
  expect(copy?.text).toBe("unfinished");
  expect(copy?.dirty).toBe(true);
  copy?.step("undo");
  expect(copy?.text).toBe("original");
  expect(copy?.dirty).toBe(false);
  expect(draft.text).toBe("unfinished");
});
