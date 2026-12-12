export const appName = "Mirin Metal";
export const docsRoute = "/docs";

export const gitConfig = {
  user: "Netko-Labs",
  repo: "mirin",
  branch: "main",
};

export const repository = `https://github.com/${gitConfig.user}/${gitConfig.repo}`;

export function encodeMarkdownUrl(slugs: string[], locale?: string): string {
  const segments = [...slugs];
  if (segments.length === 0) {
    segments.push("index.md");
  } else {
    segments[segments.length - 1] += ".md";
  }

  return `/${[locale, ...docsRoute.split("/"), ...segments].filter(Boolean).join("/")}`;
}

/** @returns page slugs */
export function decodeMarkdownUrl(segments: string[]): string[] {
  if (segments.length === 0) return [];

  const out = [...segments];
  out[out.length - 1] = out[out.length - 1].replace(/\.md$/, "");
  if (out.length === 1 && out[0] === "index") out.pop();
  return out;
}
