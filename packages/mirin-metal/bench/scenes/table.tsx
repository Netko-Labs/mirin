/**
 * A data table: rows that share one grid template (a pinned width, columns
 * sized by their content, the rest `minmax(0, 1fr)`), cells cut with an
 * ellipsis, a header, hover rows, and a toolbar whose search shrinks first.
 * Narrow, two columns are left out.
 */

import { useState } from "react";
import { type GridTrack, Text, TextInput, View } from "../../src/index.ts";
import { Badge, Button, Icon } from "./parts.tsx";
import { pick, sentence, useShell, words } from "./theme.ts";

const STATUS = ["shipped", "review", "blocked", "pending"] as const;
const TONE = {
  shipped: "success",
  review: "accent",
  blocked: "danger",
  pending: "warning",
} as const;

export function Table({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const [filter, setFilter] = useState("");
  const [selected, setSelected] = useState<number[]>([]);
  // A pinned check column, an id and a status sized by their content, the rest sharing what is left.
  const columns: GridTrack[] = wide
    ? [28, "min-content", { min: 0, max: "2fr" }, "max-content", { min: 0, max: "1fr" }, 72]
    : [28, "min-content", { min: 0, max: "1fr" }, 72];
  const rows = Array.from({ length: 22 }, (_, index) => seed * 50 + index);
  const cell = { paddingVertical: 6, paddingHorizontal: 8, justifyContent: "center" } as const;
  return (
    <View style={{ gap: 12 }}>
      <View style={{ flexDirection: "row", gap: 8, alignItems: "center" }}>
        <View
          style={{
            flex: 1,
            minWidth: 120,
            maxWidth: 360,
            flexDirection: "row",
            alignItems: "center",
            gap: 6,
            paddingHorizontal: 8,
            borderWidth: 1,
            borderColor: theme.border,
            borderRadius: 6,
          }}
        >
          <Icon name="search" size={14} />
          <TextInput
            testID="table-filter"
            value={filter}
            onChangeText={setFilter}
            placeholder={`Filter ${words(seed, 1)}…`}
            style={{
              flex: 1,
              height: 28,
              fontSize: 13,
              color: theme.text,
              placeholderColor: theme.faint,
            }}
          />
        </View>
        <Text
          style={{ fontSize: 12, color: theme.muted }}
        >{`${selected.length} of ${rows.length} selected`}</Text>
        <View style={{ marginLeft: "auto", flexDirection: "row", gap: 6 }}>
          <Button label="Export" />
          <Button label="New issue" primary />
        </View>
      </View>
      <View
        style={{ borderWidth: 1, borderColor: theme.border, borderRadius: 8, overflow: "hidden" }}
      >
        <View
          style={{ display: "grid", gridTemplateColumns: columns, backgroundColor: theme.panel }}
        >
          {["", "Id", "Title", ...(wide ? ["Status", "Owner"] : []), "Points"].map((label) => (
            <View key={label} style={cell}>
              <Text style={{ fontSize: 12, fontWeight: "600", color: theme.muted }}>{label}</Text>
            </View>
          ))}
        </View>
        {rows.map((row, index) => {
          const status = STATUS[pick(row, STATUS.length)] ?? "pending";
          const isSelected = selected.includes(index);
          return (
            <View
              key={row}
              onPress={() =>
                setSelected((now) =>
                  now.includes(index) ? now.filter((at) => at !== index) : [...now, index],
                )
              }
              style={{
                display: "grid",
                gridTemplateColumns: columns,
                borderTopWidth: 1,
                borderColor: theme.border,
                backgroundColor: isSelected
                  ? theme.accentSoft
                  : index % 2 === 1
                    ? theme.panel
                    : undefined,
                hoverBackgroundColor: theme.hover,
              }}
            >
              <View style={{ ...cell, alignItems: "center" }}>
                <View
                  style={{
                    width: 14,
                    height: 14,
                    borderRadius: 3,
                    borderWidth: 1,
                    borderColor: isSelected ? theme.accent : theme.faint,
                    backgroundColor: isSelected ? theme.accent : undefined,
                  }}
                />
              </View>
              <View style={cell}>
                <Text style={{ fontSize: 12, color: theme.muted, fontFamily: "monospace" }}>
                  {`MIR-${1000 + row}`}
                </Text>
              </View>
              <View style={{ ...cell, minWidth: 0 }}>
                <Text numberOfLines={1} style={{ fontSize: 13, color: theme.text }}>
                  {sentence(row, 14)}
                </Text>
              </View>
              {wide ? (
                <View style={{ ...cell, alignItems: "flex-start" }}>
                  <Badge tone={TONE[status]}>{status}</Badge>
                </View>
              ) : null}
              {wide ? (
                <View style={{ ...cell, minWidth: 0 }}>
                  <Text numberOfLines={1} style={{ fontSize: 12, color: theme.muted }}>
                    {words(row + 3, 2)}
                  </Text>
                </View>
              ) : null}
              <View style={{ ...cell, alignItems: "flex-end" }}>
                <Text style={{ fontSize: 12, color: theme.text }}>{pick(row + 1, 13)}</Text>
              </View>
            </View>
          );
        })}
      </View>
    </View>
  );
}
