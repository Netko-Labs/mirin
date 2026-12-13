/** Each open file has its own host. Save As always asks before writing to disk. */

import { homedir } from "node:os";
import { basename, dirname } from "node:path";
import { useState } from "react";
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

interface WindowState {
  dirty: boolean;
  busy: boolean;
  confirmDiscard: () => void;
}

function Action({ label, press }: { label: string; press: () => void }) {
  return (
    <View
      testID={label}
      accessibilityRole="button"
      accessibilityLabel={label}
      focusable
      onPress={press}
      style={{ padding: 9, borderRadius: 8, backgroundColor: "#25324b" }}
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
