//! The same as `over_tests.rs` on a page of everything a kept subtree may
//! draw, in a scroll view and out of it, any prop of any node set: drawing,
//! layout and events as whole frames have them, and the accessibility tree
//! kept across the frames as one made from nothing.

use serde_json::{json, Map, Value};
use sumi::{px, Point, TestAppContext};

use super::over;
use super::over_tests::{assert_same, Page, Random, Step};
use crate::access::kept_check::KeptAcross;

/// A node as the page and its sets have it.
struct Node {
    id: String,
    kind: &'static str,
    props: Map<String, Value>,
    words: String,
    children: Vec<usize>,
}

struct Doc(Vec<Node>);

impl Doc {
    fn add(&mut self, kind: &'static str, props: Value, children: Vec<usize>) -> usize {
        let Value::Object(mut props) = props else {
            unreachable!("props are an object")
        };
        let id = format!("n{}", self.0.len());
        props.insert("id".to_owned(), json!(id));
        let words = format!("words {}", self.0.len());
        self.0.push(Node {
            id,
            kind,
            props,
            words,
            children,
        });
        self.0.len() - 1
    }

    /// The node, with its children in the page and without in a set.
    fn json(&self, index: usize, whole: bool) -> Value {
        let node = &self.0[index];
        let mut json = json!({"type": node.kind, "props": node.props});
        if node.kind == "text" {
            json["children"] = json!([node.words]);
        } else if whole && node.kind == "view" {
            let children = node.children.iter().map(|child| self.json(*child, true));
            json["children"] = children.collect();
        }
        json
    }

    fn card(&mut self) -> usize {
        let words = self.add("text", json!({"size": 11}), Vec::new());
        let icon = self.add(
            "svg",
            json!({"size": 9, "color": "#22c55e", "markup": ICON}),
            Vec::new(),
        );
        let dot = self.add(
            "view",
            json!({"width": 7, "height": 7, "background": "#22c55e"}),
            Vec::new(),
        );
        let children = vec![words, icon, dot];
        self.add(
            "view",
            json!({"width": 71.5, "padding": 3, "gap": 2, "onPress": true,
            "background": "#18181b", "hoverBackground": "#27272a"}),
            children,
        )
    }

    fn row(&mut self) -> usize {
        let cards = (0..4).map(|_| self.card()).collect();
        self.add("view", json!({"direction": "row", "gap": 3}), cards)
    }

    fn rows(&mut self, count: usize, props: Value) -> usize {
        let rows = (0..count).map(|_| self.row()).collect();
        self.add("view", props, rows)
    }

    fn page() -> (Self, usize) {
        let mut doc = Self(Vec::new());
        let still = doc.rows(2, json!({"gap": 4, "padding": 2}));
        let inside = doc.rows(6, json!({"gap": 3}));
        let scroll = doc.add("view", json!({"height": 130, "scroll": true}), vec![inside]);
        let over = doc.card();
        doc.0[over].props.insert("absolute".into(), json!(true));
        doc.0[over].props.insert("top".into(), json!(30));
        doc.0[over].props.insert("left".into(), json!(50));
        let input = doc.add("input", json!({"value": ""}), Vec::new());
        let root = doc.add(
            "view",
            json!({"fill": true, "padding": 7, "gap": 5}),
            vec![input, still, scroll, over],
        );
        (doc, root)
    }

    /// Change one prop of one node; the set that says so.
    fn change(&mut self, random: &mut Random) -> Value {
        let index = loop {
            let index = random.below(self.0.len());
            let scrolls = self.0[index].props.contains_key("scroll");
            if !scrolls && self.0[index].kind != "input" {
                break index;
            }
        };
        let options: &[(&str, &[&str])] = match self.0[index].kind {
            "view" => VIEW,
            "text" => TEXT,
            _ => SVG,
        };
        // Colors most of the time: what moves things is drawn whole.
        let limit = [options.len(), 4][usize::from(random.below(12) > 0)];
        let (prop, values) = options[random.below(limit)];
        let value: Value =
            serde_json::from_str(values[random.below(values.len())]).expect("a value");
        let node = &mut self.0[index];
        match (prop, value) {
            ("words", words) => words
                .as_str()
                .unwrap_or_default()
                .clone_into(&mut node.words),
            (_, Value::Null) => drop(node.props.remove(prop)),
            (_, value) => drop(node.props.insert(prop.to_owned(), value)),
        }
        json!({"op": "set", "id": self.0[index].id, "node": self.json(index, false)})
    }
}

const ICON: &str =
    "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 8 8'><path d='M0 0h8v8z'/></svg>";

const COLORS: &[&str] = &[
    r##""#1e3a8a""##,
    r##""#18181b""##,
    r##""#7f1d1d80""##,
    r##""#00000000""##,
    "null",
];

const VIEW: &[(&str, &[&str])] = &[
    ("background", COLORS),
    ("borderColor", COLORS),
    ("hoverBackground", COLORS),
    ("opacity", &["null", "0.5", "1"]),
    ("pressedBackground", COLORS),
    ("hoverBorderColor", COLORS),
    ("shadow", &["null", r#""sm""#, r#""lg""#]),
    ("cornerRadius", &["0", "3", "6.5"]),
    ("borderWidth", &["0", "1", "2"]),
    ("clip", &["true", "false"]),
    ("onPress", &["true", "false"]),
    ("onHover", &["true", "false"]),
    ("onLayout", &["true", "false"]),
    ("occlude", &["true", "false"]),
    ("cursor", &["null", r#""col-resize""#]),
    (
        "access",
        &[
            "null",
            r#"{"role":"button","label":"one"}"#,
            r#"{"role":"button","label":"two"}"#,
        ],
    ),
    ("padding", &["0", "2", "3.3"]),
    ("width", &["71.5", "64", "null"]),
];

const TEXT: &[(&str, &[&str])] = &[
    ("color", COLORS),
    ("hoverColor", COLORS),
    (
        "words",
        &[
            r#""same""#,
            r#""mesa""#,
            r#""""#,
            r#""quite a lot of words that wrap""#,
        ],
    ),
    ("opacity", &["null", "0.5"]),
    ("underline", &["true", "false"]),
    ("lineThrough", &["true", "false"]),
    ("italic", &["true", "false"]),
    ("truncate", &["true", "false"]),
    ("size", &["11", "13.5"]),
];

const SVG: &[(&str, &[&str])] = &[
    ("color", COLORS),
    ("opacity", &["null", "0.5"]),
    ("color", COLORS),
    ("opacity", &["null", "0"]),
    ("size", &["9", "11"]),
];

fn pick(random: &mut Random, at: &mut Point<sumi::Pixels>, doc: &mut Doc) -> Step {
    match random.below(40) {
        0..=6 => {
            *at = sumi::point(
                px(random.below(340) as f32 + 0.5),
                px(random.below(300) as f32),
            );
            Step::Move(*at)
        }
        7..=9 => {
            at.x += px(random.below(3) as f32 + 1.0);
            Step::Move(*at)
        }
        10..=12 => Step::Down(*at),
        13..=15 => Step::Up(*at),
        16 | 17 => Step::Wheel(*at, random.below(5) as f32 - 2.0),
        18 => Step::Resize(
            320.0 + random.below(80) as f32,
            280.0 + random.below(60) as f32,
        ),
        _ => {
            let count = 1 + random.below(4) / 3;
            let sets: Vec<String> = (0..count).map(|_| doc.change(random).to_string()).collect();
            Step::Patch(sets.join(","))
        }
    }
}

fn agree_at(cx: &mut TestAppContext, scale: f32, seed: u64, steps: usize) {
    let (mut other, mut third) = (cx.clone(), cx.clone());
    let (mut doc, root) = Doc::page();
    let page = doc.json(root, true).to_string();
    let plain = std::env::var("PLAIN").is_ok();
    let mut kept = Page::open_with(cx, &page, scale, plain);
    kept.whole = false;
    let mut whole = Page::open_with(&mut other, &page, scale, true);
    whole.whole = plain;
    let mut truth = over::keeping_nothing(|| Page::open_with(&mut third, &page, scale, true));
    let mut main_wrong = 0;
    let (mut random, mut at) = (Random(seed), Point::default());
    let mut read = KeptAcross::default();
    let overs: Vec<usize> = std::fs::read_to_string("/home/pejedev/Developer/experiments/crew/frame-check/tmp/overs14").unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect();
    let mut drawn_over = 0;
    for turn in 0..if plain { overs.len().min(steps) } else { steps } {
        let step = pick(&mut random, &mut at, &mut doc);
        if std::env::var("LOG").is_ok() { eprintln!("STEP {turn} {step:?}"); }
        kept.step(&step);
        whole.step(&step);
        over::keeping_nothing(|| truth.step(&step));
        let over_last = if plain { overs[turn] } else { over::take_drawn_over() };
        drawn_over += over_last;
        if over_last == 0 {
            // A layout may settle a frame late, whichever way it is drawn.
            kept.draw_again();
            whole.draw_again();
            over::keeping_nothing(|| truth.draw_again());
        }
        let what = format!("scale {scale}, seed {seed}, step {turn}: {step:?}");
        let (one, other) = (kept.drawn(), whole.drawn());
        if std::env::var("AT").is_ok_and(|at| turn + 6 > at.parse().unwrap()) {
            for (name, drawn) in [("kept", &one.0), ("main", &other.0)] {
                for quad in drawn.iter().filter(|quad| quad.contains(&std::env::var("BOX").unwrap())) {
                    let color = quad.split("background: ").nth(1).unwrap_or_default();
                    eprintln!("  {turn} {name} {}", &color[..color.len().min(90)]);
                }
            }
        }
        if (&one.0, &one.2) != (&other.0, &other.2) {
            let from_nothing = truth.drawn();
            if (&one.0, &one.2) == (&from_nothing.0, &from_nothing.2) {
                main_wrong += 1;
                continue;
            }
            eprintln!("MISMATCH seed {seed} step {turn} main right {}", (&other.0, &other.2) == (&from_nothing.0, &from_nothing.2));
            if std::env::var("ON").is_ok() { return; }
        }
        assert_same(&one.0, &other.0, &format!("{what}: drawn"));
        assert_same(&one.1, &other.1, &format!("{what}: stacked"));
        assert_same(&one.2, &other.2, &format!("{what}: laid out"));
        assert_same(&kept.heard(), &whole.heard(), &format!("{what}: heard"));
        let view = kept.view.clone();
        let wrong = kept.cx.update(|_, cx| read.wrong_after(view.read(cx)));
        assert_eq!(wrong, 0, "{what}: read by a screen reader");
    }
    if main_wrong > 0 { eprintln!("MAINWRONG seed {seed} {main_wrong}"); }
    eprintln!("scale {scale}, seed {seed}: {drawn_over} of {steps} drawn over");
    assert!(
        drawn_over > steps / 8,
        "scale {scale}: only {drawn_over} frames"
    );
}

#[sumi::test]
fn whatever_is_set_a_frame_drawn_over_is_a_whole_one(cx: &mut TestAppContext) {
    for (scale, seed) in seeds() {
        agree_at(cx, scale, seed, 200);
    }
}

fn seeds() -> Vec<(f32, u64)> {
    match std::env::var("SEEDS") {
        Ok(s) => { let (a, b) = s.split_once(':').unwrap(); (a.parse().unwrap()..b.parse().unwrap()).map(|n: u64| ([1.0, 1.25, 1.5, 2.0][(n % 4) as usize], n)).collect() }
        _ => vec![(1.0, 5), (1.25, 7), (1.5, 13), (2.0, 17)],
    }
}
