import { describe, expect, test } from "bun:test";
import { releaseVersion, safeAppId, safeAppName, safeChannel } from "../src/shared/identity.ts";

describe("the app's identity, before it becomes a path", () => {
  test("an ordinary name, id, channel and version pass through", () => {
    expect(safeAppName("Mirin App")).toBe("Mirin App");
    expect(safeAppName("Anko — Notes")).toBe("Anko — Notes");
    expect(safeAppId("dev.peje.kitchen-sink")).toBe("dev.peje.kitchen-sink");
    expect(safeChannel("stable")).toBe("stable");
    expect(releaseVersion("0.1.0-alpha.28")).toBe("0.1.0-alpha.28");
  });

  test("a name that would delete something else is refused", () => {
    // build/<name> and .mirin/<name> are removed and rebuilt on every run.
    for (const name of ["..", ".", "", " app", "a/b", "a\\b", "a\nb", "a\0b"]) {
      expect(() => safeAppName(name)).toThrow("invalid app name");
    }
    for (const name of ["release", "Release", "dev", "workers", "sidecars", "host"]) {
      expect(() => safeAppName(name)).toThrow("folder of its own");
    }
    expect(() => safeAppName(undefined)).toThrow("invalid app name");
    expect(() => safeAppName(7)).toThrow("invalid app name");
  });

  test("an id or channel that is not one plain segment is refused", () => {
    for (const id of ["", "..", "../x", "a/b", "-x", "a b", "a."]) {
      expect(() => safeAppId(id)).toThrow("invalid app id");
    }
    for (const channel of ["", "..", "a/b", "a.b", "be ta"]) {
      expect(() => safeChannel(channel)).toThrow("invalid release channel");
    }
  });

  test("a version the updater would refuse is refused at release", () => {
    for (const version of ["1.0", "v1.2.3", "2025.06.01", "1.2.3.4", "", "latest"]) {
      expect(() => releaseVersion(version)).toThrow("invalid release version");
    }
  });
});
