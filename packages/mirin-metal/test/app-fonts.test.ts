import { expect, test } from "bun:test";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { spawnNativeHost } from "../src/host.ts";

/** A stand-in host: writes the font environment it was started with, then says its protocol. */
async function started(options: Parameters<typeof spawnNativeHost>[1]): Promise<string> {
  const dir = mkdtempSync(join(tmpdir(), "mirin-fonts-"));
  try {
    const script = join(dir, "host");
    writeFileSync(
      script,
      `#!/bin/sh\nprintf '%s|%s|%s|%s' "$MIRIN_METAL_FONT_FILES" "$MIRIN_METAL_FONT" "$MIRIN_METAL_DISPLAY_FONT" "$MIRIN_METAL_MONO_FONT" > "${dir}/started"\nprintf '%s\\n' '{"type":"protocol","nodeId":"root","patches":1}'\ncat > /dev/null\n`,
    );
    chmodSync(script, 0o755);
    const host = spawnNativeHost(script, {
      env: {
        MIRIN_METAL_FONT_FILES: "",
        MIRIN_METAL_FONT: "",
        MIRIN_METAL_DISPLAY_FONT: "",
        MIRIN_METAL_MONO_FONT: "",
      },
      ...options,
    });
    await new Promise<void>((heard) =>
      host.onEvent((event) => {
        if (event.type === "protocol") heard();
      }),
    );
    const closed = new Promise<void>((resolve) => host.onClose(resolve));
    host.close();
    await closed;
    return await Bun.file(join(dir, "started")).text();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a host starts with the app's fonts, its words', display and code families", async () => {
  const fonts = ["/app/fonts/Title.ttf", "/app/fonts/Body.otf"];
  const separator = process.platform === "win32" ? ";" : ":";
  const families = { font: "Body Sans", displayFont: "Title Sans", monoFont: "Code Mono" };
  expect(await started({ fonts, ...families, env: {} })).toBe(
    `${fonts.join(separator)}|Body Sans|Title Sans|Code Mono`,
  );
});

test("no fonts named, none set", async () => {
  expect(await started({ fonts: [] })).toBe("|||");
});
