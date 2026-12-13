/** Used only in the temporary Linux installation created by update-linux.test.ts. */
import { checkPinnedUpdate } from "../../src/lib/update-check.ts";

const key = process.env.MIRIN_TEST_UPDATE_KEY;
if (!key) throw new Error("Missing test key");
const candidate = await checkPinnedUpdate(
  {
    appId: "test.mirin.driver",
    currentRelease: 1,
    publicKey: key,
    manifestUrl: "https://example.invalid/manifest",
  },
  "cache",
  async (url) =>
    new Response(Bun.file(url.endsWith("/manifest") ? "manifest.json" : "release/app")),
);
if (!candidate?.installAndRestart) throw new Error("Expected a Linux update");
const veto = await candidate.installAndRestart(() => false);
if (veto !== false) throw new Error("Ignored veto");
await candidate.installAndRestart(() => true);
throw new Error("Expected a restart");
