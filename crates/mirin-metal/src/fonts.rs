//! A text's weight, its family and its figures: the nine CSS weights drawn as
//! asked (`Weight`); the family words are set in (`pick_sans`) and code is
//! (`pick_mono`); `display`, the
//! family numbers and large titles are set in, the display cut of the words'
//! own family (`pick_display`); and `tabular`, figures of one width.
//!
//! GPUI's text system already finds the face nearest a weight, and draws a
//! variable face (one with a weight axis) at any weight on it (sumi's
//! `cosmic_text_system.rs`); the protocol took only `normal` to `bold`, so a
//! Light or Thin cut was never asked for. A host that takes all nine says
//! `"fontWeights":true` in its `protocol` line, and one that takes a text's
//! `display` says `"displayFont":true`: one from before refuses a tree with
//! either, so a driver sends them only to a host that said so.

use std::sync::{Arc, OnceLock};

use sumi::{FontFeatures, FontWeight, SharedString};

use crate::render::{fontconfig_families, sans_family};
use crate::tree::Weight;

/// In the host binary while it draws all nine weights (`fontWeights`).
pub const FONT_WEIGHTS_MARKER: &str = "MIRIN_METAL_FONT_WEIGHTS";

/// In the host binary while a text may ask for the display cut (`displayFont`).
pub const DISPLAY_FONT_MARKER: &str = "MIRIN_METAL_DISPLAY_FONT";

/// In the host binary while a text may ask for figures of one width
/// (`tabularFigures`).
pub const TABULAR_FIGURES_MARKER: &str = "MIRIN_METAL_TABULAR_FIGURES";

/// What a family's display cut is called after its own name: Inter's is
/// Inter Display.
const DISPLAY_CUT: &str = " Display";

/// The OpenType features of a `tabular` text: `tnum`, figures of one width,
/// so a count that ticks keeps its place and a column of numbers lines up.
/// A family without the feature draws its own figures.
pub(crate) fn tabular_figures() -> FontFeatures {
    static FEATURES: OnceLock<FontFeatures> = OnceLock::new();
    FEATURES
        .get_or_init(|| FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)])))
        .clone()
}

/// The weight GPUI is asked for: CSS's number for each name.
pub(crate) fn font_weight(weight: Weight) -> FontWeight {
    match weight {
        Weight::Thin => FontWeight::THIN,
        Weight::Extralight => FontWeight::EXTRA_LIGHT,
        Weight::Light => FontWeight::LIGHT,
        Weight::Normal => FontWeight::NORMAL,
        Weight::Medium => FontWeight::MEDIUM,
        Weight::Semibold => FontWeight::SEMIBOLD,
        Weight::Bold => FontWeight::BOLD,
        Weight::Extrabold => FontWeight::EXTRA_BOLD,
        Weight::Black => FontWeight::BLACK,
    }
}

/// The display cut's family, resolved once (`pick_display`):
/// `MIRIN_METAL_DISPLAY_FONT` when the app registered it (`app_fonts.rs`)
/// or fontconfig has it, else the words' own
/// family's display cut when fontconfig has that (Inter Display for Inter),
/// else the words' family itself.
pub(crate) fn display_family() -> SharedString {
    static FAMILY: OnceLock<SharedString> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let named = std::env::var("MIRIN_METAL_DISPLAY_FONT").ok();
            pick_display(named.as_deref(), &sans_family(), |pattern| {
                crate::app_fonts::with_app_families(
                    pattern,
                    crate::app_fonts::families(),
                    fontconfig_families,
                )
            })
            .into()
        })
        .clone()
}

/// The words' family from the override (`MIRIN_METAL_FONT`) and fontconfig,
/// `families` giving every family name fontconfig matches for a name: the
/// named family when fontconfig has it, else what it matches for
/// `sans-serif`; `None` when fontconfig answers nothing. A named family it
/// lacks is passed over, said on stderr: the text system would draw it in
/// its fallback face, which has no weights.
pub(crate) fn pick_sans(
    named: Option<&str>,
    families: impl Fn(&str) -> Vec<String>,
) -> Option<String> {
    if let Some(named) = named.map(str::trim).filter(|named| !named.is_empty()) {
        // sumi resolves this name through Core Text. A separately installed
        // fontconfig can otherwise substitute its own generic sans family.
        #[cfg(target_os = "macos")]
        if named == ".SystemUIFont" {
            return Some(named.to_owned());
        }
        if let Some(family) = installed(named, &families(named)) {
            return Some(family);
        }
        eprintln!("mirin-metal: fontconfig has no {named:?} (MIRIN_METAL_FONT); using sans-serif");
    }
    families("sans-serif").into_iter().next()
}

/// The monospace family of a platform without fontconfig, one with a bold and
/// an italic face of its own. There is no family called "monospace" there: the
/// text system drew it in its fallback face, which has neither.
pub(crate) const PLATFORM_MONO: Option<&str> = if cfg!(target_os = "macos") {
    Some("Menlo")
} else if cfg!(target_os = "windows") {
    Some("Consolas")
} else {
    None
};

/// The monospace family from the override (`MIRIN_METAL_MONO_FONT`), the
/// `platform`'s own, and fontconfig: the named family when the app registered
/// it or fontconfig has it, else fontconfig's `monospace`. Where the platform
/// has its own, fontconfig says nothing of what is installed (Homebrew's
/// knows other folders), so the name is taken at its word.
pub(crate) fn pick_mono(
    named: Option<&str>,
    platform: Option<&str>,
    families: impl Fn(&str) -> Vec<String>,
) -> String {
    let named = named.map(str::trim).filter(|named| !named.is_empty());
    if let Some(named) = named {
        match (installed(named, &families(named)), platform) {
            (Some(family), _) => return family,
            (None, Some(_)) => return named.to_owned(),
            (None, None) => eprintln!(
                "mirin-metal: fontconfig has no {named:?} (MIRIN_METAL_MONO_FONT); using monospace"
            ),
        }
    }
    platform
        .map(str::to_owned)
        .or_else(|| families("monospace").into_iter().next())
        .unwrap_or_else(|| "monospace".to_owned())
}

/// The display family for words in `sans`: the override when fontconfig has
/// it, else `sans`'s own display cut when fontconfig has that, else `sans`.
/// Numbers and large titles are always set in the words' family: words in
/// Noto Sans never get Inter Display numbers beside them, though Inter is
/// installed (before, the display cut was Inter Display whatever the words
/// were set in).
pub(crate) fn pick_display(
    named: Option<&str>,
    sans: &str,
    families: impl Fn(&str) -> Vec<String>,
) -> String {
    if let Some(named) = named.map(str::trim).filter(|named| !named.is_empty()) {
        if let Some(family) = installed(named, &families(named)) {
            return family;
        }
    }
    let cut = format!("{sans}{DISPLAY_CUT}");
    installed(&cut, &families(&cut)).unwrap_or_else(|| sans.to_owned())
}

/// `family` as fontconfig spells it, when it is among the names fontconfig
/// matched for it: it always matches something, so a name it lacks comes
/// back as another family. Its own spelling, since the text system looks a
/// family up by its exact name ("inter" finds Inter's faces as "Inter").
fn installed(family: &str, matched: &[String]) -> Option<String> {
    matched
        .iter()
        .find(|name| name.eq_ignore_ascii_case(family))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::{font_weight, pick_display, pick_mono, pick_sans};
    use crate::tree::{parse_tree, NodeSpec, Weight};
    use sumi::FontWeight;

    fn text_weight(json_weight: &str) -> Weight {
        let json = format!(
            r#"{{"type":"text","props":{{"weight":"{json_weight}","display":true}},"children":["42"]}}"#
        );
        match parse_tree(&json).expect("a named weight parses") {
            NodeSpec::Text { props, .. } => {
                assert!(props.display);
                props.weight
            }
            other => panic!("not a text: {other:?}"),
        }
    }

    #[test]
    fn the_light_weights_are_drawn_as_asked_not_clamped_to_normal() {
        // Before, "light" did not parse and nothing lighter than 400 was asked of GPUI.
        let asked = [
            ("thin", 100.0),
            ("extralight", 200.0),
            ("light", 300.0),
            ("normal", 400.0),
            ("medium", 500.0),
            ("semibold", 600.0),
            ("bold", 700.0),
            ("extrabold", 800.0),
            ("black", 900.0),
        ];
        for (name, number) in asked {
            assert_eq!(font_weight(text_weight(name)), FontWeight(number), "{name}");
        }
    }

    #[test]
    fn an_unknown_weight_is_refused() {
        let json = r#"{"type":"text","props":{"weight":"300"},"children":["42"]}"#;
        assert!(
            parse_tree(json).is_err(),
            "numbers are the driver's to name"
        );
    }

    /// fontconfig on a machine with Inter and Noto Sans: its own name for an
    /// installed family (and the second name a face is listed under), else
    /// its nearest, Noto Sans, the way `fc-match` answers.
    fn fedora(pattern: &str) -> Vec<String> {
        // fontconfig matches a family whatever its case, and answers in its own.
        let names: &[&str] = match pattern.to_ascii_lowercase().as_str() {
            "inter" => &["Inter"],
            "inter light" => &["Inter", "Inter Light"],
            "inter display" => &["Inter Display"],
            _ => &["Noto Sans"],
        };
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn code_is_set_in_the_named_family_or_the_platforms() {
        assert_eq!(pick_mono(Some(" inter "), None, fedora), "Inter");
        // fontconfig lacks it: its own monospace, whatever that is here.
        assert_eq!(pick_mono(Some("Missing"), None, fedora), "Noto Sans");
        assert_eq!(pick_mono(None, None, fedora), "Noto Sans");
        assert_eq!(pick_mono(None, None, nothing), "monospace");
        // macOS: Menlo, or the name as it is; fontconfig isn't believed.
        assert_eq!(pick_mono(None, Some("Menlo"), fedora), "Menlo");
        assert_eq!(pick_mono(Some(""), Some("Menlo"), nothing), "Menlo");
        assert_eq!(
            pick_mono(Some("JetBrains Mono"), Some("Menlo"), nothing),
            "JetBrains Mono"
        );
    }

    fn nothing(_: &str) -> Vec<String> {
        Vec::new()
    }

    #[test]
    fn a_tabular_text_asks_for_figures_of_one_width() {
        let json = r#"{"type":"text","props":{"tabular":true,"size":13},"children":["10.0.2.15"]}"#;
        match parse_tree(json).expect("a tabular text parses") {
            NodeSpec::Text { props, .. } => assert!(props.tabular),
            other => panic!("not a text: {other:?}"),
        }
        assert_eq!(
            super::tabular_figures().tag_value_list(),
            &[("tnum".to_owned(), 1)]
        );
        let plain = r#"{"type":"text","props":{},"children":["Network"]}"#;
        match parse_tree(plain).expect("a text parses") {
            NodeSpec::Text { props, .. } => assert!(!props.tabular),
            other => panic!("not a text: {other:?}"),
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_native_ui_font_bypasses_fontconfig() {
        assert_eq!(
            pick_sans(Some(".SystemUIFont"), fedora).as_deref(),
            Some(".SystemUIFont")
        );
    }

    #[test]
    fn the_words_are_in_the_named_family_only_when_fontconfig_has_it() {
        assert_eq!(pick_sans(Some("Inter"), fedora).as_deref(), Some("Inter"));
        // In fontconfig's own spelling: the text system looks families up by name.
        assert_eq!(pick_sans(Some(" inter "), fedora).as_deref(), Some("Inter"));
        // A face's second name counts: fontconfig has it.
        assert_eq!(
            pick_sans(Some("Inter Light"), fedora).as_deref(),
            Some("Inter Light")
        );
        // Not installed: fontconfig's sans-serif, not a family drawn in a weightless fallback.
        assert_eq!(
            pick_sans(Some("Fira Sans"), fedora).as_deref(),
            Some("Noto Sans")
        );
        // None named, or blank: sans-serif.
        assert_eq!(pick_sans(None, fedora).as_deref(), Some("Noto Sans"));
        assert_eq!(pick_sans(Some("  "), fedora).as_deref(), Some("Noto Sans"));
        // No fontconfig: the caller's fallback.
        assert_eq!(pick_sans(Some("Inter"), nothing), None);
    }

    #[test]
    fn the_display_cut_follows_the_words_family() {
        // Words in Inter: numbers in Inter Display.
        assert_eq!(pick_display(None, "Inter", fedora), "Inter Display");
        // Words in Noto Sans, though Inter Display is installed: numbers in
        // Noto Sans too (before, Inter Display numbers sat beside Noto words).
        assert_eq!(pick_display(None, "Noto Sans", fedora), "Noto Sans");
        // A family with no display cut draws display text as any other.
        assert_eq!(pick_display(None, "Inter Display", fedora), "Inter Display");
        assert_eq!(pick_display(None, "Inter", nothing), "Inter");
    }

    #[test]
    fn the_display_override_counts_only_when_fontconfig_has_it() {
        assert_eq!(
            pick_display(Some(" inter display "), "Noto Sans", fedora),
            "Inter Display"
        );
        // Not installed, or blank: the words' own cut.
        assert_eq!(
            pick_display(Some("Fira Sans"), "Inter", fedora),
            "Inter Display"
        );
        assert_eq!(pick_display(Some("  "), "Inter", fedora), "Inter Display");
    }
}
