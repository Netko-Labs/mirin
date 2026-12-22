/** A real build that keeps itself current with createUpdater, against a local release. */
import { createUpdater, type UpdateStatus } from "../../src/updater.ts";

const { MIRIN_TEST_UPDATE_KEY: publicKey = "", MIRIN_TEST_RELEASE: folder = "" } = process.env;
const pack = Bun.file(`${folder}/packed/application.pack`);

globalThis.fetch = Object.assign(
  async (input: string | URL | Request, init?: RequestInit): Promise<Response> => {
    if (!String(input).endsWith(".pack")) return new Response(Bun.file(`${folder}/manifest.json`));
    const range = /^bytes=(\d+)-(\d+)$/.exec(new Headers(init?.headers).get("range") ?? "");
    const [from = 0, to = 0] = range?.slice(1).map(Number) ?? [];
    return new Response(pack.slice(from, to + 1), {
      status: 206,
      headers: { "content-range": `bytes ${from}-${to}/${pack.size}` },
    });
  },
  { preconnect: () => {} },
);

const seen: UpdateStatus["kind"][] = [];
const updater = createUpdater({
  appId: "test.mirin.driver",
  currentRelease: "0.1.0",
  manifestUrl: "https://example.invalid/latest.json",
  publicKey,
  checkEvery: null,
  quit: () => true,
});
updater.subscribe(() => {
  const { kind } = updater.status();
  if (seen.at(-1) !== kind) seen.push(kind);
  if (kind === "installing") console.log(seen.join(" "));
});
await updater.check();
await updater.restart();
throw new Error("Expected a restart");
