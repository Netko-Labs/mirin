//! Compare with Cosmic Text on the same two bundled faces, including the
//! missing glyphs. No installed font or display is needed for these checks.

use super::*;
use cosmic_text::{Attrs, Family, fontdb};

const LILEX: &[u8] = include_bytes!("../../../../../assets/fonts/lilex/Lilex-Regular.ttf");
const PLEX: &[u8] =
    include_bytes!("../../../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");

fn fonts() -> FontSystem {
    let mut db = fontdb::Database::new();
    db.load_font_data(LILEX.to_vec());
    db.load_font_data(PLEX.to_vec());
    db.set_sans_serif_family("IBM Plex Sans");
    FontSystem::new_with_locale_and_db("en-US".into(), db)
}

fn style(text: &str, face: &'static str, id: usize) -> AttrsList {
    let mut attrs = AttrsList::new(&Attrs::new());
    attrs.add_span(
        0..text.len(),
        &Attrs::new().family(Family::Name(face)).metadata(id),
    );
    attrs
}

fn compare(words: &mut Words, fonts: &mut FontSystem, text: &str, attrs: &AttrsList) {
    let full = ShapeLine::new(fonts, text, attrs, Shaping::Advanced, 4);
    let cached = words.shape(fonts, text, attrs).expect("eligible line");
    // ShapeLine, ShapeWord and ShapeGlyph do not implement PartialEq.
    // Compare the complete records, including font identities, byte ranges,
    // offsets and advances. There is no stored snapshot of the debug format.
    assert_eq!(format!("{full:?}"), format!("{cached:?}"), "{text:?}");
}

#[test]
fn changed_adjacent_text_preserves_every_glyph_and_its_byte_range() {
    let mut fonts = fonts();
    let mut words = Words::default();
    for (face, id) in [
        ("Lilex", 3),
        ("Lilex", 4),
        ("IBM Plex Sans", 5),
        ("Lilex", 3),
    ] {
        for text in [
            " 0001 界 0002 界 ",
            "界  99999 界 界 1",
            "a界b世界! 111  世界",
            "  été café\u{301}   ",
            "naïve — 日本語 🖥️",
            "한글\u{3000}中\u{a0}文",
            "é\u{200b}  é\u{200b}",
            "一二三，四五六。",
            "a ≠ b   λ→π  ",
        ] {
            compare(&mut words, &mut fonts, text, &style(text, face, id));
        }
    }
}

#[test]
fn complex_lines_and_large_inputs_use_the_original_shaper() {
    let mut fonts = fonts();
    let mut words = Words::default();
    let long = "界".repeat(MAX_LINE_BYTES / 3 + 1);
    for text in [
        "",
        "plain",
        "abc אבג",
        "界\t1",
        "界\n2",
        "界\u{2029}x",
        &long,
    ] {
        assert!(
            words
                .shape(&mut fonts, text, &style(text, "Lilex", 1))
                .is_none()
        );
    }
    let text = "alpha 界";
    let mut attrs = style(text, "Lilex", 1);
    attrs.add_span(
        6..text.len(),
        &Attrs::new().family(Family::Name("IBM Plex Sans")),
    );
    assert!(words.shape(&mut fonts, text, &attrs).is_none());
    let incomplete = style("alpha", "Lilex", 1);
    assert!(words.shape(&mut fonts, text, &incomplete).is_none());
}

#[test]
fn stored_text_is_bounded_and_released_on_a_style_change() {
    let mut fonts = fonts();
    let mut words = Words::default();
    for i in 0..=MAX_WORDS {
        let text = format!("résumé{i}");
        let attrs = style(&text, "Lilex", 8);
        words.shape(&mut fonts, &text, &attrs).unwrap();
        assert!(words.words.len() <= MAX_WORDS);
    }
    assert!(!words.words.contains_key("résumé0"));
    let long = "é".repeat(MAX_WORD_BYTES);
    words
        .shape(&mut fonts, &long, &style(&long, "Lilex", 8))
        .unwrap();
    assert!(!words.words.contains_key(&long));
    compare(
        &mut words,
        &mut fonts,
        "été",
        &style("été", "IBM Plex Sans", 8),
    );
    assert_eq!(words.words.len(), 1);
    assert!(words.words.contains_key("été"));
}

#[test]
fn registering_fonts_drops_previous_fallback_results() {
    use crate::CosmicTextSystem;
    use std::borrow::Cow;
    use sumi::{FontRun, PlatformTextSystem, font, px};

    let system = CosmicTextSystem::new_without_system_fonts("Lilex");
    system.add_fonts(vec![Cow::Borrowed(LILEX)]).unwrap();
    let face = system.font_id(&font("Lilex")).unwrap();
    let text = "unit 界 界";
    let runs = [FontRun {
        font_id: face,
        len: text.len(),
    }];
    let _ = system.layout_line(text, px(14.), &runs);
    assert!(system.state().read().words.words.contains_key("界"));
    system.add_fonts(vec![Cow::Borrowed(PLEX)]).unwrap();
    assert!(system.state().read().words.words.is_empty());
}

#[test]
fn punctuation_layout_and_nonbreaking_spaces_match_the_full_line() {
    let mut fonts = fonts();
    let mut words = Words::default();
    // A punctuation pair can have a font-specific ligature across a Unicode
    // break. Check both the guarded and unguarded cases.
    let mut deferred = 0;
    for a in [
        "-", "/", "|", "!", "=", ",", "[", "]", "(", ".", "+", ":", "…", "\u{a0}",
    ] {
        for b in [">", "=", "/", "?", "-", "…", "界", "\u{a0}", "é"] {
            let text = format!("x界 {a}{b} 界 2");
            let attrs = style(&text, "Lilex", 2);
            if words.shape(&mut fonts, &text, &attrs).is_some() {
                compare(&mut words, &mut fonts, &text, &attrs);
            } else {
                deferred += 1;
            }
        }
    }
    assert!(deferred > 0);
}
