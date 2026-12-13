/** The Exec string goes through both desktop-entry and argument unescaping. */
export function desktopExecutable(executable: string): string {
  if (!executable.startsWith("/") || /\p{Cc}/u.test(executable) || executable.includes("=")) {
    throw new Error("Invalid desktop executable path");
  }
  return executable
    .replaceAll("%", "%%")
    .replace(/["$\\`]/g, "\\$&")
    .replaceAll("\\", "\\\\");
}
