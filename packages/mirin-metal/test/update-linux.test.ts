import { expect, test } from "bun:test";
import { mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { buildApplication } from "../src/lib/build-application.ts";
import { replaceDriver } from "../src/lib/update-linux.ts";

const local = test.skipIf(process.platform === "win32");
function digest(bytes: Uint8Array): string {
  return new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
}

local("quit vetoes, modified updates and failed restarts leave the old driver usable", async () => {
  const dir = await mkdtemp(join(tmpdir(), "mirin-update-test-"));
  try {
    const app = join(dir, "app");
    const staged = join(dir, "staged");
    await writeFile(app, "original");
    await writeFile(staged, "updated");
    const artifact = { size: 7, sha256: digest(await readFile(staged)) };
    let restarts = 0;
    const restart = (): never => {
      restarts++;
      throw new Error("test restart failed");
    };
    const apply = (quit: () => boolean | Promise<boolean>) =>
      replaceDriver(app, staged, artifact, quit, async () => {}, restart);
    expect(await apply(() => false)).toBe(false);
    await expect(
      apply(async () => {
        const next = (await readdir(dir)).find((name) => name.startsWith(".mirin-"));
        if (!next) throw new Error("Missing temporary copy");
        await writeFile(join(dir, next), "changed");
        return true;
      }),
    ).rejects.toThrow("signed release");
    await expect(apply(() => true)).rejects.toThrow("test restart failed");
    expect(restarts).toBe(1);
    expect(await readdir(dir).then((files) => files.sort())).toEqual(["app", "staged"]);
    expect(await readFile(app, "utf8")).toBe("original");
    await writeFile(`${app}.previous`, "preserve");
    await expect(apply(() => true)).rejects.toThrow();
    expect(await readFile(`${app}.previous`, "utf8")).toBe("preserve");
    await writeFile(staged, "changed");
    let called = false;
    await expect(
      apply(() => {
        called = true;
        return true;
      }),
    ).rejects.toThrow("signed release");
    expect(called).toBe(false);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test.skipIf(process.platform !== "linux" || !process.geteuid?.())(
  "a packaged Linux driver requires the signed host, honors a veto and restarts into the new binary",
  async () => {
    const dir = await mkdtemp(join(tmpdir(), "mirin-upgrade-"));
    try {
      const id = "test.mirin.driver";
      const host = process.execPath;
      const app = await buildApplication({
        id,
        host,
        entry: join(import.meta.dir, "fixtures/update-driver.ts"),
        output: join(dir, "current"),
      });
      const entry = join(dir, "updated.ts");
      await writeFile(entry, 'console.log("updated driver")');
      const updated = await buildApplication({ id, host, entry, output: join(dir, "release") });
      const oldDigest = digest(await readFile(app));
      const bytes = await readFile(updated);
      const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
      if (!("publicKey" in keys)) throw new Error("Expected a key pair");
      const encode = (data: ArrayBuffer | Uint8Array): string =>
        Buffer.from(new Uint8Array(data)).toString("base64");
      const key = encode(await crypto.subtle.exportKey("raw", keys.publicKey));
      async function run(hostSha256: string): Promise<{ code: number; text: string }> {
        const payload = new TextEncoder().encode(
          JSON.stringify({
            version: 2,
            kind: "linux-driver",
            appId: id,
            release: 2,
            platform: "linux",
            arch: process.arch,
            url: "https://example.invalid/driver",
            size: bytes.length,
            sha256: digest(bytes),
            hostSha256,
          }),
        );
        if (!("privateKey" in keys)) throw new Error("Expected a signing key");
        const signature = await crypto.subtle.sign("Ed25519", keys.privateKey, payload);
        await writeFile(
          join(dir, "manifest.json"),
          JSON.stringify({ payload: encode(payload), signature: encode(signature) }),
        );
        const child = Bun.spawn([app], {
          cwd: dir,
          env: { ...process.env, MIRIN_TEST_UPDATE_KEY: key },
          stdout: "pipe",
          stderr: "pipe",
          timeout: 25_000,
        });
        const [code, out, err] = await Promise.all([
          child.exited,
          new Response(child.stdout).text(),
          new Response(child.stderr).text(),
        ]);
        return { code, text: code === 0 ? out : err };
      }
      const mismatch = await run("0".repeat(64));
      expect(mismatch.code).not.toBe(0);
      expect(mismatch.text).toContain("signed release");
      expect(digest(await readFile(app))).toBe(oldDigest);
      const result = await run(digest(await readFile(host)));
      expect(result.text.trim()).toBe("updated driver");
      expect(result.code).toBe(0);
      expect(digest(await readFile(`${app}.previous`))).toBe(oldDigest);
      expect(digest(await readFile(app))).toBe(digest(bytes));
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  },
  90_000,
);
