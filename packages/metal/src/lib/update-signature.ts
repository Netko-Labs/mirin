/** Verify the exact standalone application layout that Metal builds. */
import { join } from "node:path";
import { validateAppId } from "./app-directories.ts";

async function run(command: string[]): Promise<string> {
  const tool = Bun.spawn(command, {
    env: { PATH: "/usr/bin:/bin", LC_ALL: "C" },
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
    timeout: 30_000,
  });
  const [code, output, diagnostic] = await Promise.all([
    tool.exited,
    new Response(tool.stdout).text(),
    new Response(tool.stderr).text(),
  ]);
  if (code !== 0) throw new Error("macOS could not verify the application signature or identity");
  return output || diagnostic;
}

export async function plistValue(root: string, key: string): Promise<string> {
  const info = join(root, "Contents/Info.plist");
  return (await run(["/usr/bin/plutil", "-extract", key, "raw", "-o", "-", info])).trimEnd();
}

/** A locally signed build can test an Ed25519-signed release locally. A
 * Developer ID app must retain the same Apple-anchored team and identifier. */
export async function macIdentity(root: string, id: string): Promise<string> {
  validateAppId(id);
  if (
    (await plistValue(root, "CFBundleIdentifier")) !== id ||
    (await plistValue(root, "CFBundleExecutable")) !== "app"
  )
    throw new Error("Unexpected application bundle identity");
  // A bundle can be validly signed but lack a runnable slice for this release.
  const architecture = process.arch === "arm64" ? "arm64" : "x86_64";
  const display = ["/usr/bin/codesign", "--display", "--architecture", architecture];
  await run([...display, join(root, "Contents/MacOS/mirin-metal-host")]);
  const details = await run([...display, "--verbose=4", root]);
  const team = details.match(/^TeamIdentifier=([A-Z0-9]{10})$/m)?.[1];
  const local = /^Signature=adhoc$/m.test(details);
  if (!team && !local) throw new Error("Expected a matching signing team or local signature");
  const requirement = [`identifier "${id}"`];
  if (team) requirement.push("anchor apple generic", `certificate leaf[subject.OU] = "${team}"`);
  await run([
    "/usr/bin/codesign",
    "--verify",
    "--deep",
    "--strict",
    "--all-architectures",
    `-R=${requirement.join(" and ")}`,
    root,
  ]);
  return team ?? "adhoc";
}
