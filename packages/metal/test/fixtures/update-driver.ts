/** A signed local fixture for driver-only and whole application releases. */
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { checkPinnedUpdate } from "../../src/lib/update-check.ts";

const key = process.env.MIRIN_TEST_UPDATE_KEY;
if (!key) throw new Error("Missing test key");
const requested: string[] = [];
const candidate = await checkPinnedUpdate(
  {
    appId: "test.mirin.driver",
    currentRelease: 1,
    publicKey: key,
    manifestUrl: "https://example.invalid/manifest",
  },
  "cache",
  async (url, init) => {
    const { pathname } = new URL(url);
    if (pathname.startsWith("/tree/")) requested.push(pathname);
    const range = /^bytes=(\d+)-(\d+)$/.exec(new Headers(init.headers).get("range") ?? "");
    if (range) {
      const [from = 0, to = 0] = range.slice(1).map(Number);
      const pack = Bun.file(pathname.replace("/tree/", "packed/"));
      return new Response(pack.slice(from, to + 1), {
        status: 206,
        headers: { "content-range": `bytes ${from}-${to}/${pack.size}` },
      });
    }
    return new Response(
      Bun.file(
        url.endsWith("/manifest")
          ? "manifest.json"
          : url.endsWith("/bundle")
            ? "packed/application.bin"
            : pathname.startsWith("/tree/")
              ? pathname.replace("/tree/", "packed/")
              : "release/app",
      ),
    );
  },
);
if (!candidate?.installAndRestart) throw new Error("Expected an installable update");
const veto = await candidate.installAndRestart(() => false);
if (veto !== false) throw new Error("Ignored veto");
if (process.env.MIRIN_TEST_BUNDLE === "1") {
  // Change the private staged copy while the application is confirming quit.
  const next = join(
    "Original.app.previous",
    "Original.app",
    process.platform === "darwin" ? "Contents/MacOS" : "",
    "mirin-metal-host",
  );
  let refused = false;
  try {
    await candidate.installAndRestart(async () => {
      const bytes = await readFile(next);
      bytes[bytes.length - 1] = (bytes.at(-1) ?? 0) ^ 1;
      await writeFile(next, bytes);
      return true;
    });
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("prepared update changed"))
      throw error;
    refused = true;
  }
  if (!refused) throw new Error("Accepted a changed update");
  console.log("rejected changed host");
}
if (requested.length) console.log(`requested ${requested.length}`);
await candidate.installAndRestart(() => true);
throw new Error("Expected a restart");
