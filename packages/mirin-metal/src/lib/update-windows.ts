/** Install only a signed driver for the running packaged app. No launch
 * command, arguments or destination can come from the update manifest. */
import type { BigIntStats } from "node:fs";
import { lstat, mkdir, open, rmdir, unlink } from "node:fs/promises";
import { dirname, join } from "node:path";
import type { UpdateCandidate } from "../updates.ts";
import { verify } from "./update-verify.ts";
import { openWindowsFiles, type WindowsFiles } from "./update-windows-files.ts";

declare const MIRIN_COMPILED_APP_ID: string;
type Installer = NonNullable<UpdateCandidate["installAndRestart"]>;
type Binary = Pick<UpdateCandidate, "size" | "sha256">;
type Release = Binary & { hostSha256: string };

function identity(info: BigIntStats): string {
  return `${info.dev}:${info.ino}:${info.birthtimeNs}`;
}

async function regular(path: string): Promise<string> {
  const info = await lstat(path, { bigint: true });
  if (!info.isFile() || info.nlink !== 1n) throw new Error("Expected a single-link regular driver");
  return identity(info);
}

async function discardCopy(next: string, created: string): Promise<void> {
  try {
    // Do not remove a different file placed here while the user was
    // confirming quit, or while recovering from a failed move.
    if ((await regular(next)) !== created) throw new Error("Update staging file replaced");
    await unlink(next);
  } catch (error) {
    if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) throw error;
  }
}

async function requireVacant(path: string): Promise<void> {
  try {
    await lstat(path);
  } catch (error) {
    if (error instanceof Error && "code" in error && error.code === "ENOENT") return;
    throw error;
  }
  throw new Error("A previous driver already exists");
}

// Windows may allow a running image to be renamed while preventing deletion.
// Keep these local moves synchronous, fail on an occupied name, and leave
// the old driver at its backup path if rollback is itself blocked.
function publish(
  app: string,
  next: string,
  backup: string,
  files: WindowsFiles,
  launch: () => void,
): void {
  files.move(app, backup);
  let replaced = false;
  try {
    files.move(next, app);
    replaced = true;
    launch();
  } catch (error) {
    try {
      if (replaced) files.move(app, next);
      files.move(backup, app);
    } catch (rollback) {
      throw new AggregateError([error, rollback], "Recovery required from app.exe.previous");
    }
    throw error;
  }
}

export async function replaceWindowsDriver(
  app: string,
  artifact: Release,
  stage: () => Promise<string>,
  quit: Parameters<Installer>[0],
  files: WindowsFiles,
  launch: () => void,
): Promise<boolean> {
  const host = join(dirname(app), "mirin-metal-host.exe");
  const lock = `${app}.updating`;
  const next = join(lock, "app.exe");
  const backup = `${app}.previous`;
  files.check(app, false);
  const original = await regular(app);

  async function check(): Promise<void> {
    files.check(app, false);
    files.check(lock, true);
    files.check(host, false);
    if ((await regular(app)) !== original) throw new Error("The installed driver changed");
    await requireVacant(backup);
    await verify(host, artifact.hostSha256);
  }

  // Exclusive creation serializes installers across processes. Never reuse
  // even an empty staging directory left by an interrupted installation.
  await mkdir(lock);
  let created: string | undefined;
  let launched = false;
  try {
    await check();
    const path = await stage();
    files.check(path, false);
    files.check(lock, true);
    const file = await open(next, "wx");
    try {
      created = identity(await file.stat({ bigint: true }));
      await verify(path, artifact.sha256, artifact.size, file);
      await file.sync();
    } finally {
      await file.close();
    }
    await check();
    if ((await quit()) !== true) return false;
    // Revalidate after the last unsaved document has been dealt with.
    await check();
    files.check(next, false);
    if ((await regular(next)) !== created) throw new Error("Update staging file replaced");
    await verify(next, artifact.sha256, artifact.size);
    files.check(next, false);
    files.check(app, false);
    publish(app, next, backup, files, launch);
    launched = true;
    return true;
  } finally {
    // Never recursively remove an update path. No cleanup failure should
    // strand an old process after its replacement has already launched.
    if (launched) {
      await rmdir(lock).catch(() => {});
    } else {
      files.check(lock, true);
      if (created) await discardCopy(next, created);
      await rmdir(lock);
    }
  }
}

export function windowsInstaller(
  appId: string,
  artifact: Binary & { hostSha256?: string },
  stage: () => Promise<string>,
): Installer | undefined {
  const { hostSha256 } = artifact;
  if (
    !hostSha256 ||
    process.platform !== "win32" ||
    typeof MIRIN_COMPILED_APP_ID !== "string" ||
    MIRIN_COMPILED_APP_ID !== appId
  )
    return undefined;
  const app = process.execPath;
  let busy = false;
  return async (quit) => {
    if (typeof quit !== "function") throw new Error("A quit handler is required");
    if (busy) throw new Error("An installation is already in progress");
    busy = true;
    try {
      const files = await openWindowsFiles(app);
      try {
        const launch = (): void => {
          const next = Bun.spawn([app], {
            cwd: dirname(app),
            detached: true,
            stdio: ["ignore", "ignore", "ignore"],
          });
          next.unref();
        };
        const launched = await replaceWindowsDriver(
          app,
          { ...artifact, hostSha256 },
          stage,
          quit,
          files,
          launch,
        );
        if (!launched) return false;
      } finally {
        files.close();
      }
      process.exit(0);
    } finally {
      busy = false;
    }
  };
}
