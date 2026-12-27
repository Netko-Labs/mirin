//! A plain box draws, stacks and lays out what a `div` of its style does:
//! random trees shown by the host's own `RootView` both ways, patched, and
//! shown again.

use std::cell::Cell;

use sumi::{px, size, TestAppContext, VisualTestContext};

use super::*;
use crate::events::EventSender;
use crate::patch::{parse_patch, Document};
use crate::sim::{LayoutMap, LayoutNode};
use crate::tree::parse_tree;

std::thread_local! {
    /// Build every view and text as a `div`, as before plain boxes.
    pub(super) static ONLY_DIVS: Cell<bool> = const { Cell::new(false) };
    /// How many plain boxes were built.
    pub(super) static BUILT: Cell<usize> = const { Cell::new(0) };
}

/// A small deterministic generator (an LCG), so failures reproduce.
struct Random(u64);

impl Random {
    fn below(&mut self, count: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32 % count
    }

    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len() as u32) as usize]
    }

    /// One time in `odds`, one of `of`, after a comma.
    fn maybe(&mut self, odds: u32, of: &[&str]) -> String {
        match self.below(odds) {
            0 => format!(",{}", self.pick(of)),
            _ => String::new(),
        }
    }
}

fn text(random: &mut Random, id: &mut u32) -> String {
    *id += 1;
    let mut props = format!(r##""id":"{id}","color":"#d0d0{:02x}""##, *id % 256);
    for of in [
        &[r#""size":9"#, r#""size":13.5"#, r#""size":20"#][..],
        &[
            r#""lineHeight":12"#,
            r#""lineHeight":15.25"#,
            r#""lineHeight":30"#,
        ],
        &[r#""weight":"bold""#, r#""mono":true"#, r#""italic":true"#],
        &[
            r#""truncate":true"#,
            r#""align":"right""#,
            r#""align":"center""#,
        ],
        &[r#""opacity":0.5"#, r#""tabSize":4"#],
        &[r##""hoverColor":"#00ff00""##],
    ] {
        props += &random.maybe(3, of);
    }
    // The test platform draws no glyphs; a line under the text shows it.
    props += r#","underline":true"#;
    let words = random.pick(&["a", "Open", "two words", "a longer text that wraps", ""]);
    format!(r#"{{"type":"text","props":{{{props}}},"children":["{words}"]}}"#)
}

fn view(random: &mut Random, id: &mut u32, depth: u32) -> String {
    *id += 1;
    let mut props = format!(r#""id":"{id}""#);
    let row = [r#""direction":"row""#];
    for of in [
        &row[..],
        &[r#""gap":2"#, r#""gap":3.25"#, r#""wrap":true"#],
        &[
            r#""padding":4"#,
            r#""padding":1.25"#,
            r#""paddingX":8,"paddingTop":0.5"#,
        ],
        &[
            r#""width":44"#,
            r#""width":60.75"#,
            r#""widthPercent":0.5"#,
            r#""fill":true"#,
        ],
        &[
            r#""height":28"#,
            r#""height":9.5"#,
            r#""minHeight":20"#,
            r#""maxHeight":30"#,
        ],
        &[
            r#""flex":1"#,
            r#""grow":1"#,
            r#""shrink":false"#,
            r#""shrink":true"#,
        ],
        &[
            r#""center":true"#,
            r#""align":"baseline""#,
            r#""align":"end""#,
            r#""justify":"between""#,
        ],
        &[
            r##""background":"#202020""##,
            r##""background":"#20202080""##,
        ],
        &[
            r##""borderWidth":1,"borderColor":"#404040""##,
            r##""borderTop":1,"borderColor":"#505050""##,
        ],
        &[
            r#""cornerRadius":6"#,
            r#""shadow":"sm""#,
            r#""clip":true"#,
            r#""opacity":0.75"#,
        ],
    ] {
        props += &random.maybe(3, of);
    }
    // These need more than a box, or stand in the way of one.
    props += &random.maybe(
        8,
        &[
            r##""onPress":true,"hoverBackground":"#303030""##,
            r#""scroll":true"#,
            r#""occlude":true"#,
            r#""onLayout":true"#,
            r#""absolute":true,"top":3,"left":5.5"#,
        ],
    );
    let count = if depth == 0 { 0 } else { random.below(5) };
    let children: Vec<String> = (0..count)
        .map(|_| match random.below(5) {
            0 | 1 => text(random, id),
            _ => view(random, id, depth - 1),
        })
        .collect();
    format!(
        r#"{{"type":"view","props":{{{props}}},"children":[{}]}}"#,
        children.join(",")
    )
}

/// What a window drew, what is over what, and where each node is.
type Shown = (Vec<String>, Vec<String>, Vec<LayoutNode>);

/// The first tree as it opens, then with `inserted` put in, then resized.
fn shown(cx: &mut TestAppContext, tree: &str, inserted: &str, only_divs: bool) -> [Shown; 3] {
    ONLY_DIVS.set(only_divs);
    let tree = parse_tree(tree).expect("the tree parses");
    let (tx, _rx) = std::sync::mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let map = layout.clone();
    let (root, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, events, layout, cx)
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let mut places = map.snapshot();
            places.sort_by(|a, b| a.id.cmp(&b.id));
            (
                window.last_scene_drawn(),
                window.last_scene_stacking(),
                places,
            )
        })
    };
    cx.simulate_resize(size(px(400.0), px(300.0)));
    let first = draw(cx);
    let patch = format!(r#"{{"patch":[{{"op":"insert","parent":"1","node":{inserted}}}]}}"#);
    cx.update(|_, cx| {
        root.update(cx, |view, cx| {
            let ops = parse_patch(&patch).expect("the patch parses");
            view.apply_patch(ops, cx).expect("the patch applies");
            cx.notify();
        });
    });
    let patched = draw(cx);
    cx.simulate_resize(size(px(333.5), px(300.0)));
    let resized = draw(cx);
    ONLY_DIVS.set(false);
    [first, patched, resized]
}

#[sumi::test]
fn plain_boxes_draw_what_divs_do(cx: &mut TestAppContext) {
    let mut drawn = 0;
    for seed in 0..60 {
        let mut random = Random(seed);
        let mut id = 1;
        let views: Vec<String> = (0..4).map(|_| view(&mut random, &mut id, 4)).collect();
        let tree = format!(
            r#"{{"type":"view","props":{{"id":"1","fill":true}},"children":[{}]}}"#,
            views.join(",")
        );
        let inserted = view(&mut random, &mut id, 3);
        let divs = shown(cx, &tree, &inserted, true);
        assert_eq!(BUILT.get(), 0);
        let boxes = shown(cx, &tree, &inserted, false);
        assert!(BUILT.replace(0) > 0);
        for (step, (boxes, divs)) in boxes.iter().zip(&divs).enumerate() {
            drawn += divs.0.len();
            assert!(boxes == divs, "seed {seed}, step {step}: {tree}");
        }
    }
    assert!(drawn > 5_000, "the trees show something ({drawn})");
}

#[test]
fn a_look_no_node_has_is_forgotten() {
    let mut kept = Kept::<ViewProps>::default();
    let held = Arc::new(ViewProps::default());
    let look = |props: &ViewProps| BoxLook::new(styled_view(props, 1.0).style());
    assert!(kept.of(&held, false, look).is_some());
    assert!(kept.of(&held, true, |_| None).is_none());
    assert!(kept.of(&held, true, look).is_none(), "asked once");
    for _ in 0..3 * KEPT {
        kept.of(&Arc::new(ViewProps::default()), false, look);
    }
    assert!(kept.looks.len() <= KEPT);
    assert!(kept.looks.contains_key(&(Arc::as_ptr(&held), false)));
}
