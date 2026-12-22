import type { ReactElement } from "react";
import { type PressInfo, Text, View } from "../src/index.ts";

export function Action({
  label,
  press,
  pressed,
  disabled = false,
}: {
  label: string;
  press: (event: PressInfo) => void;
  pressed?: boolean;
  disabled?: boolean;
}): ReactElement {
  return (
    <View
      testID={label}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={
        disabled ? { disabled: true } : pressed === undefined ? undefined : { pressed }
      }
      focusable={!disabled}
      onPress={disabled ? undefined : press}
      style={{ padding: 9, borderRadius: 8, backgroundColor: pressed ? "#216076" : "#25324b" }}
    >
      <Text style={{ color: disabled ? "#8696b0" : "#e1eaff", fontSize: 13 }}>{label}</Text>
    </View>
  );
}
