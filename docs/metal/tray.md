# Tray actions

A [desktop host](desktop.md) can publish one tray entry. Set `menu: true`
to offer **Show** and **Quit**. The app handles both choices, so Quit can
still check for unsaved documents.

```ts
const stopShow = main.desktop.onTray(() => {
  void main.desktop.focus().catch(console.error);
});
const stopQuit = main.desktop.onTrayQuit(() => {
  void app.quit().catch(console.error);
});

await main.desktop.setTray({
  title: "Notes",
  tooltip: "Notes is running",
  icon: "doc.text",
  menu: true,
});
```

This example focuses an open, visible window. For a deferred window, the
Show handler should open it first. Register listeners before installing
the tray. A successful call to `setTray` replaces the previous configuration.
Omit `menu` or set it to false for direct activation only.

To remove the entry and stop listening while the host is still running,
call each unsubscribe function.

```ts
await main.desktop.setTray(null);
stopShow();
stopQuit();
```

| Platform | How to open the menu |
| --- | --- |
| macOS | Click the status item. An AppKit menu replaces the button's direct action until the menu is disabled. |
| Windows | Right-click the notification area icon or use its keyboard context menu. Normal activation still sends Show. |
| Linux | Open the menu from the desktop panel. The panel must support StatusNotifierItem and DBusMenu. The panel controls whether primary activation opens the menu or sends Show. |

Desktop version 1 hosts advertise menu support with `desktopActions: true`.
A driver connected to an older host can still install a tray entry without a
menu. A menu request on that host rejects with `unsupported`. The host sends
a `tray` event with action `activate` for Show or `quit` for Quit. Dismissing
the menu sends neither event.

## Linux application menus

The Linux tray and [application menu](desktop.md) use the same DBusMenu
protocol on separate connections. A tray entry belongs to the panel.
The application menu belongs to a specific X11 window.

On X11, `setApplicationMenu` looks for an existing
`com.canonical.AppMenu.Registrar` on the session bus. The host publishes
an immutable command tree for that window and queues a registration with
the registrar. Updating the menu replaces its registration. Clearing the
menu or closing the window removes it. Only enabled commands emit an
application menu event.

The call enables the window's shortcuts without waiting for a panel.
On Wayland or on an X11 desktop without an active registrar, use the
keyboard shortcuts or the app's own controls. If a global menu panel
starts later, set the menu again to register with it.

## Testing

Run `cargo test --locked --lib desktop::` in `crates/mirin-metal`.
The Linux tests start a private `dbus-daemon` to read the tray layout,
select Quit, register an X11 menu and unregister the same window.
They leave the desktop panel untouched.
Windows callback tests also run under `desktop::win32::tray::` and use a
hidden window without advertising an icon.

For a manual check, install the tray and choose Show. Confirm one callback
fires. Dismiss the menu and verify the app stays open. Choose Quit with a
close veto and verify the app stays open. Disable the menu, activate the
tray directly, then remove the tray and verify the icon disappears.

On an X11 session with a global menu panel, install a menu with an enabled
command, a separator and a disabled command. Verify the panel lists the
groups for the focused window and the enabled command fires once. Replace
the menu, then pass an empty list and verify the old entries disappear.
On a desktop without that panel, verify the enabled shortcut still works.
