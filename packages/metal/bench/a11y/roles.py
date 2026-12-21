#!/usr/bin/python3
"""Read what a screen reader reads of the roles check's nodes over AT-SPI,
and ask the slider to step: one line a node (role, name, description,
states, value and its range, actions, relations), then `increment` (the
Action interface) and `SetCurrentValue` (the Value interface) on the
slider, and `expand` on a disclosure.

    python3 bench/a11y/roles.py "<app name>"
"""

import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

import warnings  # noqa: E402

warnings.filterwarnings("ignore", category=DeprecationWarning)


def describe(node):
    parts = [node.get_role_name(), repr(node.get_name())]
    description = node.get_description()
    if description:
        parts.append("desc=" + repr(description))
    states = sorted(state.value_nick for state in node.get_state_set().get_states())
    interesting = {"checked", "indeterminate", "pressed", "invalid-entry", "required",
                   "read-only", "multiselectable", "horizontal", "vertical", "modal",
                   "editable"}
    parts.append("[" + ",".join(s for s in states if s in interesting) + "]")
    value = node.get_value_iface()
    if value is not None:
        parts.append(f"value={value.get_current_value()} in "
                     f"{value.get_minimum_value()}..{value.get_maximum_value()}")
    actions = node.get_n_actions() if node.get_action_iface() is not None else 0
    if actions:
        parts.append("actions=" + ",".join(node.get_action_name(i) for i in range(actions)))
    for relation in node.get_relation_set():
        targets = [relation.get_target(i).get_name() or relation.get_target(i).get_role_name()
                   for i in range(relation.get_n_targets())]
        parts.append(f"{relation.get_relation_type().value_nick}={targets}")
    return " ".join(parts)


def walk(node, out):
    if node.get_name() or node.get_role_name() in ("slider", "progress bar", "separator"):
        out.append(describe(node))
    for index in range(node.get_child_count()):
        child = node.get_child_at_index(index)
        if child is not None:
            walk(child, out)


def find(node, role, name=None):
    if node.get_role_name() == role and name in (None, node.get_name()):
        return node
    for index in range(node.get_child_count()):
        child = node.get_child_at_index(index)
        found = child and find(child, role, name)
        if found:
            return found
    return None


def act(node, name):
    names = [node.get_action_name(i) for i in range(node.get_n_actions())]
    return node.do_action(names.index(name))


desktop = Atspi.get_desktop(0)
for index in range(desktop.get_child_count()):
    app = desktop.get_child_at_index(index)
    if app is not None and app.get_name() == sys.argv[1]:
        lines = []
        walk(app, lines)
        print("\n".join(lines))
        slider = find(app, "slider")
        if slider is None:
            print("no slider")
            sys.exit(1)
        stepped = act(slider, "increment")
        set_to = slider.get_value_iface().set_current_value(0.0)
        more = find(app, "button", "More")
        expanded = more is not None and act(more, "expand")
        print(f"asked: increment ({stepped}), SetCurrentValue 0 ({set_to}), expand ({expanded})")
        break
else:
    print("no application named", sys.argv[1])
    sys.exit(1)
