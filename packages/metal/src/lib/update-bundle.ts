/** Whole-bundle replacement is restricted to the running standalone build. */
import { constants } from "node:fs";
import { lstat, mkdir, open, realpath, rm, stat, writeFile } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import type { UpdateCandidate } from "../updates.ts";
import { validateAppId } from "./app-directories.ts";
import {
  type BundleBytes,
  bundleFiles,
  inspectLayout,
  measureBundle,
  unpackBundle,
} from "./update-layout.ts";
import { macIdentity } from "./update-signature.ts";
import { directoryExchange } from "./update-swap.ts";

declare const MIRIN_COMPILED_APP_ID: string;
type Installer = NonNullable<UpdateCandidate["installAndRestart"]>;

async function directory(path: string): Promise<void> {
  const info = await lstat(path);
  const uid = process.geteuid?.();
  if (!uid || !info.isDirectory() || info.uid !== uid || (info.mode & 0o022) !== 0)
    throw new Error("Expected a protected application directory owned by the current user");
}

interface Installed {
  driver: string;
  signing: string;
  launcher?: Buffer;
}

async function launcher(root: string, id: string): Promise<Buffer> {
  const file = await open(
    join(root, `${id}.desktop`),
    constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
  );
  try {
    const info = await file.stat();
    if (!info.isFile() || info.size < 1 || info.size > 65536 || (info.mode & 0o022) !== 0)
      throw new Error("Expected a protected desktop entry");
    const bytes = Buffer.alloc(info.size);
    const read = await file.read(bytes);
    if (read.bytesRead !== info.size) throw new Error("Incomplete desktop entry");
    return bytes;
  } finally {
    await file.close();
  }
}

async function current(root: string, id: string): Promise<Installed> {
  const app = join(root, bundleFiles(process.platform)[0] ?? "");
  if (
    process.execPath !== app ||
    (await realpath(app)) !== app ||
    (process.platform === "darwin" && !root.endsWith(".app"))
  )
    throw new Error("Expected the running standalone application");
  await directory(dirname(root));
  await directory(root);
  await inspectLayout(root, id);
  const info = await lstat(app, { bigint: true });
  if (
    !info.isFile() ||
    info.uid !== BigInt(process.geteuid?.() ?? -1) ||
    (info.mode & 0o6022n) !== 0n
  )
    throw new Error("Unsafe installed application permissions");
  if (process.platform === "linux") {
    const running = await stat("/proc/self/exe", { bigint: true });
    if (info.dev !== running.dev || info.ino !== running.ino)
      throw new Error("The installed driver is no longer the running copy");
  }
  const signing = process.platform === "darwin" ? await macIdentity(root, id) : "linux";
  return {
    driver: `${info.dev}:${info.ino}:${info.ctimeNs}`,
    signing,
    ...(process.platform === "linux" ? { launcher: await launcher(root, id) } : {}),
  };
}

async function checkPrepared(
  root: string,
  next: string,
  id: string,
  identity: Installed,
  release: BundleBytes,
): Promise<void> {
  const installed = await current(root, id);
  if (installed.driver !== identity.driver || installed.signing !== identity.signing)
    throw new Error("The installed application changed");
  await directory(next);
  await inspectLayout(next, id);
  if (
    identity.launcher &&
    (!installed.launcher?.equals(identity.launcher) ||
      !(await launcher(next, id)).equals(identity.launcher))
  )
    throw new Error("Desktop entry changed during installation");
  const measured = await measureBundle(next);
  if (
    measured.sha256 !== release.sha256 ||
    measured.sizes.some((size, i) => size !== release.sizes[i])
  )
    throw new Error("The prepared update changed");
  if (process.platform === "darwin") {
    const team = await macIdentity(next, id);
    if (identity.signing !== team) throw new Error("Application signing identity changed");
  }
}

/** Reserve the backup before asking the app to quit. Never remove that
 * directory if it still contains the old application after a failed swap. */
export async function exchangeBundle(
  root: string,
  prepare: (next: string) => Promise<void>,
  verify: (next: string) => Promise<void>,
  quit: Parameters<Installer>[0],
  restart: () => never,
): Promise<false> {
  const backup = `${root}.previous`;
  const next = join(backup, basename(root));
  await mkdir(backup, { mode: 0o700 });
  const reserved = await lstat(backup, { bigint: true });
  async function ownsBackup(): Promise<boolean> {
    const info = await lstat(backup, { bigint: true });
    return info.isDirectory() && info.dev === reserved.dev && info.ino === reserved.ino;
  }
  let originalInBackup = false;
  try {
    await mkdir(next, { mode: 0o755 });
    await prepare(next);
    await verify(next);
    const exchange = await directoryExchange(root, next);
    try {
      if ((await quit()) !== true) return false;
      await verify(next);
      if (!(await ownsBackup())) throw new Error("Backup directory changed");
      exchange.swap();
      originalInBackup = true;
      try {
        return restart();
      } catch (error) {
        exchange.swap();
        originalInBackup = false;
        throw error;
      }
    } finally {
      exchange.close();
    }
  } finally {
    if (!originalInBackup && (await ownsBackup()))
      await rm(backup, { recursive: true, force: true });
  }
}

export function bundleInstaller(
  id: string,
  release: BundleBytes,
  stage: () => Promise<string>,
): Installer | undefined {
  if (
    typeof MIRIN_COMPILED_APP_ID !== "string" ||
    MIRIN_COMPILED_APP_ID !== id ||
    (process.platform !== "darwin" && process.platform !== "linux")
  )
    return undefined;
  validateAppId(id);
  const app = process.execPath;
  const root = process.platform === "darwin" ? dirname(dirname(dirname(app))) : dirname(app);
  let busy = false;
  return async (quit) => {
    const exec = process.execve;
    if (!exec || typeof quit !== "function")
      throw new Error("A restart and quit handler are required");
    if (busy) throw new Error("An installation is already in progress");
    busy = true;
    try {
      const identity = await current(root, id);
      const source = await stage();
      return await exchangeBundle(
        root,
        async (next) => {
          await unpackBundle(source, next, release);
          if (identity.launcher)
            await writeFile(join(next, `${id}.desktop`), identity.launcher, {
              flag: "wx",
              mode: 0o644,
            });
        },
        (next) => checkPrepared(root, next, id, identity, release),
        quit,
        () => exec.call(process, app, [app], process.env),
      );
    } finally {
      busy = false;
    }
  };
}
