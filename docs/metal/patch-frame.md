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
