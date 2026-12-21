/**
 * A dashboard: stat cards in a CSS grid (four columns, two when narrow), a
 * bar chart of views, a sparkline in SVG, and a list of recent events in a
 * scroll view of its own inside the page's.
 */

import { ScrollView, Svg, Text, View } from "../../src/index.ts";
import { Badge, Card, Heading, Icon } from "./parts.tsx";
import { pick, rng, sentence, useShell, words } from "./theme.ts";

function sparkline(seed: number, color: string): string {
  const next = rng(seed);
  const points = Array.from(
    { length: 24 },
    (_, index) => `${index * 5},${(30 - next() * 26).toFixed(1)}`,
  );
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 115 32"><polyline fill="none" stroke="${color}" stroke-width="2" points="${points.join(" ")}"/></svg>`;
}

export function Dashboard({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const next = rng(seed);
  const bars = Array.from({ length: 28 }, () => 12 + Math.round(next() * 120));
  return (
    <View style={{ gap: 16 }}>
      <Heading title="Overview" detail={sentence(seed, 8)} />
      <View
        style={{
          display: "grid",
          gridTemplateColumns: wide ? ["1fr", "1fr", "1fr", "1fr"] : ["1fr", "1fr"],
          gap: 12,
        }}
      >
        {Array.from({ length: 8 }, (_, index) => (
          <Card key={index} style={{ gap: 6 }}>
            <View
              style={{
                flexDirection: "row",
                justifyContent: "space-between",
                alignItems: "center",
              }}
            >
              <Text style={{ fontSize: 12, color: theme.muted }}>{words(seed + index, 2)}</Text>
              <Icon name="chart" size={14} />
            </View>
            <Text
              style={{ fontSize: 24, fontWeight: "700", color: theme.text, fontFamily: "display" }}
            >
              {`${pick(seed * 9 + index, 9000) + 100}`}
            </Text>
            <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
              <Badge tone={index % 3 === 0 ? "danger" : "success"}>
                {`${index % 3 === 0 ? "-" : "+"}${pick(seed + index * 3, 30)}%`}
              </Badge>
              <Svg markup={sparkline(seed + index, theme.accent)} width={80} height={22} />
            </View>
          </Card>
        ))}
      </View>
      <View
        style={{
          display: "grid",
          gridTemplateColumns: wide
            ? [
                { min: 0, max: "2fr" },
                { min: 0, max: "1fr" },
              ]
            : ["1fr"],
          gap: 12,
        }}
      >
        <Card>
          <Text style={{ fontSize: 14, fontWeight: "600", color: theme.text }}>
            Requests per hour
          </Text>
          <View style={{ flexDirection: "row", alignItems: "flex-end", gap: 3, height: 140 }}>
            {bars.map((height, index) => (
              <View
                key={index}
                onHoverChange={() => {}}
                style={{
                  flex: 1,
                  height,
                  borderRadius: 3,
                  backgroundColor: index % 7 === 6 ? theme.accent : theme.accentSoft,
                  hoverBackgroundColor: theme.warning,
                }}
              />
            ))}
          </View>
          <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
            {["00", "06", "12", "18", "24"].map((hour) => (
              <Text key={hour} style={{ fontSize: 10, color: theme.faint }}>
                {hour}
              </Text>
            ))}
          </View>
        </Card>
        <Card style={{ gap: 0, padding: 0 }}>
          <View style={{ padding: 14 }}>
            <Text style={{ fontSize: 14, fontWeight: "600", color: theme.text }}>Recent</Text>
          </View>
          <ScrollView testID="dashboard-recent" style={{ height: 180 }}>
            {Array.from({ length: 18 }, (_, index) => (
              <View
                key={index}
                style={{
                  flexDirection: "row",
                  gap: 8,
                  paddingHorizontal: 14,
                  paddingVertical: 6,
                  borderTopWidth: 1,
                  borderColor: theme.border,
                  hoverBackgroundColor: theme.hover,
                }}
              >
                <View
                  style={{
                    width: 8,
                    height: 8,
                    marginTop: 4,
                    borderRadius: 4,
                    backgroundColor: index % 4 === 0 ? theme.danger : theme.success,
                  }}
                />
                {/* A text as a row's item, shrunk: no narrower than its widest word. */}
                <Text style={{ fontSize: 12, color: theme.text }}>
                  {sentence(seed * 17 + index, 9)}
                </Text>
                <View style={{ marginLeft: "auto" }}>
                  <Text style={{ fontSize: 11, color: theme.muted }}>{`${index + 1}m`}</Text>
                </View>
              </View>
            ))}
          </ScrollView>
        </Card>
      </View>
    </View>
  );
}
