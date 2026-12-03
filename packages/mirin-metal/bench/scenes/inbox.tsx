/**
 * A mail client: folders, a long list of messages in a scroll view (one-line
 * subjects cut with an ellipsis, previews wrapped to two lines' worth), and
 * the message read beside them; narrow, the reading pane goes under the list.
 */

import { useState } from "react";
import { ScrollView, Text, View } from "../../src/index.ts";
import { Avatar, Badge, Button, Icon } from "./parts.tsx";
import { paragraph, pick, sentence, useShell, words } from "./theme.ts";

const FOLDERS = ["Inbox", "Starred", "Snoozed", "Sent", "Drafts", "Archive", "Spam", "Trash"];

export function Inbox({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const [open, setOpen] = useState(0);
  const messages = Array.from({ length: 40 }, (_, index) => seed * 100 + index);
  return (
    <View style={{ flex: 1, flexDirection: "row", minHeight: 0 }}>
      {wide ? (
        <View
          style={{ width: 168, padding: 8, gap: 2, borderRightWidth: 1, borderColor: theme.border }}
        >
          {FOLDERS.map((folder, index) => (
            <View
              key={folder}
              onPress={() => {}}
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 8,
                paddingHorizontal: 8,
                height: 28,
                borderRadius: 6,
                backgroundColor: index === 0 ? theme.hover : undefined,
                hoverBackgroundColor: theme.hover,
              }}
            >
              <Icon name={index === 1 ? "star" : "mail"} size={14} />
              <View style={{ flex: 1 }}>
                <Text style={{ fontSize: 13, color: theme.text }}>{folder}</Text>
              </View>
              <Text style={{ fontSize: 11, color: theme.muted }}>{pick(seed + index, 40)}</Text>
            </View>
          ))}
        </View>
      ) : null}
      <View style={{ flex: 1, flexDirection: wide ? "row" : "column", minWidth: 0 }}>
        <ScrollView
          testID="inbox-list"
          style={{
            width: wide ? 320 : undefined,
            flex: wide ? undefined : 1,
            borderRightWidth: 1,
            borderColor: theme.border,
          }}
        >
          {messages.map((message, index) => (
            <View
              key={message}
              onPress={() => setOpen(index)}
              style={{
                flexDirection: "row",
                gap: 10,
                padding: 10,
                borderBottomWidth: 1,
                borderColor: theme.border,
                backgroundColor: index === open ? theme.accentSoft : undefined,
                hoverBackgroundColor: theme.hover,
              }}
            >
              <Avatar seed={message} size={28} label={words(message, 1)} />
              <View style={{ flex: 1, minWidth: 0, gap: 2 }}>
                <View style={{ flexDirection: "row", alignItems: "baseline", gap: 6 }}>
                  <View style={{ flex: 1, minWidth: 0 }}>
                    <Text
                      numberOfLines={1}
                      style={{
                        fontSize: 13,
                        fontWeight: index % 3 === 0 ? "700" : "500",
                        color: theme.text,
                      }}
                    >
                      {words(message + 1, 2 + pick(message, 3))}
                    </Text>
                  </View>
                  <Text
                    style={{ fontSize: 11, color: theme.muted }}
                  >{`${1 + pick(message, 12)}:${10 + pick(message + 3, 49)}`}</Text>
                </View>
                <Text numberOfLines={1} style={{ fontSize: 12, color: theme.text }}>
                  {sentence(message + 2, 12)}
                </Text>
                <Text style={{ fontSize: 12, color: theme.muted }}>{words(message + 5, 9)}</Text>
              </View>
            </View>
          ))}
        </ScrollView>
        <ScrollView style={{ flex: 1, minWidth: 0 }}>
          <View style={{ padding: 20, gap: 14 }}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
              <Avatar seed={messages[open] ?? 0} size={40} label={words(open, 1)} />
              {/* No `minWidth: 0`: the subject's least width is its widest word. */}
              <View style={{ flex: 1, gap: 2 }}>
                <Text style={{ fontSize: 17, fontWeight: "600", color: theme.text }}>
                  {sentence((messages[open] ?? 0) + 2, 12)}
                </Text>
                <Text style={{ fontSize: 12, color: theme.muted }}>{words(open + 4, 4)}</Text>
              </View>
              <Badge tone="accent">{FOLDERS[open % FOLDERS.length] ?? ""}</Badge>
            </View>
            {Array.from({ length: 4 }, (_, index) => (
              <Text key={index} style={{ fontSize: 14, lineHeight: 22, color: theme.text }}>
                {paragraph(seed * 13 + open + index, 4)}
              </Text>
            ))}
            <View style={{ flexDirection: "row", gap: 8, flexWrap: "wrap" }}>
              <Button label="Reply" primary />
              <Button label="Reply all" />
              <Button label="Forward" />
              <Button label="Archive" />
            </View>
          </View>
        </ScrollView>
      </View>
    </View>
  );
}
