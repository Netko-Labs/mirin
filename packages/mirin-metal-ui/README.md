# @mirinjs/metal-ui

**Being rebuilt.** This package was a 1:1 port of shadcn/ui onto Metal
(`@mirinjs/metal`): every component and registry example, a JSX runtime for
`div` and `button`, and a Tailwind engine for their `className` strings. The
port was removed in 2026-12. It was never published, and nothing in the
repository used it. The package is being rebuilt as unstyled behaviors,
which an app styles itself. No copy of the removed components is kept.

What it exports today:

- `@mirinjs/metal-ui/icons`: every lucide icon under its lucide-react names
  (`ChevronRight`, `ChevronRightIcon`, `LucideChevronRight`), drawn with
  Metal's `Svg`. An icon takes `size`, `color`, `strokeWidth` and a
  `className` (`size-4`, `text-muted-foreground`). It is 16 px in the
  theme's foreground (shadcn's neutral dark tokens) unless one of those says
  otherwise. An icon's vector data loads the first time it renders.
- `@mirinjs/metal-ui/icons/create`: `createLucideIcon(name, iconNode)` for
  your own.

Also in the package, not exported: `src/tw/`, the Tailwind-class-to-style
translator the icons use for `className`. It will become an opt-in entry,
and `test/harness.ts` (a fake transport that mounts a tree headlessly) will
test the behaviors.

```sh
cd packages/mirin-metal-ui && bun test
```

Metal's engine checks and benches no longer drive this package. They run on
`@mirinjs/metal`'s own corpus (`packages/mirin-metal/bench/scenes`). See
`docs/metal.md`.
