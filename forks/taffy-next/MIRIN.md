# mirin's taffy 0.15 fork

`taffy` 0.15.0 from crates.io (DioxusLabs, MIT), the version upstream GPUI
(`../zed`) pins, forked in the monorepo (`forks/taffy-next`). It replaced a 0.9.0 fork
(`../taffy`, in git history until 2026-11-14) that the gpui 0.2.2 fork used.
Every change is marked with a `// mirin:` comment. Rows that port a change of
that fork say which (its `MIRIN.md`, in history).

**License.** `LICENSE` here is taffy's (MIT), from its repository
(https://github.com/DioxusLabs/taffy) at the tag `v0.15.0`: the crates.io
package carries none. This copy is modified (the table below); mirin's
changes are under the same terms.

| Change | Files | Why |
| --- | --- | --- |
| A flex container whose width its `min-width` or `max-width` set (not its content) lays its children out again at that width | `src/compute/flexbox.rs` (`compute_flexbox_layout`) | Port of `../taffy`'s row; 0.15 still lays the children out once, for the content's width. Upstreamable. |
| Fit-content cross size for flex base sizes in column containers | `src/compute/flexbox.rs` (`determine_flex_base_size`, `tree_measure_cross`) | Port of `../taffy`'s row (spec 9.2.3.E); not fixed in 0.15. Upstreamable. |
| Fit-content cross size for the hypothetical cross size of a non-stretched item in a column | `src/compute/flexbox.rs` (`determine_hypothetical_cross_size`; tested in mirin-metal's `render::one_line_tests`) | Port of `../taffy`'s row (spec 9.4.7); not fixed in 0.15. Upstreamable. |
| A flex item's end margins count toward its container's scrollable overflow | `src/compute/flexbox.rs` (`calculate_flex_item`; tested in mirin-metal's `render::scroll_tests`) | Port of `../taffy`'s row: 0.15 counts each item's border box (`compute_scrollable_overflow_contribution`), CSS Overflow 3 its margin box. Upstreamable. |
| `remove` clears a child's parent only where it is still that parent | `src/tree/taffy_tree.rs` | Port of `../taffy`'s row: a kept subtree is adopted by the next frame's parent before the last one is removed; removing it used to orphan the subtree. (0.15 already drops the context.) |
| `contains` | `src/tree/taffy_tree.rs` | Port of `../taffy`'s row: a kept node id can outlive its node; GPUI checks before reusing one. |
| What a layout changed below a node (`set_layout_epoch`, `below_changed_since`; `NodeData::below_changed_at`, marked in `set_unrounded_layout`) | `src/tree/taffy_tree.rs` (test `a_node_only_resized_changed_nothing_below_it`) | Port of `../taffy`'s row for upstream GPUI, which rounds itself (so the mark is on the unrounded layout, not on rounding): GPUI leaves a retained subtree whose root was only resized (a row stretched to a window's new width) undrawn while nothing of it shows, without drawing it to learn how far it reaches, when nothing below its root changed. |
| A row's result holds at another width while that changes nothing but the width (`compute_stretch_bound`, `LayoutPartialTree::set_stretch_bound`, `Cache::{store_stretchable, get_stretched}`; `NodeData::stretch_bound`) | `src/compute/flexbox.rs`, `src/tree/{cache,traits,taffy_tree}.rs` (tests `tree::taffy_tree::stretch_tests`) | Port of `../taffy`'s row. 0.15 keys a measure on the parent's size too, so a row whose width changed missed every entry, and so did each of its items (their parent's size changed with it): on a window resize every card of the stress bench ran its algorithm and measured its texts again. A row on one line, left to right, its items placed from its start, none growing, nothing in it or its own box a percentage, calc or sizing keyword, no auto margin, no absolutely positioned child and no statically positioned item with children (which would hand the row an out-of-flow box to place from its edges), lays its items out the same at any known width above their hypothetical sizes, gaps, padding and border, and under any definite available width when none is known. A query at another width answers from the entry for the same query (same mode, other dimension, definiteness and axis; the parent's size not compared), its width replaced, without laying the items out again. Randomized trees (rows of every kind, right-to-left, sizing keywords, static items with absolutely placed children) laid out across 19 widths, kept and from nothing, compare exactly, rounded and not; the stress bench's grid resized measures nothing. 0.15's associative measure cache already keeps a definite and a max-content query apart, so `../taffy`'s two extra cache slots are moot. |
| An item's automatic minimum size is not measured where it clamps nothing: the item never shrinks, and its flex base size is no less than its own main size | `src/compute/flexbox.rs` (`determine_flex_base_size`; test `a_minimum_that_clamps_nothing_is_not_measured`) | The minimum is at most the item's main size, so it is moot there, yet measuring it laid the item's content out once more at its min-content size, at every level of nested boxes. Randomized trees lay out exactly the same with and without. Upstreamable. |
| Boxes whose styles are plain (lengths, percentages and `auto`; one line; in flow; no floats, ratios or keywords) take a solver of their own, what the general ones answer, but for a float's last bit in some 1 of 75,000 random trees (seeds 2057544 and 2094301 of `compare(seed, 1_000_003)`; cause not found) (`PlainStyle`, `compute_plain_flex_layout`, `compute_plain_block_layout`; feature `plain`) | `src/compute/{plain,plain_flex,plain_block,mod}.rs`, `src/tree/{traits,taffy_tree}.rs` (tests `tree::taffy_tree::plain_tests`: 32,000 random trees against the general solvers) | Most boxes of an interface are plain, and a card of a wall is laid out some thirty times a frame: the general steps resolve every style again each time. Any other box, and a tree that ever held a float, takes the general way. |
| Styles are shared: `SharedStyle` holds a style with what was read from it once, and nodes keep an `Rc` of it (`new_leaf_shared`, `new_leaf_with_context_shared`, `new_with_children_shared`) | `src/tree/taffy_tree.rs`, `src/util/sys.rs` | A style is 400 bytes, and the nodes of a list have a handful between them. |
| The cache stores only what it keeps of an output and stops looking at its first empty entry; a container with no out-of-flow candidates skips their pass | `src/tree/cache.rs`, `src/compute/oof.rs` | Work done for every box that few need. |
| `remove_all` | `src/tree/taffy_tree.rs` (test `removing_many_nodes_is_removing_each`) | `remove` for many nodes: only a parent that stays has its list of children gone through and is marked dirty. |
| A node is laid out in another's place without the rest of the tree (`watch`, `lay_out_as`; `NodeData::asks`, `TaffyTree::moved`) | `src/tree/taffy_tree/asks.rs`, `src/tree/taffy_tree.rs` (tests `tree::taffy_tree::asks::tests`: 20,000 random trees against layouts from nothing) | GPUI draws a field's letter over the last frame, with nothing around it built. A watched node, and each around it, keeps what it was asked and answered; a new one of the same style that answers the same lies where the old one did. Where it does not (how wide a row's content is, though the row fills its parent), what is around it is asked instead, up to four nodes out. An answer that hands on a box placed from further out vouches for nothing. |
| The nodes' contexts are looked up with a hash of one multiplication | `src/tree/key_hash.rs` | Every text is asked for its context several times a layout, and the tree's own slot numbers need no hash that holds against chosen keys. |

`../taffy`'s fix for a negative margin on an item with `flex-shrink: 0` is
in 0.15 in its own way. Its incremental rounding is moot: upstream GPUI turns
taffy's rounding off and snaps edges itself. Its detached layout is not
needed: GPUI lays a copy out as a root with its twin's size
(`TaffyLayoutEngine::place_detached`). What a layout changed inside a node is
GPUI's comparison of a root's unrounded box (`TaffyLayoutEngine::node_box`),
and what a measured leaf was last asked is kept by GPUI's measure function
(`NodeContext::last`), so neither needs taffy. `../taffy`'s rule that a min-content entry does
not answer a known width equal to its own (Dashi 0.8's card as tall as its
rows) is moot: 0.15 answers a query only from an entry for the same one
(mirin-metal's `render::card_tests` passes on it unchanged). Dashi 0.8's
first baseline of a measured leaf needs no change here either: in 0.15
GPUI makes a leaf's output (`../zed/MIRIN.md`).

To update: see `../README.md` (merge the `forks-upstream-next` branch), then
reconcile the changes above. Keep the version equal to the one upstream GPUI
pins.
