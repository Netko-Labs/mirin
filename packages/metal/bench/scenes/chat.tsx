/**
 * A chat: a list of conversations, and messages as bubbles on either side
 * (as wide as their text, no wider than most of the column), day dividers,
 * a field to write in, and a member list that goes away when narrow.
 */

import { useState } from "react";
import { ScrollView, Text, TextInput, View } from "../../src/index.ts";
import { Avatar, Button } from "./parts.tsx";
import { pick, sentence, useShell, words } from "./theme.ts";

export function Chat({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const [draft, setDraft] = useState("");
  const messages = Array.from({ length: 26 }, (_, index) => seed * 70 + index);
  return (
    <View style={{ flex: 1, flexDirection: "row", minHeight: 0 }}>
      <ScrollView
        style={{ width: wide ? 220 : 64, borderRightWidth: 1, borderColor: theme.border }}
      >
        {Array.from({ length: 16 }, (_, index) => (
          <View
            key={index}
            onPress={() => {}}
            style={{
              flexDirection: "row",
              alignItems: "center",
              gap: 8,
              padding: 10,
              backgroundColor: index === 0 ? theme.hover : undefined,
              hoverBackgroundColor: theme.hover,
            }}
          >
            <Avatar seed={seed + index} size={32} label={words(seed + index, 1)} />
            {wide ? (
              <View style={{ flex: 1, minWidth: 0 }}>
                <Text
                  numberOfLines={1}
                  style={{ fontSize: 13, fontWeight: "600", color: theme.text }}
                >
                  {words(seed + index * 2, 2)}
                </Text>
                <Text numberOfLines={1} style={{ fontSize: 12, color: theme.muted }}>
                  {sentence(seed + index * 5, 10)}
                </Text>
              </View>
            ) : null}
          </View>
        ))}
      </ScrollView>
      <View style={{ flex: 1, minWidth: 0 }}>
        <ScrollView testID="chat-log" style={{ flex: 1 }}>
          <View style={{ padding: 16, gap: 8 }}>
            {messages.map((message, index) => {
              const mine = pick(message, 3) === 0;
              return (
                <View key={message} style={{ gap: 8 }}>
                  {index % 9 === 0 ? (
                    <View style={{ alignItems: "center", paddingVertical: 4 }}>
                      <Text
                        style={{ fontSize: 11, color: theme.faint }}
                      >{`Day ${index / 9 + 1}`}</Text>
                    </View>
                  ) : null}
                  <View
                    style={{
                      flexDirection: "row",
                      justifyContent: mine ? "flex-end" : "flex-start",
                      alignItems: "flex-end",
                      gap: 8,
                    }}
                  >
                    {mine ? null : <Avatar seed={message} size={24} label={words(message, 1)} />}
                    {/* A bubble as wide as its text, shrunk to fit: it wraps, no narrower than a word. */}
                    <View
                      style={{
                        maxWidth: wide ? 520 : 360,
                        paddingHorizontal: 12,
                        paddingVertical: 8,
                        borderRadius: 14,
                        backgroundColor: mine ? theme.accent : theme.panel,
                      }}
                    >
                      <Text
                        style={{
                          fontSize: 13,
                          lineHeight: 19,
                          color: mine ? theme.accentText : theme.text,
                        }}
                      >
                        {sentence(message, 4 + pick(message + 1, 30))}
                      </Text>
                    </View>
                    <Text
                      style={{ fontSize: 10, color: theme.faint }}
                    >{`${9 + pick(message, 9)}:${10 + pick(message, 49)}`}</Text>
                  </View>
                </View>
              );
            })}
          </View>
        </ScrollView>
        <View
          style={{
            flexDirection: "row",
            gap: 8,
            padding: 12,
            borderTopWidth: 1,
            borderColor: theme.border,
            alignItems: "flex-end",
          }}
        >
          <TextInput
            testID="chat-draft"
            value={draft}
            onChangeText={setDraft}
            multiline
            placeholder={`Message ${words(seed, 1)}`}
            style={{
              flex: 1,
              minHeight: 32,
              fontSize: 13,
              color: theme.text,
              placeholderColor: theme.faint,
              borderColor: theme.border,
              borderRadius: 8,
              padding: 7,
            }}
          />
          <Button label="Send" primary />
        </View>
      </View>
      {wide ? (
        <View
          style={{ width: 180, padding: 12, gap: 8, borderLeftWidth: 1, borderColor: theme.border }}
        >
          <Text style={{ fontSize: 12, fontWeight: "600", color: theme.muted }}>MEMBERS</Text>
          {Array.from({ length: 9 }, (_, index) => (
            <View key={index} style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
              <View style={{ position: "relative" }}>
                <Avatar seed={seed * 3 + index} size={22} label={words(seed + index, 1)} />
                <View
                  style={{
                    position: "absolute",
                    right: -2,
                    bottom: -2,
                    width: 9,
                    height: 9,
                    borderRadius: 5,
                    borderWidth: 2,
                    borderColor: theme.bg,
                    backgroundColor: index % 3 === 0 ? theme.faint : theme.success,
                  }}
                />
              </View>
              <Text style={{ fontSize: 12, color: theme.text }}>{words(seed + index * 7, 2)}</Text>
            </View>
          ))}
        </View>
      ) : null}
    </View>
  );
}
