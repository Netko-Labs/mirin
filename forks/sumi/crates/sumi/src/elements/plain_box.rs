//! mirin: a box that only draws: what a [`div`](crate::div) with a style and
//! children, or a style and a text, lays out and draws, without the kilobyte
//! of listeners and states a `div` has room for. Most of a page is such
//! boxes, thousands of them with a few dozen looks, so a look is worked out
//! once ([`BoxLook`]) and every box of it points to it.
//!
//! It asks for the layout nodes a `div` asks for, pushes the same masks,
//! text styles and opacity around the same children, and paints the same
//! primitives in the same order.

use std::{cell::RefCell, rc::Rc};

use refineable::Refineable;
use smallvec::SmallVec;
use taffy::SharedStyle;

use crate::{
    AnyElement, App, Bounds, Display, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Overflow, ParentElement, Pixels, SharedString, Style, StyleRefinement, TextLayout,
    Visibility, Window,
};

/// The style of a [`PlainBox`], shared by the boxes that have it.
#[derive(Clone)]
pub struct BoxLook(Rc<Look>);

struct Look {
    style: Style,
    /// What it comes to for the layout, and the rem size and scale factor
    /// that was for.
    layout: RefCell<Option<(Pixels, f32, Rc<SharedStyle>)>>,
}

impl BoxLook {
    /// The look of a `div` with this style; none for one that needs the
    /// pointer (it scrolls, or has a cursor of its own).
    pub fn new(refinement: &StyleRefinement) -> Option<Self> {
        let mut style = Style::default();
        style.refine(refinement);
        let scrolls = [style.overflow.x, style.overflow.y].contains(&Overflow::Scroll);
        (!scrolls && style.mouse_cursor.is_none()).then(|| {
            Self(Rc::new(Look {
                style,
                layout: RefCell::default(),
            }))
        })
    }

    fn layout(&self, window: &mut Window) -> Rc<SharedStyle> {
        let (rem_size, scale_factor) = (window.rem_size(), window.scale_factor());
        let mut kept = self.0.layout.borrow_mut();
        match &*kept {
            Some((rem, scale, style)) if *rem == rem_size && *scale == scale_factor => {
                style.clone()
            }
            _ => {
                let style =
                    window
                        .layout_engine_mut()
                        .shared_style(&self.0.style, rem_size, scale_factor);
                *kept = Some((rem_size, scale_factor, style.clone()));
                style
            }
        }
    }
}

type OnChildrenPrepainted = Box<dyn FnOnce(&[Bounds<Pixels>], &mut Window, &mut App)>;

/// A box that only draws. See the module docs.
pub struct PlainBox {
    look: BoxLook,
    text: Option<SharedString>,
    children: SmallVec<[AnyElement; 2]>,
    on_children_prepainted: Option<OnChildrenPrepainted>,
}

/// A box of this look, with no children yet.
pub fn plain_box(look: BoxLook) -> PlainBox {
    PlainBox {
        look,
        text: None,
        children: SmallVec::new(),
        on_children_prepainted: None,
    }
}

impl PlainBox {
    /// Hold a text, in place of children: what `div().child(text)` draws.
    pub fn text(mut self, text: SharedString) -> Self {
        self.text = Some(text);
        self
    }

    /// Hear where the children are once they are prepainted.
    pub fn on_children_prepainted(
        mut self,
        listener: impl FnOnce(&[Bounds<Pixels>], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_children_prepainted = Some(Box::new(listener));
        self
    }
}

impl ParentElement for PlainBox {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

#[doc(hidden)]
pub struct PlainBoxLayout {
    children: SmallVec<[LayoutId; 2]>,
    text: Option<(LayoutId, TextLayout)>,
}

impl Element for PlainBox {
    type RequestLayoutState = PlainBoxLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    #[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, PlainBoxLayout) {
        let style = &self.look.0.style;
        let layout = window.with_text_style(style.text_style().cloned(), |window| PlainBoxLayout {
            children: self
                .children
                .iter_mut()
                .map(|child| child.request_layout(window, cx))
                .collect(),
            text: self
                .text
                .as_mut()
                .map(|text| text.request_layout(None, None, window, cx)),
        });
        let style = self.look.layout(window);
        let engine = window.layout_engine_mut();
        let id = match &layout.text {
            Some((text, _)) => engine.request_shared_layout(style, &[*text]),
            None => engine.request_shared_layout(style, &layout.children),
        };
        (id, layout)
    }

    #[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut PlainBoxLayout,
        window: &mut Window,
        cx: &mut App,
    ) {
        let style = &self.look.0.style;
        let children: SmallVec<[Bounds<Pixels>; 4]> = match &self.on_children_prepainted {
            Some(_) => layout
                .children
                .iter()
                .map(|child| window.layout_bounds(*child))
                .collect(),
            None => SmallVec::new(),
        };
        window.with_text_style(style.text_style().cloned(), |window| {
            let mask = style.overflow_mask(bounds, window.rem_size());
            window.with_content_mask(mask, |window| {
                window.with_element_opacity(style.opacity, |window| {
                    if style.display == Display::None {
                        return;
                    }
                    if let (Some(text), Some((id, state))) = (&mut self.text, &mut layout.text) {
                        let bounds = window.layout_bounds(*id);
                        text.prepaint(None, None, bounds, state, window, cx);
                    }
                    for child in &mut self.children {
                        child.prepaint(window, cx);
                    }
                    if let Some(listener) = self.on_children_prepainted.take() {
                        listener(&children, window, cx);
                    }
                })
            })
        });
    }

    #[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut PlainBoxLayout,
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let style = &self.look.0.style;
        if style.visibility == Visibility::Hidden {
            return;
        }
        window.with_element_opacity(style.opacity, |window| {
            style.paint(bounds, window, cx, |window, cx| {
                window.with_text_style(style.text_style().cloned(), |window| {
                    let mask = style.overflow_mask(bounds, window.rem_size());
                    window.with_content_mask(mask, |window| {
                        if style.display == Display::None {
                            return;
                        }
                        if let (Some(text), Some((_, state))) = (&mut self.text, &mut layout.text) {
                            text.paint(None, None, bounds, state, &mut (), window, cx);
                        }
                        for child in &mut self.children {
                            child.paint(window, cx);
                        }
                    })
                })
            })
        });
    }
}
