/** An application is a standalone Bun executable and its matching native host. */
import { constants } from "node:fs";
import {
  access,
  chmod,
  copyFile,
  mkdir,
  mkdtemp,
  realpath,
  rename,
  rm,
  stat,
  writeFile,
} from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import {
  type BuildIdentity,
  bundleInfo,
  validateIdentity,
  windowsInstaller,
} from "./build-identity.ts";
import { buildResources } from "./build-resources.ts";
import { desktopExecutable } from "./desktop-executable.ts";

interface BuildOptions extends BuildIdentity {
  entry: string;
  host: string;
  output: string;
  resources?: string;
  aot?: boolean;
}

export function parseBuild(args: readonly string[]): BuildOptions {
  const [entry, ...flags] = args;
  if (!entry || entry.startsWith("-")) throw new Error("Expected an entry file");
  const values = new Map<string, string>();
  let aot = false;
  for (let i = 0; i < flags.length; i += 2) {
    const flag = flags[i];
    if (flag === "--aot" && !aot) {
      aot = true;
      i -= 1;
      continue;
    }
    const value = flags[i + 1];
    if (
      !flag ||
      ![
        "--id",
        "--host",
        "--out",
        "--scheme",
        "--mime",
        "--resources",
        "--extension",
        "--name",
        "--version",
      ].includes(flag) ||
      !value ||
      value.startsWith("-") ||
      values.has(flag)
    ) {
      throw new Error("Invalid or duplicate build option");
    }
    values.set(flag, value);
  }
  const id = values.get("--id");
  const host = values.get("--host");
  const out = values.get("--out");
  const scheme = values.get("--scheme");
  const mime = values.get("--mime");
  const resources = values.get("--resources");
  if (!id || !host || !out) throw new Error("Provide --id, --host and --out");
  const name = values.get("--name");
  const extension = values.get("--extension");
  const version = values.get("--version");
  validateIdentity({ id, name, version, scheme, mime, extension }, process.platform);
  if (process.platform === "darwin" && !out.endsWith(".app"))
    throw new Error("Use a .app output directory on macOS");
  return {
    id,
    host: resolve(host),
    entry: resolve(entry),
    output: resolve(out),
    name,
    version,
    extension,
    scheme,
    mime,
    resources: resources && resolve(resources),
    aot,
  };
}

export function desktopEntry(options: BuildOptions, executable: string): string {
  validateIdentity(options, "linux");
  const path = desktopExecutable(executable);
  const types = [options.mime, options.scheme && `x-scheme-handler/${options.scheme}`].filter(
    Boolean,
  );
  return [
    "[Desktop Entry]",
    "Type=Application",
    `Name=${options.name ?? options.id}`,
    `Exec="${path}" %U`,
    "Terminal=false",
    `StartupWMClass=${options.id}`,
    ...(types.length ? [`MimeType=${types.join(";")};`] : []),
    "",
  ].join("\n");
}

// Seal the finished bundle after replacing the executable's embedded data.
// An ad hoc signature is sufficient for local Apple Silicon execution.
async function signLocalBundle(bundle: string): Promise<void> {
  const signer = Bun.spawn(
    ["/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", bundle],
    { stdin: "ignore", stdout: "ignore", stderr: "inherit" },
  );
  if ((await signer.exited) !== 0) throw new Error("Could not sign the local macOS bundle");
}

export async function buildApplication(options: BuildOptions): Promise<string> {
  const { entry, host, output, id } = options;
  validateIdentity(options, process.platform);
  if (!(await stat(host)).isFile() || !(await stat(entry)).isFile()) {
    throw new Error("Entry and host must be files");
  }
  await access(host, constants.X_OK);
  const parent = dirname(output);
  await mkdir(parent, { recursive: true });
  const stage = await mkdtemp(join(parent, ".mirin-build-"));
  try {
    const mac = process.platform === "darwin";
    const suffix = process.platform === "win32" ? ".exe" : "";
    const bundle = mac ? join(stage, "Application.app") : stage;
    const folder = mac ? join(bundle, "Contents", "MacOS") : bundle;
    await mkdir(folder, { recursive: true });
    const executable = `app${suffix}`;
    const outfile = join(folder, executable);
    const result = await Bun.build({
      target: "bun",
      entrypoints: [entry],
      plugins: options.resources ? [await buildResources(options.resources, stage)] : [],
      define: {
        "process.env.NODE_ENV": '"production"',
        "process.env.MIRIN_METAL_PACKAGED": '"1"',
        MIRIN_COMPILED_APP_ID: JSON.stringify(id),
        MIRIN_COMPILED_VERSION: JSON.stringify(options.version ?? ""),
        MIRIN_COMPILED_SCHEME: JSON.stringify(options.scheme ?? ""),
        MIRIN_COMPILED_DOCUMENTS: JSON.stringify(Boolean(options.mime || options.extension)),
        MIRIN_COMPILED_EXTENSION: JSON.stringify(options.extension ?? ""),
      },
      compile: {
        outfile,
        autoloadDotenv: false,
        autoloadBunfig: false,
        autoloadTsconfig: false,
        autoloadPackageJson: false,
        ...(options.aot && { aot: true }),
        ...(process.platform === "win32" && {
          windows: { title: options.name ?? id, description: options.name ?? id },
        }),
      },
    });
    if (!result.success) throw new Error(result.logs.map(String).join("\n"));
    const native = join(folder, `mirin-metal-host${suffix}`);
    await copyFile(host, native, constants.COPYFILE_EXCL);
    await chmod(native, 0o755);
    if (mac) {
      await writeFile(join(bundle, "Contents", "Info.plist"), bundleInfo(options));
      await signLocalBundle(bundle);
    } else if (process.platform === "win32") {
      await writeFile(join(stage, "setup.iss"), windowsInstaller(options));
    } else if (process.platform === "linux") {
      const launcher = join(await realpath(parent), basename(output), executable);
      await writeFile(join(stage, `${id}.desktop`), desktopEntry(options, launcher), {
        mode: 0o644,
      });
    }
    // Reserve a new destination. Never merge with or overwrite an existing build.
    await mkdir(output, { mode: 0o755 });
    const files = mac
      ? ["Contents"]
      : [
          executable,
          basename(native),
          ...(process.platform === "linux" ? [`${id}.desktop`] : ["setup.iss"]),
        ];
    for (const file of files) await rename(join(bundle, file), join(output, file));
    return mac ? output : join(output, executable);
  } finally {
    await rm(stage, { recursive: true, force: true });
  }
}
