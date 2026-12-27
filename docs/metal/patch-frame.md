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
5. **Scene.** An operation that draws the same kind of primitive in the same
   place under the same mask has the draw order it had, so the new primitive
   is written over the old one in its sorted list (`scene/patch.rs`).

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
| what is under the pointer outside the spots changed | those elements must hear of it |
| a text asked more than 12 different sizes since it was built (a fluid layout after a resize) | its answers are no longer all kept |

## Who asks for one

- A hover, and a press with a pressed style, notify the retained subtree they
  are in. A press that shows nothing asks for no frame
  (`Window::refresh_pressed`); elsewhere it is `window.refresh()`, as upstream.
- A patch that only sets nodes inside retained subtrees, and touches no field,
  key, focus or scroll state, notifies the innermost subtree around each
  (`RootView::notify_changed`, `crates/mirin-metal/src/retain/over.rs`). The
  versions of those around it move along (`Window::patch_retained`).
- `MIRIN_METAL_PATCH=0` draws every frame whole. The trace says `patch frame`
  for one drawn over the last.

`retain/over_tests.rs` takes 250 random steps (moves, presses, sets, texts of
another width) at 1, 1.25, 1.5 and 2, and compares each frame's drawing, what
it paints over what, layout and events with a window that draws all whole.
`retain/over_wide_tests.rs` does the same on a page with scroll views, shadows,
icons and clips, any prop of any node set, against a host with patch frames
off, and checks the accessibility tree kept across them.

## What it costs

User-space instructions an action, host and driver (race kit, 2026-12-27):

| | Before | After |
| --- | --- | --- |
| hover | 6.51 M | 1.21 M |
| pick | 8.12 M | 2.74 M |

A typed letter still draws two whole frames (the field takes keys, and the
count beside it changes width), and a frame drawn whole costs 0.04 to 0.16 M
more than before.
