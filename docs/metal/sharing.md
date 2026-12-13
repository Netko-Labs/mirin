# Share one window

On macOS 14 and newer, call `desktop.shareWindow()` from an explicit
user action such as a Share Window button. The system picker offers a
single window. Canceling returns null. The selected window is the only
source for the session. The driver cannot enumerate windows, choose a
source by ID or request an entire display.

```ts
import type { DesktopServices } from "@mirinjs/metal";

async function preview(
  desktop: DesktopServices,
  show: (png: Uint8Array) => Promise<void>,
  stop: AbortSignal,
): Promise<void> {
  const share = await desktop.shareWindow();
  if (!share) return;
  try {
    while (!stop.aborted) {
      const frame = await share.frame();
      if (stop.aborted) break;
      await show(frame);
      await Bun.sleep(500);
    }
  } finally {
    await share.stop();
  }
}
```

Show a visible Stop control while sharing. The example finishes the
current request before cleanup. Calling `share.stop()` directly also
prevents a pending frame from reaching the caller. Repeated calls reuse
the same stop request. The host releases the session after 60 seconds
without a frame request or when the host exits. A second picker cannot
replace an active selection.

## Data and permissions

The Rust host uses the macOS content sharing picker and requests a
snapshot from ScreenCaptureKit for each `frame()`. It does no capture
while idle. Only one frame may be pending. The result is an in-memory
PNG of up to 1,280 pixels on the longer edge and 8 MiB. No audio or
cursor is requested. The SDK stores no capture files and sends no
frames over the network. Treat returned images as private data. A
separate application feature would be needed to record or transmit them.

The system controls consent. Selection, denial or closure of the target
window can cause a request to fail. Stop the session in a `finally` block.
If another selection is needed, wait for another user action. A host
without support rejects with `DesktopError("unsupported")`. A conflicting
picker, stale session or overlapping frame rejects as unavailable.

## Protocol

The optional `windowSharing: true` flag extends desktop version 1.
`shareWindow` takes no source parameters and returns null or its request
ID as a decimal string. `shareFrame` and `stopSharing` take that ID as
a positive safe integer in `session`. The former returns canonical base64
PNG data and the latter returns null. The driver verifies the session,
PNG size, framing and checksums. The host waits up to 14 minutes for
the picker and 15 seconds for each snapshot. A stopped session cannot
return a late image.
