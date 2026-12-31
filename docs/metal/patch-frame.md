# Patch frames

A hover, a press or a picked card changes one small subtree. A frame used to
lay out, prepaint and paint from the root down all the same, copying every
retained subtree that had not changed. A **patch frame** keeps the last frame
where it is and replaces only what changed in it.

## How

`Window::draw` tries `patch_frame` first (`forks/sumi`, `window/patch.rs`).

1. **May it?** Every view notified since the last frame names one drawn
   retained subtree (a *spot*) and nothing around the frame changed (below).
2. **Layout.** The spot's elements are built again onto the taffy nodes it
   kept, strictly (`TaffyLayoutEngine::begin_bind`): each node must ask for the
   style it had, and each measured leaf must give the answer it gave to
   everything it was ever asked. Then every layout in the window is what it
   was, and none is computed.
3. **Draw.** The spot is prepainted and painted alone into the empty next
   frame, under the context it was last drawn in (`elements/retained/spot.rs`):
   its element path, text style, content mask, element offset, opacity.
4. **Splice.** Its hitboxes, masks, dispatch nodes, listeners, cursor styles
   and primitives take the place of the old ones, slot for slot, in the last
   frame. All other indices into the frame stay as they are, so no other
   record hears of it.
   What is told of a drawing that moved (`Carried`) is told to the records
   inside it before the spot reads where it was, and the drawings around it
   hear which of the new hitboxes are hovered (`Drawn::pointed`), or a scroll
   would draw them anew.
5. **Scene.** An operation that draws the same kind of primitive in the same
   place under the same mask has the draw order it had, so the new primitive
   is written over the old one in its sorted list (`scene/patch.rs`). A
   scene's pieces are stretches of sheets that later frames and rows set aside
   share, so no sheet is edited: the new primitives go into a small sheet of
   the frame's own, and the stretches of the old ones become pieces of it,
   raised and masked as they were. A retained subtree the spot only copied
   keeps its pieces. The next whole frame copies these as any others.

## A field

A field takes the keyboard and draws another number of glyphs with each
letter, so neither step 2 nor step 5 can hold for it. The view around one, of
64 nodes at most, is a **live** retained subtree (`sumi::Retained::live`,
`crates/mirin-metal/src/retain/subtree.rs`): a whole frame always builds it
and never copies it, and it is recorded only to be drawn over later. A letter,
an edit by an input method, a text the driver sets and the caret's blink
notify that view alone (`draw_field`, `draw_live`).

- **Layout** (`TaffyLayoutEngine::lay_out_as`). The elements get new nodes.
  In the last whole frame taffy noted what the subtree's root, and each node
  around it, was asked and answered. The new root is put in the old one's
  place and asked the same: if it answers the same (how far its content
  overflows apart), it lies where that did and nothing around it moves. If
  not, the node around it is asked, a few outward: a text whose width changes
  inside a box that keeps its size ends there.
- **Splice.** As above, and the new drawing's focus, tab stops and input
  handler must match the old ones in number and place; the platform is given
  the new input handler. A drawing keeps 16 spare operations at its end, so
  that the next may have more.
- **Scene** (`scene/pieces/refit.rs`). The old primitives are taken out of
  the sorted lists and the new ones put in, whatever their number. They keep
  their draw orders among themselves and are raised as one: as high as the
  old ones were if everything they overlap that is painted before is then
  under them and everything painted after over them, by the rule the
  scene's own orders are made by, else above all that is under them. If
  neither holds, the frame is whole. One such drawing a frame.
- **Caret.** Its fade is the old drawing's or the new one's, never both; a
  frame that draws the field without a caret ends the blink.

A field shifts its text to its caret as it is placed (`follow.rs`), so a
letter is one frame, with the driver's answer to it (the count beside it, the
text as it saw it) in it when that comes in time (`answer.rs`), else after it.
The shift is found from the one the text has on whole device pixels: from the
one asked for, two a pixel apart asked for each other, and frames never ended.

## When it does not fit

Anything that does not fit gives up: the scratch is dropped and the same
`draw` goes on as a whole frame, with the spot still dirty. What the host was
told meanwhile goes too: the layout map takes back where the nodes were
recorded, and an `onLayout` is sent only once the drawing is in the frame
(`LayoutMap::hold`, `release`). A frame drawn over is
part of the whole one under it, so a subtree one of them visited may still
move with what it is in when a later one moves that
(`LayoutState::moved_since`).

## What takes the old way

| Case | Why |
| --- | --- |
| `window.refresh()`; focus, activation, viewport, scale, rem size or input modality differ from the last whole frame | anything may read them |
| a notified view that is not a patchable spot (the root view, a scroll view, a field in a view of more than 64 nodes) | what it draws is not known apart |
| a spot inside another notified spot, unless that is live and builds it | the outer one would be built over it |
| deferred draws, tooltips, prompts, drags | drawn from the root, after everything |
| accessibility tree built by sumi, the profiler's overlay | made from a whole frame |
| a spot that is pinned (tooltip, drag, group style, path, surface), takes keys or focus and is not live, or holds a scroll offset | it depends on what is around it |
| another style, measure or child list | the layout may change around it |
| another number of hitboxes, masks, nodes or listeners (a placeholder in the place of a text) | the slots do not match |
| more than 16 operations more than the last whole frame's; two live spots that both need a refit; a path, a surface or an animated sprite in one | no room, or it belongs to its frame |
| a press or a drag in a field | the window hears of it |
| in a spot that is not live, another number of operations, or a primitive that moved, changed kind, mask or atlas texture; an animated sprite; the caret | its draw order may differ |
| a mask pushed inside the spot that lets something else through | what was only copied in there is clipped by it |
| what is under the pointer outside the spots changed | those elements must hear of it |
| a text asked more than 12 different sizes since it was built (a fluid layout after a resize) | its answers are no longer all kept |

## Who asks for one

- A hover, and a press with a pressed style, notify the retained subtree they
  are in. A press that shows nothing asks for no frame
  (`Window::refresh_pressed`); elsewhere it is `window.refresh()`, as upstream.
- A patch that only sets nodes inside retained subtrees, a field's text among
  them, and touches no key, focus or scroll state, notifies the innermost subtree around each
  (`RootView::notify_changed`, `crates/mirin-metal/src/retain/over.rs`). The
  versions of those around it move along (`Window::patch_retained`): the path
  from each node set is brought in line as the patch comes
  (`Boundaries::sync_patch`, `retain/bumped.rs`), the rest of the table when a
  whole frame renders it.
- `MIRIN_METAL_PATCH=0` draws every frame whole. The trace says `patch frame`
  for one drawn over the last.

`retain/over_tests.rs` takes 250 random steps (moves, presses, sets, texts of
another width) at 1, 1.25, 1.5 and 2, and compares each frame's drawing, what
it paints over what, layout and events with a window that draws all whole.
`retain/over_wide_tests.rs` does the same on a page with scroll views, shadows,
icons and clips, any prop of any node set, against a host with patch frames
off, and checks the accessibility tree kept across them.
`retain/over_field_tests.rs` types, selects, composes, waits for the caret and
sets the texts of three fields in 250 random steps, against a window that
draws all whole.
`retain/over_mixed_tests.rs` does all that a driver does between: nodes put
in, moved and taken out, fields in rows, a virtual list, resizes, scales,
several changes to a frame. Three windows take the steps: one drawn over, one
that never is, and one drawn from nothing each time. `MIRIN_MIXED_SEED`,
`MIRIN_MIXED_RUNS` and `MIRIN_MIXED_STEPS` ask for more.
`retain/gpui_tests/over_steps.rs` mixes them with scrolls, moves, resizes and
rows set aside, so that frames are drawn over sheets that moved and are shared,
and drawings made over the last frame are copied, moved and put back.

## What it costs

User-space instructions an action, host and driver (race kit, 2026-12-27),
with rows moved and set aside and layouts kept (`engine.md`) in both:

| | Whole frames | Patch frames |
| --- | --- | --- |
| hover | 3.52 M | 0.78 M |
| pick | 4.52 M | 1.75 M |
| a typed letter | 6.27 M | 1.93 M |

A letter and the driver's answer to it are one frame there. A quarter of it is
shaping the field's text, one word that grows to 150 letters. Three things outside patch frames are in these
numbers: a glyph is hinted once for its four places in a pixel
(`sumi-wgpu`, `outlines.rs`), hitboxes far from the pointer are not clipped to
be left out, and a scene's batches are searched for (`scene/batches.rs`).
