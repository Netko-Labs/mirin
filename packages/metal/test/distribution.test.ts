import { expect, test } from "bun:test";
import { link, mkdir, mkdtemp, realpath, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildApplication, parseBuild } from "../src/lib/build-application.ts";
import { buildResources } from "../src/lib/build-resources.ts";
import { inspectLayout } from "../src/lib/update-layout.ts";
import { packagedResourcePath } from "../src/packaged.ts";

async function buildAndRelocate(...flags: string[]): Promise<void> {
  const root = await realpath(await mkdtemp(join(tmpdir(), "mirin assets ")));
  try {
    const resources = join(root, "input");
    const output = join(root, "App.app");
    const id = "dev.mirin.resources";
    await mkdir(join(resources, "nested"), { recursive: true });
    await writeFile(join(resources, "data.txt"), "outer");
    await writeFile(join(resources, "nested", "data.txt"), "inner");
    await writeFile(join(resources, "résumé 1.txt"), "unicode");
    await writeFile(join(resources, "empty"), "");
    const host = process.platform === "win32" ? process.execPath : "/usr/bin/true";
    const options = parseBuild([
      join(import.meta.dir, "fixtures/packaged-resources.ts"),
      "--host",
      host,
      "--out",
      output,
      "--id",
      id,
      "--resources",
      resources,
      ...flags,
    ]);
    const executable = await buildApplication(options);
    if (process.platform !== "win32") await inspectLayout(output, id);
    await rm(resources, { recursive: true });
    await writeFile(join(root, "data.txt"), "unexpected");
    const path = process.platform === "darwin" ? join(output, "Contents/MacOS/app") : executable;
    const child = Bun.spawn(
      [
        path,
        "data.txt",
        "nested/data.txt",
        "résumé 1.txt",
        "empty",
        "../data.txt",
        "nested\\data.txt",
        "missing",
        "__proto__",
      ],
      { cwd: root, stdout: "pipe", stderr: "inherit" },
    );
    expect(await child.exited).toBe(0);
    expect(await new Response(child.stdout).json()).toEqual([
      "outer",
      "inner",
      "unicode",
      "",
      ...Array(4).fill("Unknown packaged resource"),
    ]);
    expect(() => packagedResourcePath("data.txt")).toThrow("Unknown");
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

test("embedded resources survive relocation and keep the signed update layout", async () => {
  await buildAndRelocate();
}, 60_000);

test("so they do in an app compiled ahead of time", async () => {
  await buildAndRelocate("--aot");
}, 60_000);

test("the resource snapshot rejects hidden files, output overlap and links", async () => {
  const root = await mkdtemp(join(tmpdir(), "mirin-snapshot-"));
  try {
    const stage = join(root, "stage");
    const assets = join(root, "assets");
    await mkdir(stage);
    await mkdir(assets);
    await expect(buildResources(root, stage)).rejects.toThrow("outside");
    await writeFile(join(assets, ".env"), "private");
    await expect(buildResources(assets, stage)).rejects.toThrow("hidden");
    if (process.platform !== "win32") {
      const stage2 = join(root, "stage2");
      await mkdir(stage2);
      await rm(join(assets, ".env"));
      await symlink(stage, join(assets, "nested"));
      await expect(buildResources(assets, stage2)).rejects.toThrow("regular");
      await expect(buildResources(join(assets, "nested"), stage)).rejects.toThrow("directory");
      const stage3 = join(root, "stage3");
      await mkdir(stage3);
      await rm(join(assets, "nested"));
      await writeFile(join(root, "private"), "hidden");
      await link(join(root, "private"), join(assets, "alias"));
      await expect(buildResources(assets, stage3)).rejects.toThrow("single-link");
    }
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
