import { useEffect, useState } from "react";
import { type DesktopServices, View } from "../src/index.ts";
import { Action } from "./editor-action.tsx";
import type { EditorPlacement } from "./editor-placement.ts";

interface Props {
  desktop: DesktopServices;
  visible: boolean;
  placement?: EditorPlacement;
  status: (message: string) => void;
  run: (operation: () => Promise<void>) => void;
}

/** Keep the listeners and the startup restore independent of the toolbar. */
export function WindowTools({ desktop, visible, placement, status, run }: Props) {
  const [pinned, setPinned] = useState(false);
  useEffect(() => {
    if (placement)
      run(async () => {
        if (await placement.restore(desktop)) status("Restored window position");
      });
  }, [desktop, placement, run, status]);
  useEffect(() => {
    const offDisplay = desktop.onDisplayChange((change) => status(`Display ${change.kind}`));
    const offSleep = desktop.onSystemSleep(() => status("Going to sleep"));
    const offWake = desktop.onSystemWake(() => status("System awake"));
    return () => {
      offDisplay();
      offSleep();
      offWake();
    };
  }, [desktop, status]);

  async function center(next: boolean): Promise<void> {
    const [current, displays] = await Promise.all([desktop.windowBounds(), desktop.displays()]);
    const index = displays.findIndex((d) => d.id === current.displayId);
    if (next && displays.length < 2) {
      status("No other display connected");
      return;
    }
    const target = displays[next ? (index + 1) % displays.length : Math.max(0, index)];
    if (!target) throw new Error("No display available");
    const area = target.workArea;
    await desktop.setWindowBounds({
      ...current,
      displayId: target.id,
      x: area.x - target.x + (area.width - current.width) / 2,
      y: area.y - target.y + (area.height - current.height) / 2,
    });
    status(next ? "Moved to next display" : "Window centered");
  }

  if (!visible) return null;
  return (
    <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 7 }}>
      <Action
        label="Pin"
        pressed={pinned}
        press={() =>
          run(async () => {
            await desktop.setAlwaysOnTop(!pinned);
            setPinned(!pinned);
            status(pinned ? "Normal window order" : "Pinned above other windows");
          })
        }
      />
      <Action label="Center" press={() => run(() => center(false))} />
      <Action label="Next display" press={() => run(() => center(true))} />
      <View style={{ flex: 1 }} />
      {placement && (
        <>
          <Action
            label="Remember"
            press={() =>
              run(async () => {
                await placement.remember(desktop);
                status("Saved window position");
              })
            }
          />
          <Action
            label="Restore"
            press={() =>
              run(async () => {
                status(
                  (await placement.restore(desktop))
                    ? "Restored window position"
                    : "No saved position",
                );
              })
            }
          />
          <Action
            label="Forget"
            press={() =>
              run(async () => {
                await placement.forget();
                status("Cleared saved position");
              })
            }
          />
        </>
      )}
    </View>
  );
}
