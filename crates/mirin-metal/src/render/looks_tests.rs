//! A view's pressed and hovered looks, and a text's hover color, drawn by
//! the host's own `RootView` on sumi's test platform, inside a retained
//! subtree: each state shows as the pointer moves, goes down and comes up,
//! and goes again, though the subtree is otherwise kept (`retain.rs`).

use sumi::{
    point, px, size, Entity, Hsla, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext,
};

use crate::events::EventSender;
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

/// A card worth keeping (four nodes, nothing of the renderer's own), with
/// a look for each state, and a field beside it so the root is not kept.
/// Its text is underlined: the test platform draws no glyphs, and an
/// underline is drawn in the text's color.
const CARD: &str = r##"{"type":"view","props":{"id":"root","fill":true,"padding":20,"gap":10},"children":[
  {"type":"input","props":{"id":"query","value":""}},
  {"type":"view","props":{"id":"card","width":200,"height":60,"padding":8,"borderWidth":1,
    "background":"#202020","borderColor":"#404040","onPress":true,
    "pressedBackground":"#ff0000","hoverBorderColor":"#0000ff","pressedBorderColor":"#ffff00"},"children":[
    {"type":"view","props":{"id":"head","direction":"row"},"children":[
      {"type":"text","props":{"id":"t1","color":"#808080","hoverColor":"#00ff00","underline":true},"children":["Open"]}]},
    {"type":"text","props":{"id":"t2","color":"#808080"},"children":["plain"]}]}]}"##;

fn open(cx: &mut TestAppContext) -> (Entity<RootView>, &mut VisualTestContext) {
    let tree = parse_tree(CARD).expect("the card parses");
    let (tx, _rx) = std::sync::mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, events, layout, cx)
    });
    cx.simulate_resize(size(px(400.0), px(200.0)));
    cx.run_until_parked();
    draw(cx);
    (view, cx)
}

/// Draws a frame as the platform would ask for one (nothing refreshed by
/// hand: what a state changed must have asked for it) and says what it drew.
fn draw(cx: &mut VisualTestContext) -> Vec<String> {
    cx.run_until_parked();
    cx.update(|window, cx| {
        if window.is_dirty() {
            window.draw(cx).clear(cx);
        }
        window.last_scene_drawn()
    })
}

fn shows(drawn: &[String], color: u32) -> bool {
    let hsla = format!("{:?}", Hsla::from(sumi::rgba(color)));
    drawn.iter().any(|line| line.contains(&hsla))
}

fn centre(view: &Entity<RootView>, cx: &mut VisualTestContext, id: &str) -> Point<Pixels> {
    let bounds = cx
        .update(|_, cx| view.read(cx).layout.node(id))
        .expect("the node was painted");
    point(
        px(bounds.x + bounds.width / 2.0),
        px(bounds.y + bounds.height / 2.0),
    )
}

#[sumi::test]
fn pressed_and_hovered_looks_follow_the_pointer_in_a_kept_subtree(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let retaining = std::env::var("MIRIN_METAL_RETAIN").map_or(true, |value| value != "0");
    assert_eq!(
        cx.update(|_, cx| {
            let view = view.read(cx);
            view.boundaries.group("card", &view.tree).is_some()
        }),
        retaining,
        "the card is a retained subtree (unless MIRIN_METAL_RETAIN=0)"
    );
    let (red, green, blue, yellow) = (0xff00_00ff, 0x00ff_00ff, 0x0000_ffff, 0xffff_00ff);
    let first = draw(cx);
    assert!(!shows(&first, red) && !shows(&first, green) && !shows(&first, blue));

    // Outside the head: the card is hovered, the text's own view isn't.
    let card = centre(&view, cx, "card") + point(px(0.0), px(26.0));
    cx.simulate_mouse_move(card, None, Modifiers::default());
    let card_only = draw(cx);
    assert!(shows(&card_only, blue), "the hovered border");
    assert!(
        !shows(&card_only, green),
        "the text follows its nearest view with an id"
    );

    let at = centre(&view, cx, "head");
    cx.simulate_mouse_move(at, None, Modifiers::default());
    let hovered = draw(cx);
    assert!(shows(&hovered, blue), "the hovered border");
    assert!(
        shows(&hovered, green),
        "the text's hover color, with its view hovered"
    );
    assert!(!shows(&hovered, red), "not pressed yet");

    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    let pressed = draw(cx);
    assert!(shows(&pressed, red), "the pressed background");
    assert!(
        shows(&pressed, yellow),
        "the pressed border wins over the hovered one"
    );
    assert!(shows(&pressed, green));

    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    let released = draw(cx);
    assert!(
        !shows(&released, red) && !shows(&released, yellow),
        "released"
    );
    assert!(shows(&released, blue), "still hovered");

    cx.simulate_mouse_move(point(px(390.0), px(190.0)), None, Modifiers::default());
    let left = draw(cx);
    assert!(
        !shows(&left, blue) && !shows(&left, green),
        "the pointer left"
    );
    assert_eq!(left, first, "as it was before the pointer came");
}

#[sumi::test]
fn a_text_without_an_id_or_a_view_without_one_keeps_its_color(cx: &mut TestAppContext) {
    let tree = parse_tree(
        r##"{"type":"view","props":{"id":"root","fill":true},"children":[
          {"type":"view","props":{"id":"row","height":40,"onPress":true},"children":[
            {"type":"text","props":{"color":"#808080","hoverColor":"#00ff00"},"children":["no id"]}]}]}"##,
    )
    .expect("parses");
    let (tx, _rx) = std::sync::mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, events, layout, cx)
    });
    cx.simulate_resize(size(px(200.0), px(100.0)));
    draw(cx);
    let at = centre(&view, cx, "row");
    cx.simulate_mouse_move(at, None, Modifiers::default());
    assert!(!shows(&draw(cx), 0x00ff_00ff));
}
