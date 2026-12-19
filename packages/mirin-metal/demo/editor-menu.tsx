import { type ReactElement, useLayoutEffect, useMemo } from "react";
import {
  type ApplicationMenu,
  type ApplicationMenuItem,
  type Bounds,
  type DesktopHostTransport,
  View,
} from "../src/index.ts";
import { Action } from "./editor-action.tsx";
import type { EditorDraft } from "./editor-draft.ts";

type Command = Extract<ApplicationMenuItem, { type: "command" }>;

function command(id: string, label: string, shortcut?: string, disabled = false): Command {
  return { type: "command", id, label, shortcut, disabled };
}

function menus(
  readOnly: boolean,
  undo: boolean,
  redo: boolean,
  revert: boolean,
): { native: ApplicationMenu[]; context: Command[] } {
  const saveAs = command("saveAs", "Save as…", "Cmd+Shift+S");
  const reload = command("revert", "Revert…", "Cmd+R", readOnly || !revert);
  const edit = [
    command("undo", "Undo", "Cmd+Z", readOnly || !undo),
    command("redo", "Redo", "Cmd+Shift+Z", readOnly || !redo),
    command("copyAll", "Copy all"),
  ];
  return {
    native: [
      { label: "Mirin Editor", items: [command("quit", "Quit Mirin Editor", "Cmd+Q")] },
      {
        label: "File",
        items: [
          command("new", "New", "Cmd+N"),
          command("open", "Open…", "Cmd+O"),
          command("save", "Save", "Cmd+S"),
          saveAs,
          reload,
          { type: "separator" },
          command("close", "Close Window", "Cmd+W"),
        ],
      },
      { label: "Edit", items: edit },
      {
        label: "View",
        items: [{ ...command("preview", "Read Only", "Cmd+Shift+R"), checked: readOnly }],
      },
    ],
    context: [...edit, saveAs, reload],
  };
}

export function useEditorMenu(
  host: DesktopHostTransport,
  draft: EditorDraft,
  readOnly: boolean,
  execute: (command: string) => void,
): Command[] {
  const { canUndo, canRedo } = draft;
  const canRevert = !!draft.path || draft.dirty;
  const menu = useMemo(
    () => menus(readOnly, canUndo, canRedo, canRevert),
    [readOnly, canUndo, canRedo, canRevert],
  );
  useLayoutEffect(() => host.desktop.onApplicationMenu(execute), [host, execute]);
  useLayoutEffect(() => {
    // In a passive effect, a fast shortcut meets the old menu and is lost.
    // Older hosts and desktops without a menu can still use the Edit panel.
    void host.desktop.setApplicationMenu(menu.native).catch(() => {});
  }, [host, menu]);
  return menu.context;
}

export interface MenuPoint {
  x: number;
  y: number;
}

export function EditPanel({
  items,
  point,
  bounds,
  execute,
  dismiss,
}: {
  items: Command[];
  point: MenuPoint;
  bounds: Bounds;
  execute: (command: string) => void;
  dismiss: () => void;
}): ReactElement {
  const left = Math.max(6, Math.min(point.x, bounds.width - 172));
  const top = Math.max(6, Math.min(point.y, bounds.height - 232));
  return (
    <View
      style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0 }}
      onPress={dismiss}
      onWindowKeyDown={({ key }) => {
        if (key === "escape") dismiss();
      }}
    >
      <View
        style={{
          position: "absolute",
          left,
          top,
          width: 166,
          padding: 8,
          gap: 4,
          borderRadius: 10,
          backgroundColor: "#324564",
        }}
      >
        {items.map(({ id, label, disabled }) => (
          <Action key={id} label={label} disabled={disabled} press={() => execute(id)} />
        ))}
      </View>
    </View>
  );
}
