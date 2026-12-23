#!/usr/bin/python3
"""What a program that follows only the focus (as the Dashi shell does) hears
of an app that changes, and what it finds when it first reads it. Plain D-Bus:
libatspi registers for more. Prints one JSON object.

    python3 -I bench/a11y/unread.py "<app name>" """

import json
import os
import sys
import time

from gi.repository import Gio, GLib

ACCESSIBLE = "org.a11y.atspi.Accessible"
ROOT = "/org/a11y/atspi/accessible/root"
flags = Gio.DBusConnectionFlags
bus = Gio.DBusConnection.new_for_address_sync(
    os.environ["AT_SPI_BUS_ADDRESS"],
    flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION,
    None,
    None,
)
signals = {}
focus = []


def call(name, path, interface, member, body=None):
    return bus.call_sync(name, path, interface, member, body, None, 0, 5000, None).unpack()


def heard(_bus, sender, path, _interface, member, body):
    if sender == registry_name:
        return
    signals[member] = signals.get(member, 0) + 1
    if member == "StateChanged" and body.unpack()[0] == "focused" and body.unpack()[1] == 1:
        focus.append((sender, path))


def prop(which):
    asked = GLib.Variant("(ss)", (ACCESSIBLE, which))
    return call(name, path, "org.freedesktop.DBus.Properties", "Get", asked)[0]


def listen(seconds):
    signals.clear()
    loop = GLib.MainLoop()
    GLib.timeout_add(int(seconds * 1000), loop.quit)
    loop.run()
    return dict(signals)


def walk(name, path):
    """How many nodes are at and below `path`; one that left meanwhile is none."""
    try:
        children = call(name, path, ACCESSIBLE, "GetChildren")[0]
    except GLib.Error:
        return 0
    return 1 + sum(walk(*child) for child in children)


owner = GLib.Variant("(s)", ("org.a11y.atspi.Registry",))
registry_name = call(
    "org.freedesktop.DBus", "/", "org.freedesktop.DBus", "GetNameOwner", owner
)[0]
registry = ("org.a11y.atspi.Registry", "/org/a11y/atspi/registry", "org.a11y.atspi.Registry")
call(*registry, "RegisterEvent", GLib.Variant("(sass)", ("object:state-changed:focused", [], "")))
for interface in ("org.a11y.atspi.Cache", "org.a11y.atspi.Event.Object"):
    bus.signal_subscribe(None, interface, None, None, None, Gio.DBusSignalFlags.NONE, heard)
print("ready", flush=True)

out = {"before": listen(2.5), "focused": len(focus)}
name, path = focus[-1]
started = time.perf_counter()
# A property first, as libatspi reads (zbus answers those another way).
out["name"] = prop("Name")
out["first_read_ms"] = round((time.perf_counter() - started) * 1000, 1)
out["parent"] = prop("Parent")[1] != "/org/a11y/atspi/null"
out["role"] = call(name, path, ACCESSIBLE, "GetRole")[0]
out["walked"] = walk(name, ROOT)
out["cached"] = len(call(name, "/org/a11y/atspi/cache", "org.a11y.atspi.Cache", "GetItems")[0])
out["after"] = listen(1.0)
print(json.dumps(out), flush=True)
