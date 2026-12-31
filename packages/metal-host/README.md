# @mirinjs/metal-host (alpha)

The native half of [`@mirinjs/metal`](https://www.npmjs.com/package/@mirinjs/metal), already built.
React runs in Bun and this program opens the window, takes the input and draws on the GPU.

```sh
bun add @mirinjs/metal@next @mirinjs/metal-host@next react@19
```

```tsx
import { render, spawnNativeHost, Text } from "@mirinjs/metal";
import { hostPath } from "@mirinjs/metal-host";

render(<Text>hello</Text>, spawnNativeHost(hostPath()));
```

Installing picks one binary for your platform, a download of about 5 MB, or 12 MB on Linux.

| Platform | Needs |
| --- | --- |
| macOS arm64, x64 | macOS 12 or newer. Signed ad hoc: sign and notarize the app you ship |
| Linux x64, arm64 | glibc 2.35 or newer, a Vulkan driver, fontconfig, FreeType, xcb and xkbcommon |
| Windows x64 | Windows 10 or newer |

To package an app, give the same path to the builder.

```sh
host=$(bun -p 'require("@mirinjs/metal-host").hostPath()')
mirin-metal build src/main.tsx --host "$host" --id com.example.notes --out dist/Notes.app
```

A packaged app finds the host beside its own executable with `packagedHostPath` from
`@mirinjs/metal`.

MIT. Each platform package lists the licenses of the Rust crates inside it in
`THIRD-PARTY-LICENSES.txt`.
