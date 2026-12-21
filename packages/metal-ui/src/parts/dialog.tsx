/**
 * A dialog: modal content centred over the app, with an optional wash
 * behind it. Tab stays inside, Escape closes it, a press outside closes it
 * unless `dismissOnOutsidePress={false}` (an alert dialog), and the keyboard
 * goes back to the trigger.
 *
 *   <Dialog.Root>
 *     <Dialog.Trigger><Text>Delete…</Text></Dialog.Trigger>
 *     <Dialog.Content backdropColor="#00000066">
 *       <Dialog.Title><Text>Delete 3 files?</Text></Dialog.Title>
 *       <Dialog.Close><Text>Cancel</Text></Dialog.Close>
 *     </Dialog.Content>
 *   </Dialog.Root>
 */

import { View } from "@mirinjs/metal";
import { useLayer } from "../behaviors/layer.tsx";
import { usePresence } from "../behaviors/presence.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import {
  OPEN_OPTIONS,
  openApi,
  openName,
  openState,
  openSync,
  pressTrigger,
} from "./lib/openable.ts";
import type { OpenOptions } from "./popup-options.ts";

export interface DialogContentOptions {
  backdropColor?: string;
  dismissOnOutsidePress?: boolean;
}

const CENTRED = {
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  bottom: 0,
  alignItems: "center",
  justifyContent: "center",
} as const;

let dialogCount = 0;

export const dialogPrimitive = definePrimitive({
  name: "dialog",
  options: OPEN_OPTIONS,
  state: (options: OpenOptions) => openState(options),
  sync: openSync,
  api: (context) => ({ ...openApi(context), id: `dialog-${++dialogCount}` }),
}).parts(
  {
    root: () => ({ element: "none" }),
    trigger: (state, api) => pressTrigger(state, api),
    content: (state, api, options: DialogContentOptions) => {
      const presence = usePresence(state.open);
      const layer = useLayer({
        open: state.open,
        modal: true,
        backdropColor: options.backdropColor,
        dismissOnOutsidePress: options.dismissOnOutsidePress ?? true,
        onDismiss: (reason) => api.setOpen(false, { reason }),
        returnFocusTo: api.trigger,
      });
      if (!presence.isMounted) return { element: "hidden" };
      return {
        props: {
          ...layer.props,
          accessibilityRole: "dialog",
          // Named by its title, described by its description (ids no view carries are dropped).
          accessibilityLabelledBy: `${api.id}-title`,
          accessibilityDescribedBy: `${api.id}-description`,
        },
        data: { state: presence.state },
        wrap: (element) => layer.portal(<View style={CENTRED}>{element}</View>),
      };
    },
    title: (_state, api) => ({
      props: { accessibilityRole: "heading", nativeID: `${api.id}-title` },
    }),
    description: (_state, api) => ({ props: { nativeID: `${api.id}-description` } }),
    close: (state, api) => ({
      props: {
        focusable: true,
        accessibilityRole: "button",
        onPress: (event: unknown) => api.setOpen(false, { reason: "close", event }),
      },
      data: { state: openName(state.open) },
      control: {},
    }),
  },
  { content: ["backdropColor", "dismissOnOutsidePress"] },
);

export const Dialog = createParts(dialogPrimitive);
