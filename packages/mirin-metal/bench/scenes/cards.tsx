/**
 * Boxes: every shadow preset and spelled ones, borders of different widths
 * per side, radii, opacity, nested flex rows and columns that grow and
 * shrink by different factors, `flexGrow` against `flex`, wrapping chips,
 * and profile cards whose name and bio shrink to their widest word.
 */

import { Svg, Text, View } from "../../src/index.ts";
import { Avatar, Badge, Button, Card, Heading, ICONS } from "./parts.tsx";
import { pick, sentence, useShell, words } from "./theme.ts";

const SHADOWS = ["xs", "sm", "md", "lg", "xl", "0 0 18 2 #3b82f699", "4 6 0 0 #00000055"] as const;

export function Cards({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  return (
    <View style={{ gap: 18 }}>
      <Heading title="Boxes" detail={sentence(seed + 2, 12)} />
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 16 }}>
        {SHADOWS.map((shadow, index) => (
          <View
            key={shadow}
            style={{
              width: 92,
              height: 64,
              borderRadius: [0, 4, 8, 12, 18, 32, 6][index] ?? 0,
              backgroundColor: theme.raised,
              borderColor: theme.border,
              borderTopWidth: index % 2,
              borderLeftWidth: (index % 3) + 1,
              borderBottomWidth: index === 4 ? 4 : 1,
              borderRightWidth: 0,
              shadow,
              alignItems: "center",
              justifyContent: "center",
              opacity: index === 6 ? 0.6 : 1,
            }}
          >
            <Text style={{ fontSize: 11, color: theme.muted }}>
              {shadow.length > 3 ? "spelled" : shadow}
            </Text>
          </View>
        ))}
      </View>
      <View style={{ gap: 6 }}>
        {[
          [1, 2, 1],
          [3, 1, 1],
          [1, 1, 1],
        ].map((grows, row) => (
          <View key={row} style={{ flexDirection: "row", gap: 6, height: 34 }}>
            {grows.map((grow, index) => (
              <View
                key={index}
                style={{
                  ...(row === 2 ? { flexGrow: grow } : { flex: grow }),
                  flexDirection: "row",
                  alignItems: "center",
                  paddingHorizontal: 8,
                  borderRadius: 6,
                  backgroundColor: index === 1 ? theme.accentSoft : theme.panel,
                }}
              >
                <Text style={{ fontSize: 12, color: theme.text }}>
                  {row === 2 ? words(seed + index, index + 1) : `flex ${grow}`}
                </Text>
              </View>
            ))}
          </View>
        ))}
        <View style={{ flexDirection: "row", gap: 6, width: 420 }}>
          {/* Too wide together: the first two shrink, the third keeps its size. */}
          <View style={{ width: 200, padding: 6, backgroundColor: theme.panel, borderRadius: 6 }}>
            <Text style={{ fontSize: 12, color: theme.text }}>{words(seed + 3, 6)}</Text>
          </View>
          <View style={{ width: 200, padding: 6, backgroundColor: theme.panel, borderRadius: 6 }}>
            <Text style={{ fontSize: 12, color: theme.text }}>{words(seed + 4, 6)}</Text>
          </View>
          <View
            style={{
              width: 120,
              flexShrink: 0,
              padding: 6,
              backgroundColor: theme.accentSoft,
              borderRadius: 6,
            }}
          >
            <Text style={{ fontSize: 12, color: theme.text }}>fixed</Text>
          </View>
        </View>
      </View>
      <View
        style={{
          display: "grid",
          gridTemplateColumns: wide ? ["1fr", "1fr", "1fr"] : ["1fr", "1fr"],
          gap: 14,
        }}
      >
        {Array.from({ length: 6 }, (_, index) => {
          const person = seed * 12 + index;
          return (
            <Card key={person} style={{ gap: 12 }}>
              <View style={{ flexDirection: "row", gap: 10, alignItems: "flex-start" }}>
                <Avatar seed={person} size={44} label={words(person, 1)} />
                {/* Shrinks with the card, down to its widest word. */}
                <View style={{ flex: 1, gap: 2 }}>
                  <Text style={{ fontSize: 15, fontWeight: "600", color: theme.text }}>
                    {words(person + 1, 2 + pick(person, 3))}
                  </Text>
                  <Text style={{ fontSize: 12, color: theme.muted }}>{words(person + 2, 3)}</Text>
                </View>
                <Svg
                  markup={ICONS.star}
                  size={16}
                  color={index % 2 === 0 ? theme.warning : theme.faint}
                />
              </View>
              <Text style={{ fontSize: 12, lineHeight: 18, color: theme.text }}>
                {sentence(person + 3, 24)}
              </Text>
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 4 }}>
                {Array.from({ length: 2 + pick(person, 5) }, (_, chip) => (
                  <Badge key={chip} tone={chip === 0 ? "success" : "muted"}>
                    {words(person + chip * 7, 1)}
                  </Badge>
                ))}
              </View>
              <View
                style={{
                  flexDirection: "row",
                  gap: 6,
                  borderTopWidth: 1,
                  borderColor: theme.border,
                  paddingTop: 10,
                }}
              >
                <View style={{ flex: 1, alignItems: "center" }}>
                  <Text style={{ fontSize: 15, fontWeight: "700", color: theme.text }}>
                    {pick(person, 900)}
                  </Text>
                  <Text style={{ fontSize: 10, color: theme.muted }}>posts</Text>
                </View>
                <View style={{ flex: 1, alignItems: "center" }}>
                  <Text style={{ fontSize: 15, fontWeight: "700", color: theme.text }}>
                    {pick(person + 1, 9000)}
                  </Text>
                  <Text style={{ fontSize: 10, color: theme.muted }}>followers</Text>
                </View>
                <Button label="Follow" primary={index % 2 === 0} />
              </View>
            </Card>
          );
        })}
      </View>
    </View>
  );
}
