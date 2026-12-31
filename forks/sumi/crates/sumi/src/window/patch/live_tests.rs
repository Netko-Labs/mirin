//! What takes keys and text, drawn over the last frame alone.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use crate::{
    App, AppContext as _, Bounds, Context, Empty, Entity, FocusHandle, InputHandler,
    InteractiveElement as _, IntoElement, ParentElement as _, PatchFrame, Pixels, Point, Render,
    Styled as _, TestAppContext, UTF16Selection, VisualTestContext, Window, canvas, div, fill,
    point, px, retained, rgb, size,
};

/// The text input of one drawing: what it was drawn with, not what is now.
struct Heard {
    text: String,
    bounds: Bounds<Pixels>,
}

impl InputHandler for Heard {
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut App,
    ) -> Option<UTF16Selection> {
        None
    }
    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        None
    }
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        Some(self.text.clone())
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut App) {}
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<Bounds<Pixels>> {
        Some(self.bounds)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }
}

/// A line that types its keys, between a heading and something over it.
struct Page {
    line: Rc<RefCell<String>>,
    focus: FocusHandle,
    kept: Entity<Empty>,
    renders: Rc<Cell<usize>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        let (line, focus, kept) = (self.line.clone(), self.focus.clone(), self.kept.clone());
        let id = kept.entity_id();
        let line = retained("line", id, 0, move |_: &mut Window, _: &mut App| {
            let text = line.borrow().clone();
            let (typed, kept, input) = (line.clone(), kept.clone(), focus.clone());
            let heard = text.clone();
            div()
                .id("line")
                .track_focus(&focus)
                .on_key_down(move |event, _, cx| {
                    typed.borrow_mut().push_str(&event.keystroke.key);
                    kept.update(cx, |_, cx| cx.notify());
                })
                .flex()
                .w(px(200.0))
                .h(px(20.0))
                .bg(rgb(0x111111))
                .child(canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let (text, line) = (heard, bounds.origin);
                        for at in 0..text.len() {
                            let at = line + point(px(3.0 * at as f32), px(0.0));
                            let letter = Bounds::new(at, size(px(2.0), px(9.0)));
                            window.paint_quad(fill(letter, rgb(0xff0000)));
                        }
                        window.handle_input(&input, Heard { text, bounds }, cx);
                    },
                ))
                .into_any_element()
        })
        .patchable(true)
        .live(true);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().h(px(10.0)).bg(rgb(0x222222)))
            .child(line)
            .child(div().absolute().size(px(30.0)).bg(rgb(0x00ff00)))
    }
}

fn heard(cx: &mut VisualTestContext) -> String {
    let taken = cx.update(|window, _| window.platform_window.take_input_handler());
    let mut handler = taken.expect("the platform has an input handler");
    let text = handler.text_for_range(0..100, &mut None);
    cx.update(|window, _| window.platform_window.set_input_handler(handler));
    text.expect("it has a text")
}

#[test]
fn each_letter_replaces_the_text_input_of_the_drawing_before() {
    let mut cx = TestAppContext::single();
    let (line, renders) = (
        Rc::<RefCell<String>>::default(),
        Rc::<Cell<usize>>::default(),
    );
    let page = (line.clone(), renders.clone());
    let (page, cx) = cx.add_window_view(move |_, cx| Page {
        line: page.0,
        focus: cx.focus_handle(),
        kept: cx.new(|_| Empty),
        renders: page.1,
    });
    let drawn_over = Rc::<Cell<usize>>::default();
    let count = drawn_over.clone();
    cx.update(|window, cx| {
        window.on_patch_frame(move |frame, _, _| {
            count.set(count.get() + usize::from(matches!(frame, PatchFrame::Drawn(_))));
        });
        let focus = page.read(cx).focus.clone();
        focus.focus(window, cx);
        window.refresh();
    });
    cx.run_until_parked();
    assert_eq!(heard(cx), "");

    let quads =
        |cx: &mut VisualTestContext| cx.update(|window, _| window.rendered_frame.scene.quads.len());
    // The first key takes the window from the pointer: a frame of its own.
    cx.simulate_keystrokes("escape");
    line.borrow_mut().clear();
    cx.update(|window, _| window.refresh());
    let empty = quads(cx);
    let whole = renders.get();
    drawn_over.set(0);
    // More than the room left behind a drawing for the next: one in between
    // is a whole frame.
    for letters in 1..=40 {
        cx.simulate_keystrokes("a");
        assert_eq!(
            *line.borrow(),
            "a".repeat(letters),
            "each key is heard once"
        );
        assert_eq!(heard(cx), *line.borrow());
        assert_eq!(quads(cx), empty + letters);
        assert!(cx.update(|window, cx| page.read(cx).focus.is_focused(window)));
    }
    let whole = renders.get() - whole;
    assert_eq!(drawn_over.get() + whole, 40, "a letter is one frame");
    assert!(whole < 5, "{whole} letters drew the page");
}
