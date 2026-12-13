/** Built only inside the Windows updater integration test's private directory. */
import { resolve } from "node:path";
import { checkPinnedUpdate } from "../../src/lib/update-check.ts";

const publicKey = process.env.MIRIN_TEST_WINDOWS_KEY;
if (!publicKey) throw new Error("Missing test key");
const candidate = await checkPinnedUpdate(
  {
    appId: "test.mirin.windows",
    currentRelease: 1,
    publicKey,
    manifestUrl: "https://example.invalid/manifest",
  },
  resolve("cache"),
  async (url) =>
    new Response(Bun.file(url.endsWith("/manifest") ? "manifest.json" : "release/app.exe")),
);
if (!candidate?.installAndRestart) throw new Error("Expected a Windows update");
const veto = await candidate.installAndRestart(() => false);
if (veto !== false) throw new Error("Ignored veto");
await candidate.installAndRestart(() => true);
throw new Error("Expected a restart");
