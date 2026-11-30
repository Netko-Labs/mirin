export function trustedBaseUrl(raw: string): string {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    throw new Error(`invalid update baseUrl: ${raw}`);
  }
  assertTrustedUpdateUrl(url.toString());
  url.hash = "";
  url.search = "";
  return url.toString().replace(/\/$/, "");
}

export function assertTrustedUpdateUrl(raw: string): void {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    throw new Error(`invalid update URL: ${raw}`);
  }
  if (url.protocol === "https:") return;
  if (url.protocol === "http:" && isLoopbackHost(url.hostname)) return;
  throw new Error("update URLs must use HTTPS, except loopback HTTP for local testing");
}

function isLoopbackHost(hostname: string): boolean {
  const host = hostname.toLowerCase();
  return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
}

export function artifactUrl(base: string, fileName: string): string {
  if (
    fileName.length === 0 ||
    fileName.includes("/") ||
    fileName.includes("\\") ||
    fileName.includes("?") ||
    fileName.includes("#") ||
    fileName === "." ||
    fileName === ".."
  ) {
    throw new Error(`unsafe update artifact name: ${fileName}`);
  }
  return `${base}/${fileName}`;
}

const MAX_REDIRECTS = 5;

/** `fetch` that checks every hop: `redirect: "follow"` only shows the final
 *  URL, so an `http://` hop in the middle of a chain would go unseen. */
export async function fetchTrusted(url: string): Promise<Response> {
  let next = url;
  for (let hop = 0; hop <= MAX_REDIRECTS; hop += 1) {
    assertTrustedUpdateUrl(next);
    const response = await fetch(next, { redirect: "manual" });
    const location = response.headers.get("location");
    if (response.status < 300 || response.status >= 400 || !location) return response;
    await response.body?.cancel();
    next = new URL(location, next).toString();
  }
  throw new Error("update URL redirected too many times");
}
