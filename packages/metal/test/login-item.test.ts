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
import { loginService } from "../src/lib/macos-login.ts";
import { loginEntry } from "../src/lib/windows-login.ts";
import { xdgLoginItem } from "../src/lib/xdg-login.ts";
import { getLoginItem, setLoginItem } from "../src/login-item.ts";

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

test("development processes cannot use the login API", () => {
  expect(() => getLoginItem(appId)).toThrow("packaged");
  expect(() => setLoginItem(appId, true)).toThrow("packaged");
});

test("Service Management preserves user approval and confirms state changes", () => {
  let state = 0;
  const operations: boolean[] = [];
  const apply = (enabled?: boolean): boolean =>
    loginService(
      () => state,
      (value) => {
        operations.push(value);
        state = Number(value);
        return true;
      },
      enabled,
    );
  expect(apply()).toBe(false);
  expect(apply(false)).toBe(false);
  expect(apply(true)).toBe(true);
  expect(apply(true)).toBe(true);
  state = 2;
  expect(apply()).toBe(false);
  expect(() => apply(true)).toThrow("Approve");
  expect(apply(false)).toBe(false);
  state = 3;
  expect(() => apply(true)).toThrow("unavailable");
  expect(operations).toEqual([true, false]);
  expect(() =>
    loginService(
      () => 0,
      () => false,
      true,
    ),
  ).toThrow("change");
  expect(() =>
    loginService(
      () => 0,
      () => true,
      true,
    ),
  ).toThrow("confirm");
});

test("Windows login registration only removes its exact, quoted executable", () => {
  const app = "C:\\Users\\tester\\My App\\app.exe";
  let existing: Buffer | null = null;
  const operations: (Buffer | null)[] = [];
  const apply = (enabled?: boolean): boolean =>
    loginEntry(
      app,
      existing,
      (value) => {
        existing = value;
        operations.push(value);
      },
      enabled,
    );
  expect(apply()).toBe(false);
  expect(apply(false)).toBe(false);
  expect(apply(true)).toBe(true);
  expect(apply(true)).toBe(true);
  expect(apply()).toBe(true);
  expect(apply(false)).toBe(false);
  const bytes = Buffer.from(`"${app}"\0`, "utf16le");
  expect(operations).toEqual([bytes, null]);
  existing = Buffer.from(`"${app}" --foreign\0`, "utf16le");
  for (const enabled of [undefined, true, false]) expect(() => apply(enabled)).toThrow("unrelated");
  expect(() => loginEntry(`${app}"`, null, () => {}, true)).toThrow("executable");
  expect(operations).toEqual([bytes, null]);
});
