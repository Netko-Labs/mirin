//! The same as `over_field_tests.rs` and `over_wide_tests.rs` with all that a
//! driver does between: nodes put in, moved and taken out, fields in cards,
//! scroll views and a virtual list, typed in while the window is resized,
//! scaled, left and come back to, several changes to a frame. Three windows
//! take the steps: one that is drawn over, one that never is, and one drawn
//! from nothing each time.
// conventions: >300 lines — a page, what may happen to it and the three windows; split when next touched

use serde_json::{json, Map, Value};
use sumi::{px, Keystroke, Point, TestAppContext, WindowVisibility};

use super::over;
use super::over_field_tests::{without_fade, Act, KEYS};
use super::over_tests::{Page, Random, Step};
use crate::access::kept_check::KeptAcross;
use crate::caret::blink::BLINK_TEST_LOCK;
use crate::pulse::REDUCE_TEST_LOCK;

struct Node {
    kind: &'static str,
    props: Map<String, Value>,
    words: String,
    children: Vec<usize>,
    parent: Option<usize>,
}

/// The driver's tree; a node that left keeps its place, without a parent.
pub(super) struct Doc {
    nodes: Vec<Node>,
    pub(super) root: usize,
    list: usize,
    revision: usize,
}

const COLORS: &[&str] = &["#1e3a8a", "#18181b", "#7f1d1d80", "#00000000"];

impl Doc {
    fn add(&mut self, kind: &'static str, props: Value, children: Vec<usize>) -> usize {
        let Value::Object(mut props) = props else {
            unreachable!("props are an object")
        };
        let index = self.nodes.len();
        props.insert("id".to_owned(), json!(format!("n{index}")));
        for child in &children {
            self.nodes[*child].parent = Some(index);
        }
        self.nodes.push(Node {
            kind,
            props,
            words: format!("words {index}"),
            children,
            parent: None,
        });
        index
    }

    pub(super) fn json(&self, index: usize, whole: bool) -> Value {
        let node = &self.nodes[index];
        let mut json = json!({"type": node.kind, "props": node.props});
        if node.kind == "text" {
            json["children"] = json!([node.words]);
        } else if whole && node.kind == "view" {
            let children = node.children.iter().map(|child| self.json(*child, true));
            json["children"] = children.collect();
        }
        json
    }

    fn text(&mut self) -> usize {
        self.add("text", json!({"size": 11, "color": "#d4d4d8"}), Vec::new())
    }

    fn field(&mut self, random: &mut Random) -> usize {
        let mut props = json!({"value": "", "revision": 0, "size": 12, "color": "#e4e4e7",
            "background": "#18181b", "borderColor": "#3f3f46", "focusBorderColor": "#3b82f6",
            "placeholder": "Find", "onChange": true, "padding": random.below(4)});
        match random.below(6) {
            0 => props["align"] = json!("right"),
            1 => props["multiline"] = json!(true),
            2 => {
                props["multiline"] = json!(true);
                props["height"] = json!(34);
            }
            3 => props["flex"] = json!(1),
            _ => {}
        }
        if props["flex"].is_null() && random.below(3) > 0 {
            props["width"] = json!(60 + random.below(50));
        }
        self.add("input", props, Vec::new())
    }

    /// Another program's picture, of one that never comes.
    fn embed(&mut self, mut props: Value) -> usize {
        props["socket"] = json!("/nonexistent/mirin-test.sock");
        self.add("embed", props, Vec::new())
    }

    fn card(&mut self, random: &mut Random) -> usize {
        let mut children = vec![self.text(), self.text()];
        if random.below(2) == 0 {
            children.insert(random.below(3), self.field(random));
        }
        let dot = json!({"width": 7, "height": 7, "background": "#22c55e"});
        children.push(self.add("view", dot, Vec::new()));
        let mut props = json!({"padding": 3, "gap": 2, "onPress": true,
            "background": "#18181b", "hoverBackground": "#27272a"});
        if random.below(3) == 0 {
            props["direction"] = json!("row");
        }
        if random.below(3) > 0 {
            props["width"] = json!(80.5);
        }
        if random.below(6) == 0 {
            props["onLayout"] = json!(true);
        }
        if random.below(5) == 0 {
            props["opacity"] = json!(0.6);
        }
        if random.below(4) == 0 {
            props["clip"] = json!(true);
            props["cornerRadius"] = json!(5);
        }
        self.add("view", props, children)
    }

    fn row(&mut self, random: &mut Random) -> usize {
        let mut cards: Vec<usize> = (0..2 + random.below(2))
            .map(|_| self.card(random))
            .collect();
        if random.below(3) == 0 {
            cards.push(self.field(random));
        }
        self.add("view", json!({"direction": "row", "gap": 3}), cards)
    }

    fn list_row(&mut self, random: &mut Random) -> usize {
        let mut children = vec![self.text(), self.text(), self.text()];
        if random.below(4) == 0 {
            children.push(self.field(random));
        }
        let props = json!({"direction": "row", "gap": 4, "padding": 2, "hoverBackground": "#27272a",
            "onPress": true});
        self.add("view", props, children)
    }

    pub(super) fn page(random: &mut Random) -> Self {
        let mut doc = Self {
            nodes: Vec::new(),
            root: 0,
            list: 0,
            revision: 0,
        };
        let bar = [doc.text(), doc.field(random), doc.text(), doc.card(random)];
        let bar = doc.add(
            "view",
            json!({"direction": "row", "gap": 6, "align": "center"}),
            bar.to_vec(),
        );
        let still = doc.row(random);
        let rows = (0..4).map(|_| doc.row(random)).collect();
        let inside = doc.add("view", json!({"gap": 3, "background": "#111113"}), rows);
        let scroll = doc.add("view", json!({"height": 110, "scroll": true}), vec![inside]);
        let rows = (0..66).map(|_| doc.list_row(random)).collect();
        doc.list = doc.add(
            "view",
            json!({"height": 90, "scroll": true, "gap": 1, "onScroll": true}),
            rows,
        );
        let over = doc.card(random);
        let place = json!({"absolute": true, "top": random.below(60), "left": random.below(200)});
        for (prop, value) in place.as_object().into_iter().flatten() {
            doc.nodes[over].props.insert(prop.clone(), value.clone());
        }
        let list = doc.list;
        let mut children = vec![bar, still, scroll, list, over];
        if doc.nodes.len().is_multiple_of(3) {
            let in_row = doc.embed(json!({"width": 30, "height": 20}));
            doc.nodes[still].children.insert(1, in_row);
            doc.nodes[in_row].parent = Some(still);
            let across = json!({"width": 120, "height": 70});
            children.insert(4, doc.embed(across));
        }
        doc.root = doc.add(
            "view",
            json!({"fill": true, "padding": 7, "gap": 5}),
            children,
        );
        doc
    }

    /// The nodes in the tree, a view before what is in it.
    fn shown(&self) -> Vec<usize> {
        let mut all = vec![self.root];
        let mut at = 0;
        while let Some(&index) = all.get(at) {
            all.extend(&self.nodes[index].children);
            at += 1;
        }
        all
    }

    fn is_fixed(&self, index: usize) -> bool {
        index == self.root || self.nodes[index].props.contains_key("scroll")
    }

    fn is_in(&self, index: usize, around: usize) -> bool {
        let mut at = Some(index);
        while let Some(index) = at {
            if index == around {
                return true;
            }
            at = self.nodes[index].parent;
        }
        false
    }

    /// Few enough of the steps are on the list's rows for the rest to be met.
    fn pick(&self, random: &mut Random, fits: impl Fn(&Self, usize) -> bool) -> Option<usize> {
        let of_list = random.below(4) == 0;
        let some = self.shown().into_iter();
        let some: Vec<usize> = some
            .filter(|index| self.is_in(*index, self.list) == of_list && fits(self, *index))
            .collect();
        (!some.is_empty()).then(|| some[random.below(some.len())])
    }

    fn leave(&mut self, index: usize) {
        if let Some(parent) = self.nodes[index].parent.take() {
            self.nodes[parent].children.retain(|child| *child != index);
        }
    }

    /// Put `index` into a view, before one of its children or last.
    fn enter(&mut self, index: usize, parent: usize, random: &mut Random) -> Option<String> {
        let at = random.below(self.nodes[parent].children.len() + 1);
        let before = self.nodes[parent].children.get(at).copied();
        self.nodes[parent].children.insert(at, index);
        self.nodes[index].parent = Some(parent);
        before.map(|before| format!("n{before}"))
    }

    fn structure(&mut self, random: &mut Random) -> Option<Value> {
        let holds = |doc: &Self, index: usize| {
            doc.nodes[index].kind == "view" && !doc.nodes[index].props.contains_key("scroll")
        };
        let goes = |doc: &Self, index: usize| !doc.is_fixed(index);
        let op = match random.below(3) {
            0 => {
                let parent = self.pick(random, holds)?;
                let node = match random.below(4) {
                    0 => self.text(),
                    1 => self.field(random),
                    2 => self.card(random),
                    _ => self.list_row(random),
                };
                let before = self.enter(node, parent, random);
                json!({"op": "insert", "parent": format!("n{parent}"), "before": before,
                    "node": self.json(node, true)})
            }
            1 => {
                let node = self.pick(random, goes)?;
                self.leave(node);
                json!({"op": "remove", "id": format!("n{node}")})
            }
            _ => {
                let node = self.pick(random, goes)?;
                let parent = match random.below(2) {
                    0 => self.nodes[node].parent?,
                    _ => self.pick(random, holds)?,
                };
                if self.is_in(parent, node) {
                    return None;
                }
                self.leave(node);
                let before = self.enter(node, parent, random);
                json!({"op": "move", "id": format!("n{node}"), "parent": format!("n{parent}"),
                    "before": before})
            }
        };
        let mut op = op;
        if op["before"].is_null() {
            op.as_object_mut()?.remove("before");
        }
        Some(op)
    }

    fn change(
        &mut self,
        random: &mut Random,
        typed: &dyn Fn(&str) -> Option<String>,
    ) -> Option<Value> {
        let index = self.pick(random, |doc, index| !doc.is_fixed(index))?;
        let color = json!(COLORS[random.below(COLORS.len())]);
        let kind = self.nodes[index].kind;
        let (prop, value) = match kind {
            "text" => match random.below(4) {
                0 | 1 => {
                    let words = [
                        "same",
                        "mesa",
                        "",
                        "quite a lot of words that wrap",
                        "9 chars",
                    ];
                    words[random.below(5)].clone_into(&mut self.nodes[index].words);
                    ("size", json!(11))
                }
                2 => ("size", json!([11, 14][random.below(2)])),
                _ => ("color", color),
            },
            "input" => match random.below(8) {
                0..=3 => {
                    let value = match random.below(3) {
                        0 => {
                            self.revision += 1;
                            let revision = json!(self.revision);
                            self.nodes[index].props.insert("revision".into(), revision);
                            json!(["", "set by the driver, and long", "short"][random.below(3)])
                        }
                        _ => json!(typed(&format!("n{index}")).unwrap_or_default()),
                    };
                    ("value", value)
                }
                4 => ("background", color),
                5 => ("readOnly", json!(random.below(3) == 0)),
                6 => ("size", json!([12, 12, 15][random.below(3)])),
                _ => (
                    "placeholder",
                    json!(["Find", "", "Something longer"][random.below(3)]),
                ),
            },
            "embed" => match random.below(3) {
                0 => ("opacity", [json!(0.5), json!(1)][random.below(2)].clone()),
                1 => ("cornerRadius", json!(random.below(9))),
                _ => ("width", json!(20 + random.below(70))),
            },
            _ => match random.below(14) {
                0..=4 => ("background", color),
                5 => ("hoverBackground", color),
                6 => (
                    "opacity",
                    [json!(0.5), json!(1), Value::Null][random.below(3)].clone(),
                ),
                7 => ("borderWidth", json!(random.below(3))),
                8 => ("borderColor", color),
                9 => ("clip", json!(random.below(2) == 0)),
                10 => (
                    "padding",
                    [json!(0), json!(3), json!(3.3)][random.below(3)].clone(),
                ),
                11 => ("occlude", json!(random.below(2) == 0)),
                12 => (
                    "shadow",
                    [json!("sm"), Value::Null][random.below(2)].clone(),
                ),
                _ => (
                    "width",
                    [json!(80.5), json!(64), Value::Null][random.below(3)].clone(),
                ),
            },
        };
        match value {
            Value::Null => drop(self.nodes[index].props.remove(prop)),
            value => drop(self.nodes[index].props.insert(prop.to_owned(), value)),
        }
        Some(json!({"op": "set", "id": format!("n{index}"), "node": self.json(index, false)}))
    }
}

#[derive(Clone, Debug)]
pub(super) enum Turn {
    One(Act),
    /// Letters, and patches among them, with no frame between.
    Hurry(Vec<Result<&'static str, String>>),
    /// The same while the window is hidden; then it shows.
    Away(Vec<Result<&'static str, String>>),
    Scale(f32),
    Active(bool),
}

impl Page<'_> {
    fn turn(&mut self, turn: &Turn) {
        match turn {
            Turn::One(act) => return self.act(act),
            Turn::Away(all) => {
                self.cx.simulate_visibility_change(WindowVisibility::Hidden);
                self.cx.run_until_parked();
                self.hurry(all);
                self.act(&Act::Wait(400));
                self.cx
                    .simulate_visibility_change(WindowVisibility::Visible);
            }
            Turn::Hurry(all) => self.hurry(all),
            Turn::Scale(scale) => self.cx.simulate_scale_factor_change(*scale),
            Turn::Active(true) => self.cx.update(|window, _| window.activate_window()),
            Turn::Active(false) => self.cx.deactivate_window(),
        }
        self.act(&Act::Wait(0));
    }

    fn hurry(&mut self, all: &[Result<&'static str, String>]) {
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            for one in all {
                match one {
                    Ok(key) => {
                        let key = Keystroke::parse(key).expect("a key");
                        window.dispatch_keystroke(key, cx);
                    }
                    Err(ops) => {
                        let line = format!(r#"{{"patch":[{ops}]}}"#);
                        let ops = crate::patch::parse_patch(&line).expect("a patch");
                        view.update(cx, |view, cx| {
                            let held = view.apply_patch(ops, cx).expect("it applies");
                            view.notify_changed(held, window, cx);
                        });
                    }
                }
            }
        });
    }

    fn field_under(&mut self, random: &mut Random) -> Option<(String, Point<sumi::Pixels>)> {
        let view = self.view.clone();
        let mut all: Vec<(String, Point<sumi::Pixels>)> = self.cx.update(|_, cx| {
            let view = view.read(cx);
            let ids = view.inputs.keys();
            ids.filter_map(|id| Some((id.clone(), view.layout.bounds(id)?.origin)))
                .collect()
        });
        all.sort_by(|one, other| one.0.cmp(&other.0));
        (!all.is_empty()).then(|| all.swap_remove(random.below(all.len())))
    }

    fn focused(&mut self) -> Option<String> {
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            let mut inputs = view.read(cx).inputs.iter();
            let found = inputs.find(|(_, state)| state.focus.is_focused(window));
            found.map(|(id, _)| id.clone())
        })
    }

    /// What it shows and heard, without what only the clock moves. A place
    /// told of is only checked: a drawing that is copied elsewhere tells of
    /// none, and which are copied is up to each window.
    fn told(&mut self) -> [Vec<String>; 5] {
        let caret = self.caret();
        let (drawn, stacked, laid_out) = self.drawn();
        let tidy = |lines: Vec<String>| {
            let lines = lines.into_iter().map(|line| without_thumb_under(&line));
            let lines = lines.filter(|line| is_drawn(line));
            let lines = lines.map(|line| line.replace(" -0px", " 0px").replace("(-0px", "(0px"));
            lines
                .map(|line| match &caret.0 {
                    Some(fading) => without_fade(&line, fading),
                    None => line,
                })
                .collect::<Vec<_>>()
        };
        let mut laid_out: Vec<_> = laid_out.iter().map(|node| format!("{node:?}")).collect();
        laid_out.sort();
        let (moved, heard): (Vec<_>, Vec<_>) =
            (self.heard().into_iter()).partition(|event| event.contains("kind: Resize"));
        let mut heard: Vec<_> = heard.iter().map(|event| without_length(event)).collect();
        heard.extend(moved.into_iter().rev().take(1).filter(|event| {
            let is_there = |node: &String| event.contains(node.as_str());
            !laid_out.iter().any(is_there)
        }));
        [
            tidy(drawn),
            tidy(stacked),
            laid_out,
            heard,
            vec![format!("{caret:?}")],
        ]
    }
}

/// How long a list is, but for the rows it has laid out, is a guess.
fn without_length(event: &str) -> String {
    let Some((before, rest)) = event.split_once("content_height: ") else {
        return event.to_owned();
    };
    let rest = rest.split_once(',').map_or("", |(_, rest)| rest);
    format!("{before}{rest}")
}

const THUMB: &str = "background: Solid(Hsla { h: 0.0, s: 0.0, l: 0.5019608";

/// What is drawn over what, but for the scrollbars that are under it.
pub(super) fn without_thumb_under(line: &str) -> String {
    let Some((above, below)) = line.split_once(" over [") else {
        return line.to_owned();
    };
    let below = below.trim_end_matches(']').split("\", \"");
    let below: Vec<_> = below
        .map(|it| it.trim_matches('"'))
        .filter(|it| !it.contains(THUMB))
        .collect();
    format!("{above} over {below:?}")
}

/// The first four numbers of `from`.
fn numbers(from: &str) -> Vec<f32> {
    let numbers = from.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-');
    numbers
        .filter_map(|number| number.parse().ok())
        .take(4)
        .collect()
}

/// Whether it is a scrollbar, which fades by the clock: its thumb, or what
/// takes its presses, as wide as a bar's or narrower.
pub(super) fn is_scrollbar(line: &str) -> bool {
    let line = line.strip_prefix("stacked ").unwrap_or(line);
    let is_narrow = || {
        let at = line.find("Bounds")?;
        numbers(&line[at..]).get(2).map(|width| *width < 15.0)
    };
    line.contains(THUMB) || (line.starts_with("Hitbox") && is_narrow() == Some(true))
}

/// Whether anything of it shows, and it is no scrollbar.
fn is_drawn(line: &str) -> bool {
    let line = line.strip_prefix("stacked ").unwrap_or(line);
    let own = if line.starts_with("Hitbox") {
        "Bounds"
    } else {
        "bounds: Bounds"
    };
    let rects = [line.find(own), line.find("ContentMask {")];
    let (mut left, mut top, mut right, mut bottom) = (0f32, 0f32, f32::MAX, f32::MAX);
    for at in rects.into_iter().flatten() {
        let [x, y, width, height] = numbers(&line[at..])[..] else {
            continue;
        };
        (left, top) = (left.max(x), top.max(y));
        (right, bottom) = (right.min(x + width), bottom.min(y + height));
    }
    right - left > 0.001 && bottom - top > 0.001 && !is_scrollbar(line)
}

pub(super) fn any_turn(kept: &mut Page, doc: &mut Doc, random: &mut Random) -> Turn {
    let mut patch = |kept: &mut Page, random: &mut Random, structure: bool| {
        let mut ops = Vec::new();
        for _ in 0..1 + random.below(4) / 2 {
            if structure && random.below(3) > 0 {
                ops.extend(doc.structure(random));
            } else {
                let buffers: Vec<(String, String)> = {
                    let view = kept.view.clone();
                    kept.cx.update(|_, cx| {
                        let inputs = view.read(cx).inputs.iter();
                        inputs
                            .map(|(id, state)| (id.clone(), state.field.buffer.clone()))
                            .collect()
                    })
                };
                let typed = |id: &str| {
                    let mut found = buffers.iter().filter(|(field, _)| field == id);
                    found.next().map(|(_, text)| text.clone())
                };
                ops.extend(doc.change(random, &typed));
            }
        }
        let ops: Vec<String> = ops.iter().map(Value::to_string).collect();
        (!ops.is_empty()).then(|| ops.join(","))
    };
    let anywhere = |random: &mut Random| {
        sumi::point(
            px(random.below(330) as f32 + 0.5),
            px(random.below(290) as f32),
        )
    };
    let act = match random.below(40) {
        0..=4 => Act::Step(Step::Move(anywhere(random))),
        5 => Act::Step(Step::Down(anywhere(random))),
        6 => Act::Step(Step::Up(anywhere(random))),
        7..=9 => match kept.field_under(random) {
            Some((_, at)) => {
                let along = sumi::point(px(4. + random.below(40) as f32), px(6.));
                let from = at + along;
                let to = [from, from + sumi::point(px(25.), px(0.))][random.below(2)];
                Act::Drag(from, to)
            }
            None => Act::Wait(40),
        },
        10..=12 => Act::Step(Step::Wheel(anywhere(random), random.below(5) as f32 - 2.0)),
        13 => Act::Step(Step::Resize(
            320.0 + random.below(80) as f32,
            280.0 + random.below(90) as f32,
        )),
        14 | 15 => Act::Wait([40, 300, 520, 960, 1050, 1300][random.below(6)]),
        16 => match kept.focused() {
            Some(id) => Act::Compose(
                Box::leak(id.into_boxed_str()),
                ["n", "ni", "nihon", ""][random.below(4)],
            ),
            None => Act::Wait(40),
        },
        17 => return Turn::Scale([1.0, 1.25, 1.5, 1.75, 2.0][random.below(5)]),
        18 => return Turn::Active(random.below(4) > 0),
        19 | 20 => match patch(kept, random, true) {
            Some(ops) => Act::Step(Step::Patch(ops)),
            None => Act::Wait(40),
        },
        21..=26 => match patch(kept, random, false) {
            Some(ops) => Act::Step(Step::Patch(ops)),
            None => Act::Wait(40),
        },
        27 | 28 => {
            let count = 2 + random.below(3);
            let mut all = Vec::new();
            for _ in 0..count {
                let structure = random.below(6) == 0;
                all.push(match random.below(2) {
                    0 => Ok(KEYS[random.below(KEYS.len())]),
                    _ => match patch(kept, random, structure) {
                        Some(ops) => Err(ops),
                        None => Ok("a"),
                    },
                });
            }
            return match random.below(4) {
                0 => Turn::Away(all),
                _ => Turn::Hurry(all),
            };
        }
        _ => Act::Keys(KEYS[random.below(KEYS.len())]),
    };
    Turn::One(act)
}

/// What one has and the other has not.
fn differ(one: &[Vec<String>; 5], other: &[Vec<String>; 5]) -> Option<String> {
    let kinds = ["drawn", "stacked", "laid out", "heard", "caret"];
    let at = (0..5).find(|at| one[*at] != other[*at])?;
    let only = |a: &[String], b: &[String]| {
        let only = a.iter().filter(|line| !b.contains(line)).take(4);
        only.map(|line| line.chars().take(420).collect::<String>())
            .collect::<Vec<_>>()
    };
    let (a, b) = (&one[at], &other[at]);
    Some(format!(
        "{}: {:#?}\nbut {:#?}",
        kinds[at],
        only(a, b),
        only(b, a)
    ))
}

/// What is wrong after a turn.
pub(super) enum Flaw {
    /// In the window drawn over alone.
    New(String),
    /// In the one never drawn over as well.
    Old(String),
}

pub(super) struct Windows<'a> {
    pub(super) kept: Page<'a>,
    plain: Page<'a>,
    whole: Page<'a>,
    read: KeptAcross,
    scale: f32,
    drawn_over: usize,
}

impl<'a> Windows<'a> {
    pub(super) fn open(apps: &'a mut [TestAppContext; 3], page: &str, scale: f32) -> Self {
        let [one, two, three] = apps;
        let kept = Page::open_with(one, page, scale, false);
        let mut plain = Page::open_with(two, page, scale, true);
        plain.whole = false;
        let whole = Page::open_with(three, page, scale, true);
        over::take_drawn_over();
        Self {
            kept,
            plain,
            whole,
            read: KeptAcross::default(),
            scale,
            drawn_over: 0,
        }
    }

    pub(super) fn drawn_over(&self) -> usize {
        self.drawn_over
    }

    pub(super) fn take(&mut self, turn: &Turn) -> Result<(), Flaw> {
        if let Turn::Scale(scale) = turn {
            self.scale = *scale;
        }
        let mut pages = [&mut self.kept, &mut self.plain, &mut self.whole];
        for page in &mut pages {
            page.turn(turn);
        }
        match over::take_drawn_over() {
            // A layout may settle a frame late, whichever way it is drawn.
            0 => {
                for page in &mut pages {
                    page.draw_again();
                }
            }
            frames => self.drawn_over += frames,
        }
        let [kept, plain, whole] = pages.map(|page| page.told());
        if let Some(flaw) = differ(&kept, &plain) {
            if differ(&kept, &whole).is_none() {
                return Err(Flaw::Old(flaw));
            }
            let is_new = differ(&plain, &whole).is_none();
            return Err(Flaw::New(format!("the other is right: {is_new}\n{flaw}")));
        }
        if let Some(flaw) = differ(&kept, &whole) {
            return Err(Flaw::Old(flaw));
        }
        let view = self.kept.view.clone();
        let read = &mut self.read;
        match self.kept.cx.update(|_, cx| read.wrong_after(view.read(cx))) {
            0 => Ok(()),
            wrong => Err(Flaw::New(format!("read by a screen reader: {wrong}"))),
        }
    }
}

fn run(scale: f32, seed: u64, steps: usize) -> (usize, Option<Flaw>) {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut doc = Doc::page(&mut random);
    let page = doc.json(doc.root, true);
    let mut apps = [(); 3].map(|()| TestAppContext::single());
    let mut windows = Windows::open(&mut apps, &page.to_string(), scale);
    for step in 0..steps {
        let turn = match step {
            0 => Turn::Active(true),
            _ => any_turn(&mut windows.kept, &mut doc, &mut random),
        };
        if let Err(flaw) = windows.take(&turn) {
            let said = |flaw| format!("step {step} at {}: {turn:?}\n{flaw}", windows.scale);
            let flaw = match flaw {
                Flaw::New(flaw) => Flaw::New(said(flaw)),
                Flaw::Old(flaw) => Flaw::Old(said(flaw)),
            };
            return (windows.drawn_over, Some(flaw));
        }
    }
    (windows.drawn_over, None)
}

fn env(name: &str, or: u64) -> u64 {
    std::env::var(name).map_or(or, |value| value.parse().expect("a number"))
}

/// `MIRIN_MIXED_SEED`, `MIRIN_MIXED_RUNS` and `MIRIN_MIXED_STEPS` ask for
/// others.
#[sumi::test]
fn whatever_a_driver_does_a_frame_drawn_over_is_a_whole_one(_cx: &mut TestAppContext) {
    let _blink = BLINK_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _reduce = REDUCE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (first, runs) = (env("MIRIN_MIXED_SEED", 1), env("MIRIN_MIXED_RUNS", 4));
    let steps = env("MIRIN_MIXED_STEPS", 120) as usize;
    let mut flaws = 0;
    for seed in first..first + runs {
        let scale = [1.0, 1.25, 1.5, 2.0][seed as usize % 4];
        let (drawn_over, flaw) = run(scale, seed, steps);
        match flaw {
            None => eprintln!("SEED {seed}: {drawn_over} drawn over"),
            Some(Flaw::Old(old)) => eprintln!("SEED {seed} OLD {old}"),
            Some(Flaw::New(new)) => {
                flaws += 1;
                eprintln!("SEED {seed} NEW {new}");
            }
        }
    }
    assert_eq!(flaws, 0);
}
