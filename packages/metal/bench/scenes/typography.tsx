/**
 * Text: paragraphs wrapped at several widths, one-line titles cut with an
 * ellipsis in rows that shrink (`minWidth: 0`), sizes and weights side by
 * side on one baseline, alignments, decorations, monospace, and centered
 * columns whose text is longer than the column.
 */

import { Text, View } from "../../src/index.ts";
import { Badge, Card, Heading } from "./parts.tsx";
import { paragraph, sentence, useShell, words } from "./theme.ts";

const SIZES = [11, 12, 13, 14, 16, 18, 20, 24, 30];
const WEIGHTS = ["300", "400", "500", "600", "700", "800"] as const;

export function Typography({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const columns = wide ? 3 : 2;
  return (
    <View style={{ gap: 18 }}>
      <Heading title="Typography" detail={sentence(seed, 18)} />
      <View style={{ flexDirection: "row", alignItems: "baseline", gap: 10, flexWrap: "wrap" }}>
        {SIZES.map((size, index) => (
          <Text
            key={size}
            style={{
              fontSize: size,
              color: theme.text,
              fontWeight: WEIGHTS[index % WEIGHTS.length],
            }}
          >
            {words(seed + size, 2)}
          </Text>
        ))}
      </View>
      <View style={{ flexDirection: "row", gap: 12 }}>
        {Array.from({ length: columns }, (_, column) => (
          <Card key={column} style={{ flex: 1, minWidth: 0 }}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
              <View style={{ flex: 1, minWidth: 0 }}>
                <Text
                  numberOfLines={1}
                  style={{ fontSize: 15, fontWeight: "600", color: theme.text }}
                >
                  {sentence(seed * 3 + column, 16)}
                </Text>
              </View>
              <Badge tone={column === 0 ? "accent" : "muted"}>{`v${column + 1}`}</Badge>
            </View>
            <Text style={{ fontSize: 13, lineHeight: 20, color: theme.muted }}>
              {paragraph(seed * 5 + column, 3 + column)}
            </Text>
            <Text style={{ fontSize: 12, color: theme.faint, textAlign: "right" }}>
              {words(seed + column * 11, 3)}
            </Text>
          </Card>
        ))}
      </View>
      <View style={{ gap: 6 }}>
        {[480, 360, 240, 160].map((width, index) => (
          <View key={width} style={{ flexDirection: "row", gap: 10, alignItems: "flex-start" }}>
            <View style={{ width: 40 }}>
              <Text style={{ fontSize: 11, color: theme.faint, fontFamily: "monospace" }}>
                {width}
              </Text>
            </View>
            <View style={{ width, borderLeftWidth: 2, borderColor: theme.accent, paddingLeft: 8 }}>
              <Text
                style={{
                  fontSize: 13,
                  color: theme.text,
                  textAlign: index % 2 === 0 ? "left" : "center",
                }}
              >
                {paragraph(seed + width, 2)}
              </Text>
            </View>
          </View>
        ))}
      </View>
      <View style={{ flexDirection: wide ? "row" : "column", gap: 12 }}>
        {Array.from({ length: 3 }, (_, index) => (
          // A centered column narrower than its text: the text takes the column's width and wraps.
          <View
            key={index}
            style={{
              width: wide ? 220 : 320,
              alignItems: "center",
              padding: 12,
              gap: 6,
              borderWidth: 1,
              borderColor: theme.border,
              borderRadius: 8,
            }}
          >
            <Text style={{ fontSize: 14, fontWeight: "600", color: theme.text }}>
              {words(seed + index, 2)}
            </Text>
            <Text style={{ fontSize: 12, color: theme.muted }}>
              {sentence(seed * 7 + index, 20)}
            </Text>
          </View>
        ))}
      </View>
      <View style={{ gap: 4 }}>
        <Text style={{ fontSize: 13, color: theme.text, textDecorationLine: "underline" }}>
          {sentence(seed + 1)}
        </Text>
        <Text style={{ fontSize: 13, color: theme.muted, textDecorationLine: "line-through" }}>
          {sentence(seed + 2)}
        </Text>
        <Text style={{ fontSize: 13, color: theme.text, fontStyle: "italic" }}>
          {sentence(seed + 3)}
        </Text>
        <Text style={{ fontSize: 12, color: theme.text, fontFamily: "monospace" }}>
          {`const ${words(seed, 1)} = render(<App />, spawnNativeHost(host)); // ${words(seed + 4, 6)}`}
        </Text>
        <Text style={{ fontSize: 28, color: theme.text, fontFamily: "display", fontWeight: "700" }}>
          {`${(seed * 7919) % 100000} ${words(seed + 9, 1)}`}
        </Text>
      </View>
    </View>
  );
}
