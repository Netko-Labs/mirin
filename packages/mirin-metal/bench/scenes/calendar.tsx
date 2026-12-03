/**
 * A calendar: a month as a 7-column grid (events cut to one line, a cell
 * spanning two columns), and a day's hours with events placed absolutely by
 * their start and length, overlapping ones side by side, and a line for now.
 * Narrow, the day goes under the month.
 */

import { ScrollView, Text, View } from "../../src/index.ts";
import { Heading } from "./parts.tsx";
import { pick, sentence, useShell, words } from "./theme.ts";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const HOUR = 44;

export function Calendar({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const hues = [theme.accent, theme.success, theme.warning, theme.danger];
  return (
    <View style={{ gap: 16 }}>
      <Heading title={`Month ${1 + (seed % 12)}`} detail={sentence(seed + 3, 9)} />
      <View style={{ flexDirection: wide ? "row" : "column", gap: 16, alignItems: "flex-start" }}>
        <View
          style={{
            flex: wide ? 1 : undefined,
            alignSelf: wide ? undefined : "stretch",
            minWidth: 0,
            borderWidth: 1,
            borderColor: theme.border,
            borderRadius: 8,
            overflow: "hidden",
          }}
        >
          <View
            style={{
              display: "grid",
              gridTemplateColumns: DAYS.map(() => "1fr" as const),
              backgroundColor: theme.panel,
            }}
          >
            {DAYS.map((day) => (
              <View key={day} style={{ padding: 6, alignItems: "center" }}>
                <Text style={{ fontSize: 11, fontWeight: "600", color: theme.muted }}>{day}</Text>
              </View>
            ))}
          </View>
          <View
            style={{
              display: "grid",
              gridTemplateColumns: DAYS.map(() => ({ min: 0, max: "1fr" }) as const),
            }}
          >
            {Array.from({ length: 35 }, (_, index) => {
              const day = index - (seed % 5) + 1;
              const events = pick(seed * 35 + index, 4);
              const wideCell = index === 9 || index === 23;
              return (
                <View
                  key={index}
                  onPress={() => {}}
                  style={{
                    gridColumn: wideCell ? { span: 2 } : undefined,
                    minHeight: 72,
                    padding: 4,
                    gap: 2,
                    borderTopWidth: 1,
                    borderLeftWidth: index % 7 === 0 ? 0 : 1,
                    borderColor: theme.border,
                    backgroundColor: day < 1 || day > 30 ? theme.panel : undefined,
                    hoverBackgroundColor: theme.hover,
                  }}
                >
                  <Text
                    style={{
                      fontSize: 11,
                      color: day === 14 ? theme.accent : theme.muted,
                      fontWeight: day === 14 ? "700" : "400",
                    }}
                  >
                    {day < 1 ? 30 + day : day > 30 ? day - 30 : day}
                  </Text>
                  {Array.from({ length: events }, (_, event) => (
                    <View
                      key={event}
                      style={{
                        borderRadius: 3,
                        paddingHorizontal: 4,
                        backgroundColor: theme.accentSoft,
                        minWidth: 0,
                      }}
                    >
                      <Text numberOfLines={1} style={{ fontSize: 10, color: theme.text }}>
                        {words(seed + index * 3 + event, 3)}
                      </Text>
                    </View>
                  ))}
                </View>
              );
            })}
          </View>
        </View>
        <ScrollView
          testID="calendar-day"
          style={{
            width: wide ? 300 : undefined,
            alignSelf: wide ? undefined : "stretch",
            height: 420,
            borderWidth: 1,
            borderColor: theme.border,
            borderRadius: 8,
          }}
        >
          <View style={{ position: "relative", height: HOUR * 14 }}>
            {Array.from({ length: 14 }, (_, hour) => (
              <View
                key={hour}
                style={{
                  position: "absolute",
                  top: hour * HOUR,
                  left: 0,
                  right: 0,
                  height: HOUR,
                  borderTopWidth: 1,
                  borderColor: theme.border,
                  paddingLeft: 6,
                }}
              >
                <Text style={{ fontSize: 10, color: theme.faint }}>{`${7 + hour}:00`}</Text>
              </View>
            ))}
            {Array.from({ length: 7 }, (_, event) => {
              const start = pick(seed + event * 13, 12);
              const length = 1 + pick(seed + event, 3);
              const side = event % 2;
              return (
                <View
                  key={event}
                  onPress={() => {}}
                  style={{
                    position: "absolute",
                    top: start * HOUR + 2,
                    height: length * HOUR - 4,
                    left: side === 0 ? 48 : 166,
                    width: 110,
                    padding: 4,
                    borderRadius: 6,
                    borderLeftWidth: 3,
                    borderColor: hues[event % hues.length],
                    backgroundColor: theme.panel,
                    overflow: "hidden",
                  }}
                >
                  <Text style={{ fontSize: 11, fontWeight: "600", color: theme.text }}>
                    {words(seed + event * 5, 2)}
                  </Text>
                  <Text style={{ fontSize: 10, color: theme.muted }}>
                    {sentence(seed + event, 8)}
                  </Text>
                </View>
              );
            })}
            <View
              style={{
                position: "absolute",
                top: 5.5 * HOUR,
                left: 40,
                right: 0,
                height: 2,
                backgroundColor: theme.danger,
              }}
            />
          </View>
        </ScrollView>
      </View>
    </View>
  );
}
