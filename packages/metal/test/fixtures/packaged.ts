/** Compiled by packaged-native.test.ts. Never search PATH for another host. */
import { packagedHostPath, requestSingleInstance, spawnNativeHost } from "../../src/index.ts";

const id = process.env.MIRIN_TEST_OWNER;
if (!id || process.env.MIRIN_METAL_PACKAGED !== "1") throw new Error("Expected a packaged driver");
const host = spawnNativeHost(packagedHostPath(), { deferred: true, appId: id });
const exited = new Promise<void>((resolve) => host.onExit(() => resolve()));
try {
  const mode = await host.desktop.powerMode();
  const owner = await requestSingleInstance(id, () => {});
  if (owner) {
    await owner.release();
    throw new Error("Did not reach the original application");
  }
  console.log(mode);
} finally {
  host.close();
  await exited;
}
