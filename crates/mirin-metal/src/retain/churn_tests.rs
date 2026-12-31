//! A window whose tree changes at random (patches, whole trees, several
//! between two frames) shows what a window opened with the tree it ends with
//! shows: scene, stacking and layout map.

// conventions: >300 lines — the generator and the windows it compares; split when next touched

use sumi::{point, px, size, Entity, Modifiers, TestAppContext, VisualTestContext};

use crate::events::EventSender;
use crate::patch::{parse_patch, Document};
use crate::sim::{LayoutMap, LayoutNode};
use crate::tree::{parse_tree, NodeSpec};
use crate::window::RootView;

struct Random(u64);

impl Random {
    fn below(&mut self, count: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % count
    }

    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

const PROPS: &[&[&str]] = &[
    &[r#""direction":"row""#],
    &[r#""gap":2"#, r#""gap":3.25"#],
    &[r#""padding":4"#, r#""padding":1.25"#],
    &[
        r#""width":44"#,
        r#""width":60.75"#,
        r#""widthPercent":0.5"#,
        r#""fill":true"#,
    ],
    &[
        r#""height":28"#,
        r#""height":9.5"#,
        r#""height":120"#,
        r#""minHeight":20"#,
    ],
    &[r#""flex":1"#, r#""grow":1"#, r#""shrink":false"#],
    &[
        r##""background":"#202020""##,
        r##""background":"#20408080""##,
        r##""background":"#602020""##,
    ],
    &[
        r##""borderWidth":1,"borderColor":"#404040""##,
        r##""borderTop":1,"borderColor":"#505050""##,
    ],
    &[
        r#""clip":true"#,
        r#""opacity":0.75"#,
        r#""opacity":0"#,
        r#""cornerRadius":6"#,
        r#""shadow":"sm""#,
    ],
    &[
        r#""relative":true,"top":300"#,
        r#""absolute":true,"top":3,"left":5.5"#,
    ],
    &[
        r##""onPress":true,"hoverBackground":"#303030""##,
        r#""onHover":true"#,
        r#""onLayout":true"#,
        r#""focusable":true"#,
        r#""occlude":true"#,
    ],
];

fn view_head(random: &mut Random, id: &str) -> String {
    let mut props = format!(r#""id":"{id}""#);
    for of in PROPS {
        if random.below(4) == 0 {
            props = format!("{props},{}", random.pick(of));
        }
    }
    format!(r#"{{"type":"view","props":{{{props}}}"#)
}

fn text(random: &mut Random, id: &str) -> String {
    let look = random.pick(&["", r#","size":9"#]);
    let words = random.pick(&["a", "Open", "a longer text that wraps"]);
    format!(
        r##"{{"type":"text","props":{{"id":"{id}","color":"#d0d0d0","underline":true{look}}},"children":["{words}"]}}"##
    )
}

/// Ids given so far, and the ones that left: some come back.
#[derive(Default)]
struct Ids {
    last: usize,
    gone: Vec<String>,
}

impl Ids {
    fn next(&mut self, random: &mut Random) -> String {
        if !self.gone.is_empty() && random.below(2) == 0 {
            let at = random.below(self.gone.len());
            return self.gone.swap_remove(at);
        }
        self.last += 1;
        format!("n{}", self.last)
    }
}

fn node(random: &mut Random, ids: &mut Ids, depth: usize) -> String {
    let id = ids.next(random);
    if depth == 0 || random.below(3) == 0 {
        return text(random, &id);
    }
    let head = view_head(random, &id);
    let children: Vec<String> = (0..random.below(5))
        .map(|_| node(random, ids, depth - 1))
        .collect();
    format!(r#"{head},"children":[{}]}}"#, children.join(","))
}

/// Each node under `node`: its id, whether it is a view, the ids below it.
fn walk(node: &NodeSpec, all: &mut Vec<(String, bool, Vec<String>)>) -> Vec<String> {
    let mut below = Vec::new();
    if let NodeSpec::View { children, .. } = node {
        for child in children {
            let id = child.key().expect("every node has an id").to_owned();
            let ids = walk(child, all);
            below.push(id.clone());
            below.extend(ids.iter().cloned());
            all.push((id, matches!(child, NodeSpec::View { .. }), ids));
        }
    }
    below
}

fn op(random: &mut Random, ids: &mut Ids, tree: &NodeSpec) -> String {
    let mut all = Vec::new();
    walk(tree, &mut all);
    let views: Vec<&str> = all
        .iter()
        .filter(|(_, is_view, _)| *is_view)
        .map(|(id, ..)| id.as_str())
        .chain(["root"])
        .collect();
    let parent = random.pick(&views);
    if all.is_empty() || random.below(5) == 0 {
        let depth = random.below(4);
        let node = node(random, ids, depth);
        return format!(r#"{{"op":"insert","parent":"{parent}","node":{node}}}"#);
    }
    let (id, is_view, below) = &all[random.below(all.len())];
    match random.below(6) {
        0 => {
            ids.gone.push(id.clone());
            ids.gone.extend(below.iter().cloned());
            format!(r#"{{"op":"remove","id":"{id}"}}"#)
        }
        1 if parent != id && !below.iter().any(|each| each == parent) => {
            format!(r#"{{"op":"move","id":"{id}","parent":"{parent}"}}"#)
        }
        _ => {
            let node = match is_view {
                true => view_head(random, id) + "}",
                false => text(random, id),
            };
            format!(r#"{{"op":"set","id":"{id}","node":{node}}}"#)
        }
    }
}

pub(super) type Shown = (Vec<String>, Vec<String>, Vec<LayoutNode>);

pub(super) fn open(
    cx: &mut TestAppContext,
    tree: NodeSpec,
    scale: f32,
) -> (Entity<RootView>, &mut VisualTestContext) {
    let (tx, _rx) = std::sync::mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, events, layout, cx)
    });
    cx.simulate_scale_factor_change(scale);
    cx.simulate_resize(size(px(400.0), px(300.0)));
    cx.run_until_parked();
    (view, cx)
}

pub(super) fn shown(view: &Entity<RootView>, cx: &mut VisualTestContext, at: (f32, f32)) -> Shown {
    for frame in 0..2 {
        if frame == 1 {
            cx.simulate_mouse_move(point(px(at.0), px(at.1)), None, Modifiers::default());
        }
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
    cx.update(|window, cx| {
        let mut places = view.read(cx).layout.snapshot();
        places.sort_by(|a, b| a.id.cmp(&b.id));
        let one_zero = |of: Vec<String>| {
            of.iter()
                .map(|each| each.replace(" -0px", " 0px"))
                .collect()
        };
        (
            one_zero(window.last_scene_drawn()),
            one_zero(window.last_scene_stacking()),
            places,
        )
    })
}

fn churn(cx: &mut TestAppContext, seed: u64, scale: f32) {
    let mut random = Random(seed);
    let mut ids = Ids::default();
    let pages: Vec<String> = (0..4).map(|_| node(&mut random, &mut ids, 4)).collect();
    let tree = parse_tree(&format!(
        r#"{{"type":"view","props":{{"id":"root","fill":true}},"children":[{}]}}"#,
        pages.join(",")
    ))
    .expect("the tree parses");
    let mut now = Document::new(tree.clone());
    let mut kept = Vec::new();
    let (view, window) = open(cx, tree, scale);
    for _ in 0..8 {
        let mut log = Vec::new();
        for _ in 0..random.below(4) + 1 {
            let is_whole = random.below(4) == 0;
            let mut ops = Vec::new();
            for _ in 0..random.below(4) + usize::from(!is_whole) {
                let op = op(&mut random, &mut ids, &now);
                let line = format!(r#"{{"patch":[{op}]}}"#);
                now.apply(parse_patch(&line).expect("the op parses"))
                    .expect("the op applies");
                ops.push(op);
            }
            log.push(format!("whole: {is_whole}, {ops:?}"));
            let patch = parse_patch(&format!(r#"{{"patch":[{}]}}"#, ops.join(",")));
            let tree = (**now.tree()).clone();
            window.update(|_, cx| {
                view.update(cx, |view, cx| match is_whole {
                    true => view.set_tree(tree, cx),
                    false => {
                        let patch = patch.expect("the patch parses");
                        view.apply_patch(patch, cx).expect("the patch applies");
                    }
                })
            });
        }
        let at = (random.below(200) as f32, random.below(200) as f32);
        kept.push((
            shown(&view, window, at),
            (**now.tree()).clone(),
            at,
            log.join("\n"),
        ));
    }
    for (step, (kept, tree, at, log)) in kept.into_iter().enumerate() {
        let (view, window) = open(cx, tree, scale);
        assert!(
            kept == shown(&view, window, at),
            "seed {seed} at {scale}, step {step}:\n{log}"
        );
    }
}

#[sumi::test]
fn a_tree_that_changed_at_random_shows_what_a_new_one_does(cx: &mut TestAppContext) {
    for seed in 0..40 {
        churn(cx, seed, [1.0, 1.25, 1.5, 2.0][seed as usize % 4]);
    }
}

/// Two updates with no frame between them (a hidden window draws none): the
/// whole tree equals what the patch left, not what the last frame drew.
#[sumi::test]
fn a_whole_tree_after_a_patch_no_frame_drew_shows_what_the_patch_changed(cx: &mut TestAppContext) {
    let tree = |background: &str| {
        parse_tree(&format!(
            r##"{{"type":"view","props":{{"id":"root","fill":true}},"children":[
            {{"type":"view","props":{{"id":"card","width":40,"height":30,"background":"{background}"}},"children":[
              {{"type":"text","props":{{"id":"a"}},"children":["a"]}},
              {{"type":"view","props":{{"id":"b"}}}},{{"type":"view","props":{{"id":"c"}}}}]}}]}}"##
        ))
        .expect("a card")
    };
    let patch = r##"{"patch":[{"op":"set","id":"card","node":{"type":"view","props":
        {"id":"card","width":40,"height":30,"background":"#1e3a8a"}}}]}"##;
    let at = (300.0, 200.0);
    let (view, window) = open(cx, tree("#18181b"), 1.0);
    let before = shown(&view, window, at);
    window.update(|_, cx| {
        view.update(cx, |view, cx| {
            let ops = parse_patch(patch).expect("the patch parses");
            view.apply_patch(ops, cx).expect("the patch applies");
            view.set_tree(tree("#1e3a8a"), cx);
        })
    });
    let kept = shown(&view, window, at);
    let (view, window) = open(cx, tree("#1e3a8a"), 1.0);
    assert!(kept == shown(&view, window, at) && kept != before);
}
