//! mirin: a window's glass on Wayland. The panes its elements painted in a
//! frame (`Scene::glass`) are sent just before that frame is presented, so
//! the commit that shows the frame carries them too: the blur region
//! (`ext-background-effect-v1`, the union of the panes with their corners cut
//! in steps) and, for each pane, its exact radius and material level
//! (Dashi's `dashi_glass_v1`, `dashi.rs`; the XML is dashi-comp's,
//! `crates/dashi-comp/protocols/`). A panel that grows never shows glass a
//! frame behind its content. A pane something clips (a list scrolled past
//! it) is sent whole and cut to what shows (`cut_pane`, version 3), so the
//! compositor cuts it straight there instead of rounding the part that shows
//! as a pane of its own (which read as a squashed card); an older Dashi gets
//! the part that shows, as before. A pane painted untinted (an app that tints
//! its own glass) is sent with `untint_pane` (version 5); an older Dashi
//! tints it, as before.
//!
//! The protocol's rules are kept on this side, since breaking one ends the
//! connection ([`PaneSender`]): a cut or an untint goes only right after the
//! add_pane of its pane, at most 16 panes go between two commits, and a list
//! that was never committed is not added to. A window never sends `clear`:
//! Dashi's builds with version 5 shipped `untint_pane` at its opcode (3) and
//! read a `clear` as an `untint_pane`, a protocol error (Toasti's window
//! closed, 2026-12-11). Its glass object is destroyed instead (opcode 0 in
//! every version), which empties the list the same way, and a new one is
//! made when panes come back.
//!
//! Panes are sent only where both protocols are and the compositor says it
//! blurs; otherwise nothing is bound or sent. The app leaves its fills out
//! (`Window::is_glass_available`) only once the compositor said it draws this
//! surface's panes (`drawing`): until then, and when the person turned glass
//! off for the app, it paints them. Nothing is sent while the panes stay the
//! same: the compositor keeps double-buffered state until it is set again.

use sumi::{Bounds, Corners, GlassMaterial, GlassPane, Pixels, Size, point, px, size};
use wayland_client::WEnum;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::Capability;
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;

use super::client::Globals;
use super::dashi::GlassPanes;
use super::window::add_rounded_rect;

/// The most panes a commit may carry, and the largest radius, as the
/// protocol says (more is a protocol error).
const MOST_PANES: usize = 16;
const MOST_RADIUS: i32 = 512;

/// A pane as `dashi_glass_v1.add_pane` sends it: whole surface-local
/// logical pixels, its radius held to half its shorter side; and what of it
/// shows (`cut_pane`), when that is less than all of it; and whether it
/// wears its level's tint (`untint_pane` when not).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WirePane {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) radius: u32,
    /// The protocol's `level` enum's value.
    pub(super) level: u32,
    pub(super) cut: Option<Bounds<i32>>,
    pub(super) tinted: bool,
}

impl WirePane {
    fn bounds(&self) -> Bounds<i32> {
        Bounds::new(point(self.x, self.y), size(self.width, self.height))
    }
}

/// `bounds` in whole pixels, each edge rounded to the nearest (so two panes
/// that touch still touch and never overlap).
fn whole(bounds: Bounds<Pixels>) -> Bounds<i32> {
    let edge = |value: Pixels| f32::from(value).round() as i32;
    let (left, top) = (edge(bounds.left()), edge(bounds.top()));
    let (right, bottom) = (edge(bounds.right()), edge(bounds.bottom()));
    Bounds::new(point(left, top), size(right - left, bottom - top))
}

/// `a` and `b`'s overlap; none when they don't.
fn overlap(a: Bounds<i32>, b: Bounds<i32>) -> Option<Bounds<i32>> {
    let (left, top) = (a.origin.x.max(b.origin.x), a.origin.y.max(b.origin.y));
    let right = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    (right > left && bottom > top)
        .then(|| Bounds::new(point(left, top), size(right - left, bottom - top)))
}

/// The protocol's number for `material` (its `level` enum).
fn level_number(material: GlassMaterial) -> u32 {
    match material {
        GlassMaterial::Thin => 0,
        GlassMaterial::Regular => 1,
        GlassMaterial::Thick => 2,
        GlassMaterial::Paper => 3,
        GlassMaterial::Veil => 4,
    }
}

/// The panes on a surface of `surface` size, in whole pixels; a pane that
/// shows nothing on the surface is dropped. With `cuts` (the compositor has
/// `cut_pane`) each is its whole shape, cut to what shows of it when that is
/// less; without, the part that shows, as a pane of its own. The first 16
/// (the backmost) are kept: a commit takes no more.
pub(super) fn wire_panes(panes: &[GlassPane], surface: Size<Pixels>, cuts: bool) -> Vec<WirePane> {
    let on_surface = whole(Bounds::new(point(px(0.0), px(0.0)), surface));
    panes
        .iter()
        .filter_map(|pane| {
            let shows = overlap(whole(pane.bounds), on_surface)?;
            let shape = if cuts { whole(pane.shape) } else { shows };
            let radius = f32::from(pane.corner_radius).round().max(0.0) as i32;
            let (width, height) = (shape.size.width, shape.size.height);
            Some(WirePane {
                x: shape.origin.x,
                y: shape.origin.y,
                width,
                height,
                radius: radius.min(width / 2).min(height / 2).min(MOST_RADIUS) as u32,
                level: level_number(pane.material),
                cut: (shows != shape).then_some(shows),
                tinted: pane.tinted,
            })
        })
        .take(MOST_PANES)
        .collect()
}

/// The blur region's rectangles for `panes`: each pane with its corners cut
/// in one-pixel steps (as the whole-window blur does), within what shows of
/// it, back to back.
pub(super) fn region_rects(panes: &[WirePane], mut add: impl FnMut(i32, i32, i32, i32)) {
    for pane in panes {
        add_rounded_rect(
            pane.bounds(),
            Corners::all(px(pane.radius as f32)),
            |x, y, width, height| {
                let row = Bounds::new(point(x, y), size(width, height));
                let kept = pane.cut.map_or(Some(row), |cut| overlap(row, cut));
                if let Some(kept) = kept {
                    add(
                        kept.origin.x,
                        kept.origin.y,
                        kept.size.width,
                        kept.size.height,
                    );
                }
            },
        );
    }
}

/// Whether the compositor cuts a pane to what shows (`cut_pane`, dashi-chrome-v1 version 3).
pub(super) fn cuts(globals: &Globals) -> bool {
    globals
        .chrome_manager
        .as_ref()
        .is_some_and(|manager| dashi_cuts(manager))
}

#[cfg(feature = "dashi")]
fn dashi_cuts(manager: &super::dashi::ChromeManager) -> bool {
    use wayland_client::Proxy;
    manager.version() >= 3
}

#[cfg(not(feature = "dashi"))]
fn dashi_cuts(manager: &super::dashi::ChromeManager) -> bool {
    match *manager {}
}

/// Whether the compositor draws a pane without its level's tint
/// (`untint_pane`, dashi-chrome-v1 version 5).
pub(super) fn untints(globals: &Globals) -> bool {
    globals
        .chrome_manager
        .as_ref()
        .is_some_and(|manager| dashi_untints(manager))
}

#[cfg(feature = "dashi")]
fn dashi_untints(manager: &super::dashi::ChromeManager) -> bool {
    use wayland_client::Proxy;
    manager.version() >= 5
}

#[cfg(not(feature = "dashi"))]
fn dashi_untints(manager: &super::dashi::ChromeManager) -> bool {
    match *manager {}
}

/// One `dashi_glass_v1` request a window sends (`GlassPanes::send` puts it
/// on the wire, each at the opcode the compositor's version has it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GlassRequest {
    AddPane(WirePane),
    /// Cuts the pane added last (version 3).
    CutPane(Bounds<i32>),
    /// Leaves the level's tint off the pane added last (version 5).
    UntintPane,
}

/// The requests that send `panes` as a list: each pane's `add_pane`, then,
/// while it is the pane added last, its `cut_pane` and its `untint_pane`.
pub(super) fn requests(panes: &[WirePane]) -> Vec<GlassRequest> {
    let mut requests = Vec::with_capacity(panes.len());
    for pane in panes {
        requests.push(GlassRequest::AddPane(*pane));
        if let Some(cut) = pane.cut {
            requests.push(GlassRequest::CutPane(cut));
        }
        if !pane.tinted {
            requests.push(GlassRequest::UntintPane);
        }
    }
    requests
}

/// A surface's glass object, as [`PaneSender`] uses it (`GlassPanes`; a
/// recording one in the tests).
pub(super) trait GlassObject {
    fn send(&self, request: GlassRequest);
    /// Its panes go on the surface's next commit.
    fn destroy(&self);
}

/// A window's glass object and what the compositor holds pending of it,
/// kept so that no request breaks the protocol: a broken rule is a protocol
/// error, and the compositor ends the connection (the window is gone).
pub(super) struct PaneSender<O> {
    object: Option<O>,
    /// Panes added since the surface's last commit: the compositor's
    /// pending list, which the next add_pane appends to.
    added: usize,
    /// The last pane's add_pane went out (its cut and untint may follow).
    last_added: bool,
}

impl<O> Default for PaneSender<O> {
    fn default() -> Self {
        Self {
            object: None,
            added: 0,
            last_added: false,
        }
    }
}

impl<O: GlassObject> PaneSender<O> {
    /// Sends `panes` as the list the surface's next commit applies; none
    /// destroys the object (never `clear`, module docs). A list sent since
    /// the last commit is still pending, and adding to it would draw both
    /// (more than 16 is a protocol error): the object goes, and its list
    /// with it, and a new one takes the panes. The object is made with
    /// `make` when there is none; false when it can't be (an older Dashi).
    pub(super) fn set(&mut self, panes: &[WirePane], make: impl FnOnce() -> Option<O>) -> bool {
        if self.added > 0 || panes.is_empty() {
            self.drop_object();
        }
        if panes.is_empty() {
            return true;
        }
        if self.object.is_none() {
            self.object = make();
        }
        let Some(object) = self.object.as_ref() else {
            return false;
        };
        for request in requests(panes) {
            let allowed = match request {
                GlassRequest::AddPane(_) => {
                    self.last_added = self.added < MOST_PANES;
                    self.added += usize::from(self.last_added);
                    self.last_added
                }
                // They change the pane added last: there must be one, and its own.
                GlassRequest::CutPane(_) | GlassRequest::UntintPane => self.last_added,
            };
            if allowed {
                object.send(request);
            }
        }
        true
    }

    /// The surface committed: its pending list was applied, and the next
    /// add_pane starts a new one.
    pub(super) fn committed(&mut self) {
        self.added = 0;
        self.last_added = false;
    }

    /// The object goes; its panes go on the next commit.
    pub(super) fn drop_object(&mut self) {
        if let Some(object) = self.object.take() {
            object.destroy();
        }
        // A destroyed object's list is empty; a new object's adds start it.
        self.added = 0;
        self.last_added = false;
    }
}

/// What a window has sent of its glass, and the object that sends the panes.
#[derive(Default)]
pub(super) struct WindowGlass {
    panes: PaneSender<GlassPanes>,
    sent: Vec<WirePane>,
    /// The compositor said it draws this surface's panes (`drawing`).
    drawn: bool,
    /// The colour behind the first pane, as the compositor last said (`tone`).
    tone: Option<u32>,
}

/// Whether glass can be drawn for a window on this connection now: Dashi's
/// glass protocol, the background effect, and the compositor's blur.
pub(super) fn supported(globals: &Globals) -> bool {
    globals.background_effects_manager.is_some()
        && globals.blur_capable.get()
        && globals
            .chrome_manager
            .as_ref()
            .is_some_and(|manager| dashi_has_glass(manager))
}

#[cfg(feature = "dashi")]
fn dashi_has_glass(manager: &super::dashi::ChromeManager) -> bool {
    use wayland_client::Proxy;
    manager.version() >= 2
}

#[cfg(not(feature = "dashi"))]
fn dashi_has_glass(manager: &super::dashi::ChromeManager) -> bool {
    match *manager {}
}

impl WindowGlass {
    /// Sends the frame's panes (none when glass is off), when they differ
    /// from what was sent last. Called just before the frame is presented:
    /// its commit applies them.
    pub(super) fn frame(
        &mut self,
        panes: Vec<WirePane>,
        surface: &WlSurface,
        globals: &Globals,
        effects: &mut Option<ExtBackgroundEffectSurfaceV1>,
    ) {
        if panes == self.sent {
            return;
        }
        if panes.is_empty() {
            if let Some(effects) = effects.as_ref() {
                effects.set_blur_region(None);
            }
            self.panes.set(&[], || None);
            self.sent = panes;
            return;
        }
        let (Some(effects_manager), Some(chrome_manager)) = (
            globals.background_effects_manager.as_ref(),
            globals.chrome_manager.as_ref(),
        ) else {
            return;
        };
        if !self.panes.set(&panes, || {
            GlassPanes::get(chrome_manager, surface, &globals.qh)
        }) {
            return;
        }
        let effects = effects
            .get_or_insert_with(|| effects_manager.get_background_effect(surface, &globals.qh, ()));
        let region = globals.compositor.create_region(&globals.qh, ());
        region_rects(&panes, |x, y, width, height| {
            region.add(x, y, width, height)
        });
        effects.set_blur_region(Some(&region));
        region.destroy();
        self.sent = panes;
    }

    /// The surface committed (a frame was presented, or a commit of its
    /// own): the compositor applied what was sent.
    pub(super) fn committed(&mut self) {
        self.panes.committed();
    }

    /// Whether the compositor draws this window's panes, as it last said.
    pub(super) fn is_drawn(&self) -> bool {
        self.drawn
    }

    /// What the compositor says now; whether that changed. (Only Dashi's
    /// protocol says it: without the `dashi` feature nothing calls it.)
    #[cfg_attr(not(feature = "dashi"), allow(dead_code))]
    pub(super) fn set_drawn(&mut self, drawn: bool) -> bool {
        std::mem::replace(&mut self.drawn, drawn) != drawn
    }

    /// The colour behind the first pane (`0xRRGGBB`), as the compositor last said.
    pub(super) fn tone(&self) -> Option<u32> {
        self.tone
    }

    /// The compositor's `tone`; whether it changed.
    #[cfg_attr(not(feature = "dashi"), allow(dead_code))]
    pub(super) fn set_tone(&mut self, rgb: u32) -> bool {
        let rgb = rgb & 0xff_ffff;
        self.tone.replace(rgb) != Some(rgb)
    }

    /// Whether the compositor holds panes of this window's now.
    pub(super) fn has_panes(&self) -> bool {
        !self.sent.is_empty()
    }

    /// The whole-window blur took the region: the panes go (in the same
    /// commit as the region), and the next frame without it sends
    /// everything again.
    pub(super) fn yield_region(&mut self) {
        if !self.sent.is_empty() {
            self.panes.drop_object();
        }
        self.sent.clear();
    }

    /// Before the surface goes: the glass object first.
    pub(super) fn destroy(&mut self) {
        self.panes.drop_object();
    }
}

/// The `blur` capability's bit. ext-background-effect-v1 as wayland-protocols
/// 0.32.9 ships it says `value="0"` (a typo upstream fixed later); the
/// protocol, and Dashi, send bit 1.
const BLUR_BIT: u32 = 1;

/// Whether the background effect manager's `capabilities` says it blurs.
/// The bits are read whatever wayland-rs made of them: with the typo above,
/// `capabilities(1)` arrives as `Unknown(1)`, and no window ever had glass.
pub(super) fn blur_capability(flags: WEnum<Capability>) -> bool {
    let bits = match flags {
        WEnum::Value(flags) => flags.bits(),
        WEnum::Unknown(bits) => bits,
    };
    bits & BLUR_BIT != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(x: f32, y: f32, width: f32, height: f32, radius: f32) -> GlassPane {
        let bounds = Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
        GlassPane {
            bounds,
            shape: bounds,
            corner_radius: px(radius),
            material: GlassMaterial::Regular,
            tinted: true,
        }
    }

    fn wire(x: i32, y: i32, width: i32, height: i32, radius: u32, level: u32) -> WirePane {
        WirePane {
            x,
            y,
            width,
            height,
            radius,
            level,
            cut: None,
            tinted: true,
        }
    }

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Bounds<i32> {
        Bounds::new(point(x, y), size(width, height))
    }

    const SURFACE: Size<Pixels> = Size {
        width: px(400.0),
        height: px(300.0),
    };

    #[test]
    fn edges_round_to_the_nearest_pixel_so_touching_panes_still_touch() {
        let panes = wire_panes(
            &[
                pane(10.4, 20.6, 99.8, 50.0, 12.0),
                pane(110.2, 20.6, 40.0, 50.0, 0.0),
            ],
            SURFACE,
            false,
        );
        assert_eq!(panes[0], wire(10, 21, 100, 50, 12, 1));
        // The first ends at 110.2 → 110, where the second starts.
        assert_eq!(panes[0].x + panes[0].width, panes[1].x);
    }

    #[test]
    fn panes_are_clipped_to_the_surface_and_empty_ones_dropped() {
        let panes = wire_panes(
            &[
                pane(-20.0, 280.0, 100.0, 50.0, 8.0),
                pane(500.0, 10.0, 50.0, 50.0, 8.0),
                pane(50.0, 50.0, 0.3, 40.0, 0.0),
            ],
            SURFACE,
            false,
        );
        assert_eq!(panes, vec![wire(0, 280, 80, 20, 8, 1)]);
    }

    #[test]
    fn a_clipped_pane_is_sent_whole_and_cut_to_what_shows() {
        // A widget 356 × 160, radius 18, its list cut at y 260: only its top 60 show.
        let card = GlassPane {
            bounds: Bounds::new(point(px(10.0), px(200.0)), size(px(356.0), px(60.0))),
            shape: Bounds::new(point(px(10.0), px(200.0)), size(px(356.0), px(160.0))),
            corner_radius: px(18.0),
            material: GlassMaterial::Paper,
            tinted: true,
        };
        let panes = wire_panes(&[card], SURFACE, true);
        assert_eq!(
            panes,
            vec![WirePane {
                cut: Some(rect(10, 200, 356, 60)),
                ..wire(10, 200, 356, 160, 18, 3)
            }]
        );
        // The region is the pane's rounded shape within the cut: its top corners round,
        // its foot straight at the cut, nothing below it.
        let mut rows = Vec::new();
        region_rects(&panes, |x, y, width, height| {
            rows.push((x, y, width, height))
        });
        assert!(
            rows.iter()
                .all(|&(_, y, _, height)| y >= 200 && y + height <= 260)
        );
        assert!(
            rows.iter().any(|&(x, y, _, _)| y == 200 && x > 10),
            "a round top corner"
        );
        assert!(
            rows.iter()
                .any(|&(x, y, width, height)| x == 10 && width == 356 && y + height == 260),
            "a straight foot"
        );
        // An older Dashi: the part that shows, as a pane of its own.
        let old = wire_panes(&[card], SURFACE, false);
        assert_eq!(old, vec![wire(10, 200, 356, 60, 18, 3)]);
    }

    #[test]
    fn an_untinted_pane_is_sent_untinted() {
        let mine = GlassPane {
            tinted: false,
            ..pane(0.0, 0.0, 240.0, 300.0, 12.0)
        };
        let panes = wire_panes(&[mine, pane(240.0, 0.0, 160.0, 300.0, 12.0)], SURFACE, true);
        assert_eq!(
            panes,
            vec![
                WirePane {
                    tinted: false,
                    ..wire(0, 0, 240, 300, 12, 1)
                },
                wire(240, 0, 160, 300, 12, 1),
            ]
        );
    }

    #[test]
    fn the_radius_is_at_most_half_the_shorter_side_and_512() {
        let panes = wire_panes(&[pane(0.0, 0.0, 200.0, 30.0, 40.0)], SURFACE, true);
        assert_eq!(panes[0].radius, 15);
        let large = Size {
            width: px(4000.0),
            height: px(3000.0),
        };
        let panes = wire_panes(&[pane(0.0, 0.0, 2000.0, 2000.0, 900.0)], large, true);
        assert_eq!(panes[0].radius, 512);
    }

    #[test]
    fn a_commit_carries_the_backmost_sixteen() {
        let many: Vec<GlassPane> = (0..20)
            .map(|index| pane(index as f32 * 10.0, 0.0, 8.0, 8.0, 0.0))
            .collect();
        let panes = wire_panes(&many, SURFACE, true);
        assert_eq!(panes.len(), 16);
        assert_eq!(panes[0].x, 0);
        assert_eq!(panes[15].x, 150);
    }

    #[test]
    fn every_material_has_its_protocol_level() {
        let numbers: Vec<u32> = [
            GlassMaterial::Thin,
            GlassMaterial::Regular,
            GlassMaterial::Thick,
            GlassMaterial::Paper,
            GlassMaterial::Veil,
        ]
        .into_iter()
        .map(level_number)
        .collect();
        assert_eq!(numbers, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn what_the_compositor_says_is_kept_and_a_change_is_told() {
        let mut glass = WindowGlass::default();
        assert!(!glass.is_drawn(), "no glass until the compositor says so");
        assert!(glass.set_drawn(true));
        assert!(!glass.set_drawn(true));
        assert!(glass.is_drawn());
        assert!(glass.set_drawn(false));
    }

    #[test]
    fn the_region_is_each_pane_with_its_corners_cut() {
        let panes = [wire(10, 10, 20, 10, 0, 1), wire(50, 0, 8, 8, 4, 0)];
        let mut rects = Vec::new();
        region_rects(&panes, |x, y, width, height| {
            rects.push((x, y, width, height))
        });
        assert_eq!(rects[0], (10, 10, 20, 10));
        // The rounded pane: rows cut at its corners, never wider than it,
        // and covering every one of its rows.
        let rounded = &rects[1..];
        assert!(
            rounded
                .iter()
                .all(|&(x, _, width, _)| x >= 50 && x + width <= 58)
        );
        let rows: u32 = rounded.iter().map(|&(_, _, _, height)| height as u32).sum();
        assert_eq!(rows, 8);
        assert!(
            rounded.iter().any(|&(x, y, _, _)| y == 0 && x > 50),
            "a cut corner"
        );
    }

    #[test]
    fn blur_is_read_from_the_bits_whatever_wayland_rs_made_of_them() {
        use super::{WEnum, blur_capability};
        assert!(blur_capability(WEnum::Unknown(1)));
        assert!(blur_capability(WEnum::Unknown(3)));
        assert!(!blur_capability(WEnum::Unknown(0)));
        assert!(!blur_capability(WEnum::Unknown(2)));
    }

    /// What goes to the compositor, in order: requests, objects made and
    /// destroyed, and the surface's commits.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Wire {
        Make,
        Send(GlassRequest),
        Destroy,
        Commit,
    }

    /// A glass object that writes what it sends to a shared log.
    struct Recorded(std::rc::Rc<std::cell::RefCell<Vec<Wire>>>);

    impl GlassObject for Recorded {
        fn send(&self, request: GlassRequest) {
            self.0.borrow_mut().push(Wire::Send(request));
        }

        fn destroy(&self) {
            self.0.borrow_mut().push(Wire::Destroy);
        }
    }

    /// dashi-comp's rules for one surface (`dashi_glass.rs`,
    /// `surfaces.rs`, and the manager's `get_glass`), with what each
    /// commit shows. A broken rule is the protocol error it would post.
    #[derive(Default)]
    struct Compositor {
        object: bool,
        pending: Option<Vec<WirePane>>,
        shown: Vec<WirePane>,
    }

    impl Compositor {
        fn take(&mut self, wire: Wire) -> Result<(), String> {
            match wire {
                Wire::Make if self.object => Err("glass_exists".into()),
                Wire::Make => {
                    self.object = true;
                    Ok(())
                }
                Wire::Destroy => {
                    self.object = false;
                    self.pending = Some(Vec::new());
                    Ok(())
                }
                Wire::Send(_) if !self.object => Err("a request on a dead object".into()),
                Wire::Send(GlassRequest::AddPane(pane)) => {
                    let panes = self.pending.get_or_insert_with(Vec::new);
                    if panes.len() >= MOST_PANES {
                        return Err("too_many_panes".into());
                    }
                    // What the pane is is the requests' business; the test
                    // reads it back whole, cut and tint as sent.
                    panes.push(WirePane {
                        cut: None,
                        tinted: true,
                        ..pane
                    });
                    Ok(())
                }
                Wire::Send(GlassRequest::CutPane(cut)) => {
                    match self.pending.as_mut().and_then(|panes| panes.last_mut()) {
                        Some(last) => {
                            last.cut = Some(cut);
                            Ok(())
                        }
                        None => Err("no_pane: cut_pane".into()),
                    }
                }
                Wire::Send(GlassRequest::UntintPane) => {
                    match self.pending.as_mut().and_then(|panes| panes.last_mut()) {
                        Some(last) => {
                            last.tinted = false;
                            Ok(())
                        }
                        None => Err("no_pane: untint_pane".into()),
                    }
                }
                Wire::Commit => {
                    if let Some(panes) = self.pending.take() {
                        self.shown = panes;
                    }
                    Ok(())
                }
            }
        }
    }

    /// A window's glass driven frame by frame, as `WindowGlass::frame` does,
    /// with every request checked by the compositor's rules as it goes.
    struct Window {
        sender: PaneSender<Recorded>,
        log: std::rc::Rc<std::cell::RefCell<Vec<Wire>>>,
        compositor: Compositor,
        sent: Vec<WirePane>,
    }

    impl Window {
        fn new() -> Self {
            Self {
                sender: PaneSender::default(),
                log: Default::default(),
                compositor: Compositor::default(),
                sent: Vec::new(),
            }
        }

        /// One frame with `panes`; `presented` when its present (the
        /// commit) went through.
        fn frame(&mut self, panes: &[WirePane], presented: bool) {
            if panes != self.sent.as_slice() {
                let log = self.log.clone();
                let made = self.sender.set(panes, || {
                    log.borrow_mut().push(Wire::Make);
                    Some(Recorded(log.clone()))
                });
                assert!(made);
                self.sent = panes.to_vec();
            }
            if presented {
                self.log.borrow_mut().push(Wire::Commit);
                self.sender.committed();
            }
            let wire: Vec<Wire> = self.log.borrow_mut().drain(..).collect();
            for message in wire {
                if let Err(error) = self.compositor.take(message) {
                    panic!("protocol error {error} at {message:?} (frame {panes:?})");
                }
            }
            if presented {
                assert_eq!(self.compositor.shown, panes, "what the commit shows");
            }
        }
    }

    fn untinted(pane: WirePane) -> WirePane {
        WirePane {
            tinted: false,
            ..pane
        }
    }

    #[test]
    fn a_pane_is_added_then_cut_then_untinted() {
        let cut = rect(0, 0, 240, 100);
        let pane = WirePane {
            cut: Some(cut),
            tinted: false,
            ..wire(0, 0, 240, 300, 12, 2)
        };
        assert_eq!(
            requests(&[pane, wire(240, 0, 10, 10, 0, 1)]),
            vec![
                GlassRequest::AddPane(pane),
                GlassRequest::CutPane(cut),
                GlassRequest::UntintPane,
                GlassRequest::AddPane(wire(240, 0, 10, 10, 0, 1)),
            ]
        );
    }

    #[test]
    fn toastis_sidebar_never_breaks_the_protocol() {
        // Toasti's sidebar (thick glass, untinted when the person picked a
        // tint), its peek (a second pane), hidden and shown, its tints and
        // the theme switched: every frame's commit shows that frame's panes,
        // and no request breaks a rule. No `clear` exists to be sent.
        let sidebar = wire(8, 8, 240, 584, 14, 2);
        let dark = wire(8, 8, 240, 584, 14, 1);
        let peek = WirePane {
            cut: Some(rect(8, 8, 200, 200)),
            ..wire(8, 8, 200, 300, 12, 1)
        };
        let frames: Vec<(Vec<WirePane>, bool)> = vec![
            (vec![sidebar], true),
            (vec![untinted(sidebar)], true),
            (vec![], true),
            (vec![untinted(sidebar)], true),
            (vec![], true),
            (vec![untinted(peek)], true),
            (vec![untinted(peek), untinted(sidebar)], true),
            (vec![], true),
            (vec![sidebar], true),
            (vec![untinted(dark)], true),
            (vec![dark], true),
            (vec![], true),
            (vec![], true),
            (vec![untinted(sidebar)], true),
        ];
        let mut window = Window::new();
        for _ in 0..3 {
            for (panes, presented) in &frames {
                window.frame(panes, *presented);
            }
        }
    }

    #[test]
    fn a_list_never_committed_is_not_added_to() {
        // The present failed (the surface was lost): the list is still
        // pending, and the next frame's panes must not land on it.
        let mut window = Window::new();
        let many: Vec<WirePane> = (0..16)
            .map(|x| untinted(wire(x * 10, 0, 8, 8, 0, 1)))
            .collect();
        window.frame(&many, false);
        let fewer = many[..12].to_vec();
        window.frame(&fewer, false);
        window.frame(&many[..3], true);
        window.frame(&[], false);
        window.frame(&many[..2], true);
    }

    #[test]
    fn a_cut_or_untint_goes_only_after_its_own_pane() {
        // The 17th pane is never added (a commit takes 16), so its untint
        // must not land on the 16th.
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut sender = PaneSender::default();
        let mut panes: Vec<WirePane> = (0..16).map(|x| wire(x * 10, 0, 8, 8, 0, 1)).collect();
        panes.push(untinted(wire(200, 0, 8, 8, 0, 1)));
        assert!(sender.set(&panes, || Some(Recorded(log.clone()))));
        let sent = log.borrow();
        assert_eq!(sent.len(), 16);
        assert!(!sent.contains(&Wire::Send(GlassRequest::UntintPane)));
    }

    #[test]
    fn no_panes_destroys_the_object_and_panes_make_a_new_one() {
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut sender = PaneSender::default();
        let make = || {
            log.borrow_mut().push(Wire::Make);
            Some(Recorded(log.clone()))
        };
        let pane = wire(0, 0, 10, 10, 0, 1);
        assert!(sender.set(&[pane], make));
        sender.committed();
        assert!(sender.set(&[], || None));
        sender.committed();
        assert!(sender.set(&[pane], || {
            log.borrow_mut().push(Wire::Make);
            Some(Recorded(log.clone()))
        }));
        assert_eq!(
            *log.borrow(),
            vec![
                Wire::Make,
                Wire::Send(GlassRequest::AddPane(pane)),
                Wire::Destroy,
                Wire::Make,
                Wire::Send(GlassRequest::AddPane(pane)),
            ]
        );
        // An older Dashi makes none: nothing is sent, and it says so.
        let mut old: PaneSender<Recorded> = PaneSender::default();
        assert!(!old.set(&[pane], || None));
    }
}
