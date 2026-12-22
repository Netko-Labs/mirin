/** Decode the host's window, input and rendering events after NDJSON framing. */
import type { Bounds, LayoutNode, Modifiers, NativeEvent, TextInputKey } from "../types.ts";
import { isPath } from "./desktop-wire.ts";
import { parseProtocol } from "./protocol.ts";

const TEXT_INPUT_KEYS: ReadonlySet<unknown> = new Set<TextInputKey>([
  "Escape",
  "ArrowUp",
  "ArrowDown",
  "Shift+Tab",
]);

function isTextInputKey(value: unknown): value is TextInputKey {
  return TEXT_INPUT_KEYS.has(value);
}

export function nativeEventFromRecord(record: Record<string, unknown>): NativeEvent | null {
  if (typeof record.nodeId !== "string") {
    return null;
  }
  if (record.type === "chrome") {
    return record.nodeId === "root" ? parseChromeEvent(record) : null;
  }
  if (record.type === "active") {
    return record.nodeId === "root" && typeof record.active === "boolean"
      ? { type: "active", nodeId: "root", active: record.active }
      : null;
  }
  if (record.type === "scale") {
    const { scale } = record;
    return record.nodeId === "root" && isFiniteNumber(scale) && scale > 0
      ? { type: "scale", nodeId: "root", scale }
      : null;
  }
  if (record.type === "appearance") {
    const { appearance } = record;
    return record.nodeId === "root" && (appearance === "light" || appearance === "dark")
      ? { type: "appearance", nodeId: "root", appearance }
      : null;
  }
  if (record.type === "glass") {
    const { drawing, tone } = record;
    if (record.nodeId !== "root" || typeof drawing !== "boolean") return null;
    const said = typeof tone === "string" && /^#[0-9a-f]{6}$/i.test(tone) ? tone : null;
    return {
      type: "glass",
      nodeId: "root",
      drawing,
      tone: said,
      ...(record.untinted === true ? { untinted: true } : {}),
    };
  }
  if (record.type === "frame" || record.type === "close-request") {
    return record.nodeId === "root" ? { type: record.type, nodeId: "root" } : null;
  }
  const nodeId = record.nodeId;
  const bounds = parseBounds(record.bounds);
  const withBounds = bounds ? { bounds } : {};
  switch (record.type) {
    case "press": {
      const modifiers = parseModifiers(record);
      return { type: "press", nodeId, ...withBounds, ...(modifiers ? { modifiers } : {}) };
    }
    case "visibility":
      return nodeId === "root" && typeof record.visible === "boolean"
        ? { type: "visibility", nodeId: "root", visible: record.visible }
        : null;
    case "protocol":
      return parseProtocol(record);
    case "settled":
      return nodeId === "root" && typeof record.quiet === "boolean"
        ? {
            type: "settled",
            nodeId: "root",
            quiet: record.quiet,
            ...(typeof record.scene === "string" ? { scene: record.scene } : {}),
            ...(typeof record.frames === "string" ? { frames: record.frames } : {}),
          }
        : null;
    case "resync":
      return nodeId === "root"
        ? {
            type: "resync",
            nodeId: "root",
            reason: typeof record.value === "string" ? record.value : "",
          }
        : null;
    case "typing":
      return nodeId === "root" && typeof record.typing === "boolean"
        ? { type: "typing", nodeId: "root", typing: record.typing }
        : null;
    case "focus":
      return typeof record.focused === "boolean" && typeof record.visible === "boolean"
        ? {
            type: "focus",
            nodeId,
            focused: record.focused,
            visible: record.focused && record.visible,
          }
        : null;
    case "accessaction":
      return record.value === "increment" || record.value === "decrement"
        ? { type: "accessaction", nodeId, action: record.value }
        : null;
    case "hover":
      return typeof record.hovered === "boolean"
        ? { type: "hover", nodeId, hovered: record.hovered, ...withBounds }
        : null;
    case "pointer": {
      const { phase, x, y } = record;
      if (phase !== "down" && phase !== "move" && phase !== "up" && phase !== "hover") return null;
      if (!isFiniteNumber(x) || !isFiniteNumber(y)) return null;
      const modifiers = parseModifiers(record);
      return {
        type: "pointer",
        nodeId,
        phase,
        x,
        y,
        ...withBounds,
        ...(modifiers ? { modifiers } : {}),
      };
    }
    case "resize":
      return bounds ? { type: "resize", nodeId, bounds } : null;
    case "contextmenu": {
      if (!isFiniteNumber(record.x) || !isFiniteNumber(record.y)) return null;
      const modifiers = parseModifiers(record);
      return {
        type: "contextmenu",
        nodeId,
        x: record.x,
        y: record.y,
        ...(typeof record.offset === "number" ? { offset: record.offset } : {}),
        ...(modifiers ? { modifiers } : {}),
      };
    }
    case "layout":
      return nodeId === "root" && Array.isArray(record.nodes)
        ? { type: "layout", nodeId: "root", nodes: record.nodes.flatMap(parseLayoutNode) }
        : null;
    case "runpress": {
      const { run, offset } = record;
      if (!isIndex(run) || !isIndex(offset)) return null;
      const modifiers = parseModifiers(record) ?? {
        shift: false,
        control: false,
        alt: false,
        super: false,
      };
      return { type: "runpress", nodeId, run, offset, modifiers };
    }
    case "scroll": {
      const bounds = parseBounds(record);
      const { contentWidth, contentHeight } = record;
      if (!bounds || !isFiniteNumber(contentWidth) || !isFiniteNumber(contentHeight)) return null;
      return { type: "scroll", nodeId, ...bounds, contentWidth, contentHeight };
    }
    case "imageerror":
      return typeof record.value === "string"
        ? { type: "imageerror", nodeId, error: record.value }
        : null;
    case "selection": {
      const { start, end, textHash } = record;
      if (!isIndex(start) || !isIndex(end) || end < start || !isOptionalHash(textHash)) return null;
      return typeof textHash === "number"
        ? { type: "selection", nodeId, start, end, textHash }
        : { type: "selection", nodeId, start, end };
    }
    case "change": {
      const { value, baseHash, textHash } = record;
      if (typeof value !== "string" || !isOptionalHash(baseHash) || !isOptionalHash(textHash))
        return null;
      return {
        type: "change",
        nodeId,
        value,
        ...(typeof baseHash === "number" ? { baseHash } : {}),
        ...(typeof textHash === "number" ? { textHash } : {}),
      };
    }
    case "submit":
      return typeof record.value === "string"
        ? { type: "submit", nodeId, value: record.value }
        : null;
    case "keydown":
    case "windowkey": {
      const { key, text, ctrl, alt, shift, meta, repeat, pasted } = record;
      if (typeof key !== "string") return null;
      const info = {
        key,
        ...(typeof text === "string" ? { text } : {}),
        ctrl: ctrl === true,
        alt: alt === true,
        shift: shift === true,
        meta: meta === true,
        repeat: repeat === true,
      };
      return record.type === "keydown"
        ? { type: "keydown", nodeId, ...info }
        : { type: "windowkey", nodeId, ...info, ...(typeof pasted === "string" ? { pasted } : {}) };
    }
    case "wheel":
      return isFiniteNumber(record.dx) && isFiniteNumber(record.dy)
        ? { type: "wheel", nodeId, dx: record.dx, dy: record.dy }
        : null;
    case "drop": {
      const { phase, x, y, paths, ctrl, alt, shift } = record;
      if (phase !== "enter" && phase !== "over" && phase !== "leave" && phase !== "drop")
        return null;
      if (!isFiniteNumber(x) || !isFiniteNumber(y)) return null;
      if (!Array.isArray(paths) || !paths.every(isPath)) return null;
      if ((phase === "leave") !== (paths.length === 0)) return null;
      if ([ctrl, alt, shift].some((value) => value !== undefined && typeof value !== "boolean")) {
        return null;
      }
      return {
        type: "drop",
        nodeId,
        phase,
        x,
        y,
        paths,
        ctrl: ctrl === true,
        alt: alt === true,
        shift: shift === true,
      };
    }
    case "dragend":
      return typeof record.dropped === "boolean"
        ? { type: "dragend", nodeId, dropped: record.dropped }
        : null;
    case "key":
      return isTextInputKey(record.value) ? { type: "key", nodeId, value: record.value } : null;
    default:
      return null;
  }
}

/** The modifiers a press, a right-click or a pointer phase carries (`meta` is Super); undefined from an older host that sends none. */
function parseModifiers(record: Record<string, unknown>): Modifiers | undefined {
  const { shift, ctrl, alt, meta } = record;
  if ([shift, ctrl, alt, meta].every((held) => held === undefined)) return undefined;
  return { shift: shift === true, control: ctrl === true, alt: alt === true, super: meta === true };
}

function parseChromeEvent(record: Record<string, unknown>): NativeEvent | null {
  const { titleBar } = record;
  if (titleBar !== "standard" && titleBar !== "unified") return null;
  if (record.controls === null) return { type: "chrome", nodeId: "root", titleBar, controls: null };
  const controls = parseBounds(record.controls);
  if (!controls) return null;
  const movable = record.movable === true ? { movable: true } : {};
  return { type: "chrome", nodeId: "root", titleBar, controls, ...movable };
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function isIndex(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

// Older hosts omit the hash. A malformed hash cannot identify the text of an edit.
function isOptionalHash(value: unknown): value is number | undefined {
  return value === undefined || (isIndex(value) && value <= 0xffffffff);
}

export function parseBounds(value: unknown): Bounds | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const { x, y, width, height } = value as Record<string, unknown>;
  if (!isFiniteNumber(x) || !isFiniteNumber(y) || !isFiniteNumber(width) || !isFiniteNumber(height))
    return undefined;
  return { x, y, width, height };
}

function parseLayoutNode(value: unknown): LayoutNode[] {
  if (
    typeof value !== "object" ||
    value === null ||
    !("id" in value) ||
    typeof value.id !== "string"
  )
    return [];
  const bounds = parseBounds(value);
  return bounds ? [{ id: value.id, ...bounds }] : [];
}
