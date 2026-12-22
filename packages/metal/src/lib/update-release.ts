/** A release is a version such as 0.2.0, or the increasing number of older formats. */
export type Release = number | string;

const VERSION =
  /^(?:0|[1-9]\d{0,8})(?:\.(?:0|[1-9]\d{0,8})){2}(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;

export const isVersion = (value: unknown): value is string =>
  typeof value === "string" && value.length <= 64 && VERSION.test(value);

export const isNumbered = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value >= 0;

export const isRelease = (value: unknown): value is Release =>
  isNumbered(value) || isVersion(value);

/** An app that moves from numbers to versions updates to its first version. */
export function isNewer(release: Release, than: Release): boolean {
  if (typeof release === "string")
    return typeof than === "number" || Bun.semver.order(release, than) > 0;
  return typeof than === "number" && release > than;
}
