import { Text, View } from "../src/index.ts";

export function Action({
  label,
  press,
  pressed,
}: {
  label: string;
  press: () => void;
  pressed?: boolean;
}) {
  return (
    <View
      testID={label}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={pressed === undefined ? undefined : { pressed }}
      focusable
      onPress={press}
      style={{ padding: 9, borderRadius: 8, backgroundColor: pressed ? "#216076" : "#25324b" }}
    >
      <Text style={{ color: "#e1eaff", fontSize: 13 }}>{label}</Text>
    </View>
  );
}
