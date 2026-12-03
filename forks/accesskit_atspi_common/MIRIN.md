# mirin's AccessKit AT-SPI layer fork

`accesskit_atspi_common` 0.21.1 from crates.io (The AccessKit contributors,
MIT OR Apache-2.0), forked in the monorepo (`forks/accesskit_atspi_common`)
because a large tree cost the Unix adapter's thread time that grew with the
square of a parent's children. `forks/accesskit_unix` depends on it by path,
and `crates/mirin-metal` (both builds) patches crates.io's to it. Every change
is marked with a `// mirin:` comment in the source.

**License.** `LICENSE-APACHE`, `LICENSE-MIT`, `LICENSE.chromium` (some files derive from Chromium,
as their headers say) and `AUTHORS` here are
AccessKit's, from its repository (https://github.com/AccessKit/accesskit) at
the tag `accesskit_unix-v0.24.1`: the crates.io package carries none. This
copy is modified (the table below); mirin's changes are under the same terms.

| Change | Files | Why |
| --- | --- | --- |
| A node's place among its filtered siblings is looked up, for a parent with many (`SiblingIndex`) | `src/sibling_index.rs` (new; tests in `src/sibling_index/tests.rs`), `src/context.rs` (`write_tree`, `generation`, `sibling_index`), `src/adapter.rs`, `src/node.rs` (`index_in_parent`, `cache_node`), `src/lib.rs` | Every node the tree adds to the bus goes through `cache_node` (the `AddAccessible` signal), which counted the filtered siblings before the node, running the filter (which walks the node's ancestors) at each step: n children added at once cost O(n²) filter runs. On Metal's stress bench a switch of layout re-adds 2500 cards under one parent: 0.6–0.9 s of the adapter thread's CPU, 77% of it in that count. Now a node with fewer than 16 filtered siblings before it is counted as before; past that, the parent's filtered children are listed once for the tree as it is (each write of the tree is a new generation, and the list is dropped with it) and the place is looked up. The same for `Accessible.GetIndexInParent`. A node the list leaves out is counted as before. The test checks every place and child count against the count on random trees changed at random. Upstreamable. |
| Children gained and lost are found through sets for long lists (`ChildSet`) | `src/node.rs` (`notify_children_changes`) | When a node with n filtered children changed (a window resized whose list is among its children), each child was searched for in the other list: n² comparisons on the window's thread (2.2–2.6 ms at 2500 children; 0.7 ms now). Lists of at most 16, or looked up in at most 16 times, are still searched; the events and their order are the same (the same test). Upstreamable. |
| `EditableText`'s `InsertText` and `DeleteText` (`PlatformNode::insert_text`, `delete_text`) | `src/node.rs` | The adapter answered both as not supported, so an agent or a screen reader could only set a field's text whole (`SetTextContents`). Each is now the range selected (`SetTextSelection`) and replaced (`ReplaceSelectedText`; nothing, for a delete), two requests the provider takes in order; a read-only node, or one that is not a text input, refuses. Offsets are characters as in `Text`, an end of -1 the text's end, and an end before the start is swapped. Metal answers both requests (`crates/mirin-metal/src/edit.rs`). Upstreamable. |
| Expand and collapse: a state and actions (`State::Expandable`, `Expanded`, `Collapsed`; `action_list`) | `src/node.rs` (`state`, `supports_action`, `n_actions`, `get_action_name`, `action_at`, `PlatformNode::do_action`) | A node with an expanded state reached AT-SPI as neither expandable nor expanded or collapsed, so a disclosure read as a plain button, and every node had at most one action, `click`. A node with an expanded state is now `EXPANDABLE` and `EXPANDED` or `COLLAPSED` (and a change sends `state-changed` as any state does), and its actions are `click`, then `expand` and `collapse` when it takes them (AccessKit's `Action::Expand`, `Collapse`); `DoAction(i)` asks for the action at `i`. Upstreamable. |
| Increment and decrement: actions; an invalid entry: a state (`action_list`, `State::InvalidEntry`) | `src/node.rs` (`action_list`, `state`; tests in `src/node/mirin_tests.rs`) | A slider or a spin button that a provider lets a screen reader step (AccessKit's `Action::Increment`, `Decrement`) offered no AT-SPI action for it, and a node with AccessKit's `invalid` reached AT-SPI with no state for it. Its actions now go on with `increment` and `decrement` after `click`, `expand` and `collapse` (as at-spi2-atk names GTK's), and an invalid node is `INVALID_ENTRY`. Metal maps both from a view's `onAccessAction` and `accessibilityState.invalid` (`crates/mirin-metal/src/access/roles.rs`). Upstreamable. |
| The consumer fork by path (`[dependencies.accesskit_consumer] path`) | `Cargo.toml` | The places above rely on the consumer's sibling walks agreeing with its lists of children (`forks/accesskit_consumer/MIRIN.md`), also when this crate is built alone for its tests. |

Its tests build it alone with mirin-metal's lockfile:
`cp ../../crates/mirin-metal/Cargo.lock . && CARGO_TARGET_DIR=../../crates/mirin-metal/target/atspi-alone cargo test --lib`,
then remove the copied `Cargo.lock`.

To update: see `../README.md` (merge the `forks-upstream` branch), then
reconcile the changes above.
