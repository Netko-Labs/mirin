/**
 * React's production build for a bench, as an app started by `mirin-metal
 * run` gets it. React picks its build from `NODE_ENV` when it first loads,
 * which Bun leaves unset (the development build: two to three times slower
 * renders), and nothing here sets a `define` for it. So a bench that
 * imports this first, started without `NODE_ENV`, runs itself again with
 * `NODE_ENV=production` and exits with that run's code; `NODE_ENV=development`
 * (or any other value) keeps the build it names.
 *
 * Import it before anything that loads React: modules are evaluated in
 * import order, and this one never returns to the rest when it runs again.
 */

if (process.env.NODE_ENV === undefined) {
  const again = Bun.spawnSync([process.execPath, ...process.argv.slice(1)], {
    env: { ...process.env, NODE_ENV: "production" },
    stdin: "inherit",
    stdout: "inherit",
    stderr: "inherit",
  });
  process.exit(again.exitCode ?? 1);
}
