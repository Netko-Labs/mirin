/** Run with Bun, or as the entry for mirin-metal build. */
import { isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  appPaths,
  createApplication,
  packagedHostPath,
  requestSingleInstance,
  type SecondLaunch,
} from "../src/index.ts";
import type { EditorDraft } from "./editor-draft.ts";
import { loadDocument } from "./editor-file.ts";
import { editorPlacement } from "./editor-placement.ts";
import { openEditor } from "./editor-window.tsx";

const appId = "dev.netko.mirin.editor";
const binaryPath =
  process.env.MIRIN_METAL_PACKAGED === "1"
    ? packagedHostPath()
    : (process.env.MIRIN_METAL_HOST ??
      resolve(import.meta.dir, "../../../crates/mirin-metal/target/debug/mirin-metal-host"));
const app = createApplication({ binaryPath, appId });
let sequence = 0;
let opening = 0;

function add(doc: { text: string; path?: string } | EditorDraft): void {
  const slot = ++sequence;
  const placement = editorPlacement(appPaths(appId).config, slot);
  const { host } = openEditor(
    app,
    String(slot),
    doc,
    add,
    placement,
    process.env.MIRIN_EDITOR_RECOVER === "1" ? add : undefined,
  );
  host.onExit(() => {
    if (!opening && !app.list().length) void instance?.release();
  });
}

async function launch({ args, cwd }: SecondLaunch): Promise<void> {
  opening++;
  try {
    if (!args.length) {
      add({ text: "" });
      if (app.list().length === 1) add({ text: "" });
    }
    for (const arg of args) {
      if (!isAbsolute(arg) && /^[a-z][a-z0-9+.-]*:/i.test(arg) && !arg.startsWith("file:"))
        throw new Error("Expected a file path or local file URL");
      const path = arg.startsWith("file:") ? fileURLToPath(arg) : resolve(cwd, arg);
      add(await loadDocument(path));
    }
  } finally {
    opening--;
    // A second launch may have been reading a file when the last host exited.
    if (!opening && !app.list().length) void instance?.release();
  }
}

const instance = await requestSingleInstance(appId, launch);
if (instance !== null) {
  try {
    await launch({ args: Bun.argv.slice(2), cwd: process.cwd() });
  } catch (error) {
    console.error(error instanceof Error ? error.message : "Could not open document");
    if (!app.list().length) await instance?.release();
    process.exitCode = 1;
  }
}
