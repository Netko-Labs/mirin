/**
 * A gallery: images (PNG, WebP and an SVG file) cropped to cover and fitted
 * to contain, with rounded corners, in tiles that wrap (four across, two
 * when narrow); captions centered under them and wrapped; a strip of
 * thumbnails that scrolls across.
 */

import { useState } from "react";
import { Image, ScrollView, Text, View } from "../../src/index.ts";
import { IMAGE_FILES } from "./images.tsx";
import { Heading, Icon } from "./parts.tsx";
import { sentence, useShell, words } from "./theme.ts";

export function Gallery({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const [picked, setPicked] = useState(0);
  const across = wide ? 4 : 2;
  const tiles = Array.from({ length: 12 }, (_, index) => seed * 20 + index);
  return (
    <View style={{ gap: 16 }}>
      <Heading title="Gallery" detail={sentence(seed + 5, 12)} />
      <ScrollView testID="gallery-strip" style={{ overflow: "scroll-x", height: 76 }}>
        <View style={{ flexDirection: "row", gap: 8 }}>
          {Array.from({ length: 24 }, (_, index) => (
            <View
              key={index}
              onPress={() => setPicked(index)}
              style={{
                width: 96,
                height: 68,
                borderRadius: 8,
                borderWidth: index === picked ? 2 : 1,
                borderColor: index === picked ? theme.accent : theme.border,
                overflow: "hidden",
              }}
            >
              <Image
                source={IMAGE_FILES[index % IMAGE_FILES.length] ?? ""}
                resizeMode="cover"
                style={{ width: 96, height: 68 }}
              />
            </View>
          ))}
        </View>
      </ScrollView>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 12 }}>
        {tiles.map((tile, index) => (
          <View
            key={tile}
            onHoverChange={() => {}}
            style={{
              width: `${Math.floor(100 / across) - 2}%`,
              alignItems: "center",
              gap: 6,
              padding: 8,
              borderRadius: 12,
              hoverBackgroundColor: theme.hover,
            }}
          >
            <View
              style={{
                alignSelf: "stretch",
                aspectRatio: 4 / 3,
                borderRadius: 10,
                overflow: "hidden",
                backgroundColor: theme.panel,
              }}
            >
              <Image
                source={IMAGE_FILES[(index + seed) % IMAGE_FILES.length] ?? ""}
                resizeMode={index % 2 === 0 ? "cover" : "contain"}
                style={{ flex: 1, borderRadius: 10 }}
              />
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
              <Icon name={index % 3 === 0 ? "star" : "file"} size={12} />
              <Text style={{ fontSize: 12, fontWeight: "600", color: theme.text }}>
                {words(tile, 2)}
              </Text>
            </View>
            {/* Centered, longer than the tile: it takes the tile's width and wraps. */}
            <Text style={{ fontSize: 11, color: theme.muted, textAlign: "center" }}>
              {sentence(tile + 1, 14)}
            </Text>
          </View>
        ))}
      </View>
    </View>
  );
}
