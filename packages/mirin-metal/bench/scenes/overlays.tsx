/**
 * Overlays through a portal into the window-wide layer: a menu anchored by
 * its trigger's painted bounds, a dialog over a scrim that occludes the page,
 * a toast pinned to a corner, and a tooltip on hover. The page under them is
 * a list of settings-like rows.
 */

import { type ReactNode, useState } from "react";
import { type Bounds, createPortal, Text, View } from "../../src/index.ts";
import { Button, Card, Heading, Icon } from "./parts.tsx";
import { paragraph, sentence, useShell, words } from "./theme.ts";

function Portal({ children }: { children: ReactNode }) {
  const { layer } = useShell();
  return layer ? createPortal(children, layer) : null;
}

export function Overlays({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const [menu, setMenu] = useState<Bounds | null>(null);
  const [dialog, setDialog] = useState(false);
  const [tip, setTip] = useState<Bounds | null>(null);
  const [toasts, setToasts] = useState(1);
  return (
    <View style={{ gap: 16 }}>
      <Heading title="Overlays" detail={sentence(seed, 14)} />
      <View style={{ flexDirection: "row", gap: 8, flexWrap: "wrap" }}>
        <View
          testID="overlay-menu"
          onPress={(event) => setMenu((open) => (open ? null : (event.bounds ?? null)))}
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 6,
            paddingHorizontal: 12,
            height: 30,
            borderRadius: 6,
            borderWidth: 1,
            borderColor: theme.border,
            hoverBackgroundColor: theme.hover,
          }}
        >
          <Text style={{ fontSize: 13, color: theme.text }}>Options</Text>
          <Icon name="chevron" size={12} />
        </View>
        <Button
          label="Open dialog"
          testID="overlay-dialog"
          onPress={() => setDialog(true)}
          primary
        />
        <Button
          label="Toast"
          testID="overlay-toast"
          onPress={() => setToasts((count) => (count % 3) + 1)}
        />
        <View
          onHoverChange={(hovered, bounds) => setTip(hovered ? (bounds ?? null) : null)}
          style={{
            width: 30,
            height: 30,
            borderRadius: 15,
            alignItems: "center",
            justifyContent: "center",
            borderWidth: 1,
            borderColor: theme.border,
          }}
        >
          <Icon name="bell" size={14} />
        </View>
      </View>
      <View
        style={{ display: "grid", gridTemplateColumns: wide ? ["1fr", "1fr"] : ["1fr"], gap: 12 }}
      >
        {Array.from({ length: 6 }, (_, index) => (
          <Card key={index}>
            <Text style={{ fontSize: 14, fontWeight: "600", color: theme.text }}>
              {sentence(seed + index, 4)}
            </Text>
            <Text style={{ fontSize: 12, color: theme.muted }}>
              {paragraph(seed * 3 + index, 2)}
            </Text>
          </Card>
        ))}
      </View>
      {menu ? (
        <Portal>
          <View
            occlude
            style={{
              position: "absolute",
              left: menu.x,
              top: menu.y + menu.height + 4,
              minWidth: 200,
              padding: 4,
              borderRadius: 8,
              borderWidth: 1,
              borderColor: theme.border,
              backgroundColor: theme.raised,
              shadow: "lg",
            }}
          >
            {Array.from({ length: 7 }, (_, index) => (
              <View
                key={index}
                onPress={() => setMenu(null)}
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 8,
                  paddingHorizontal: 8,
                  height: 28,
                  borderRadius: 5,
                  hoverBackgroundColor: theme.hover,
                  borderTopWidth: index === 4 ? 1 : 0,
                  borderColor: theme.border,
                }}
              >
                <Icon
                  name={index === 4 ? "close" : "check"}
                  size={12}
                  color={index === 1 ? theme.accent : theme.faint}
                />
                <Text style={{ fontSize: 13, color: index === 4 ? theme.danger : theme.text }}>
                  {words(seed + index, 2)}
                </Text>
                <View style={{ marginLeft: "auto" }}>
                  <Text
                    style={{ fontSize: 11, color: theme.faint }}
                  >{`⌘${String.fromCharCode(65 + index)}`}</Text>
                </View>
              </View>
            ))}
          </View>
        </Portal>
      ) : null}
      {tip ? (
        <Portal>
          <View
            style={{
              position: "absolute",
              left: tip.x - 40,
              top: tip.y - 34,
              paddingHorizontal: 8,
              paddingVertical: 4,
              borderRadius: 5,
              backgroundColor: theme.text,
            }}
          >
            <Text style={{ fontSize: 11, color: theme.bg }}>{words(seed, 3)}</Text>
          </View>
        </Portal>
      ) : null}
      <Portal>
        <View style={{ position: "absolute", right: 16, bottom: 16, gap: 8, width: 300 }}>
          {Array.from({ length: toasts }, (_, index) => (
            <View
              key={index}
              occlude
              style={{
                flexDirection: "row",
                gap: 10,
                padding: 12,
                borderRadius: 10,
                borderWidth: 1,
                borderColor: theme.border,
                backgroundColor: theme.raised,
                shadow: "xl",
              }}
            >
              <Icon name="bell" size={16} color={theme.accent} />
              <View style={{ flex: 1, gap: 2 }}>
                <Text style={{ fontSize: 13, fontWeight: "600", color: theme.text }}>
                  {sentence(seed + index * 3, 3)}
                </Text>
                <Text style={{ fontSize: 12, color: theme.muted }}>
                  {sentence(seed + index * 5, 12)}
                </Text>
              </View>
            </View>
          ))}
        </View>
      </Portal>
      {dialog ? (
        <Portal>
          <View
            occlude
            onPress={() => setDialog(false)}
            style={{
              position: "absolute",
              top: 0,
              left: 0,
              right: 0,
              bottom: 0,
              backgroundColor: theme.scrim,
              alignItems: "center",
              justifyContent: "center",
              padding: 24,
            }}
          >
            {/* Centered in a column: as wide as its text, never wider than the window. */}
            <View
              occlude
              onPress={() => {}}
              style={{
                padding: 20,
                gap: 12,
                borderRadius: 12,
                backgroundColor: theme.raised,
                shadow: "xl",
                borderWidth: 1,
                borderColor: theme.border,
              }}
            >
              <Text style={{ fontSize: 18, fontWeight: "600", color: theme.text }}>
                {sentence(seed + 7, 5)}
              </Text>
              <Text style={{ fontSize: 13, lineHeight: 20, color: theme.muted }}>
                {paragraph(seed + 8, 4)}
              </Text>
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: 8 }}>
                <Button
                  label="Cancel"
                  testID="overlay-dialog-cancel"
                  onPress={() => setDialog(false)}
                />
                <Button label="Continue" onPress={() => setDialog(false)} primary />
              </View>
            </View>
          </View>
        </Portal>
      ) : null}
    </View>
  );
}
