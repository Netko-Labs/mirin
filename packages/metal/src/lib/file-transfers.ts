import type { DragFiles } from "../types.ts";
import { isPath } from "./desktop-wire.ts";

/** Send the entire selection or disable the source. A preview is optional. */
export function dragFilesForHost(files?: DragFiles): DragFiles | undefined {
  if (!files || !Array.isArray(files.paths) || files.paths.length === 0) return;
  const paths = [...files.paths];
  if (!paths.every(isPath)) return;
  const { icon, iconSize } = files;
  return {
    paths,
    ...(isPath(icon) ? { icon } : {}),
    ...(iconSize !== undefined && Number.isFinite(iconSize)
      ? { iconSize: Math.max(1, Math.min(512, Math.round(iconSize))) }
      : {}),
  };
}
