import { afterEach, describe, expect, test } from "bun:test";
import { fetchTrusted } from "../src/updater/lib/urls.ts";

describe("fetching an update URL", () => {
  let server: ReturnType<typeof Bun.serve> | undefined;

  afterEach(async () => {
    await server?.stop(true);
  });

  function serve(redirects: Record<string, string>): string {
    server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(request) {
        const path = new URL(request.url).pathname;
        const location = redirects[path];
        return location
          ? new Response(null, { status: 302, headers: { location } })
          : new Response(`body of ${path}`);
      },
    });
    return `http://127.0.0.1:${server.port}`;
  }

  test("follows redirects that stay trusted", async () => {
    const base = serve({ "/a": "/b", "/b": "/c" });
    const response = await fetchTrusted(`${base}/a`);
    expect(await response.text()).toBe("body of /c");
  });

  test("refuses a hop that is plain http to another host", async () => {
    // `redirect: "follow"` would have fetched it and shown only where it ended.
    const base = serve({ "/a": "http://updates.example.invalid/next" });
    await expect(fetchTrusted(`${base}/a`)).rejects.toThrow("must use HTTPS");
  });

  test("gives up on a loop", async () => {
    const base = serve({ "/a": "/b", "/b": "/a" });
    await expect(fetchTrusted(`${base}/a`)).rejects.toThrow("too many times");
  });
});
