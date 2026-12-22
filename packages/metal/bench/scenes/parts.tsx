/**
 * Small pieces the scenes share: icons as SVG markup, an avatar, a badge, a
 * button, a section heading, a card. Each is built from `@mirinjs/metal`'s
 * own components only.
 */

import type { ReactNode } from "react";
import { Svg, Text, View, type ViewStyle } from "../../src/index.ts";
import { useShell } from "./theme.ts";

const svg = (body: string): string =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;

export const ICONS = {
  search: svg('<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/>'),
  chevron: svg('<path d="m9 18 6-6-6-6"/>'),
  folder: svg(
    '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
  ),
  file: svg(
    '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>',
  ),
  star: svg(
    '<path d="M12 2 15.1 8.3 22 9.3 17 14.1 18.2 21 12 17.8 5.8 21 7 14.1 2 9.3 8.9 8.3 12 2z"/>',
  ),
  check: svg('<path d="M20 6 9 17l-5-5"/>'),
  close: svg('<path d="M18 6 6 18"/><path d="m6 6 12 12"/>'),
  bell: svg(
    '<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>',
  ),
  chart: svg('<path d="M3 3v18h18"/><path d="m19 9-5 5-4-4-3 3"/>'),
  mail: svg('<rect width="20" height="16" x="2" y="4" rx="2"/><path d="m22 7-10 5L2 7"/>'),
} as const;

export function Icon({
  name,
  size = 16,
  color,
}: {
  name: keyof typeof ICONS;
  size?: number;
  color?: string;
}) {
  const { theme } = useShell();
  return <Svg markup={ICONS[name]} size={size} color={color ?? theme.muted} />;
}

/** A round avatar: a disc in a colour picked by `seed`, with initials. */
export function Avatar({ seed, size = 32, label }: { seed: number; size?: number; label: string }) {
  const hues = ["#7c3aed", "#0891b2", "#db2777", "#ea580c", "#16a34a", "#2563eb"];
  return (
    <View
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        backgroundColor: hues[seed % hues.length],
        alignItems: "center",
        justifyContent: "center",
        flexShrink: 0,
      }}
    >
      <Text style={{ color: "#ffffff", fontSize: Math.round(size * 0.38), fontWeight: "600" }}>
        {label.slice(0, 2).toUpperCase()}
      </Text>
    </View>
  );
}

export function Badge({
  children,
  tone = "muted",
}: {
  children: ReactNode;
  tone?: "muted" | "accent" | "success" | "warning" | "danger";
}) {
  const { theme } = useShell();
  const color = tone === "muted" ? theme.muted : theme[tone];
  return (
    <View
      style={{
        paddingHorizontal: 6,
        paddingVertical: 2,
        borderRadius: 999,
        borderWidth: 1,
        borderColor: color,
        flexShrink: 0,
      }}
    >
      <Text style={{ fontSize: 11, color, fontWeight: "500" }}>{children}</Text>
    </View>
  );
}

export function Button({
  label,
  testID,
  onPress,
  primary = false,
}: {
  label: string;
  testID?: string;
  onPress?: () => void;
  primary?: boolean;
}) {
  const { theme } = useShell();
  return (
    <View
      testID={testID}
      onPress={onPress ?? (() => {})}
      style={{
        paddingHorizontal: 12,
        height: 30,
        justifyContent: "center",
        borderRadius: 6,
        borderWidth: primary ? 0 : 1,
        borderColor: theme.border,
        backgroundColor: primary ? theme.accent : theme.raised,
        hoverBackgroundColor: primary ? theme.accentSoft : theme.hover,
        flexShrink: 0,
      }}
    >
      <Text
        style={{ fontSize: 13, fontWeight: "500", color: primary ? theme.accentText : theme.text }}
      >
        {label}
      </Text>
    </View>
  );
}

export function Heading({ title, detail }: { title: string; detail?: string }) {
  const { theme } = useShell();
  return (
    <View style={{ gap: 4 }}>
      <Text style={{ fontSize: 20, fontWeight: "600", color: theme.text }}>{title}</Text>
      {detail ? <Text style={{ fontSize: 13, color: theme.muted }}>{detail}</Text> : null}
    </View>
  );
}

export function Card({ children, style }: { children: ReactNode; style?: ViewStyle }) {
  const { theme } = useShell();
  return (
    <View
      style={{
        backgroundColor: theme.raised,
        borderWidth: 1,
        borderColor: theme.border,
        borderRadius: 10,
        padding: 14,
        gap: 10,
        shadow: "sm",
        ...style,
      }}
    >
      {children}
    </View>
  );
}
