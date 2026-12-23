import { validateAppId } from "./app-directories.ts";
import { isVersion } from "./update-release.ts";

export interface BuildIdentity {
  id: string;
  name?: string;
  version?: string;
  scheme?: string;
  mime?: string;
  extension?: string;
}

/** These fields become literal desktop, plist and installer metadata.
 * Keep them free of command, markup and installer metacharacters. */
export function validateIdentity(options: BuildIdentity, platform: string): void {
  const { id, name, version, scheme, mime, extension } = options;
  validateAppId(id);
  if (!/^[a-zA-Z][a-zA-Z0-9-]*(?:\.[a-zA-Z0-9-]+)+$/.test(id) || id.length > 200)
    throw new Error("Expected a reverse-domain application id");
  if (platform === "win32" && id.length > 128)
    throw new Error("Windows application IDs cannot exceed 128 characters");
  if (
    name !== undefined &&
    (!/^[\p{L}\p{N}][\p{L}\p{N} .-]{0,79}$/u.test(name) ||
      /[ .]$|^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)/i.test(name))
  )
    throw new Error("Invalid application name");
  if (version !== undefined && !isVersion(version))
    throw new Error("Expected --version to be a version such as 0.2.0");
  if (
    scheme !== undefined &&
    (!/^[a-z][a-z0-9+.-]{0,62}$/.test(scheme) ||
      ["file", "data", "javascript", "vbscript", "about"].includes(scheme))
  )
    throw new Error("Invalid URL scheme");
  if (
    mime !== undefined &&
    (!/^[a-z0-9][a-z0-9.-]*\/[a-z0-9][a-z0-9.+-]*$/.test(mime) || mime.length > 255)
  )
    throw new Error("Invalid MIME type");
  if (extension !== undefined && !/^[a-z0-9][a-z0-9_-]{0,31}$/.test(extension))
    throw new Error("Invalid file extension");
  if (platform === "linux" && extension && !mime)
    throw new Error("Provide --mime for Linux file associations");
}

export function bundleInfo(options: BuildIdentity): string {
  validateIdentity(options, "darwin");
  const { id, name, version, scheme, mime, extension } = options;
  // Apple allows only numbers here. The full version is the short one.
  const build = version?.split("-")[0] ?? "1";
  const urls = scheme
    ? `
  <key>CFBundleURLTypes</key><array><dict>
    <key>CFBundleURLName</key><string>${id}.url</string>
    <key>CFBundleURLSchemes</key><array><string>${scheme}</string></array>
    <key>CFBundleTypeRole</key><string>Viewer</string>
  </dict></array>`
    : "";
  const document =
    extension || mime
      ? `
  <key>CFBundleDocumentTypes</key><array><dict>
    <key>CFBundleTypeName</key><string>${name ?? id} Document</string>
    <key>CFBundleTypeRole</key><string>Viewer</string>
    <key>LSHandlerRank</key><string>Alternate</string>
    ${extension ? `<key>CFBundleTypeExtensions</key><array><string>${extension}</string></array>` : ""}
    ${mime ? `<key>CFBundleTypeMIMETypes</key><array><string>${mime}</string></array>` : ""}
  </dict></array>`
      : "";
  return `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>app</string>
  <key>CFBundleIdentifier</key><string>${id}</string>
  <key>CFBundleName</key><string>${name ?? id}</string>
  <key>CFBundleDisplayName</key><string>${name ?? id}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>${build}</string>${
    version
      ? `
  <key>CFBundleShortVersionString</key><string>${version}</string>`
      : ""
  }
  <key>NSHighResolutionCapable</key><true/>${urls}${document}
</dict>
</plist>\n`;
}

/** Inno Setup evaluates {app} at install time. The two binaries may move
 * together before installation. Advertise private ProgIDs without assigning
 * the user's default extension, protocol or UserChoice key. */
export function windowsInstaller(options: BuildIdentity): string {
  validateIdentity(options, "win32");
  const { id, name = id, version = "1", scheme, mime, extension } = options;
  const capabilities = `Software\\${id}\\Capabilities`;
  const registry: string[] = [];
  function value(key: string, label: string, text: string): void {
    registry.push(
      `Root: HKCU; Subkey: "${key}"; ValueType: string; ValueName: "${label}"; ValueData: "${text.replaceAll('"', '""')}"; Flags: uninsdeletevalue uninsdeletekeyifempty`,
    );
  }
  // Keep private ProgIDs under the Windows length limit.
  const prefix = `Mirin.${new Bun.CryptoHasher("sha256").update(id).digest("hex").slice(0, 24)}`;
  function register(kind: "File" | "URL"): string {
    const progId = `${prefix}.${kind}`;
    const key = `Software\\Classes\\${progId}`;
    value(key, "", `${name} ${kind}`);
    if (kind === "URL") value(key, "URL Protocol", "");
    value(`${key}\\shell\\open\\command`, "", '"{app}\\app.exe" "%1"');
    return progId;
  }
  if (extension || mime || scheme) {
    value("Software\\RegisteredApplications", id, capabilities);
    value(capabilities, "ApplicationDescription", name);
    value(capabilities, "ApplicationIcon", "{app}\\app.exe,0");
    if (extension || mime) {
      const file = register("File");
      if (extension) {
        value(`${capabilities}\\FileAssociations`, `.${extension}`, file);
        value(`Software\\Classes\\.${extension}\\OpenWithProgids`, file, "");
      }
      if (mime) value(`${capabilities}\\MIMEAssociations`, mime, file);
    }
    if (scheme) value(`${capabilities}\\URLAssociations`, scheme, register("URL"));
  }
  return [
    "\uFEFF[Setup]",
    `AppId=${id}`,
    `AppName=${name}`,
    `AppVersion=${version}`,
    "PrivilegesRequired=lowest",
    `DefaultDirName={localappdata}\\Programs\\${id}`,
    `OutputBaseFilename=${id}-setup`,
    ...(registry.length ? ["ChangesAssociations=yes"] : []),
    "[Files]",
    'Source: "app.exe"; DestDir: "{app}"; Flags: ignoreversion',
    'Source: "mirin-metal-host.exe"; DestDir: "{app}"; Flags: ignoreversion',
    "[Icons]",
    `Name: "{userprograms}\\${name}"; Filename: "{app}\\app.exe"; AppUserModelID: "${id}"`,
    ...(registry.length ? ["[Registry]", ...registry] : []),
    "",
  ].join("\r\n");
}
