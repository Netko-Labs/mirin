# Mirin Metal website

From the repository root, run `bun install --frozen-lockfile`, then
`cd packages/docs` and `bun run build`. The build prerenders the pages,
search index and Markdown exports into `.output/public`.

Run `wrangler dev` with Wrangler 4 to check the production routing locally.
Missing paths must return 404, including retired guides. After review, run
`wrangler deploy` from this directory with access to the Cloudflare account
for `netko.dev`. The static assets Worker serves the existing proxied
`mirin.netko.dev` hostname. Rebuild before every deployment.
