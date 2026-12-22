/**
 * The image files the scenes show, and when the host has them.
 *
 * A host decodes an image file off the frame, on a thread of its own, and
 * nothing tells the driver when it is done: the frame after draws it. A
 * check that compares what two hosts drew (`layout-check.tsx --scene`) would
 * then see the image in one host's frame and not in the other's, as the
 * decode happened to fall. So the shell shows every file once, from the
 * first frame, at its own size, in a view that hears its layout: that view
 * is 0 px wide until its image is decoded. `imagesIn()` says when every
 * one has been laid out at its size; a host keeps what it decoded by path,
 * so every later use of these files draws in the frame that shows it. A
 * host that holds its frames until asked (check mode) lays a decoded image
 * out only in a frame a `settle` asks for, so a check settles again until
 * they are in, rather than waiting for them.
 */

import { resolve } from "node:path";
import { Image, View } from "../../src/index.ts";

/** The image fixtures the engine's own tests use (`crates/mirin-metal/tests/images`): 64 × 48 each. */
const IMAGES = resolve(import.meta.dir, "../../../../crates/mirin-metal/tests/images");
export const IMAGE_FILES = ["ok.png", "ok.webp", "ok.svg"].map((name) => resolve(IMAGES, name));

const loading = new Set(IMAGE_FILES);

/** Whether the host has decoded every file (`Preload` laid out at its size). */
export function imagesIn(): boolean {
  return loading.size === 0;
}

/** Every file once, at its own size: what `imagesIn` tells of. */
export function Preload() {
  return (
    <View style={{ flexDirection: "row", gap: 6, padding: 6, overflow: "hidden", flexShrink: 0 }}>
      {IMAGE_FILES.map((file) => (
        <View
          key={file}
          onLayout={(bounds) => {
            if (bounds.width > 0) loading.delete(file);
          }}
          style={{ flexShrink: 0 }}
        >
          <Image source={file} />
        </View>
      ))}
    </View>
  );
}
