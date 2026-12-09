//! When the driver hears the window's appearance (`appearance` events).
//!
//! On Linux the platform's first word is a guess: sumi reads the desktop's
//! colour scheme from xdg-desktop-portal after the window opens, and until
//! it answers the window says light. So there the first word waits for the
//! appearance to change from that guess, or for `FIRST_WORD_WAIT`, whichever
//! comes first; a dark desktop is never told light first. Elsewhere the
//! window knows at once. After the first word, each change is said once
//! (Wayland also calls the observer when the window controls move).

use std::time::Duration;

use sumi::WindowAppearance;

/// How long the first word waits for the portal (Linux).
pub(crate) const FIRST_WORD_WAIT: Duration = Duration::from_millis(300);

/// Whether the platform's first appearance is a guess the portal may correct.
pub(crate) const FIRST_WORD_WAITS: bool = cfg!(any(target_os = "linux", target_os = "freebsd"));

pub(crate) struct AppearanceWord {
    first: WindowAppearance,
    said: Option<WindowAppearance>,
}

impl AppearanceWord {
    /// The word for a window that opened with `first`, and what to say now:
    /// `first`, unless the first word waits.
    pub(crate) fn new(first: WindowAppearance, waits: bool) -> (Self, Option<WindowAppearance>) {
        let said = (!waits).then_some(first);
        (Self { first, said }, said)
    }

    /// The platform says the appearance may have changed: what to say, if anything.
    pub(crate) fn changed(&mut self, now: WindowAppearance) -> Option<WindowAppearance> {
        // Before the first word, a change is from the platform's guess.
        if now == self.said.unwrap_or(self.first) {
            return None;
        }
        self.said = Some(now);
        Some(now)
    }

    /// The wait for the first word is over: say it, unless a change already did.
    pub(crate) fn waited(&mut self, now: WindowAppearance) -> Option<WindowAppearance> {
        if self.said.is_some() {
            return None;
        }
        self.said = Some(now);
        Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::AppearanceWord;
    use sumi::WindowAppearance::{Dark, Light};

    #[test]
    fn a_window_that_knows_says_at_once_then_each_change() {
        let (mut word, now) = AppearanceWord::new(Dark, false);
        assert_eq!(now, Some(Dark));
        assert_eq!(word.changed(Dark), None);
        assert_eq!(word.changed(Light), Some(Light));
        assert_eq!(word.waited(Light), None);
    }

    #[test]
    fn a_guess_waits_for_the_portal_or_the_wait() {
        // The portal says dark: dark is the first word, never light.
        let (mut word, now) = AppearanceWord::new(Light, true);
        assert_eq!(now, None);
        assert_eq!(word.changed(Light), None, "the controls moved: no word");
        assert_eq!(word.changed(Dark), Some(Dark));
        assert_eq!(word.waited(Dark), None);
        assert_eq!(word.changed(Light), Some(Light));

        // The portal agrees with the guess (or never answers): the wait says it.
        let (mut word, _) = AppearanceWord::new(Light, true);
        assert_eq!(word.waited(Light), Some(Light));
        assert_eq!(word.changed(Light), None);
        assert_eq!(word.changed(Dark), Some(Dark));
    }
}
