//! AppKit owns the window backdrop. Only the root may omit its solid fill.
//! Keep the effect behind both the remote web layer and sumi's input view.
use objc2::{rc::Retained, runtime::AnyClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSGlassEffectView, NSView, NSWindowOrderingMode, NSWorkspace,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{Window, WindowBackgroundAppearance};

use super::Material;
use crate::{tree::NodeSpec, window::RootView};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Style {
    #[default]
    Solid,
    Frosted,
    Liquid,
}

fn style(material: Option<Material>, reduce_transparency: bool, supports_glass: bool) -> Style {
    match material {
        None => Style::Solid,
        Some(_) if reduce_transparency => Style::Solid,
        Some(Material::Veil) if supports_glass => Style::Liquid,
        Some(_) => Style::Frosted,
    }
}

#[derive(Default)]
pub(crate) struct Backdrop {
    style: Style,
    effect: Option<Retained<NSGlassEffectView>>,
}

impl Backdrop {
    pub(super) fn drawing(&self) -> bool {
        self.style != Style::Solid
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        if let Some(effect) = self.effect.take() {
            effect.removeFromSuperview();
        }
    }
}

pub(crate) fn update_backdrop(view: &mut RootView, window: &Window) {
    let material = match view.tree.tree().as_ref() {
        NodeSpec::View { props, .. } => props.material,
        _ => None,
    };
    if material.is_none() && !view.backdrop.drawing() {
        return;
    }
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return;
    };
    let next = style(
        material,
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency(),
        material == Some(Material::Veil) && AnyClass::get(c"NSGlassEffectView").is_some(),
    );
    if next == view.backdrop.style {
        return;
    }
    let was_drawing = view.backdrop.drawing();
    let mut backdrop = Backdrop {
        style: next,
        effect: None,
    };
    match next {
        Style::Solid => window.set_background_appearance(WindowBackgroundAppearance::Opaque),
        Style::Frosted => window.set_background_appearance(WindowBackgroundAppearance::Blurred),
        Style::Liquid => {
            // SAFETY: sumi lends a live NSView for this paint. The main-thread
            // borrow ends here and only the retained parent is used below.
            let Some(parent) = (unsafe { raw.ns_view.cast::<NSView>().as_ref().superview() })
            else {
                return;
            };
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            let effect =
                NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(main), parent.bounds());
            effect.setCornerRadius(0.);
            effect.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            parent.addSubview_positioned_relativeTo(&effect, NSWindowOrderingMode::Below, None);
            backdrop.effect = Some(effect);
        }
    }
    view.backdrop = backdrop;
    let drawing = view.backdrop.drawing();
    if drawing != was_drawing {
        view.events.glass(drawing, None, true);
    }
    crate::trace::log(format_args!("glass: AppKit backdrop {drawing} ({next:?})"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_supported_veil_selects_liquid_glass() {
        for material in [
            Material::Thin,
            Material::Regular,
            Material::Thick,
            Material::Paper,
            Material::Veil,
        ] {
            assert_eq!(style(Some(material), true, true), Style::Solid);
            assert_eq!(style(Some(material), false, false), Style::Frosted);
            let expected = if material == Material::Veil {
                Style::Liquid
            } else {
                Style::Frosted
            };
            assert_eq!(style(Some(material), false, true), expected);
        }
        assert_eq!(style(None, false, true), Style::Solid);
    }
}
