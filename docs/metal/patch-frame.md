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

Anything that does not fit gives up: the scratch is dropped and the same
`draw` goes on as a whole frame, with the spot still dirty.

## What takes the old way

| Case | Why |
| --- | --- |
| `window.refresh()`; focus, activation, viewport, scale, rem size or input modality differ from the last whole frame | anything may read them |
| a notified view that is not a patchable spot (the root view, a field, a scroll view) | what it draws is not known apart |
| a spot inside another notified spot | the outer one would be built over it |
| deferred draws, tooltips, prompts, drags | drawn from the root, after everything |
| accessibility tree built by sumi, the profiler's overlay | made from a whole frame |
| a spot that is pinned (tooltip, drag, group style, path, surface), takes keys or focus, or holds a scroll offset | it depends on what is around it |
| another style, measure or child list | the layout may change around it |
| another number of hitboxes, masks, nodes, listeners or operations | the slots do not match |
| a primitive that moved, changed kind, mask or atlas texture; an animated sprite; the caret | its draw order may differ |
| a mask pushed inside the spot that lets something else through | what was only copied in there is clipped by it |
| what is under the pointer outside the spots changed | those elements must hear of it |
| a text asked more than 12 different sizes since it was built (a fluid layout after a resize) | its answers are no longer all kept |

## Who asks for one

- A hover, and a press with a pressed style, notify the retained subtree they
  are in. A press that shows nothing asks for no frame
  (`Window::refresh_pressed`); elsewhere it is `window.refresh()`, as upstream.
- A patch that only sets nodes inside retained subtrees, and touches no field,
  key, focus or scroll state, notifies the innermost subtree around each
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
`retain/gpui_tests/over_steps.rs` mixes them with scrolls, moves, resizes and
rows set aside, so that frames are drawn over sheets that moved and are shared,
and drawings made over the last frame are copied, moved and put back.

## What it costs

User-space instructions an action, host and driver (race kit, 2026-12-27),
with rows moved and set aside and layouts kept (`engine.md`) in both:

| | Whole frames | Patch frames |
| --- | --- | --- |
| hover | 3.52 M | 0.94 M |
| pick | 4.52 M | 1.94 M |

A typed letter still draws two whole frames (the field takes keys, and the
count beside it changes width).
