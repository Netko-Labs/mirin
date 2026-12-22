/** A resident job with a tray menu. Run from source or build it as an app
 * for notifications on macOS. No login item or global shortcut is installed. */
import { resolve } from "node:path";
import { useEffect, useRef, useState } from "react";
import { packagedHostPath, render, spawnNativeHost, Text, View } from "../src/index.ts";
import { Action } from "./editor-action.tsx";

const appId = "dev.netko.mirin.background";
const binary =
  process.env.MIRIN_METAL_PACKAGED === "1"
    ? packagedHostPath()
    : (process.env.MIRIN_METAL_HOST ??
      resolve(import.meta.dir, "../../../crates/mirin-metal/target/debug/mirin-metal-host"));
const host = spawnNativeHost(binary, { appId, deferred: true });
const desktop = host.desktop;
const options = { title: "Background job", width: 520, height: 250 };
let hidden = false;

async function show(): Promise<void> {
  if (hidden) {
    hidden = false;
    host.open(options);
  } else await desktop.focus();
}

function Background() {
  const [tray, setTray] = useState(false);
  const [running, setRunning] = useState(false);
  const [status, setStatus] = useState("Ready");
  const cancel = useRef(false);
  useEffect(() => {
    const offShow = desktop.onTray(show);
    const offQuit = desktop.onTrayQuit(() => host.close());
    const icon =
      process.platform === "darwin"
        ? "tray"
        : process.platform === "win32"
          ? "information"
          : "system-run";
    void desktop
      .setTray({ title: options.title, icon, menu: true })
      .then(() => setTray(true))
      .catch(() => setStatus("No tray available. Keep this window open."));
    return () => {
      offShow();
      offQuit();
      cancel.current = true;
    };
  }, []);

  async function start(): Promise<void> {
    if (running) return;
    cancel.current = false;
    setRunning(true);
    try {
      await desktop.withIdleSleepPrevented(async () => {
        await desktop.setBadge(1).catch(() => {});
        for (let step = 0; step <= 20 && !cancel.current; step++) {
          setStatus(`Processing sample job · ${step * 5}%`);
          await desktop.setProgress(step / 20).catch(() => {});
          await Bun.sleep(400);
        }
      });
      setStatus(cancel.current ? "Cancelled" : "Complete");
      if (hidden && !cancel.current)
        await desktop.notify("Job complete", "Open the job window", show).catch(() => {
          setStatus("Complete. Notifications unavailable.");
        });
    } catch {
      setStatus("Couldn't keep the computer awake for the job.");
    } finally {
      await Promise.allSettled([desktop.setBadge(null), desktop.setProgress(null)]);
      setRunning(false);
    }
  }

  return (
    <View style={{ flex: 1, backgroundColor: "#101725", padding: 24, gap: 16 }}>
      <Text style={{ color: "#ebf0fc", fontSize: 22 }}>Background job</Text>
      <Text style={{ color: "#a6b5cf", fontSize: 15 }}>{status}</Text>
      <View style={{ flexDirection: "row", gap: 8 }}>
        <Action
          label={running ? "Cancel" : "Start job"}
          press={() => {
            if (running) cancel.current = true;
            else void start();
          }}
        />
        {tray && (
          <Action
            label="Hide to tray"
            press={() => {
              hidden = true;
              host.hide();
            }}
          />
        )}
        <Action label="Quit" press={() => host.close()} />
      </View>
    </View>
  );
}

render(<Background />, host);
host.open(options);
