//! mirin: a node laid out in another's place without all that is around it.
//! What is around a node knows of it its style and what it answered; one of
//! the same style that answers all the same is laid out where that one was,
//! and changes nothing around it. Where an answer differs (how wide a row's
//! content is, though the row is as wide as its parent), what is around it is
//! asked the same instead, and so on outward. The answers are kept of the
//! nodes the caller names (`TaffyTree::watch`) and of all around them: GPUI
//! draws what changed over the last frame, and lays it out alone
//! (`Window::patch_frame`).
// conventions: >300 lines — half of it is its tests; split when next touched

use super::*;

/// The most asks kept of a node: one asked more is not vouched for.
const MOST: usize = 24;

/// How many nodes around it are asked instead before it is given up.
const OUTWARD_MOST: usize = 4;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Asks {
    kept: Vec<(LayoutInput, LayoutOutput)>,
    /// It was asked more, or what its answer took is not kept.
    more: bool,
}

impl Asks {
    /// `known`: answered from the cache, which leaves the node as it was. It
    /// is of use once: whether another node answers it so too.
    pub(super) fn note(&mut self, input: LayoutInput, output: &LayoutOutput, known: bool) {
        if let Some(before) = self.kept.iter().position(|(kept, _)| *kept == input) {
            if known {
                return;
            }
            // Worked out again: what is inside is laid out for the last.
            self.kept.remove(before);
        }
        if self.kept.len() == MOST {
            self.more = true;
        } else {
            self.kept.push((input, output.clone()));
        }
    }

    pub(super) fn give_up(&mut self) {
        self.more = true;
    }
}

impl<NodeContext> TaffyTree<NodeContext> {
    /// Keep what `node` is asked and what it answers from now on.
    pub fn watch(&mut self, node: NodeId) {
        if let Some(data) = self.nodes.get_mut(node.into()) {
            data.asks = Some(Box::default());
        }
    }

    /// Put `node` in the place of `last`, watched since it was made, and lay
    /// it out as what is around that one did. Whether it is then where and
    /// what `last` was, and nothing outside it is anywhere else; if not,
    /// `last` is in its place again, but not laid out.
    pub fn lay_out_as<MeasureFunction>(
        &mut self,
        node: NodeId,
        last: NodeId,
        measure_function: MeasureFunction,
    ) -> bool
    where
        MeasureFunction: FnMut(LayoutInput, NodeId, Option<&mut NodeContext>, &Style) -> LayoutOutput,
    {
        let same_style = {
            let (new, old) = (&self.nodes[node.into()].style, &self.nodes[last.into()].style);
            Rc::ptr_eq(new, old) || **new == **old
        };
        if !same_style {
            return false;
        }
        if self.nodes[last.into()].asks.is_none() {
            return false;
        }
        let laid_out = self.nodes[last.into()].clone();
        let data = &mut self.nodes[node.into()];
        data.asks.clone_from(&laid_out.asks);
        data.unrounded_layout = laid_out.unrounded_layout;
        data.final_layout = laid_out.final_layout;
        self.put_child(last, node);
        self.moved = Some(Vec::new());
        let mut view = TaffyView { taffy: self, measure_function };
        let mut before: Vec<(NodeId, Option<Box<Asks>>)> = Vec::new();
        let mut at = Some(node);
        let mut holds = false;
        while let Some(asked) = at {
            match view.answers_as_before(asked) {
                Some(same) => holds = same,
                None => break,
            }
            if holds || before.len() == OUTWARD_MOST {
                break;
            }
            // What is around it asks it anew.
            let asks = &mut view.taffy.nodes[asked.into()].asks;
            before.push((asked, asks.replace(Box::default())));
            at = view.taffy.parent(asked);
        }
        let moved = self.moved.take().unwrap_or_default();
        holds = holds && self.is_all_inside(&moved, node, last);
        if !holds {
            for (id, asks) in before {
                self.nodes[id.into()].asks = asks;
            }
            self.put_child(node, last);
            // What is around was asked with the other in its place.
            let _ = self.mark_dirty(last);
        }
        holds
    }

    /// `new` in the place of `old` among its parent's children. What the
    /// parent keeps of its layout stays.
    fn put_child(&mut self, old: NodeId, new: NodeId) {
        let Some(parent) = self.parents[old.into()].take() else {
            return;
        };
        if let Some(place) = self.children[parent.into()].iter_mut().find(|child| **child == old) {
            *place = new;
        }
        self.parents[new.into()] = Some(parent);
    }

    /// Whether the nodes in `moved`, each with the layout it had, are in
    /// `node` or have that layout now.
    fn is_all_inside(&self, moved: &[(NodeId, Layout)], node: NodeId, last: NodeId) -> bool {
        let is_inside = |id: NodeId| {
            let mut at = self.parent(id);
            while let Some(around) = at.filter(|around| *around != node) {
                at = self.parent(around);
            }
            at.is_some()
        };
        // How far its content reaches is its own; its parent said it is well.
        let is_there = {
            let mut layout = self.nodes[node.into()].unrounded_layout;
            let last = &self.nodes[last.into()].unrounded_layout;
            #[cfg(feature = "content_size")]
            {
                layout.scrollable_overflow_rect = last.scrollable_overflow_rect;
            }
            layout == *last
        };
        let mut looked_at: Vec<NodeId> = Vec::from([node]);
        is_there
            && moved.iter().all(|(id, had)| {
                if looked_at.contains(id) {
                    return true;
                }
                looked_at.push(*id);
                self.nodes[(*id).into()].unrounded_layout == *had || is_inside(*id)
            })
    }
}

impl<NodeContext, MeasureFunction> TaffyView<'_, NodeContext, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, NodeId, Option<&mut NodeContext>, &Style) -> LayoutOutput,
{
    /// Whether `node`, laid out anew, answers all it was asked as it did.
    /// `None`: what it was asked is not known.
    fn answers_as_before(&mut self, node: NodeId) -> Option<bool> {
        let data = &mut self.taffy.nodes[node.into()];
        data.cache.clear();
        let asks = data.asks.take()?;
        let known = !asks.more && !asks.kept.is_empty();
        let same = known
            && asks.kept.iter().all(|(input, output)| {
                let answer = self.compute_child_layout(
                    node,
                    *input,
                    #[cfg(feature = "block_layout")]
                    None,
                );
                // A box placed from further out is laid out there.
                answer == *output && answer.oof_candidates.is_empty()
            });
        self.taffy.nodes[node.into()].asks = Some(asks);
        known.then_some(same)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    fn row(taffy: &mut TaffyTree, widths: &[f32], gap: f32) -> NodeId {
        let items: Vec<_> = widths
            .iter()
            .map(|width| {
                let size = Size { width: length(*width), height: length(10.0) };
                taffy.new_leaf(Style { size, flex_shrink: 0.0, ..Default::default() }).unwrap()
            })
            .collect();
        let gap = Size { width: length(gap), height: length(0.0) };
        taffy.new_with_children(Style { gap, ..Default::default() }, &items).unwrap()
    }

    fn page(taffy: &mut TaffyTree, row: NodeId, fit: bool) -> NodeId {
        let style = Style {
            flex_direction: FlexDirection::Column,
            align_items: if fit { AlignItems::START } else { AlignItems::STRETCH },
            size: Size { width: length(200.0), height: auto() },
            padding: Rect::length(7.0),
            ..Default::default()
        };
        let root = taffy.new_with_children(style, &[row]).unwrap();
        taffy.compute_layout(root, Size::MAX_CONTENT).unwrap();
        root
    }

    fn lays_out_as(taffy: &mut TaffyTree, node: NodeId, last: NodeId) -> bool {
        taffy.lay_out_as(node, last, |inputs, _, _, style| {
            compute_leaf_layout(inputs, style, |_, _| 0.0, |_, _| Size::ZERO)
        })
    }

    #[test]
    fn what_changes_inside_a_box_that_keeps_its_size_is_laid_out_alone() {
        let mut taffy: TaffyTree = TaffyTree::new();
        taffy.disable_rounding();
        let last = row(&mut taffy, &[20.0, 30.0], 4.0);
        taffy.watch(last);
        let root = page(&mut taffy, last, false);
        let node = row(&mut taffy, &[25.0, 30.0], 4.0);
        assert!(lays_out_as(&mut taffy, node, last));
        assert_eq!(taffy.child_at_index(root, 0), Ok(node));
        assert_eq!(taffy.parent(node), Some(root));
        assert_eq!(taffy.parent(last), None);
        // As the page lays it out itself.
        let twin = row(&mut taffy, &[25.0, 30.0], 4.0);
        page(&mut taffy, twin, false);
        assert_eq!(taffy.layout(node).unwrap(), taffy.layout(twin).unwrap());
        for at in 0..2 {
            let of = |parent| *taffy.layout(taffy.child_at_index(parent, at).unwrap()).unwrap();
            assert_eq!(of(node), of(twin));
        }
        // And another in its place.
        let next = row(&mut taffy, &[1.0, 2.0], 4.0);
        assert!(lays_out_as(&mut taffy, next, node));
    }

    #[test]
    fn what_changes_a_box_is_not() {
        let mut taffy: TaffyTree = TaffyTree::new();
        taffy.disable_rounding();
        let last = row(&mut taffy, &[20.0, 30.0], 4.0);
        taffy.watch(last);
        let root = page(&mut taffy, last, true);
        let wider = row(&mut taffy, &[25.0, 30.0], 4.0);
        assert!(!lays_out_as(&mut taffy, wider, last));
        assert_eq!(taffy.parent(last), Some(root));
        let looser = row(&mut taffy, &[20.0, 30.0], 5.0);
        assert!(!lays_out_as(&mut taffy, looser, last));
        // One that did not fit is asked again as it was.
        let same = row(&mut taffy, &[30.0, 20.0], 4.0);
        assert!(lays_out_as(&mut taffy, same, last));
        let unwatched = row(&mut taffy, &[20.0, 30.0], 4.0);
        assert!(!lays_out_as(&mut taffy, same, unwatched));
    }

    /// Random boxes with a kept one somewhere in them, whose texts then
    /// change: laid out in its place, where that is found to hold, is laid
    /// out from nothing.
    #[cfg(feature = "plain")]
    #[test]
    fn laid_out_alone_is_laid_out_whole() {
        use super::super::plain_tests::{answer, lay_out, some_node, style, Random};

        fn words(taffy: &mut TaffyTree<usize>, node: NodeId, random: &mut Random) {
            if taffy.get_node_context(node).is_some() && random.one_in(2) {
                taffy.set_node_context(node, Some(random.next() as usize % 24 + 1)).unwrap();
            }
            for child in taffy.children(node).unwrap() {
                words(taffy, child, random);
            }
        }
        /// Boxes around the kept one, with others beside it.
        fn around(taffy: &mut TaffyTree<usize>, inner: NodeId, seed: u64) -> NodeId {
            let mut random = Random(seed);
            let mut node = inner;
            for _ in 0..random.next() % 4 + 1 {
                let mut children = Vec::new();
                for _ in 0..random.next() % 3 {
                    children.push(some_node(taffy, &mut random, 30, 1));
                }
                let place = random.next() as usize % (children.len() + 1);
                children.insert(place, node);
                let mut style = style(&mut random, 30);
                if random.one_in(2) {
                    style.size.width = length(150.0 + random.length(100.0));
                }
                node = taffy.new_with_children(style, &children).unwrap();
            }
            node
        }
        fn kept(taffy: &mut TaffyTree<usize>, seed: u64, change: u64) -> NodeId {
            let node = some_node(taffy, &mut Random(seed ^ 0x5eed), 30, 3);
            words(taffy, node, &mut Random(change));
            node
        }
        fn same(one: &TaffyTree<usize>, other: &TaffyTree<usize>, nodes: (NodeId, NodeId), seed: u64) {
            assert_eq!(one.unrounded_layout(nodes.0), other.unrounded_layout(nodes.1), "seed {seed}");
            let children = (one.children(nodes.0).unwrap(), other.children(nodes.1).unwrap());
            assert_eq!(children.0.len(), children.1.len());
            for pair in children.0.into_iter().zip(children.1) {
                same(one, other, pair, seed);
            }
        }

        let available = Size { width: AvailableSpace::Definite(300.0), height: AvailableSpace::Definite(200.0) };
        let mut held = 0;
        for seed in 0..20_000 {
            let mut taffy: TaffyTree<usize> = TaffyTree::new();
            taffy.disable_rounding();
            let mut last = kept(&mut taffy, seed, 0);
            taffy.watch(last);
            let root = around(&mut taffy, last, seed);
            lay_out(&mut taffy, root, available);
            for change in 1..4 {
                let node = kept(&mut taffy, seed, change);
                if !taffy.lay_out_as(node, last, answer) {
                    // The next is laid out with all around it.
                    break;
                }
                held += 1;
                last = node;
                let mut whole: TaffyTree<usize> = TaffyTree::new();
                whole.disable_rounding();
                let twin = kept(&mut whole, seed, change);
                let page = around(&mut whole, twin, seed);
                lay_out(&mut whole, page, available);
                same(&taffy, &whole, (root, page), seed);
            }
        }
        std::println!("{held} held");
        assert!(held > 10_000, "only {held} were laid out alone");
    }
}
