import { describe, expect, test } from "bun:test";
import { parseVersionInfo } from "../src/updater/lib/version-info.ts";

const valid = {
  version: "1.2.3-beta.1",
  channel: "stable",
  baseUrl: "https://updates.example.com/app",
  name: "My App",
  identifier: "com.example.app",
};

describe("the bundle's version.json", () => {
  test("is read field by field", () => {
    expect(parseVersionInfo({ ...valid, extra: true })).toEqual(valid);
  });

  test("is no version when a field is missing or the wrong type", () => {
    expect(parseVersionInfo({})).toBeNull();
    expect(parseVersionInfo(null)).toBeNull();
    expect(parseVersionInfo([valid])).toBeNull();
    for (const key of Object.keys(valid)) {
      expect(parseVersionInfo({ ...valid, [key]: undefined })).toBeNull();
      expect(parseVersionInfo({ ...valid, [key]: 7 })).toBeNull();
    }
  });

  test("refuses anything that would leave its directory or its script", () => {
    expect(parseVersionInfo({ ...valid, identifier: "../../etc" })).toBeNull();
    expect(parseVersionInfo({ ...valid, channel: ".." })).toBeNull();
    expect(parseVersionInfo({ ...valid, channel: "a/b" })).toBeNull();
    expect(parseVersionInfo({ ...valid, name: "a\\b" })).toBeNull();
    expect(parseVersionInfo({ ...valid, name: "a\nb" })).toBeNull();
    expect(parseVersionInfo({ ...valid, version: "1.0" })).toBeNull();
    expect(parseVersionInfo({ ...valid, baseUrl: "http://updates.example.com" })).toBeNull();
  });
});
