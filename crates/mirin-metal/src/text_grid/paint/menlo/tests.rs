use super::*;
use sumi::{font, FontStyle, FontWeight, TextSystem};
use sumi_apple::AppleTextSystem;

fn window() -> WindowTextSystem {
    let text = TextSystem::new(Arc::new(AppleTextSystem::new()));
    WindowTextSystem::new(Arc::new(text))
}

fn verify(
    system: &WindowTextSystem,
    size: Pixels,
    text: &str,
    runs: &[FontRun],
    menlo: &mut Menlo,
) {
    let plain = system.layout_grid_line(text, size, runs);
    let template = menlo
        .template(text, size, runs, system)
        .expect("system Menlo");
    assert_eq!(plain.width, template.width, "{text}");
    assert_eq!(plain.len, template.len);
    assert_eq!(plain.runs.len(), template.runs.len());
    for (expected, actual) in plain.runs.iter().zip(&template.runs) {
        assert_eq!(expected.font_id, actual.font_id);
        assert_eq!(expected.glyphs.len(), actual.glyphs.len());
        let bank = menlo.alphabet(actual.font_id);
        for (a, b) in expected.glyphs.iter().zip(&actual.glyphs) {
            assert_eq!(a.index, b.index);
            assert_eq!(a.position, b.position, "{text}");
            assert_eq!(a.is_emoji, b.is_emoji);
            let id = bank.map_or(b.id, |bank| bank.lookup(text, b.index, b.id));
            assert_eq!(a.id, id, "{text} at byte {}", b.index);
        }
    }
}

#[test]
fn all_printable_pairs_keep_their_glyphs_and_positions_in_each_system_face() {
    let system = window();
    let faces: Vec<_> = (0..4)
        .map(|i| {
            let mut descriptor = font("Menlo");
            if i & 1 != 0 {
                descriptor.weight = FontWeight::BOLD;
            }
            if i & 2 != 0 {
                descriptor.style = FontStyle::Italic;
            }
            system.resolve_font(&descriptor)
        })
        .collect();
    for size in [px(13.), px(18.5)] {
        let mut menlo = Menlo::default();
        for &font_id in &faces {
            for a in b' '..=b'~' {
                let text: String = (b' '..=b'~').flat_map(|b| [a as char, b as char]).collect();
                verify(
                    &system,
                    size,
                    &text,
                    &[FontRun {
                        font_id,
                        len: text.len(),
                    }],
                    &mut menlo,
                );
            }
        }
        for i in 0..16 {
            let fields = [
                format!("log-{i:03} "),
                "123中文456".into(),
                format!("JK.界/{i:x}"),
                "fi fl ffi!".into(),
            ];
            let runs: Vec<_> = fields
                .iter()
                .zip(&faces)
                .map(|(s, &font_id)| FontRun {
                    len: s.len(),
                    font_id,
                })
                .collect();
            verify(&system, size, &fields.concat(), &runs, &mut menlo);
        }
    }
}

#[test]
fn refuse_contextual_text_and_other_faces() {
    for text in [
        "1234 e\u{301}",
        "x👩‍🚀1234",
        "12界\u{fe0f}ab",
        "125مرحبا",
        "a\tcounter",
    ] {
        assert!(mask(text, &mut String::new()).is_none());
    }
    let system = window();
    let text = "office 12";
    let runs = &[FontRun {
        font_id: system.resolve_font(&font("Helvetica")),
        len: text.len(),
    }];
    assert!(Menlo::default()
        .template(text, px(13.), runs, &system)
        .is_none());
}
