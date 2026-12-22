/** Publishing against a stand-in for GitHub. What counts is what an installed copy then finds. */
import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdtemp, readdir, readFile, realpath, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { buildApplication } from "../src/lib/build-application.ts";
import { checkPinnedUpdate } from "../src/lib/update-check.ts";
import { createSigningKey, readSigningKey, type SigningKey } from "../src/lib/update-key.ts";
import { parsePublish, publishRelease } from "../src/lib/update-publish.ts";
import { githubReleases } from "../src/updates.ts";

const mac = test.skipIf(process.platform !== "darwin");
const id = "test.mirin.published";
const repository = "example/editor";
let dir = "";
let key: SigningKey;

beforeEach(async () => {
  dir = await realpath(await mkdtemp(join(tmpdir(), "mirin-publish-")));
  await createSigningKey(id, join(dir, "key"));
  key = await readSigningKey(id, join(dir, "key"));
});
afterEach(() => rm(dir, { recursive: true, force: true }));

interface FakeRelease {
  isDraft: boolean;
  assets: Map<string, Uint8Array<ArrayBuffer>>;
}

class GitHub {
  readonly releases = new Map<string, FakeRelease>();
  readonly calls: string[] = [];
  latest = "";
  visibility = "PUBLIC";

  readonly gh = async (args: readonly string[]) => {
    const [noun = "", verb = "", tag = "", file = ""] = args;
    const answer = (stdout = "", stderr = "") => ({ code: stderr ? 1 : 0, stdout, stderr });
    if (noun === "repo") return answer(JSON.stringify({ visibility: this.visibility }));
    if (verb !== "view")
      this.calls.push([verb, tag, verb === "upload" ? basename(file) : ""].join(" ").trim());
    const release = this.releases.get(tag);
    if (verb === "create") {
      this.releases.set(tag, { isDraft: args.includes("--draft"), assets: new Map() });
      return answer();
    }
    if (!release) return answer("", "release not found");
    if (verb === "upload") {
      if (release.assets.has(basename(file)) && !args.includes("--clobber"))
        return answer("", "asset already exists");
      release.assets.set(basename(file), new Uint8Array(await readFile(file)));
    } else if (verb === "edit") {
      release.isDraft = false;
      this.latest = tag;
    } else {
      const assets = [...release.assets.keys()].map((name) => ({ name }));
      return answer(JSON.stringify({ isDraft: release.isDraft, assets }));
    }
    return answer();
  };

  readonly download = async (url: string, init: RequestInit): Promise<Response> => {
    const path = url.replace(`https://github.com/${repository}/releases/`, "");
    const [, , name = ""] = path.split("/");
    const tag = path.startsWith("latest/") ? this.latest : path.split("/")[1];
    const release = this.releases.get(tag ?? "");
    const bytes = release?.isDraft === false ? release.assets.get(name) : undefined;
    if (!bytes) return new Response(null, { status: 404 });
    const range = /^bytes=(\d+)-(\d+)$/.exec(new Headers(init.headers).get("range") ?? "");
    if (!range) return new Response(init.method === "HEAD" ? null : bytes);
    const [from = 0, to = 0] = range.slice(1).map(Number);
    const headers = { "content-range": `bytes ${from}-${to}/${bytes.length}` };
    return new Response(bytes.slice(from, to + 1), { status: 206, headers });
  };
}

async function build(version?: string): Promise<string> {
  const output = join(dir, version ?? "none", "My Editor.app");
  const entry = join(dir, "entry.ts");
  await writeFile(entry, `console.log(${JSON.stringify(version ?? "")});`);
  return buildApplication({ id, entry, host: "/usr/bin/true", output, version });
}

const publish = (github: GitHub, root: string, isDraft = false, signing = key) =>
  publishRelease({ root, appId: id, repository, isDraft }, signing, { ...github, log: () => {} });

const find = (github: GitHub, currentRelease: string) =>
  checkPinnedUpdate(
    {
      appId: id,
      currentRelease,
      manifestUrl: githubReleases(repository),
      publicKey: key.publicKey,
    },
    join(dir, "cache"),
    github.download,
  );

mac(
  "a published version reaches an installed copy, and only a newer one follows it",
  async () => {
    const github = new GitHub();
    const root = await build("0.2.0-alpha.1");
    const target = `darwin-${process.arch}`;
    const pack = `My-Editor-0.2.0-alpha.1-${target}.pack`;
    expect(await publish(github, root)).toContain("Published v0.2.0-alpha.1");
    expect(github.calls).toEqual([
      "create v0.2.0-alpha.1",
      `upload v0.2.0-alpha.1 ${pack}`,
      `upload v0.2.0-alpha.1 latest-${target}.json`,
      "edit v0.2.0-alpha.1",
    ]);
    expect(await find(github, "0.2.0-alpha.1")).toBeNull();
    const update = await find(github, "0.1.0");
    expect(update?.release).toBe("0.2.0-alpha.1");
    expect(await readdir((await update?.stage()) ?? "")).toContain("index.json");

    github.calls.length = 0;
    await expect(publish(github, root)).rejects.toThrow("not newer");
    await createSigningKey(id, join(dir, "other"));
    const other = await readSigningKey(id, join(dir, "other"));
    await expect(publish(github, await build("0.2.0"), false, other)).rejects.toThrow("signature");
    await expect(publish(github, await build())).rejects.toThrow("--version");
    github.visibility = "PRIVATE";
    await expect(publish(github, root)).rejects.toThrow("not a public repository");
    expect(github.calls).toEqual([]);
  },
  60_000,
);

mac(
  "a draft waits for the other platforms and can be sent again",
  async () => {
    const github = new GitHub();
    const root = await build("1.0.0");
    expect(await publish(github, root, true)).toContain("draft");
    expect(github.releases.get("v1.0.0")?.isDraft).toBe(true);
    await expect(find(github, "0.9.0")).rejects.toThrow("404");
    github.releases.get("v1.0.0")?.assets.set("latest-linux-x64.json", new Uint8Array(1));
    await publish(github, root);
    expect(github.calls.filter((call) => call.startsWith("create"))).toHaveLength(1);
    expect(github.releases.get("v1.0.0")?.assets.size).toBe(3);
    expect((await find(github, "0.9.0"))?.release).toBe("1.0.0");
  },
  60_000,
);

test("a key file is private, never replaced, and gives back its public half", async () => {
  const file = join(dir, "key");
  if (process.platform !== "win32") expect((await stat(file)).mode & 0o777).toBe(0o600);
  expect(Buffer.from(key.publicKey, "base64")).toHaveLength(32);
  await expect(createSigningKey(id, file)).rejects.toThrow("EEXIST");
  await writeFile(join(dir, "broken"), "not a key");
  await expect(readSigningKey(id, join(dir, "broken"))).rejects.toThrow("not one that keygen made");
  await expect(createSigningKey("../bad", join(dir, "new"))).rejects.toThrow();
});

test("release options name one application and one repository", () => {
  const args = ["App.app", "--id", id, "--github", repository];
  expect(parsePublish([...args, "--draft"])).toMatchObject({
    appId: id,
    repository,
    isDraft: true,
  });
  for (const bad of [
    [],
    ["--id", id],
    ["App.app", "--id", id],
    [...args, "--github", "x/y"],
    [...args, "--version", "1.0.0"],
    [...args, "--commit", "main"],
    ["App.app", "--id", id, "--github", "toasti"],
  ])
    expect(() => parsePublish(bad)).toThrow();
});
