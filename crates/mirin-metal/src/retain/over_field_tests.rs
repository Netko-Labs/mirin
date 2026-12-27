//! The same as `over_tests.rs` on a page of fields, typed in, pressed,
//! composed in and set by the driver: what a letter draws over the last
//! frame is what drawing the window whole gives.
// conventions: >300 lines — one page and all that is done to its fields; split when next touched

use serde_json::{json, Value};
use sumi::{px, InputHandler, Modifiers, MouseButton, Point, TestAppContext};

use super::over;
use super::over_tests::{assert_same, Page, Random, Step};
use crate::access::kept_check::KeptAcross;
use crate::caret::blink::BLINK_TEST_LOCK;
use crate::ime::FieldInput;
use crate::pulse::REDUCE_TEST_LOCK;
use crate::tree::NodeSpec;

const FIELDS: [&str; 3] = ["query", "name", "notes"];

fn field(id: &str, value: &str, revision: usize) -> Value {
    let mut props = json!({"id": id, "value": value, "revision": revision, "width": 90, "padding": 3,
        "size": 13, "color": "#e4e4e7", "background": "#18181b", "borderColor": "#3f3f46",
        "focusBorderColor": "#3b82f6", "placeholder": "Find", "onChange": true});
    match id {
        "name" => {
            props["align"] = json!("right");
            props["selectionTextColor"] = json!("#ffffff");
        }
        "notes" => {
            props["multiline"] = json!(true);
            props["height"] = json!(46);
        }
        _ => {}
    }
    json!({"type": "input", "props": props})
}

fn text(id: &str, words: &str) -> Value {
    json!({"type": "text", "props": {"id": id, "size": 12, "color": "#a1a1aa"}, "children": [words]})
}

fn button(id: &str) -> Value {
    json!({"type": "view", "props": {"id": id, "padding": 3, "onPress": true, "background": "#18181b",
        "hoverBackground": "#27272a", "pressedBackground": "#3f3f46"},
        "children": [text(&format!("{id}-label"), id)]})
}

fn card(index: usize) -> Value {
    let parts = ["a", "b"].map(|part| text(&format!("card{index}{part}"), part));
    json!({"type": "view", "props": {"id": format!("card{index}"), "padding": 4, "onPress": true,
        "background": "#18181b", "hoverBackground": "#27272a"}, "children": [
        parts[0], parts[1], {"type": "view", "props": {"id": format!("dot{index}"), "width": 5,
        "height": 5, "background": "#22c55e"}, "children": []}]})
}

/// A bar with a field and how long its text is, a form with two, cards, and
/// a sheet of glass over a corner of the bar.
fn page() -> Value {
    let cards: Vec<Value> = (0..4).map(card).collect();
    json!({"type": "view", "props": {"id": "root", "fill": true, "padding": 7, "gap": 5}, "children": [
        {"type": "view", "props": {"id": "bar", "direction": "row", "gap": 6, "align": "center"},
         "children": [text("title", "fields"), field("query", "", 0), text("count", "0 chars"),
            button("one"), button("two")]},
        {"type": "view", "props": {"id": "form", "gap": 3, "padding": 2}, "children": [
            {"type": "view", "props": {"id": "line", "direction": "row"}, "children": [
                text("label", "Name"), field("name", "", 0)]},
            field("notes", "", 0)]},
        {"type": "view", "props": {"id": "cards", "direction": "row", "gap": 3}, "children": cards},
        {"type": "view", "props": {"id": "over", "absolute": true, "top": 4, "left": 110, "width": 40,
            "height": 9, "background": "#33445580"}, "children": []}]})
}

#[derive(Clone, Debug)]
pub(super) enum Act {
    Step(Step),
    Keys(&'static str),
    Compose(&'static str, &'static str),
    /// Nothing for a while: the caret blinks.
    Wait(u64),
    /// Press in a field and select to a place in it.
    Drag(Point<sumi::Pixels>, Point<sumi::Pixels>),
}

pub(super) const KEYS: [&str; 18] = [
    "a",
    "w",
    "space",
    "a",
    "b",
    "i",
    "m",
    "backspace",
    "left",
    "right",
    "home",
    "end",
    "shift-left",
    "shift-home",
    "ctrl-a",
    "ctrl-z",
    "ctrl-shift-z",
    "tab",
];

struct Pages<'a> {
    kept: Page<'a>,
    whole: Page<'a>,
    random: Random,
    revision: usize,
    /// The frames with a caret that fades.
    faded: usize,
}

impl Page<'_> {
    pub(super) fn act(&mut self, act: &Act) {
        match act {
            Act::Step(step) => {
                // A press, or a wheel, comes where the pointer is.
                if let Step::Down(at) | Step::Up(at) | Step::Wheel(at, _) = step {
                    self.step(&Step::Move(*at));
                }
                self.step(step);
            }
            Act::Keys(keys) => self.cx.simulate_keystrokes(keys),
            Act::Compose(id, text) => self.compose(id, text),
            Act::Wait(ms) => self
                .cx
                .executor()
                .advance_clock(std::time::Duration::from_millis(*ms)),
            Act::Drag(from, to) => {
                self.step(&Step::Move(*from));
                let modifiers = Modifiers::default();
                self.cx
                    .simulate_mouse_down(*from, MouseButton::Left, modifiers);
                self.settle();
                self.cx
                    .simulate_mouse_move(*to, MouseButton::Left, modifiers);
                self.settle();
                self.cx.simulate_mouse_up(*to, MouseButton::Left, modifiers);
            }
        }
        self.settle();
        // One at the right moves to its caret in the frame after.
        for _ in 0..4 {
            self.cx
                .update(|window, cx| window.run_next_frame_callbacks(cx));
            self.settle();
        }
    }

    /// As an input method composes in the field, if it has the keyboard.
    fn compose(&mut self, id: &str, text: &str) {
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            let Some(state) = view.read(cx).inputs.get(id) else {
                return;
            };
            if !state.focus.is_focused(window) {
                return;
            }
            let cell = std::rc::Rc::clone(&state.selection.drawn);
            let drawn = cell.borrow();
            let Some(drawn) = drawn.as_ref() else { return };
            let mut handler = FieldInput {
                view: view.clone(),
                id: id.to_owned(),
                multiline: id == "notes",
                on_change: true,
                drawn: drawn.field.clone(),
                text: drawn.display.text.clone(),
                layout: drawn.layout.clone(),
            };
            if text.is_empty() {
                handler.replace_text_in_range(None, "漢", window, cx);
            } else {
                handler.replace_and_mark_text_in_range(None, text, None, window, cx);
            }
        });
    }

    /// Which quad fades as the caret, and whether its next hold is waited for.
    pub(super) fn caret(&mut self) -> (Option<String>, bool) {
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            let is_waited_for = view.read(cx).caret_wake.is_set();
            (window.last_scene_fading_caret(), is_waited_for)
        })
    }

    pub(super) fn buffer(&mut self, id: &str) -> String {
        let view = self.view.clone();
        self.cx
            .update(|_, cx| view.read(cx).inputs[id].field.buffer.clone())
    }
}

impl<'a> Pages<'a> {
    fn open(
        cx: &'a mut TestAppContext,
        other: &'a mut TestAppContext,
        scale: f32,
        seed: u64,
    ) -> Self {
        let page = page().to_string();
        crate::tree::parse_tree(&page).expect("the page parses");
        let mut kept = Page::open_with(cx, &page, scale, false);
        let mut whole = Page::open_with(other, &page, scale, true);
        for page in [&mut kept, &mut whole] {
            page.cx.update(|window, _| window.activate_window());
            page.settle();
        }
        Self {
            kept,
            whole,
            random: Random(seed),
            revision: 0,
            faded: 0,
        }
    }

    fn in_field(&mut self) -> Point<sumi::Pixels> {
        let id = FIELDS[self.random.below(3)];
        let along = self.random.below(70) as f32;
        self.kept.on(id, along)
    }

    fn pick(&mut self) -> Act {
        match self.random.below(30) {
            0 | 1 => {
                let at = self.in_field();
                Act::Drag(at, at)
            }
            2 => Act::Drag(self.in_field(), self.in_field()),
            3 | 4 => {
                let (x, y) = (self.random.below(320), self.random.below(200));
                Act::Step(Step::Move(sumi::point(px(x as f32 + 0.5), px(y as f32))))
            }
            5 => {
                let at = self
                    .kept
                    .on(["one", "two", "card1"][self.random.below(3)], 0.0);
                Act::Step(Step::Down(at))
            }
            6 => {
                let at = self.kept.on("one", 0.0);
                Act::Step(Step::Up(at))
            }
            7 | 8 => Act::Compose(
                FIELDS[self.random.below(3)],
                ["n", "ni", "nihon", ""][self.random.below(4)],
            ),
            9..=11 => Act::Wait([40, 300, 520, 960, 1050, 1300][self.random.below(6)]),
            // What the driver answers a letter with: the count, and the text.
            12..=17 => {
                let typed = self.kept.buffer("query");
                let mut sets = vec![json!({"op": "set", "id": "count",
                    "node": text("count", &format!("{} chars", typed.len()))})];
                match self.random.below(6) {
                    0 => {
                        self.revision += 1;
                        let value = ["", "set by the driver, and long", "short"];
                        let id = FIELDS[self.random.below(3)];
                        let value = value[self.random.below(3)];
                        sets.push(
                            json!({"op": "set", "id": id, "node": field(id, value, self.revision)}),
                        );
                    }
                    1 => sets.push(
                        json!({"op": "set", "id": "bar", "node": {"type": "view", "props":
                        {"id": "bar", "direction": "row", "gap": 6, "align": "center",
                         "background": (["#111113", "#00000000"][self.random.below(2)])}}}),
                    ),
                    _ => {
                        let revision = self.revision;
                        sets.push(json!({"op": "set", "id": "query", "node": field("query", &typed, revision)}));
                    }
                }
                let sets: Vec<String> = sets.iter().map(Value::to_string).collect();
                Act::Step(Step::Patch(sets.join(",")))
            }
            _ => Act::Keys(KEYS[self.random.below(KEYS.len())]),
        }
    }

    fn agree(&mut self, what: &str) {
        let caret = self.kept.caret();
        assert_eq!(caret, self.whole.caret(), "{what}: the caret");
        let (mut one, mut other) = (self.kept.drawn(), self.whole.drawn());
        if let Some(fading) = &caret.0 {
            self.faded += 1;
            for line in [&mut one.0, &mut one.1, &mut other.0, &mut other.1]
                .into_iter()
                .flatten()
            {
                *line = without_fade(line, fading);
            }
        }
        assert_same(&one.0, &other.0, &format!("{what}: drawn"));
        assert_same(&one.1, &other.1, &format!("{what}: stacked"));
        assert_same(&one.2, &other.2, &format!("{what}: laid out"));
        assert_same(
            &self.kept.heard(),
            &self.whole.heard(),
            &format!("{what}: heard"),
        );
    }
}

/// How far a caret has faded is of the moment it is shown, not drawn.
pub(super) fn without_fade(line: &str, fading: &str) -> String {
    let ink = "background: Solid(Hsla {";
    let parts = line.split(fading).collect::<Vec<_>>();
    let (first, rest) = parts.split_first().expect("a split has a part");
    let faded = rest.iter().map(|part| {
        let ink = part
            .find(ink)
            .and_then(|at| Some((at, at + part[at..].find("})")?)));
        match ink {
            Some((from, to)) => format!("{fading}{}fading{}", &part[..from], &part[to..]),
            None => format!("{fading}{part}"),
        }
    });
    std::iter::once((*first).to_owned()).chain(faded).collect()
}

fn agree_at(cx: &mut TestAppContext, scale: f32, seed: u64, steps: usize) -> usize {
    // Of an app of its own: each window is the active one, on its own clock.
    let mut other = TestAppContext::single();
    let mut pages = Pages::open(cx, &mut other, scale, seed);
    let mut read = KeptAcross::default();
    over::take_drawn_over();
    for turn in 0..steps {
        let act = pages.pick();
        pages.kept.act(&act);
        pages.whole.act(&act);
        let what = format!("scale {scale}, seed {seed}, step {turn}: {act:?}");
        pages.agree(&what);
        let view = pages.kept.view.clone();
        let wrong = pages
            .kept
            .cx
            .update(|_, cx| read.wrong_after(view.read(cx)));
        assert_eq!(wrong, 0, "{what}: read by a screen reader");
    }
    let drawn_over = over::take_drawn_over();
    assert!(drawn_over > steps / 3, "scale {scale}: only {drawn_over}");
    pages.faded
}

#[sumi::test]
fn a_field_drawn_over_the_last_frame_is_a_whole_frames(cx: &mut TestAppContext) {
    let _blink = BLINK_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _reduce = REDUCE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut faded = 0;
    for (scale, seed) in [(1.0, 5), (1.0, 15), (1.25, 7), (1.5, 9), (2.0, 13)] {
        faded += agree_at(cx, scale, seed, 250);
    }
    assert!(faded > 0, "a caret fades");
}

/// A letter, and the driver's answer to it, are each one frame that builds
/// the bar alone, however long the text gets.
#[sumi::test]
fn a_letter_draws_the_view_around_its_field_alone(cx: &mut TestAppContext) {
    let mut page = Page::open_with(cx, &page().to_string(), 1.5, false);
    let at = page.on("query", 0.0);
    page.act(&Act::Drag(at, at));
    page.act(&Act::Keys("a"));
    over::take_drawn_over();
    for letters in 2..40 {
        super::take_counts();
        page.act(&Act::Keys("w"));
        page.patch(
            &json!({"op": "set", "id": "count", "node": text("count", &format!("{letters} chars"))})
                .to_string(),
        );
        assert_eq!(over::take_drawn_over(), 2, "letter {letters}");
        assert_eq!(super::take_counts().built, 2);
    }
    let view = page.view.clone();
    let drawn = page.cx.update(|_, cx| {
        let view = view.read(cx);
        let Some(NodeSpec::Input { .. }) = view.tree.find("query") else {
            panic!("the field is in the tree");
        };
        view.inputs["query"].scroll.get()
    });
    assert!(drawn > 0.0, "the text is followed to its end");
}
