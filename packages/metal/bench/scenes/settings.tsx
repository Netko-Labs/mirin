/**
 * A settings page: sections of rows with a label and a wrapped description
 * beside a control (a switch, a segmented control, a field), cards with
 * borders between rows. Narrow, a row's control goes under its text.
 */

import { useState } from "react";
import { Text, TextInput, View } from "../../src/index.ts";
import { Card, Heading } from "./parts.tsx";
import { sentence, useShell, words } from "./theme.ts";

function Switch({ on, onPress }: { on: boolean; onPress: () => void }) {
  const { theme } = useShell();
  return (
    <View
      onPress={onPress}
      style={{
        width: 36,
        height: 20,
        borderRadius: 10,
        padding: 2,
        flexShrink: 0,
        backgroundColor: on ? theme.accent : theme.faint,
        alignItems: on ? "flex-end" : "flex-start",
      }}
    >
      <View
        style={{ width: 16, height: 16, borderRadius: 8, backgroundColor: "#ffffff", shadow: "xs" }}
      />
    </View>
  );
}

function Segmented({
  options,
  value,
  onChange,
}: {
  options: string[];
  value: number;
  onChange: (index: number) => void;
}) {
  const { theme } = useShell();
  return (
    <View
      style={{
        flexDirection: "row",
        padding: 2,
        borderRadius: 7,
        backgroundColor: theme.panel,
        flexShrink: 0,
      }}
    >
      {options.map((option, index) => (
        <View
          key={option}
          onPress={() => onChange(index)}
          style={{
            paddingHorizontal: 10,
            height: 24,
            justifyContent: "center",
            borderRadius: 5,
            backgroundColor: index === value ? theme.raised : undefined,
            shadow: index === value ? "sm" : undefined,
            hoverBackgroundColor: index === value ? undefined : theme.hover,
          }}
        >
          <Text style={{ fontSize: 12, color: index === value ? theme.text : theme.muted }}>
            {option}
          </Text>
        </View>
      ))}
    </View>
  );
}

export function Settings({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const [switches, setSwitches] = useState(() =>
    Array.from({ length: 12 }, (_, index) => index % 3 !== 1),
  );
  const [segments, setSegments] = useState([0, 1, 2]);
  const [name, setName] = useState(words(seed, 2));
  const sections = ["General", "Appearance", "Notifications", "Privacy"];
  return (
    <View style={{ gap: 18, maxWidth: 760 }}>
      <Heading title="Settings" detail={sentence(seed + 1, 10)} />
      {sections.map((section, sectionIndex) => (
        <View key={section} style={{ gap: 8 }}>
          <Text style={{ fontSize: 12, fontWeight: "600", color: theme.muted }}>
            {section.toUpperCase()}
          </Text>
          <Card style={{ padding: 0, gap: 0 }}>
            {Array.from({ length: 3 }, (_, rowIndex) => {
              const index = sectionIndex * 3 + rowIndex;
              const control =
                rowIndex === 1 ? (
                  <Segmented
                    options={["Auto", words(seed + index, 1), "Off"]}
                    value={segments[sectionIndex % 3] ?? 0}
                    onChange={(value) =>
                      setSegments((now) =>
                        now.map((at, which) => (which === sectionIndex % 3 ? value : at)),
                      )
                    }
                  />
                ) : sectionIndex === 0 && rowIndex === 0 ? (
                  <TextInput
                    testID="settings-name"
                    value={name}
                    onChangeText={setName}
                    style={{
                      width: 200,
                      height: 28,
                      fontSize: 13,
                      color: theme.text,
                      borderColor: theme.border,
                      focusBorderColor: theme.accent,
                      borderRadius: 6,
                      padding: 6,
                    }}
                  />
                ) : (
                  <Switch
                    on={switches[index] ?? false}
                    onPress={() =>
                      setSwitches((now) => now.map((on, at) => (at === index ? !on : on)))
                    }
                  />
                );
              return (
                <View
                  key={rowIndex}
                  style={{
                    flexDirection: wide ? "row" : "column",
                    alignItems: wide ? "center" : "flex-start",
                    gap: 12,
                    padding: 14,
                    borderTopWidth: rowIndex === 0 ? 0 : 1,
                    borderColor: theme.border,
                  }}
                >
                  {/* No `minWidth: 0`: the text shrinks to its widest word, no further. */}
                  <View style={{ flex: 1, gap: 3 }}>
                    <Text style={{ fontSize: 14, fontWeight: "500", color: theme.text }}>
                      {sentence(seed * 3 + index, 3)}
                    </Text>
                    <Text style={{ fontSize: 12, color: theme.muted }}>
                      {sentence(seed * 11 + index, 22)}
                    </Text>
                  </View>
                  {control}
                </View>
              );
            })}
          </Card>
        </View>
      ))}
    </View>
  );
}
