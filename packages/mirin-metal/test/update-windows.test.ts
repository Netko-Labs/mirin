import { expect, test } from "bun:test";
import { existsSync, lstatSync, renameSync } from "node:fs";
import { link, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir, userInfo } from "node:os";
import { join } from "node:path";

import { buildApplication } from "../src/lib/build-application.ts";
import { replaceWindowsDriver } from "../src/lib/update-windows.ts";
import { profileDriver, type WindowsFiles } from "../src/lib/update-windows-files.ts";

function digest(bytes: string | Uint8Array): string {
  return new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
}

test("Windows driver paths stay inside a local profile without streams or aliases", () => {
  const home = "C:\\Users\\Ada";
  expect(profileDriver(`${home}\\A folder\\app.exe`, home)).toBe(true);
  for (const path of [
    "C:\\Users\\Ada2\\app.exe",
    "C:\\Users\\Ada\\..\\app.exe",
    "C:\\Users\\Ada\\foo:bar\\app.exe",
    "C:\\Users\\Ada\\LPT1\\app.exe",
    "C:\\Users\\Ada\\bad.\\app.exe",
    "C:\\Users\\Ada\\bun.exe",
    "\\\\server\\share\\app.exe",
    "\\\\?\\C:\\Users\\Ada\\app.exe",
    `${home}\\a\0b\\app.exe`,
    `${home}\\${"x".repeat(260)}\\app.exe`,
  ])
    expect(profileDriver(path, home)).toBe(false);
});

// Exercise the actual filesystem transactions on every runner. The native
// test below also runs Windows' image locking and no-overwrite moves.
const local: WindowsFiles = {
  move(from, to) {
    if (existsSync(to)) throw new Error("Occupied destination");
    renameSync(from, to);
  },
  check(path, directory) {
    const info = lstatSync(path);
    if (directory ? !info.isDirectory() : !info.isFile()) throw new Error("Unexpected update path");
  },
};

async function fixture() {
  const dir = await mkdtemp(join(tmpdir(), "mirin-windows-update-"));
  const app = join(dir, "app.exe");
  const staged = join(dir, "staged");
  const host = join(dir, "mirin-metal-host.exe");
  const backup = `${app}.previous`;
  const lock = `${app}.updating`;
  await writeFile(app, "original");
  await writeFile(staged, "updated");
  await writeFile(host, "host");
  const apply = (
    quit: () => boolean | Promise<boolean> = () => true,
    files: WindowsFiles = local,
    launch: () => void = () => {},
  ) =>
    replaceWindowsDriver(
      app,
      { size: 7, sha256: digest("updated"), hostSha256: digest("host") },
      async () => staged,
      quit,
      files,
      launch,
    );
  return {
    app,
    staged,
    host,
    backup,
    lock,
    apply,
    cleanup: () => rm(dir, { recursive: true, force: true }),
  };
}

test("Windows rechecks the signed files before and after asking the app to close", async () => {
  const f = await fixture();
  try {
    expect(await f.apply(() => false)).toBe(false);
    expect(existsSync(f.lock)).toBe(false);
    await expect(
      f.apply(async () => {
        await writeFile(join(f.lock, "app.exe"), "changed");
        return true;
      }),
    ).rejects.toThrow("signed release");
    await expect(
      f.apply(async () => {
        await writeFile(f.host, "bad");
        return true;
      }),
    ).rejects.toThrow("signed release");
    let calls = 0;
    const consent = (): boolean => {
      calls++;
      return true;
    };
    await expect(f.apply(consent)).rejects.toThrow("signed release");
    await writeFile(f.host, "host");
    await writeFile(f.staged, "changed");
    await expect(f.apply(consent)).rejects.toThrow("signed release");
    expect(calls).toBe(0);
    expect(await readFile(f.app, "utf8")).toBe("original");
    expect(existsSync(f.backup)).toBe(false);
  } finally {
    await f.cleanup();
  }
});

test("Windows preserves the current image if either move or launch fails", async () => {
  const f = await fixture();
  try {
    for (const problem of [1, 2, 3]) {
      let step = 0;
      const check = (): void => {
        if (++step === problem) throw new Error("Locked");
      };
      await expect(
        f.apply(
          () => true,
          {
            ...local,
            move(from, to) {
              check();
              local.move(from, to);
            },
          },
          check,
        ),
      ).rejects.toThrow("Locked");
      expect(await readFile(f.app, "utf8")).toBe("original");
      expect(existsSync(f.backup)).toBe(false);
      expect(existsSync(f.lock)).toBe(false);
    }
    expect(await f.apply()).toBe(true);
    expect(await readFile(f.app, "utf8")).toBe("updated");
    expect(await readFile(f.backup, "utf8")).toBe("original");
    await expect(f.apply()).rejects.toThrow("already exists");
    expect(await readFile(f.backup, "utf8")).toBe("original");
  } finally {
    await f.cleanup();
  }
});

test("a replacement staging file is never launched or deleted", async () => {
  const f = await fixture();
  try {
    const next = join(f.lock, "app.exe");
    await expect(
      f.apply(async () => {
        renameSync(next, join(f.lock, "owned"));
        await writeFile(next, "preserve");
        return true;
      }),
    ).rejects.toThrow("staging file replaced");
    expect(await readFile(next, "utf8")).toBe("preserve");
    expect(await readFile(f.app, "utf8")).toBe("original");
  } finally {
    await f.cleanup();
  }
});

test("a blocked Windows rollback keeps the previous binary for manual recovery", async () => {
  const f = await fixture();
  try {
    await expect(
      f.apply(
        () => true,
        {
          ...local,
          move(from, to) {
            if (from === f.backup) throw new Error("Locked backup");
            local.move(from, to);
          },
        },
        () => {
          throw new Error("Launch failed");
        },
      ),
    ).rejects.toThrow("Recovery required");
    expect(await readFile(f.backup, "utf8")).toBe("original");
  } finally {
    await f.cleanup();
  }
});

test("Windows will not install over a hard link, abandoned lock or concurrent transaction", async () => {
  const f = await fixture();
  try {
    await link(f.app, f.backup);
    await expect(f.apply()).rejects.toThrow("regular driver");
    await rm(f.backup);
    await mkdir(f.lock);
    await expect(f.apply()).rejects.toThrow();
    expect(existsSync(f.lock)).toBe(true);
    await rm(f.lock, { recursive: true });
    expect(
      await f.apply(async () => {
        await expect(f.apply()).rejects.toThrow();
        return false;
      }),
    ).toBe(false);
    expect(await readFile(f.app, "utf8")).toBe("original");
  } finally {
    await f.cleanup();
  }
});

test.skipIf(process.platform !== "win32")(
  "a signed Windows update restarts a real compiled driver and preserves the old executable",
  async () => {
    const root = join(userInfo().homedir, "AppData", "Local");
    const dir = await mkdtemp(join(root, "mirin windows update "));
    try {
      const id = "test.mirin.windows";
      const host = process.execPath;
      const app = await buildApplication({
        entry: join(import.meta.dir, "fixtures/update-windows.ts"),
        id,
        host,
        output: join(dir, "current"),
      });
      const entry = join(dir, "updated.ts");
      await writeFile(entry, 'await Bun.write("launched", "new driver")');
      const next = await buildApplication({ entry, id, host, output: join(dir, "release") });
      const originalDigest = digest(await readFile(app));
      const bytes = await readFile(next);
      const hash = digest(bytes);
      const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
      if (!("publicKey" in keys)) throw new Error("Expected a key pair");
      const encode = (value: Uint8Array | ArrayBuffer): string =>
        Buffer.from(new Uint8Array(value)).toString("base64");
      const key = encode(await crypto.subtle.exportKey("raw", keys.publicKey));
      const run = async (hostSha256: string): Promise<{ code: number; error: string }> => {
        const payload = new TextEncoder().encode(
          JSON.stringify({
            version: 2,
            kind: "windows-driver",
            appId: id,
            release: 2,
            platform: "win32",
            arch: process.arch,
            size: bytes.length,
            sha256: hash,
            hostSha256,
            url: "https://example.invalid/file",
          }),
        );
        const signature = await crypto.subtle.sign("Ed25519", keys.privateKey, payload);
        await writeFile(
          join(dir, "manifest.json"),
          JSON.stringify({ payload: encode(payload), signature: encode(signature) }),
        );
        const child = Bun.spawn([app], {
          cwd: dir,
          env: { ...process.env, MIRIN_TEST_WINDOWS_KEY: key },
          stdout: "ignore",
          stderr: "pipe",
          timeout: 30_000,
        });
        const [code, error] = await Promise.all([child.exited, new Response(child.stderr).text()]);
        return { code, error };
      };
      const mismatch = await run("0".repeat(64));
      expect(mismatch.code).not.toBe(0);
      expect(mismatch.error).toContain("signed release");
      expect(digest(await readFile(app))).toBe(originalDigest);
      const result = await run(digest(await readFile(host)));
      if (result.code) throw new Error(result.error);
      const marker = join(dir, "current", "launched");
      const deadline = performance.now() + 10_000;
      while (!existsSync(marker) && performance.now() < deadline) await Bun.sleep(25);
      expect(await readFile(marker, "utf8")).toBe("new driver");
      expect(digest(await readFile(`${app}.previous`))).toBe(originalDigest);
      expect(digest(await readFile(app))).toBe(hash);
      expect(existsSync(`${app}.updating`)).toBe(false);
    } finally {
      await rm(dir, { recursive: true, force: true, maxRetries: 12, retryDelay: 100 });
    }
  },
  90_000,
);
