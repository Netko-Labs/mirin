import type { NativeEvent } from "../types.ts";

type Protocol = Extract<NativeEvent, { type: "protocol" }>;
type Capability = Exclude<keyof Protocol, "type" | "nodeId" | "patches" | "desktop">;

// Keep the allowlist exhaustive as capabilities are added to NativeEvent.
// A newer host may also send flags this driver doesn't understand.
const CAPABILITIES = Object.keys({
  applicationMenu: true,
  windowPlacement: true,
  desktopEvents: true,
  settle: true,
  activation: true,
  rebase: true,
  selectionHash: true,
  noSelectionEcho: true,
  revisionRebase: true,
  scroll: true,
  imageError: true,
  opaqueSurface: true,
  fieldText: true,
  readOnly: true,
  runFont: true,
  shiftTabKey: true,
  fontWeights: true,
  displayFont: true,
  dots: true,
  pulse: true,
  caretBlink: true,
  motion: true,
  glass: true,
  materialTint: true,
  keepsFocus: true,
  focusGap: true,
  selectedText: true,
  highlightText: true,
  focusCommands: true,
  focusEvents: true,
  groupEnds: true,
  accessRoles: true,
  stateLooks: true,
  tabularFigures: true,
  exclusiveZone: true,
  embed: true,
  embedKeys: true,
  windowControls: true,
  windowControlsOrigin: true,
} satisfies Record<Capability, true>) as Capability[];

export function parseProtocol(record: Record<string, unknown>): Protocol | null {
  const { nodeId, patches } = record;
  if (
    nodeId !== "root" ||
    typeof patches !== "number" ||
    !Number.isSafeInteger(patches) ||
    patches < 0
  )
    return null;
  const event: Protocol = { type: "protocol", nodeId, patches };
  if (record.desktop === 1) event.desktop = 1;
  for (const capability of CAPABILITIES) {
    if (record[capability] === true) event[capability] = true;
  }
  return event;
}
