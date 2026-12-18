//! A field's caret drawn through the host's own `RootView` on sumi's test
//! platform: it fades on the display's frames and holds on one timer,
//! stays shown while keys come in, rests after about 10 s, goes when the
//! window is not the active one or text is selected, and is steady with the
//! host's blink off. The only drawn test that turns the blink off (it is the
//! host's, shared by every test).

use std::sync::mpsc;
use std::time::Duration;

use sumi::{px, size, Entity, TestAppContext, VisualTestContext};

use super::blink::{set_caret_blink, BLINK_TEST_LOCK};
use crate::events::EventSender;
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

const FIELD: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"name","value":"hi","autofocus":true,"color":"#202020"}}]}"##;

/// Whether a rebuild or a timer is pending. Fades run during presentation.
#[derive(Debug, PartialEq)]
struct Asks {
    frame: bool,
    timer: bool,
}

/// Draw what the window waits for; the caret's alpha in it (`None`: not
/// drawn) and what it asks for next.
fn draw(view: &Entity<RootView>, cx: &mut VisualTestContext) -> (Option<f32>, Asks) {
    cx.run_until_parked();
    let scene = cx.update(|window, cx| {
        window.run_next_frame_callbacks(cx);
        window.refresh();
        window.draw(cx).clear(cx);
        window.last_scene_drawn()
    });
    let frame = cx.update(|window, _| window.frame_pending());
    let timer = view.read_with(cx, |view, _| view.caret_timer.is_some());
    (caret_alpha(&scene), Asks { frame, timer })
}

/// The caret is the only quad in the field's ink (`#202020`): its alpha.
fn caret_alpha(scene: &[String]) -> Option<f32> {
    let quad = scene
        .iter()
        .find(|line| line.starts_with("Quad") && line.contains("l: 0.1254"))?;
    let alpha = quad
        .split("background: Solid(Hsla {")
        .nth(1)?
        .split("a: ")
        .nth(1)?
        .split([' ', '}', ','])
        .next()?;
    alpha.parse().ok()
}

fn advance(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
}

#[sumi::test]
fn the_caret_blinks_rests_and_goes_with_the_keyboard(cx: &mut TestAppContext) {
    let _blink = BLINK_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _reduce = crate::pulse::REDUCE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = crate::pulse::set_reduce_motion(false);
    let _ = set_caret_blink(true);
    let tree = parse_tree(FIELD).expect("the field parses");
    let (tx, _rx) = mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, events, layout, cx)
    });
    cx.simulate_resize(size(px(200.0), px(60.0)));
    cx.update(|window, _| window.activate_window());
    let focus = crate::focus::FocusCommand::Focus {
        id: "name".to_owned(),
        visible: None,
    };
    cx.update(|window, cx| view.update(cx, |view, cx| view.focus_command(focus, window, cx)));
    draw(&view, cx);

    // Focused: shown and steady, one timer, no frames.
    let (alpha, asks) = draw(&view, cx);
    assert_eq!(alpha, Some(1.0));
    assert_eq!(
        asks,
        Asks {
            frame: false,
            timer: true
        }
    );
    // 500 ms steady and 40% of a cycle shown: the fade runs without asking for another draw.
    advance(cx, 1000);
    let (alpha, asks) = draw(&view, cx);
    assert!(alpha.is_some_and(|alpha| alpha > 0.9), "{alpha:?}");
    assert_eq!(
        asks,
        Asks {
            frame: false,
            timer: true
        }
    );
    advance(cx, 125);
    let (alpha, _) = draw(&view, cx);
    assert!(
        alpha.is_some_and(|alpha| (alpha - 0.5).abs() < 0.05),
        "{alpha:?}"
    );
    // Hidden: nothing drawn, one timer to the fade in.
    advance(cx, 200);
    assert_eq!(
        draw(&view, cx),
        (
            None,
            Asks {
                frame: false,
                timer: true
            }
        )
    );

    // A letter: shown at once, steady again.
    cx.simulate_keystrokes("a");
    assert_eq!(
        draw(&view, cx),
        (
            Some(1.0),
            Asks {
                frame: false,
                timer: true
            }
        )
    );
    advance(cx, 400);
    assert_eq!(draw(&view, cx).0, Some(1.0), "still steady 400 ms after");

    // About 10 s with nothing: it rests, shown, and asks for nothing.
    for _ in 0..120 {
        advance(cx, 100);
        draw(&view, cx);
    }
    assert_eq!(
        draw(&view, cx),
        (
            Some(1.0),
            Asks {
                frame: false,
                timer: false
            }
        )
    );

    // Text selected: the wash says where you are, no caret.
    view.update(cx, |view, _| {
        let field = &mut view.inputs.get_mut("name").expect("the field").field;
        field.anchor = Some(0);
    });
    assert_eq!(
        draw(&view, cx),
        (
            None,
            Asks {
                frame: false,
                timer: false
            }
        )
    );
    view.update(cx, |view, _| {
        view.inputs.get_mut("name").expect("the field").field.anchor = None;
    });
    assert_eq!(draw(&view, cx).0, Some(1.0));

    // The window is not the active one: no caret, nothing asked for. Back:
    // shown, from the start.
    cx.deactivate_window();
    assert_eq!(
        draw(&view, cx),
        (
            None,
            Asks {
                frame: false,
                timer: false
            }
        )
    );
    cx.update(|window, _| window.activate_window());
    assert_eq!(
        draw(&view, cx),
        (
            Some(1.0),
            Asks {
                frame: false,
                timer: true
            }
        )
    );

    // The blink off: steady, nothing asked for, however long.
    assert!(set_caret_blink(false));
    advance(cx, 1300);
    assert_eq!(
        draw(&view, cx),
        (
            Some(1.0),
            Asks {
                frame: false,
                timer: false
            }
        )
    );
    assert!(set_caret_blink(true));
}
