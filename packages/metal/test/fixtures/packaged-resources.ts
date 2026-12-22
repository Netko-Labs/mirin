import { getLoginItem } from "../../src/login-item.ts";
import { packagedResourcePath } from "../../src/packaged.ts";

let rejected = false;
try {
  getLoginItem("dev.mirin.foreign");
} catch (error) {
  rejected = error instanceof Error && error.message.includes("packaged");
}
if (!rejected) throw new Error("A packaged application cannot manage another ID");

const answers = await Promise.all(
  Bun.argv.slice(2).map(async (name) => {
    try {
      return await Bun.file(packagedResourcePath(name)).text();
    } catch (error) {
      return error instanceof Error ? error.message : "failed";
    }
  }),
);
console.log(JSON.stringify(answers));
