// Install one platform's packed host as npm would, then start it: bun scripts/check-host-package.ts TARGET OUT
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { crateVersion, HOST, parseTarget, publishOrder } from "./lib/host-packages.ts";

const target = parseTarget(Bun.argv[2]);
const out = resolve(Bun.argv[3] ?? "");
const manifest = Bun.file(join(import.meta.dir, "../crates/mirin-metal/Cargo.toml"));
const version = crateVersion(await manifest.text());
const folder = mkdtempSync(join(tmpdir(), "mirin-install-"));
try {
  for (const { name, file } of publishOrder(version)) {
    if (name !== HOST && name !== `${HOST}-${target}`) continue;
    const into = join(folder, "node_modules", name);
    mkdirSync(into, { recursive: true });
    // Through stdin: Git Bash's tar reads the C: of a Windows path as a remote host.
    const tar = Bun.spawnSync(["tar", "-xz", "-f", "-", "--strip-components=1"], {
      cwd: into,
      stdin: await Bun.file(join(out, file)).bytes(),
    });
    if (tar.exitCode !== 0) throw new Error(tar.stderr.toString());
  }
  const { hostPath } = await import(
    pathToFileURL(join(folder, "node_modules", HOST, "src/index.ts")).href
  );
  // Deferred: it announces itself and waits for a tree, without a window.
  const host = Bun.spawn([hostPath(target)], {
    env: { ...process.env, MIRIN_METAL_DEFERRED: "1" },
    stdin: "pipe",
    stdout: "pipe",
    stderr: "inherit",
  });
  const timer = setTimeout(() => host.kill(), 20_000);
  let text = "";
  for await (const chunk of host.stdout) {
    text += Buffer.from(chunk).toString();
    if (text.includes("\n")) break;
  }
  clearTimeout(timer);
  host.kill();
  await host.exited;
  const hello = JSON.parse(text.split("\n")[0] ?? "");
  if (hello.type !== "protocol" || hello.hostVersion !== version)
    throw new Error(`Expected host ${version}, got ${text.slice(0, 200)}`);
  console.log(`${target} host ${version} installs and starts`);
} finally {
  // Windows can hold the executable for a moment after it exits.
  rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
