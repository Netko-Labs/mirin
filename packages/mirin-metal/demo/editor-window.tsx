/** Each open file has its own host. Save As always asks before writing to disk. */

import { homedir } from "node:os";
import { basename, dirname } from "node:path";
import { useEffect, useLayoutEffect, useState } from "react";
import {
  type Application,
  type DesktopHostTransport,
  type NativeRoot,
  render,
  Text,
  TextInput,
  View,
} from "../src/index.ts";
import { type Document, loadDocument, saveDocument } from "./editor-file.ts";

const menus = [
  {
    label: "Mirin Editor",
    items: [{ type: "command", id: "quit", label: "Quit Mirin Editor", shortcut: "Cmd+Q" }],
  },
  {
    label: "File",
    items: [
      { type: "command", id: "new", label: "New", shortcut: "Cmd+N" },
      { type: "command", id: "open", label: "Open…", shortcut: "Cmd+O" },
      { type: "command", id: "save", label: "Save As…", shortcut: "Cmd+Shift+S" },
      { type: "separator" },
      { type: "command", id: "close", label: "Close Window", shortcut: "Cmd+W" },
    ],
  },
] as const;

interface WindowState {
  dirty: boolean;
  busy: boolean;
  confirmDiscard: () => void;
}

function Action({
  label,
  press,
  pressed,
}: {
  label: string;
  press: () => void;
  pressed?: boolean;
}) {
  return (
    <View
      testID={label}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={pressed === undefined ? undefined : { pressed }}
      focusable
      onPress={press}
      style={{ padding: 9, borderRadius: 8, backgroundColor: pressed ? "#216076" : "#25324b" }}
    >
      <Text style={{ color: "#e1eaff", fontSize: 13 }}>{label}</Text>
    </View>
  );
}

interface EditorProps {
  app: Application;
  host: DesktopHostTransport;
  id: string;
  initial: Document;
  state: WindowState;
  newWindow: (doc: Document) => void;
}

function Editor({ app, host, id, initial, state, newWindow }: EditorProps) {
  const [doc, setDoc] = useState(initial);
  const [saved, setSaved] = useState(initial.text);
  const [readOnly, setReadOnly] = useState(false);
  const [status, setStatus] = useState("Plain text  ·  UTF-8");
  const [discard, setDiscard] = useState(false);
  state.confirmDiscard = () => setDiscard(true);

  function run(task: () => Promise<void>): void {
    if (state.busy) return;
    state.busy = true;
    void task()
      .catch((error: unknown) => {
        setStatus(error instanceof Error ? error.message : "Action failed");
      })
      .finally(() => {
        state.busy = false;
      });
  }

  async function open(): Promise<void> {
    const [path] = (await host.desktop.openDialog()) ?? [];
    if (path) newWindow(await loadDocument(path));
  }

  async function save(): Promise<void> {
    const path = await host.desktop.saveDialog({
      directory: doc.path ? dirname(doc.path) : homedir(),
      name: doc.path ? basename(doc.path) : "Untitled.txt",
    });
    if (!path) return;
    // The user may keep typing while a portal is open. Only mark the
    // snapshot we actually wrote as saved.
    const written = doc.text;
    await saveDocument(path, written);
    setSaved(written);
    setDoc((current) => ({ ...current, path }));
    setStatus("Saved a copy");
    host.setTitle(basename(path));
  }

  // Install once per host. Subscribe to the latest committed document so a
  // menu action uses the same draft and close checks as a toolbar click.
  useLayoutEffect(() =>
    host.desktop.onApplicationMenu((command) => {
      if (command === "open") run(open);
      if (command === "save") run(save);
      if (command === "new") newWindow({ text: "" });
      if (command === "close") void app.close(id);
      if (command === "quit") void app.quit();
      if (command === "preview") setReadOnly((value) => !value);
    }),
  );
  useEffect(() => {
    if (process.platform !== "darwin") return;
    void host.desktop
      .setApplicationMenu([
        ...menus,
        {
          label: "View",
          items: [
            {
              type: "command",
              id: "preview",
              label: "Read Only",
              shortcut: "Cmd+Shift+R",
              checked: readOnly,
            },
          ],
        },
      ])
      .catch(() => setStatus("Use toolbar controls"));
  }, [host, readOnly]);

  state.dirty = doc.text !== saved;
  return (
    <View style={{ flex: 1, padding: 18, gap: 13, backgroundColor: "#101725" }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 7 }}>
        <Action label="New" press={() => newWindow({ text: "" })} />
        <Action label="Open…" press={() => run(open)} />
        <Action label="Save as…" press={() => run(save)} />
        <Action
          label="Copy all"
          press={() =>
            run(async () => {
              await host.desktop.writeText(doc.text);
              setStatus("Copied to clipboard");
            })
          }
        />
        {doc.path && (
          <Action label="Reveal" press={() => run(() => host.desktop.revealPath(doc.path ?? ""))} />
        )}
        <View style={{ flex: 1 }} />
        <Action label="Read only" pressed={readOnly} press={() => setReadOnly((value) => !value)} />
        <Action
          label="Quit"
          press={() => {
            void app.quit();
          }}
        />
      </View>
      <TextInput
        testID="editor"
        accessibilityLabel="Document text"
        autoFocus
        multiline
        readOnly={readOnly}
        value={doc.text}
        placeholder="Start writing…"
        onChangeText={(text) => {
          state.dirty = text !== saved;
          setDoc((current) => ({ ...current, text }));
          setDiscard(false);
          setStatus("Plain text  ·  UTF-8");
        }}
        style={{
          flex: 1,
          width: "100%",
          padding: 18,
          borderRadius: 10,
          fontSize: 17,
          backgroundColor: "#182338",
          color: "#ebf0fc",
          focusBorderColor: "#70d6ec",
        }}
      />
      {discard && state.dirty ? (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
          <Text style={{ color: "#ffda96" }}>Unsaved changes</Text>
          <View style={{ flex: 1 }} />
          <Action label="Keep editing" press={() => setDiscard(false)} />
          <Action
            label="Discard and close"
            press={() => {
              if (!state.busy) {
                state.dirty = false;
                void app.close(id);
              }
            }}
          />
        </View>
      ) : (
        <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
          <Text style={{ color: "#a6b5cf", fontSize: 13 }}>{status}</Text>
          <Text style={{ color: "#81d2e6", fontSize: 13 }}>
            {readOnly ? "Read only  ·  " : ""}
            {state.dirty ? "Unsaved  ·  " : ""}
            {doc.text.length} characters
          </Text>
        </View>
      )}
    </View>
  );
}

export function openEditor(
  app: Application,
  id: string,
  initial: Document,
  newWindow: EditorProps["newWindow"],
): { host: DesktopHostTransport; root: NativeRoot } {
  const state: WindowState = { busy: false, dirty: false, confirmDiscard: () => {} };
  const host = app.open(id, {
    title: initial.path ? basename(initial.path) : `Untitled · ${id}`,
    width: 780,
    height: 510,
    minWidth: 560,
    minHeight: 280,
    beforeClose: () => {
      if (state.busy) return false;
      if (state.dirty) state.confirmDiscard();
      return !state.dirty;
    },
  });
  const root = render(<Editor {...{ app, host, id, initial, state, newWindow }} />, host);
  return { host, root };
}
