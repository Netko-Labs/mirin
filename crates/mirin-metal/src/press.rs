//! Which view a press goes to: the innermost one that handles it. A left
//! press fires `onPress` on the deepest view under the pointer that has one,
//! and only there; `onPointer` captures for the deepest view with it; a
//! right press fires the deepest `onContextMenu`. Ancestors with the same
//! handler stay quiet, as on the web when every handled press calls
//! `stopPropagation`, and so do views a sibling is drawn over (an event
//! block over a time slot). Hover is not claimed: every view under the
//! pointer is hovered, as in CSS.
//!
//! GPUI runs mouse listeners in reverse paint order (children paint after
//! their parents, later siblings over earlier ones), so the first view to
//! claim a press during its dispatch is the innermost, topmost one. The
//! claims reset in the capture phase of each press (`pointer.rs`), before any
//! view's listener runs. Views behind an `occlude` view never hear it.
//!
//! Two opt-in ways a press reaches past where it went down, for menus:
//!
//! - `pressOnRelease`: a button let go over the view presses it though the
//!   press began elsewhere (hold the right button on a page, move onto the
//!   menu's row it opened, let go). Only once the pointer is
//!   [`RELEASE_TRAVEL`] from where the press began, so a plain click that
//!   opens a menu under the pointer never chooses the row it lands on.
//! - `passRightPress`: an overlay's outside that closes on a right press
//!   hands the press on to what is under it ([`PassedPress`]): the app
//!   closes the overlay in its `contextmenu` handler, and when a tree
//!   without the view comes, it is drawn at once and the press is sent
//!   again where it went down (and let go, if it was meanwhile;
//!   `pointer::pass_on`). One right press closes a menu and opens the next
//!   one there, a page's included.

use std::time::{Duration, Instant};

use sumi::{Modifiers, MouseButton, Pixels, Point};

/// How far from where a press began the pointer must be let go for a
/// `pressOnRelease` view to be pressed (the drag threshold, `drag.rs`).
pub(crate) const RELEASE_TRAVEL: f32 = 6.0;

/// How long a `passRightPress` press waits for its view to leave the tree
/// before it is dropped (an app that kept the overlay open).
pub(crate) const PASS_WAIT: Duration = Duration::from_millis(750);

/// Each pair of presses in a multi-click sequence performs one title-bar action.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DragAction {
    Move,
    DoubleClick,
}

/// The views that took the current presses, by handler.
#[derive(Debug, Default)]
pub(crate) struct Claims {
    /// The `onPress` view the current left press belongs to.
    press: Option<String>,
    /// The `onPointer` view capturing the current left press.
    pointer: Option<String>,
    /// A text field or an inner drag region already handled this press.
    drag_blocked: bool,
    /// The `onContextMenu` view the current right press belongs to.
    menu: Option<String>,
    /// The `pressOnRelease` view the current release belongs to.
    release: Option<String>,
    /// Where the current left and right presses went down.
    left_at: Option<Point<Pixels>>,
    right_at: Option<Point<Pixels>>,
}

impl Claims {
    /// A left press begins: nobody has it yet.
    pub(crate) fn begin_left(&mut self) {
        self.press = None;
        self.pointer = None;
        self.drag_blocked = false;
    }

    /// A right press begins: nobody has it yet.
    pub(crate) fn begin_right(&mut self) {
        self.menu = None;
    }

    /// A button went down at `at` (before any view hears it).
    pub(crate) fn pressed_at(&mut self, button: MouseButton, at: Point<Pixels>) {
        match button {
            MouseButton::Left => self.left_at = Some(at),
            MouseButton::Right => self.right_at = Some(at),
            _ => {}
        }
    }

    /// A button is let go: no view has the release yet.
    pub(crate) fn begin_release(&mut self) {
        self.release = None;
    }

    /// A `pressOnRelease` view heard `button` let go over it at `at`. True
    /// when that presses it: it is the innermost such view under the
    /// pointer, the press began at least [`RELEASE_TRAVEL`] away, and it is
    /// not a left press of its own (that one is its click).
    pub(crate) fn release_presses(
        &mut self,
        id: &str,
        button: MouseButton,
        at: Point<Pixels>,
    ) -> bool {
        if !claim(&mut self.release, id) {
            return false;
        }
        let began = match button {
            MouseButton::Left if self.owns_press(id) => return false,
            MouseButton::Left => self.left_at,
            MouseButton::Right => self.right_at,
            _ => None,
        };
        began.is_some_and(|began| {
            let (dx, dy) = (f32::from(at.x - began.x), f32::from(at.y - began.y));
            dx.hypot(dy) >= RELEASE_TRAVEL
        })
    }

    /// An `onPress` view heard the left button go down over it. True when the
    /// press is its own: it is the first (innermost) to ask, or asked before.
    pub(crate) fn claim_press(&mut self, id: &str) -> bool {
        claim(&mut self.press, id)
    }

    /// Whether the current left press belongs to `id` (its click may fire).
    pub(crate) fn owns_press(&self, id: &str) -> bool {
        self.press.as_deref() == Some(id)
    }

    /// An `onPointer` view heard the left button go down over it. True when
    /// it is the one to capture the press.
    pub(crate) fn claim_pointer(&mut self, id: &str) -> bool {
        claim(&mut self.pointer, id)
    }

    pub(crate) fn prevent_window_drag(&mut self) {
        self.drag_blocked = true;
    }

    /// Only the first eligible region may act. A second zoom would undo the first.
    pub(crate) fn claim_drag_region(&mut self, clicks: usize) -> Option<DragAction> {
        if self.drag_blocked || self.press.is_some() || self.pointer.is_some() {
            return None;
        }
        self.prevent_window_drag();
        Some(if clicks >= 2 && clicks.is_multiple_of(2) {
            DragAction::DoubleClick
        } else {
            DragAction::Move
        })
    }

    /// An `onContextMenu` view heard the right button go down over it. True
    /// when the menu is its to open.
    pub(crate) fn claim_menu(&mut self, id: &str) -> bool {
        claim(&mut self.menu, id)
    }
}

/// A right press a `passRightPress` view took, waiting for the view to go
/// so it can be sent on to what is under it.
#[derive(Debug, Clone)]
pub(crate) struct PassedPress {
    /// The view that took it.
    pub(crate) node: String,
    pub(crate) position: Point<Pixels>,
    pub(crate) modifiers: Modifiers,
    pub(crate) click_count: usize,
    /// Where and with what the button was let go, if it was.
    pub(crate) released: Option<(Point<Pixels>, Modifiers)>,
    pub(crate) at: Instant,
}

/// What to do with a waiting press as a new tree comes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PassNext {
    /// Its view is still there: wait.
    Wait,
    /// Its view is gone: send it on.
    Send,
    /// Its view stayed too long: drop it.
    Drop,
}

impl PassedPress {
    /// What to do now that the tree does (`present`) or doesn't hold its
    /// view. Past [`PASS_WAIT`] it is dropped either way: a press sent on
    /// long after it was made is not the one the person made.
    pub(crate) fn next(&self, present: bool, now: Instant) -> PassNext {
        if now.duration_since(self.at) > PASS_WAIT {
            PassNext::Drop
        } else if present {
            PassNext::Wait
        } else {
            PassNext::Send
        }
    }

    /// The input that sends it on: the pointer where it went down, the
    /// press, its release if it came meanwhile, and the pointer back to
    /// `now_at`, where it is now.
    pub(crate) fn replay(&self, now_at: Point<Pixels>) -> Vec<sumi::PlatformInput> {
        use sumi::{MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
        let mut input = vec![
            PlatformInput::MouseMove(MouseMoveEvent {
                position: self.position,
                pressed_button: None,
                modifiers: self.modifiers,
            }),
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position: self.position,
                modifiers: self.modifiers,
                click_count: self.click_count,
                first_mouse: false,
            }),
        ];
        let mut last = self.position;
        if let Some((position, modifiers)) = self.released {
            if position != last {
                input.push(PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: Some(MouseButton::Right),
                    modifiers,
                }));
            }
            input.push(PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Right,
                position,
                modifiers,
                click_count: self.click_count,
            }));
            last = position;
        }
        if now_at != last {
            input.push(PlatformInput::MouseMove(MouseMoveEvent {
                position: now_at,
                pressed_button: self.released.is_none().then_some(MouseButton::Right),
                modifiers: self.modifiers,
            }));
        }
        input
    }
}

fn claim(slot: &mut Option<String>, id: &str) -> bool {
    match slot {
        Some(owner) => owner == id,
        None => {
            *slot = Some(id.to_string());
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sumi::{point, px, Modifiers, MouseButton};

    use super::{Claims, DragAction, PassNext, PassedPress, PASS_WAIT, RELEASE_TRAVEL};

    #[test]
    fn nested_drag_regions_handle_each_press_once() {
        let mut claims = Claims::default();
        for clicks in 1..=4 {
            claims.begin_left();
            let expected = if clicks == 2 || clicks == 4 {
                DragAction::DoubleClick
            } else {
                DragAction::Move
            };
            assert_eq!(claims.claim_drag_region(clicks), Some(expected));
            assert_eq!(claims.claim_drag_region(clicks), None);
        }
    }

    #[test]
    fn controls_inside_a_drag_region_keep_double_clicks() {
        let mut claims = Claims::default();
        claims.begin_left();
        claims.claim_press("button");
        assert_eq!(claims.claim_drag_region(2), None);
        claims.begin_left();
        claims.claim_pointer("slider");
        assert_eq!(claims.claim_drag_region(2), None);
        claims.begin_left();
        claims.prevent_window_drag();
        assert_eq!(claims.claim_drag_region(2), None);
    }

    #[test]
    fn the_innermost_pressable_takes_the_press() {
        let mut claims = Claims::default();
        claims.begin_left();
        // Deepest first: the checkbox, then the row it sits in.
        assert!(claims.claim_press("checkbox"));
        assert!(!claims.claim_press("row"));
        assert!(claims.owns_press("checkbox"));
        assert!(!claims.owns_press("row"));
    }

    #[test]
    fn each_press_starts_unclaimed() {
        let mut claims = Claims::default();
        claims.begin_left();
        assert!(claims.claim_press("checkbox"));
        // The next press lands on the row only.
        claims.begin_left();
        assert!(!claims.owns_press("checkbox"));
        assert!(claims.claim_press("row"));
        assert!(claims.owns_press("row"));
    }

    #[test]
    fn asking_again_keeps_the_claim() {
        let mut claims = Claims::default();
        claims.begin_left();
        assert!(claims.claim_press("button"));
        assert!(claims.claim_press("button"));
    }

    fn passed(released: Option<(f32, f32)>) -> PassedPress {
        PassedPress {
            node: "outside".into(),
            position: point(px(10.0), px(20.0)),
            modifiers: Modifiers::default(),
            click_count: 1,
            released: released.map(|(x, y)| (point(px(x), px(y)), Modifiers::default())),
            at: Instant::now(),
        }
    }

    #[test]
    fn a_passed_press_waits_for_its_view_and_no_longer_than_it_may() {
        let press = passed(None);
        assert_eq!(press.next(true, press.at), PassNext::Wait);
        assert_eq!(press.next(false, press.at), PassNext::Send);
        // Too late, whether its view went or not.
        let late = press.at + PASS_WAIT + Duration::from_millis(1);
        assert_eq!(press.next(true, late), PassNext::Drop);
        assert_eq!(press.next(false, late), PassNext::Drop);
    }

    #[test]
    fn a_passed_press_is_sent_where_it_was_made_with_its_release() {
        use sumi::PlatformInput;
        let kinds = |input: Vec<PlatformInput>| {
            input
                .into_iter()
                .map(|event| match event {
                    PlatformInput::MouseMove(m) => {
                        ("move", f32::from(m.position.x), m.pressed_button.is_some())
                    }
                    PlatformInput::MouseDown(d) => ("down", f32::from(d.position.x), true),
                    PlatformInput::MouseUp(u) => ("up", f32::from(u.position.x), false),
                    _ => ("other", 0.0, false),
                })
                .collect::<Vec<_>>()
        };
        // Still held: down where it was made, then the pointer back where it is, held.
        assert_eq!(
            kinds(passed(None).replay(point(px(40.0), px(20.0)))),
            [
                ("move", 10.0, false),
                ("down", 10.0, true),
                ("move", 40.0, true)
            ]
        );
        // Let go meanwhile, where the pointer still is: down, then up there.
        assert_eq!(
            kinds(passed(Some((30.0, 20.0))).replay(point(px(30.0), px(20.0)))),
            [
                ("move", 10.0, false),
                ("down", 10.0, true),
                ("move", 30.0, true),
                ("up", 30.0, false)
            ]
        );
    }

    #[test]
    fn a_release_far_enough_from_its_press_presses_the_innermost_view() {
        let mut claims = Claims::default();
        claims.pressed_at(MouseButton::Right, point(px(0.0), px(0.0)));
        claims.begin_release();
        // Hardly moved: nothing.
        assert!(!claims.release_presses("row", MouseButton::Right, point(px(3.0), px(4.0))));
        claims.begin_release();
        assert!(claims.release_presses(
            "row",
            MouseButton::Right,
            point(px(0.0), px(RELEASE_TRAVEL))
        ));
        // The menu around it does not.
        assert!(!claims.release_presses(
            "menu",
            MouseButton::Right,
            point(px(0.0), px(RELEASE_TRAVEL))
        ));
        // A left press of its own is its click.
        claims.begin_left();
        claims.pressed_at(MouseButton::Left, point(px(0.0), px(0.0)));
        assert!(claims.claim_press("row"));
        claims.begin_release();
        assert!(!claims.release_presses("row", MouseButton::Left, point(px(50.0), px(0.0))));
        claims.begin_release();
        assert!(claims.release_presses("other", MouseButton::Left, point(px(50.0), px(0.0))));
    }

    #[test]
    fn press_pointer_and_menu_are_claimed_apart() {
        let mut claims = Claims::default();
        claims.begin_left();
        claims.begin_right();
        // A slider (onPointer) inside a pressable card: each takes its own.
        assert!(claims.claim_pointer("slider"));
        assert!(claims.claim_press("card"));
        assert!(!claims.claim_pointer("panel"));
        // Right presses are separate: the icon's menu, not the bar's.
        assert!(claims.claim_menu("icon"));
        assert!(!claims.claim_menu("bar"));
        // A new left press leaves the menu's claim alone, and the reverse.
        claims.begin_left();
        assert!(!claims.claim_menu("bar"));
        claims.begin_right();
        assert!(claims.claim_menu("bar"));
        assert!(!claims.owns_press("card"));
    }
}

#[cfg(test)]
mod gpui_tests;
