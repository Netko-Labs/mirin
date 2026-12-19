//! Precise scrolling for macOS remote layers. The scroll packet keeps its
//! original size and keyboard modifiers in the low four bits.

use objc2_app_kit::{NSEventPhase, NSEventType};
use sumi::Window;

const PRECISE: u32 = 1 << 4;
const PHASE_MASK: u32 = 0x3f;

fn phases(window: &Window) -> Option<(NSEventPhase, NSEventPhase)> {
    // During synchronous scroll dispatch AppKit still has both phases.
    // sumi's touch phase alone cannot distinguish momentum from contact.
    let native = crate::desktop::appkit_window(window)?;
    let event = native.currentEvent()?;
    if event.r#type() != NSEventType::ScrollWheel
        || event.windowNumber() != native.windowNumber()
        || !event.hasPreciseScrollingDeltas()
    {
        return None;
    }
    Some((event.phase(), event.momentumPhase()))
}

fn flags(phases: Option<(NSEventPhase, NSEventPhase)>) -> u32 {
    let Some((contact, momentum)) = phases else {
        return PRECISE;
    };
    let contact = contact.bits() as u32 & PHASE_MASK;
    let momentum = momentum.bits() as u32 & PHASE_MASK;
    PRECISE | (contact << 8) | (momentum << 16)
}

pub(super) fn precise_flags(window: &Window) -> u32 {
    flags(phases(window))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precise_scroll_preserves_both_phases_and_leaves_modifier_bits_free() {
        let none = NSEventPhase::empty();
        assert_eq!(flags(None), 0x10);
        assert_eq!(flags(Some((NSEventPhase::Began, none))), 0x110);
        assert_eq!(flags(Some((NSEventPhase::Ended, none))), 0x810);
        assert_eq!(flags(Some((none, NSEventPhase::Changed))), 0x40010);
        assert_eq!(flags(Some((none, NSEventPhase::Ended))), 0x80010);
    }
}
