import { expect, test } from "bun:test";
import { isAbsolute } from "node:path";

import { appPaths } from "../src/app-paths.ts";
import { resolveAppPaths } from "../src/lib/app-directories.ts";

const id = "dev.netko.my-app";

test("app paths are absolute for the running platform", () => {
  for (const path of Object.values(appPaths(id))) expect(isAbsolute(path)).toBe(true);
});

test("Linux uses absolute XDG paths, ignoring relative and empty values", () => {
  expect(
    resolveAppPaths(id, "linux", {
      HOME: "/home/me",
      XDG_CONFIG_HOME: "relative",
      XDG_CACHE_HOME: "",
      XDG_DATA_HOME: "/var/my data",
    }),
  ).toEqual({
    config: "/home/me/.config/dev.netko.my-app",
    data: "/var/my data/dev.netko.my-app",
    cache: "/home/me/.cache/dev.netko.my-app",
  });
  expect(() => resolveAppPaths(id, "linux", { HOME: "relative" })).toThrow("absolute");
});

test("macOS separates application support and caches", () => {
  expect(resolveAppPaths(id, "darwin", { HOME: "/Users/me" })).toEqual({
    data: "/Users/me/Library/Application Support/dev.netko.my-app",
    config: "/Users/me/Library/Application Support/dev.netko.my-app/config",
    cache: "/Users/me/Library/Caches/dev.netko.my-app",
  });
});

test("Windows accepts absolute AppData roots and falls back to the user profile", () => {
  expect(
    resolveAppPaths(id, "win32", {
      USERPROFILE: "C:\\Users\\Me",
      LOCALAPPDATA: "C:relative",
      APPDATA: "D:\\Roaming",
    }),
  ).toEqual({
    data: "C:\\Users\\Me\\AppData\\Local\\dev.netko.my-app",
    config: "D:\\Roaming\\dev.netko.my-app",
    cache: "C:\\Users\\Me\\AppData\\Local\\dev.netko.my-app\\Cache",
  });
  expect(() => resolveAppPaths(id, "win32", { USERPROFILE: "\\relative" })).toThrow("absolute");
});

test("reject nonportable and traversing app ids before joining paths", () => {
  for (const name of [
    "",
    ".",
    "..",
    "a..b",
    "../file",
    "/tmp",
    "a\\b",
    "a:b",
    "app.",
    "a\0",
    "con.txt",
    "NUL",
    "com1",
    "a".repeat(256),
  ]) {
    expect(() => appPaths(name)).toThrow("application id");
  }
});
