/** A signed Linux driver release can replace only the running app.
 * The feed cannot supply a destination, restart command or arguments. */
import { constants } from "node:fs";
import { type FileHandle, link, lstat, open, rename, stat, unlink } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import type { UpdateCandidate } from "../updates.ts";

// Injected by mirin-metal build. An environment variable cannot opt a script in.
declare const MIRIN_COMPILED_APP_ID: string;
type Installer = NonNullable<UpdateCandidate["installAndRestart"]>;
type Binary = { size: number; sha256: string };

async function verify(
  path: string,
  sha256: string,
  size?: number,
  copy?: FileHandle,
): Promise<void> {
  const input = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const info = await input.stat();
    const limit = size ?? info.size;
    if (!info.isFile() || info.size !== limit || limit < 1)
      throw new Error("Expected a regular update file of the signed size");
    const hash = new Bun.CryptoHasher("sha256");
    const buffer = new Uint8Array(128 * 1024);
    let total = 0;
    for (;;) {
      const { bytesRead } = await input.read(buffer, 0, buffer.length, null);
      if (!bytesRead) break;
      total += bytesRead;
      if (total > limit) throw new Error("Update changed while reading");
      const chunk = buffer.subarray(0, bytesRead);
      hash.update(chunk);
      if (copy) {
        let offset = 0;
        while (offset < bytesRead) {
          const { bytesWritten } = await copy.write(chunk.subarray(offset));
          if (!bytesWritten) throw new Error("Could not copy driver");
          offset += bytesWritten;
        }
      }
    }
    if (total !== limit || hash.digest("hex") !== sha256)
      throw new Error("Installed host or update does not match the signed release");
  } finally {
    await input.close();
  }
}

async function checkInstall(app: string, hostSha256: string): Promise<void> {
  const dir = dirname(app);
  const uid = process.geteuid?.();
  const directory = await lstat(dir);
  const driver = await lstat(app, { bigint: true });
  const running = await stat("/proc/self/exe", { bigint: true });
  if (
    !uid ||
    basename(app) !== "app" ||
    !directory.isDirectory() ||
    directory.uid !== uid ||
    (directory.mode & 0o022) !== 0 ||
    !driver.isFile() ||
    driver.uid !== BigInt(uid) ||
    (driver.mode & 0o6022n) !== 0n ||
    driver.dev !== running.dev ||
    driver.ino !== running.ino
  )
    throw new Error("Expected a user-owned running Linux app in a protected directory");
  await verify(join(dir, "mirin-metal-host"), hostSha256);
}

/** Install from a private sibling with a same-filesystem rename. The backup
 * also serializes competing installers. Never overwrite a previous backup. */
export async function replaceDriver(
  app: string,
  staged: string,
  release: Binary,
  quit: Parameters<Installer>[0],
  check: () => Promise<void>,
  restart: () => never,
): Promise<false> {
  const next = join(dirname(app), `.mirin-${crypto.randomUUID()}`);
  const backup = `${app}.previous`;
  const copy = await open(next, "wx", 0o600);
  let prepared = true;
  try {
    try {
      await verify(staged, release.sha256, release.size, copy);
      await copy.chmod(0o700);
      await copy.sync();
    } finally {
      await copy.close();
    }
    await link(app, backup);
    let replaced = false;
    try {
      await check();
      if ((await quit()) !== true) return false;
      // The app may have spent minutes confirming unsaved edits.
      await check();
      await verify(next, release.sha256, release.size);
      await rename(next, app);
      replaced = true;
      prepared = false;
      return restart();
    } catch (error) {
      if (replaced) await rename(backup, app);
      throw error;
    } finally {
      if (!replaced) await unlink(backup);
    }
  } finally {
    if (prepared) await unlink(next);
  }
}

export function driverInstaller(
  appId: string,
  artifact: Binary & { hostSha256?: string },
  stage: () => Promise<string>,
): Installer | undefined {
  const { hostSha256 } = artifact;
  if (
    !hostSha256 ||
    process.platform !== "linux" ||
    typeof MIRIN_COMPILED_APP_ID !== "string" ||
    MIRIN_COMPILED_APP_ID !== appId
  )
    return undefined;
  const app = process.execPath;
  const check = (): Promise<void> => checkInstall(app, hostSha256);
  let busy = false;
  return async (quit) => {
    const exec = process.execve;
    if (!exec || typeof quit !== "function")
      throw new Error("A restart and quit handler are required");
    if (busy) throw new Error("An installation is already in progress");
    busy = true;
    try {
      await check();
      const staged = await stage();
      return await replaceDriver(app, staged, artifact, quit, check, () =>
        exec.call(process, app, [app], process.env),
      );
    } finally {
      busy = false;
    }
  };
}
