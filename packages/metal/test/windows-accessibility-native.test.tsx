/** Exercise the Windows accessibility provider through UI Automation. No
 * pointer movement, simulated input, global tree scan or system preference. */
import { expect, test } from "bun:test";
import { useState } from "react";
import { parseNativeEvent } from "../src/host.ts";
import { type NativeEvent, type NativeTransport, render, Text, View } from "../src/index.ts";
import { markAnnounces } from "../src/lib/handshake.ts";

const binary = process.env.MIRIN_METAL_TEST_HOST;

// Start from our child's HWND only. Both the process and the unique title
// must match before querying descendants or invoking a control.
const automation = `
$ErrorActionPreference = 'Stop'
try {
    Add-Type -AssemblyName UIAutomationTypes, UIAutomationClient
} catch {
    exit 72
}
$fixture = Get-Process -Id ([int]$env:MIRIN_TEST_PID)
$clock = [System.Diagnostics.Stopwatch]::StartNew()
$invoked = $false
$buttonType = [System.Windows.Automation.ControlType]::Button
$role = [System.Windows.Automation.PropertyCondition]::new(
    [System.Windows.Automation.AutomationElement]::ControlTypeProperty, $buttonType)
while ($clock.Elapsed.TotalSeconds -lt 20) {
    Start-Sleep -Milliseconds 100
    $fixture.Refresh()
    if ($fixture.HasExited) { throw 'Fixture exited before UI Automation completed' }
    if ($fixture.MainWindowHandle -eq [IntPtr]::Zero -or
        $fixture.MainWindowTitle -cne $env:MIRIN_TEST_TITLE) { continue }
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($fixture.MainWindowHandle)
    if ($window.Current.ProcessId -ne $fixture.Id) { throw 'Unexpected window owner' }
    $label = if ($invoked) { 'Counter 1' } else { 'Counter 0' }
    $name = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty, $label)
    $condition = [System.Windows.Automation.AndCondition]::new($role, $name)
    $button = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
    if ($null -eq $button) { continue }
    if ($button.Current.ProcessId -ne $fixture.Id -or $button.Current.Name -cne $label -or
        $button.Current.ControlType -ne $buttonType) { throw 'Unexpected accessible button' }
    if ($invoked) {
        Write-Output 'Button Counter 1'
        exit 0
    }
    $action = $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
    $action.Invoke()
    $invoked = $true
}
if ($invoked) { throw 'The button label did not change after Invoke' }
throw 'The named button was absent from the fixture accessibility tree'
`;

function Counter() {
  const [count, setCount] = useState(0);
  return (
    <View style={{ flex: 1, padding: 20 }}>
      <View
        accessibilityRole="button"
        accessibilityLabel={`Counter ${count}`}
        onPress={() => setCount((current) => current + 1)}
        style={{ padding: 12 }}
      >
        <Text>Increment</Text>
      </View>
    </View>
  );
}

const clients = ["pwsh.exe", "powershell.exe"].map((executable) => [
  executable,
  "-NoLogo",
  "-NoProfile",
  "-NonInteractive",
  "-Command",
  automation,
]);

async function invoke(pid: number, title: string, commands = clients): Promise<string> {
  // Only fall back before Invoke, when PowerShell is missing or the script
  // could not load the UI Automation assemblies (exit 72).
  for (const command of commands) {
    let client: Bun.Subprocess<"ignore", "pipe", "inherit">;
    try {
      client = Bun.spawn(command, {
        env: { ...process.env, MIRIN_TEST_PID: String(pid), MIRIN_TEST_TITLE: title },
        stdin: "ignore",
        stdout: "pipe",
        stderr: "inherit",
        timeout: 27_000,
      });
    } catch (error) {
      if (error instanceof Error && "code" in error && error.code === "ENOENT") continue;
      throw error;
    }
    const [code, output] = await Promise.all([client.exited, new Response(client.stdout).text()]);
    if (code === 72) continue;
    if (code !== 0) throw new Error(`UI Automation client exited with code ${code}`);
    return output.trim();
  }
  throw new Error("No PowerShell client with Windows UI Automation is available");
}

test("UI Automation falls back when the first executable or its assemblies are missing", async () => {
  const fallback = [process.execPath, "-e", "console.log('fallback')"];
  for (const missing of [
    [`missing-${crypto.randomUUID()}.exe`],
    [process.execPath, "-e", "process.exit(72)"],
  ]) {
    expect(await invoke(process.pid, "fixture", [missing, fallback])).toBe("fallback");
  }
});

test("a failed UI Automation action is never replayed", async () => {
  await expect(
    invoke(process.pid, "fixture", [
      [process.execPath, "-e", "process.exit(1)"],
      [process.execPath, "-e", "console.log('unexpected retry')"],
    ]),
  ).rejects.toThrow("exited with code 1");
});

test.skipIf(process.platform !== "win32" || !binary)(
  "UI Automation sees the real window's named button and Invoke updates React",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const title = `Mirin UI Automation ${crypto.randomUUID()}`;
    // Keep the process handle to target only this host instance. Use the
    // renderer and its normal protocol negotiation for both tree revisions.
    const child = Bun.spawn([binary], {
      stdin: "pipe",
      stdout: "pipe",
      stderr: "inherit",
      env: {
        ...process.env,
        MIRIN_METAL_TITLE: title,
        MIRIN_METAL_SIZE: "320x160",
        MIRIN_METAL_DEFERRED: undefined,
      },
    });
    const receivers: ((event: NativeEvent) => void)[] = [];
    const transport = markAnnounces<NativeTransport>({
      send(line) {
        child.stdin.write(`${line}\n`);
        void child.stdin.flush();
      },
      onEvent(listener) {
        receivers.push(listener);
      },
      onClose(listener) {
        void child.exited.then(listener);
      },
      simulate() {
        throw new Error("Expected a real UI Automation action");
      },
      close() {
        void child.stdin.end();
      },
    });
    const root = render(<Counter />, transport);
    const events = (async () => {
      const decoder = new TextDecoder();
      let pending = "";
      const reader = child.stdout.getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) return;
        const lines = (pending + decoder.decode(value, { stream: true })).split("\n");
        pending = lines.pop() ?? "";
        for (const line of lines) {
          const event = parseNativeEvent(line);
          if (event) for (const receive of receivers) receive(event);
        }
      }
    })();
    try {
      expect(await invoke(child.pid, title)).toBe("Button Counter 1");
      expect(root.lastTree()).toContain("Counter 1");
    } finally {
      root.unmount();
      if ((await Promise.race([child.exited, Bun.sleep(1500).then(() => null)])) === null)
        child.kill();
      await events;
    }
  },
  40_000,
);
