import { afterAll, describe, expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { scaffold } from "../src/scaffold.ts";

const ROOT = join(import.meta.dir, "..", "..", "..", ".mirin-test");
const dirs: string[] = [];

function target(name: string): string {
  const dir = join(ROOT, crypto.randomUUID(), name);
  dirs.push(join(dir, ".."));
  return dir;
}

afterAll(async () => {
  for (const dir of dirs) await Bun.$`rm -rf ${dir}`.quiet();
});

describe("scaffolding an app", () => {
  test("names it after its directory, in every file that carries the name", () => {
    const dir = target("my-app");
    expect(scaffold(`${dir}/`)).toBe("my-app");
    expect(JSON.parse(readFileSync(join(dir, "package.json"), "utf8")).name).toBe("my-app");
    expect(readFileSync(join(dir, "mirin.config.ts"), "utf8")).toContain('name: "my-app"');
    expect(readFileSync(join(dir, "mirin.config.ts"), "utf8")).toContain('id: "dev.local.myapp"');
  });

  test("refuses a name its files could not hold, before writing anything", () => {
    // The name goes into JSON, TypeScript and HTML as written.
    for (const name of ['say "hi"', "a<b>", "it's", "a$b", "a&b"]) {
      const dir = target(name);
      expect(() => scaffold(dir)).toThrow("invalid app name");
      expect(existsSync(dir)).toBe(false);
    }
  });
});
