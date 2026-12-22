/** One native host and one independent editing history per window. */
import { homedir } from "node:os";
import { basename, dirname } from "node:path";
import { useCallback, useReducer, useState } from "react";
import {
  type Application,
  type Bounds,
  type DesktopHostTransport,
  type NativeRoot,
  render,
  Text,
  TextInput,
  View,
} from "../src/index.ts";
import { Action } from "./editor-action.tsx";
import { EditorDraft } from "./editor-draft.ts";
import { type Document, loadDocument } from "./editor-file.ts";
import { EditPanel, type MenuPoint, useEditorMenu } from "./editor-menu.tsx";
import type { EditorPlacement } from "./editor-placement.ts";
import { WindowTools } from "./editor-tools.tsx";

interface WindowState {
  busy: boolean;
  discardRevision?: number;
  confirmDiscard: () => void;
}

interface EditorProps {
  app: Application;
  host: DesktopHostTransport;
  id: string;
  draft: EditorDraft;
  recovered: boolean;
  state: WindowState;
  placement?: EditorPlacement;
  newWindow: (doc: Document) => void;
}

const DEFAULT_STATUS = "Plain text  ·  UTF-8";

function Editor({ app, host, id, draft, recovered, state, newWindow, placement }: EditorProps) {
  const [tools, setTools] = useState(false);
  const [bounds, setBounds] = useState<Bounds>();
  const [point, setPoint] = useState<MenuPoint>();
  const [readOnly, setReadOnly] = useState(false);
  const [status, setStatus] = useState(
    recovered ? "Recovered draft  ·  Review before saving" : DEFAULT_STATUS,
  );
  const [discard, setDiscard] = useState(false);
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  state.confirmDiscard = () => {
    setPoint(undefined);
    setDiscard(true);
  };

  const run = useCallback(
    (task: () => Promise<void>): void => {
      if (state.busy) return;
      state.busy = true;
      void task()
        .catch((error: unknown) => {
          setStatus(error instanceof Error ? error.message : "Action failed");
        })
        .finally(() => {
          state.busy = false;
        });
    },
    [state],
  );

  function changed(message = DEFAULT_STATUS): void {
    setDiscard(false);
    setStatus(message);
    refresh();
  }

  async function open(): Promise<void> {
    const [path] = (await host.desktop.openDialog()) ?? [];
    if (path) newWindow(await loadDocument(path));
  }

  async function save(as: boolean): Promise<void> {
    const path =
      !as && draft.path
        ? draft.path
        : await host.desktop.saveDialog({
            directory: draft.path ? dirname(draft.path) : homedir(),
            name: draft.path ? basename(draft.path) : "Untitled.txt",
          });
    if (!path) return;
    await draft.save(path);
    changed(draft.dirty ? "Saved earlier revision" : "Saved");
    host.setTitle(basename(path));
  }

  function execute(command: string): void {
    setPoint(undefined);
    switch (command) {
      case "open":
        run(open);
        break;
      case "new":
        newWindow({ text: "" });
        break;
      case "close":
        void app.close(id);
        break;
      case "quit":
        void app.quit();
        break;
      case "preview":
        setReadOnly((value) => !value);
        break;
      case "save":
      case "saveAs":
        run(() => save(command === "saveAs"));
        break;
      case "copyAll":
        run(async () => {
          await host.desktop.writeText(draft.text);
          setStatus("Copied to clipboard");
        });
        break;
      case "revert":
        if (!readOnly) run(async () => changed(await draft.revert(host.desktop)));
        break;
      case "undo":
      case "redo":
        if (!readOnly) {
          draft.step(command);
          changed();
        }
        break;
    }
  }

  const menu = useEditorMenu(host, draft, readOnly, execute);
  return (
    <View
      onLayout={setBounds}
      style={{ position: "relative", flex: 1, padding: 18, gap: 13, backgroundColor: "#101725" }}
    >
      <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 7 }}>
        <Action label="New" press={() => execute("new")} />
        <Action label="Open…" press={() => execute("open")} />
        <Action label="Save" press={() => execute("save")} />
        <Action
          label="Edit"
          pressed={!!point}
          press={({ bounds: button }) =>
            setPoint(button ? { x: button.x, y: button.y + button.height + 4 } : { x: 150, y: 54 })
          }
        />
        {draft.path && (
          <Action
            label="Reveal"
            press={() => run(() => host.desktop.revealPath(draft.path ?? ""))}
          />
        )}
        <View style={{ flex: 1 }} />
        <Action label="Window" pressed={tools} press={() => setTools((value) => !value)} />
        <Action label="Read only" pressed={readOnly} press={() => execute("preview")} />
        <Action label="Quit" press={() => execute("quit")} />
      </View>
      <WindowTools
        desktop={host.desktop}
        placement={bounds ? placement : undefined}
        visible={tools}
        status={setStatus}
        run={run}
      />
      <View
        testID="editor-area"
        style={{ flex: 1 }}
        onContextMenu={({ x, y }) => setPoint({ x, y })}
      >
        <TextInput
          testID="editor"
          accessibilityLabel="Document text"
          autoFocus
          multiline
          readOnly={readOnly}
          value={draft.text}
          placeholder="Start writing…"
          onChangeText={(text) => {
            draft.edit(text);
            changed();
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
      </View>
      {discard && draft.dirty ? (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
          <Text style={{ color: "#ffda96" }}>Unsaved changes</Text>
          <View style={{ flex: 1 }} />
          <Action label="Keep editing" press={() => setDiscard(false)} />
          <Action
            label="Discard and close"
            press={() => {
              if (!state.busy) {
                state.discardRevision = draft.revision;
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
            {draft.dirty ? "Unsaved  ·  " : ""}
            {draft.text.length} characters
          </Text>
        </View>
      )}
      {point && bounds && (
        <EditPanel
          items={menu}
          point={point}
          bounds={bounds}
          execute={execute}
          dismiss={() => setPoint(undefined)}
        />
      )}
    </View>
  );
}

export function openEditor(
  app: Application,
  id: string,
  initial: Document | EditorDraft,
  newWindow: EditorProps["newWindow"],
  placement?: EditorPlacement,
  recover?: (draft: EditorDraft) => void,
): { host: DesktopHostTransport; root: NativeRoot } {
  const state: WindowState = { busy: false, confirmDiscard: () => {} };
  const recovered = initial instanceof EditorDraft;
  const draft = recovered ? initial : new EditorDraft(initial);
  const host = app.open(id, {
    title: draft.path ? basename(draft.path) : `Untitled · ${id}`,
    width: 780,
    height: 510,
    minWidth: 560,
    minHeight: 280,
    beforeClose: () => {
      if (state.busy) return false;
      if (!draft.dirty || state.discardRevision === draft.revision) return true;
      state.confirmDiscard();
      return false;
    },
  });
  if (recover && !recovered) {
    host.onExit((exit) => {
      if (state.discardRevision === draft.revision) return;
      const copy = draft.recover(exit);
      if (copy) recover(copy);
    });
  }
  const root = render(
    <Editor {...{ app, host, id, draft, recovered, state, newWindow, placement }} />,
    host,
  );
  return { host, root };
}
