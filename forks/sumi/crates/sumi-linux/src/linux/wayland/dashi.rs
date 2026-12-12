//! mirin: Dashi's own Wayland protocols, the ones no other compositor has.
//! They are behind the `dashi` cargo feature, so an app for a plain Wayland
//! desktop builds without them. There is one today, `dashi-chrome-v1`:
//!
//! - the unified title bar: a toplevel whose title bar appears transparent
//!   asks Dashi to draw none and to put its traffic lights over the window,
//!   and hears where they are ([`TitleBar`]); since its version 4, it hides
//!   those lights for a while and shows them again, and since its version 6
//!   it places them (a sidebar on the right, or floating in);
//! - since its version 2, glass: each pane's corner radius and material
//!   level, which `ext-background-effect-v1`'s region cannot say, and
//!   whether the compositor draws them ([`GlassPanes`], sent by `glass.rs`);
//!   since version 3, a pane cut to what shows of it, its shape kept; since
//!   version 5, a pane without its level's tint (the app tints it).
//!
//! Without the feature nothing is bound, as on a compositor that lacks the
//! global: the window keeps the standard title bar (xdg-decoration),
//! `chrome_controls` answers `None`, and there is no glass. Layer surfaces (wlr-layer-shell),
//! session lock (ext-session-lock-v1) and drags (wl_data_device) are
//! standard or wlr protocols and are not here.

#[cfg(feature = "dashi")]
mod chrome;
// mirin: the order each interface shipped in, pinned by a test (wire.rs).
#[cfg(test)]
mod wire;

pub(super) use title_bar::{ChromeManager, GlassPanes, TitleBar, bind_chrome_manager};

#[cfg(feature = "dashi")]
mod title_bar {
    use sumi::{Bounds, px, size};
    use wayland_backend::client::ObjectId;
    use wayland_client::globals::GlobalList;
    use wayland_client::protocol::wl_surface::WlSurface;
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
    use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

    use super::chrome::{dashi_chrome_manager_v1, dashi_chrome_v1, dashi_glass_v1};
    use crate::linux::wayland::glass::{GlassObject, GlassRequest};
    use crate::linux::{WaylandClientStatePtr, get_window};

    /// Dashi's `dashi_chrome_manager_v1` global; `None` on every other
    /// compositor.
    pub(in crate::linux::wayland) type ChromeManager =
        dashi_chrome_manager_v1::DashiChromeManagerV1;

    /// Version 1 has the title bar; version 2 adds glass; version 3 cuts a
    /// pane to what shows of it; version 4 hides the title bar's lights;
    /// version 5 leaves a pane's tint out; version 6 places the lights.
    pub(in crate::linux::wayland) fn bind_chrome_manager(
        globals: &GlobalList,
        qh: &QueueHandle<WaylandClientStatePtr>,
    ) -> Option<ChromeManager> {
        globals.bind(qh, 1..=6, ()).ok()
    }

    /// A surface's panes of glass (`dashi_glass_v1`): their radius and
    /// level, double-buffered like the blur region that goes with them. It
    /// hears whether the compositor draws them (`drawing`).
    pub(in crate::linux::wayland) struct GlassPanes(dashi_glass_v1::DashiGlassV1);

    impl GlassPanes {
        /// The glass object of `surface`, when the manager is version 2 or
        /// later (an older Dashi has no glass).
        pub(in crate::linux::wayland) fn get(
            manager: &ChromeManager,
            surface: &WlSurface,
            qh: &QueueHandle<WaylandClientStatePtr>,
        ) -> Option<Self> {
            (manager.version() >= dashi_chrome_manager_v1::REQ_GET_GLASS_SINCE)
                .then(|| Self(manager.get_glass(surface, qh, surface.id())))
        }
    }

    impl GlassObject for GlassPanes {
        /// `request` at the opcode this compositor has it. Dashi's version 5
        /// put `untint_pane` before `clear` (opcode 3, and `clear` at 4);
        /// version 6 put it back after `clear` (opcode 4, as this XML has
        /// it), so every message keeps the opcode 0.10.0 shipped (Dashi's
        /// D1610). A request a version lacks is not sent: an older Dashi
        /// cuts nothing (`wire_panes` sends the part that shows) and tints
        /// every pane.
        fn send(&self, request: GlassRequest) {
            let version = self.0.version();
            match request {
                GlassRequest::AddPane(pane) => {
                    // `wire_panes` makes only known levels.
                    if let Ok(level) = dashi_glass_v1::Level::try_from(pane.level) {
                        self.0.add_pane(
                            pane.x,
                            pane.y,
                            pane.width,
                            pane.height,
                            pane.radius,
                            level,
                        );
                    }
                }
                GlassRequest::CutPane(cut) => {
                    if version >= dashi_glass_v1::REQ_CUT_PANE_SINCE {
                        self.0.cut_pane(
                            cut.origin.x,
                            cut.origin.y,
                            cut.size.width,
                            cut.size.height,
                        );
                    }
                }
                GlassRequest::UntintPane => match version {
                    0..UNTINT_SINCE => {}
                    UNTINT_SINCE => self.send_raw(UNTINT_PANE_V5),
                    _ => self.0.untint_pane(),
                },
            }
        }

        fn destroy(&self) {
            self.0.destroy();
        }
    }

    /// The version `untint_pane` came in, and its opcode there (before
    /// `clear`); from version 6 it is the generated request's.
    const UNTINT_SINCE: u32 = 5;
    const UNTINT_PANE_V5: u16 = 3;

    impl GlassPanes {
        /// A request with no arguments, by its opcode, for a version whose
        /// wire this XML no longer has. The backend checks it against the
        /// XML's message at that opcode (`clear`: no arguments either).
        fn send_raw(&self, opcode: u16) {
            let Some(backend) = self.0.backend().upgrade() else {
                return;
            };
            let message = wayland_backend::protocol::Message {
                sender_id: self.0.id(),
                opcode,
                args: Default::default(),
            };
            if let Err(error) = backend.send_request(message, None, None) {
                log::warn!("dashi_glass_v1: request {opcode} not sent: {error}");
            }
        }
    }

    // The compositor says whether it draws the surface's panes (the window
    // paints its fills while it does not) and the colour behind the first
    // one (`tone`), which the window tells its observers: words on the
    // glass lean to it.
    impl Dispatch<dashi_glass_v1::DashiGlassV1, ObjectId> for WaylandClientStatePtr {
        fn event(
            this: &mut Self,
            _: &dashi_glass_v1::DashiGlassV1,
            event: dashi_glass_v1::Event,
            surface_id: &ObjectId,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            let client = this.get_client();
            let mut state = client.borrow_mut();
            let Some(window) = get_window(&mut state, surface_id) else {
                return;
            };
            drop(state);
            match event {
                dashi_glass_v1::Event::Drawing { drawing } => {
                    let drawn =
                        matches!(drawing.into_result(), Ok(dashi_glass_v1::Drawing::Material));
                    window.set_glass_drawn(drawn);
                }
                dashi_glass_v1::Event::Tone { rgb } => window.set_glass_tone(rgb),
            }
        }
    }

    /// A toplevel's unified title bar: no compositor title bar, its traffic
    /// lights over the window. It lives with the toplevel and is destroyed
    /// before it.
    pub(in crate::linux::wayland) struct TitleBar(dashi_chrome_v1::DashiChromeV1);

    impl TitleBar {
        /// Asks for the unified style; before the toplevel's first commit, so
        /// the window opens placed for it.
        pub(in crate::linux::wayland) fn unified(
            manager: &ChromeManager,
            toplevel: &XdgToplevel,
            qh: &QueueHandle<WaylandClientStatePtr>,
            surface: ObjectId,
        ) -> Self {
            let chrome = manager.get_chrome(toplevel, qh, surface);
            chrome.set_style(dashi_chrome_v1::Style::Unified);
            Self(chrome)
        }

        /// Hides the traffic lights (presses there are the window's) or
        /// shows them again; `controls` keeps saying where they go. Only
        /// with version 4: an older Dashi keeps showing them.
        pub(in crate::linux::wayland) fn set_controls_visible(&self, visible: bool) {
            if self.0.version() >= dashi_chrome_v1::REQ_SET_CONTROLS_VISIBLE_SINCE {
                self.0.set_controls_visible(u32::from(visible));
            }
        }

        /// Whether the app can place the traffic lights: version 6.
        pub(in crate::linux::wayland) fn movable(&self) -> bool {
            self.0.version() >= dashi_chrome_v1::REQ_SET_CONTROLS_ORIGIN_SINCE
        }

        /// Puts the lights' area at `x`, `y` (surface-local, logical), drawn
        /// and pressed there; `controls` then says the new place. Only with
        /// version 6: an older Dashi keeps them at the top-left.
        pub(in crate::linux::wayland) fn set_controls_origin(&self, x: i32, y: i32) {
            if self.movable() {
                self.0.set_controls_origin(x, y);
            }
        }

        pub(in crate::linux::wayland) fn destroy(&self) {
            self.0.destroy();
        }
    }

    delegate_noop!(WaylandClientStatePtr: ignore dashi_chrome_manager_v1::DashiChromeManagerV1);

    // The compositor tells where its traffic lights are (`controls`); an
    // empty rectangle means none (standard style, or unified was not honored).
    impl Dispatch<dashi_chrome_v1::DashiChromeV1, ObjectId> for WaylandClientStatePtr {
        fn event(
            this: &mut Self,
            _: &dashi_chrome_v1::DashiChromeV1,
            event: dashi_chrome_v1::Event,
            surface_id: &ObjectId,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            let client = this.get_client();
            let mut state = client.borrow_mut();
            let Some(window) = get_window(&mut state, surface_id) else {
                return;
            };
            drop(state);
            let dashi_chrome_v1::Event::Controls {
                x,
                y,
                width,
                height,
            } = event;
            window.set_chrome_controls((width > 0 && height > 0).then(|| Bounds {
                origin: sumi::point(px(x as f32), px(y as f32)),
                size: size(px(width as f32), px(height as f32)),
            }));
        }
    }
}

/// Without the `dashi` feature: the same names, never made, so the window
/// and the client need no condition of their own.
#[cfg(not(feature = "dashi"))]
mod title_bar {
    use wayland_backend::client::ObjectId;
    use wayland_client::QueueHandle;
    use wayland_client::globals::GlobalList;
    use wayland_client::protocol::wl_surface::WlSurface;
    use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

    use crate::linux::WaylandClientStatePtr;

    #[derive(Clone)]
    pub(in crate::linux::wayland) enum ChromeManager {}

    pub(in crate::linux::wayland) fn bind_chrome_manager(
        _globals: &GlobalList,
        _qh: &QueueHandle<WaylandClientStatePtr>,
    ) -> Option<ChromeManager> {
        None
    }

    pub(in crate::linux::wayland) enum GlassPanes {}

    impl GlassPanes {
        pub(in crate::linux::wayland) fn get(
            manager: &ChromeManager,
            _surface: &WlSurface,
            _qh: &QueueHandle<WaylandClientStatePtr>,
        ) -> Option<Self> {
            match *manager {}
        }
    }

    impl crate::linux::wayland::glass::GlassObject for GlassPanes {
        fn send(&self, _request: crate::linux::wayland::glass::GlassRequest) {
            match *self {}
        }

        fn destroy(&self) {
            match *self {}
        }
    }

    pub(in crate::linux::wayland) enum TitleBar {}

    impl TitleBar {
        pub(in crate::linux::wayland) fn unified(
            manager: &ChromeManager,
            _toplevel: &XdgToplevel,
            _qh: &QueueHandle<WaylandClientStatePtr>,
            _surface: ObjectId,
        ) -> Self {
            match *manager {}
        }

        pub(in crate::linux::wayland) fn set_controls_visible(&self, _visible: bool) {
            match *self {}
        }

        pub(in crate::linux::wayland) fn movable(&self) -> bool {
            match *self {}
        }

        pub(in crate::linux::wayland) fn set_controls_origin(&self, _x: i32, _y: i32) {
            match *self {}
        }

        pub(in crate::linux::wayland) fn destroy(&self) {
            match *self {}
        }
    }
}
