/**
 * `scenes` on a stand-in host, driven the way a person would: switch scene,
 * type in the search field, toggle the theme. No process and no compositor:
 * what is timed (or recorded) is the driver alone.
 */

import { type NativeEvent, type NativeRoot, render } from "../../src/index.ts";
import { quiet, type StandIn, type StandInOptions, standIn } from "../lib/standin.ts";
import { listScenes, Scenes } from "../scenes/index.tsx";

const PRESS_BOUNDS = { x: 10, y: 10, width: 80, height: 30 };
const WINDOW = { x: 0, y: 0, width: 1280, height: 800 };

export interface Session {
  host: StandIn;
  root: NativeRoot;
  /** Every sidebar entry (`scene:<entry>`). */
  entries: string[];
  /** The window resized to `width` px: the layout event of the view that fills it. */
  resizeOf(width: number): NativeEvent;
  /** A press on the node with `testID`; throws when nothing has it. */
  pressOf(testID: string): NativeEvent;
  /** The field with `testID` typed in (the whole new value). */
  changeOf(testID: string, value: string): NativeEvent;
  /** Press the node with `testID`; false when nothing has it. */
  press(testID: string): boolean;
  /** Type into the field with `testID` (the whole new value). */
  type(testID: string, value: string): boolean;
  /** Wait for the driver to go quiet, answering each new `onLayout` node as a host would. */
  settle(): Promise<void>;
}

export interface SessionOptions extends StandInOptions {
  initial?: string;
  /** How long without a send counts as quiet. */
  quietMs?: number;
}

export async function openScenes(options: SessionOptions = {}): Promise<Session> {
  const measured = new Set<string>();
  const pending: string[] = [];
  const host = standIn({
    ...options,
    onSend(line) {
      // The ids of views that ask for their layout, as the host would answer them.
      for (const match of line.matchAll(/"id":"(\d+)"[^{}]*?"onLayout":true/g)) {
        const id = match[1];
        if (id !== undefined && !measured.has(id)) {
          measured.add(id);
          pending.push(id);
        }
      }
      options.onSend?.(line);
    },
  });
  const root = render(<Scenes initial={options.initial ?? "settings"} />, host.transport);
  let first = true;
  let windowId: string | undefined;
  const session: Session = {
    host,
    root,
    entries: listScenes(),
    resizeOf(width) {
      if (!windowId) throw new Error("no view asked for the window's layout");
      return { type: "resize", nodeId: windowId, bounds: { ...WINDOW, width } };
    },
    pressOf(testID) {
      const id = root.nodeId(testID);
      if (!id) throw new Error(`no node with testID ${testID}`);
      return { type: "press", nodeId: id, bounds: PRESS_BOUNDS };
    },
    changeOf(testID, value) {
      const id = root.nodeId(testID);
      if (!id) throw new Error(`no node with testID ${testID}`);
      return { type: "change", nodeId: id, value };
    },
    press(testID) {
      if (!root.nodeId(testID)) return false;
      host.emit(session.pressOf(testID));
      return true;
    },
    type(testID, value) {
      if (!root.nodeId(testID)) return false;
      host.emit(session.changeOf(testID, value));
      return true;
    },
    async settle() {
      for (let round = 0; round < 8; round += 1) {
        await quiet(host, options.quietMs ?? 30);
        if (pending.length === 0) return;
        for (const id of pending.splice(0)) {
          // The first is the window's own view; any other a scene's.
          const bounds = first ? WINDOW : { ...WINDOW, width: 200, height: 120 };
          if (first) windowId = id;
          first = false;
          host.emit({ type: "resize", nodeId: id, bounds });
        }
      }
    },
  };
  await session.settle();
  return session;
}
