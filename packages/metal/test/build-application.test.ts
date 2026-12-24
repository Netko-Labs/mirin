import { expect, test } from "bun:test";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildApplication, desktopEntry, parseBuild } from "../src/lib/build-application.ts";
import { bundleInfo, validateIdentity, windowsInstaller } from "../src/lib/build-identity.ts";

const args = ["app.tsx", "--host", "host", "--id", "dev.mirin.editor", "--out", "Editor.app"];

test("build requires an explicit entry, host, application ID and fresh output", () => {
  const options = parseBuild(args);
  expect(options.id).toBe("dev.mirin.editor");
  for (const invalid of [
    [],
    args.slice(1),
    args.slice(0, -2),
    [...args, "--host", "other"],
    [...args, "--id"],
    [...args, "--unknown", "true"],
    [...args, "--aot", "--aot"],
    [...args, "--name", "--aot"],
  ]) {
    expect(() => parseBuild(invalid)).toThrow();
  }
  for (const id of ["../escape", "invalid", "editor\nExec=other", "bad.id/path", "a.<xml>"]) {
    expect(() => parseBuild(args.map((arg) => (arg === "dev.mirin.editor" ? id : arg)))).toThrow();
  }
  expect(() => parseBuild([...args, "--scheme", "url;command"])).toThrow();
  expect(() => parseBuild([...args, "--mime", "text/plain;other"])).toThrow();
  expect(options.aot).toBe(false);
  expect(parseBuild([...args.slice(0, 1), "--aot", ...args.slice(1)])).toEqual({
    ...options,
    aot: true,
  });
});

test("desktop entries quote the launcher and keep file arguments separate", () => {
  const options = { ...parseBuild(args), mime: "text/plain", scheme: "my-editor" };
  const entry = desktopEntry(options, "/tmp/Document 100%/app");
  expect(entry).toContain('Exec="/tmp/Document 100%%/app" %U\n');
  expect(entry).toContain("MimeType=text/plain;x-scheme-handler/my-editor;");
  expect(desktopEntry(options, '/tmp/"$file"/app')).toContain(
    String.raw`Exec="/tmp/\\"\\$file\\"/app" %U`,
  );
  for (const path of ["/tmp/a\nExec=test", "/tmp/a=1", "/tmp/\tapp"]) {
    expect(() => desktopEntry(options, path)).toThrow();
  }
});

test("a broken build leaves existing output intact", async () => {
  const dir = await mkdtemp(join(tmpdir(), "metal-build-"));
  try {
    const output = join(dir, "Editor.app");
    await writeFile(output, "keep");
    const entry = join(dir, "driver.ts");
    await writeFile(entry, "const =");
    const opts = parseBuild([
      entry,
      "--host",
      process.execPath,
      "--out",
      output,
      "--id",
      "dev.mirin.editor",
    ]);
    await expect(buildApplication(opts)).rejects.toThrow();
    expect(await readFile(output, "utf8")).toBe("keep");
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test("portable identity flags safely declare opt-in document types and protocols", () => {
  const options = parseBuild([
    ...args,
    "--scheme",
    "example-notes",
    "--mime",
    "text/plain",
    "--extension",
    "txt",
    "--name",
    "Mirin Notes",
  ]);
  const plist = bundleInfo(options);
  expect(plist).toContain("<key>CFBundleDisplayName</key><string>Mirin Notes</string>");
  expect(plist).toContain("<key>CFBundleURLSchemes</key><array><string>example-notes</string>");
  expect(plist).toContain("<key>CFBundleTypeExtensions</key><array><string>txt</string>");
  expect(plist).toContain("<key>CFBundleTypeMIMETypes</key><array><string>text/plain</string>");
  expect(plist).toContain("<key>LSHandlerRank</key><string>Alternate</string>");
  expect(desktopEntry(options, "/folder/app")).toContain("Name=Mirin Notes\n");
  expect(bundleInfo(parseBuild(args))).not.toContain("CFBundleURLTypes");
  const versioned = bundleInfo(parseBuild([...args, "--version", "0.2.0-alpha.1"]));
  expect(versioned).toContain("<key>CFBundleVersion</key><string>0.2.0</string>");
  expect(versioned).toContain("<string>0.2.0-alpha.1</string>");
  expect(() => parseBuild([...args, "--version", "1.0"])).toThrow("such as 0.2.0");
  const installer = windowsInstaller(options);
  expect(installer).toContain("PrivilegesRequired=lowest");
  expect(installer).toContain('AppUserModelID: "dev.mirin.editor"');
  expect(installer).toContain('Subkey: "Software\\RegisteredApplications"');
  expect(installer).toContain('Capabilities\\URLAssociations"');
  expect(installer).toContain('Capabilities\\FileAssociations"');
  expect(installer).toContain('Software\\Classes\\.txt\\OpenWithProgids"');
  expect(installer).toContain('ValueData: """{app}\\app.exe"" ""%1"""');
  expect(installer).not.toContain('Subkey: "Software\\Classes\\.txt"');
  expect(installer).not.toContain("UserChoice");
  expect(installer).not.toContain("HKLM");
  expect(windowsInstaller(parseBuild(args))).not.toContain("[Registry]");
});

test("reject markup, installer directives, alternate streams and unsafe flags", () => {
  const options = parseBuild(args);
  for (const properties of [
    { name: 'Notes"\n[Run]' },
    { name: "A <tag>" },
    { name: "{app}" },
    { name: "NUL" },
    { scheme: "file" },
    { scheme: "javascript" },
    { scheme: "notes;command" },
    { extension: ".txt" },
    { extension: "file:stream" },
    { extension: "*" },
    { mime: "text/foo%1" },
  ]) {
    expect(() => windowsInstaller({ ...options, ...properties })).toThrow();
    expect(() => bundleInfo({ ...options, ...properties })).toThrow();
  }
  expect(() => validateIdentity({ ...options, extension: "txt" }, "linux")).toThrow("--mime");
  expect(() => parseBuild([...args, "--resources", "a", "--resources", "b"])).toThrow();
});
