import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { xdgLoginItem } from "../src/lib/xdg-login.ts";

const appId = "dev.netko.test";
const executable = '/tmp/fake editor 100%/$"name"/app';
const unix = test.skipIf(process.platform === "win32");
let config: string;
let folder: string;
let target: string;

beforeEach(() => {
  config = mkdtempSync(join(tmpdir(), "mirin-login-"));
  folder = join(config, "autostart");
  target = join(folder, `${appId}.desktop`);
});

afterEach(() => rmSync(config, { recursive: true, force: true }));

unix("read and disable have no side effects until the user opts in", () => {
  expect(xdgLoginItem(config, appId, executable)).toBe(false);
  expect(xdgLoginItem(config, appId, executable, false)).toBe(false);
  expect(existsSync(folder)).toBe(false);
  expect(xdgLoginItem(config, appId, executable, true)).toBe(true);
  expect(xdgLoginItem(config, appId, executable)).toBe(true);
  expect(xdgLoginItem(config, appId, executable, true)).toBe(true);
  expect(readdirSync(folder)).toEqual([`${appId}.desktop`]);
  expect(readFileSync(target, "utf8")).toContain(
    'Exec="/tmp/fake editor 100%%/\\\\$\\\\"name\\\\"/app"\n',
  );
  expect(statSync(target).mode & 0o777).toBe(0o600);
  expect(xdgLoginItem(config, appId, executable, false)).toBe(false);
  expect(existsSync(target)).toBe(false);
});

unix("foreign entries and links are never replaced or removed", () => {
  mkdirSync(folder, { mode: 0o700 });
  writeFileSync(target, "other app");
  for (const value of [true, false, undefined]) {
    expect(() => xdgLoginItem(config, appId, executable, value)).toThrow("unrelated");
    expect(readFileSync(target, "utf8")).toBe("other app");
  }
  const linkId = "test.link";
  symlinkSync(target, join(folder, `${linkId}.desktop`));
  expect(() => xdgLoginItem(config, linkId, executable, false)).toThrow("unrelated");
  expect(readFileSync(target, "utf8")).toBe("other app");
});

unix("reject invalid paths, injected keys and symlinked autostart folders", () => {
  for (const path of ["relative", "/path/with=equals", "/tmp/app\nExec=other"]) {
    expect(() => xdgLoginItem(config, appId, path, true)).toThrow("executable");
  }
  expect(() => xdgLoginItem(config, "../other", executable, true)).toThrow("application id");
  symlinkSync(config, folder);
  expect(() => xdgLoginItem(config, appId, executable, true)).toThrow("Unsafe");
  expect(readdirSync(config)).toEqual(["autostart"]);
});
