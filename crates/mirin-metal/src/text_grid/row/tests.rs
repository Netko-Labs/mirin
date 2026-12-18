use super::{FontRun, Row, Rule};
use crate::text_grid::{GridSpan, Underline};

fn span(x: u32, width: u32, text: &str) -> GridSpan {
    GridSpan {
        x,
        width,
        text: text.into(),
        ..GridSpan::default()
    }
}

fn placed(row: &Row) -> Vec<(&str, u32, u32, bool)> {
    row.clusters
        .iter()
        .map(|c| (&row.text[c.start..c.end], c.x, c.width, c.is_centred))
        .collect()
}

#[test]
fn a_character_a_column_unless_the_counts_differ() {
    let row = Row::new(
        &[
            span(0, 3, "a b"),
            span(5, 2, "日"),
            span(7, 1, "e\u{301}"),
            span(8, 2, "👩‍🚀"),
        ],
        0xffffffff,
    );
    assert_eq!(
        placed(&row),
        [
            ("a", 0, 1, false),
            ("b", 2, 1, false),
            ("日", 5, 2, true),
            ("e\u{301}", 7, 1, true),
            ("👩‍🚀", 8, 2, true),
        ]
    );
    // Every byte of a cluster finds it; a space finds none.
    let wide = row.text.find('日').expect("the wide character is shaped");
    assert_eq!(row.cluster_at(wide + 2), Some(2));
    assert_eq!(row.cluster_at(1), None);
}

#[test]
fn box_drawing_leaves_the_text_and_joins_into_runs() {
    let row = Row::new(&[span(0, 6, "┌──x─┐"), span(6, 2, "██")], 0xffffffff);
    let runs: Vec<_> = row
        .shapes
        .iter()
        .map(|run| (run.character, run.x, run.count))
        .collect();
    assert_eq!(
        runs,
        [
            ('┌', 0, 1),
            ('─', 1, 2),
            ('─', 4, 1),
            ('┐', 5, 1),
            ('█', 6, 2)
        ]
    );
    assert_eq!(placed(&row), [("x", 3, 1, false)]);
    assert_eq!(row.text, "   x    ");
}

#[test]
fn neighbours_of_one_look_share_a_font_run_and_a_fill() {
    let with = |x, bold, background: &str| GridSpan {
        bold,
        background: Some(background.into()),
        ..span(x, 2, "ab")
    };
    let row = Row::new(
        &[
            with(0, false, "#111111"),
            with(2, false, "#111111"),
            with(4, true, "#222222"),
        ],
        0xffffffff,
    );
    let font = |len, bold| FontRun {
        len,
        bold,
        italic: false,
    };
    assert_eq!(row.fonts, [font(4, false), font(2, true)]);
    let fills: Vec<_> = row.fills.iter().map(|fill| (fill.x, fill.width)).collect();
    assert_eq!(fills, [(0, 4), (4, 2)]);
}

#[test]
fn a_control_character_draws_nothing_and_keeps_its_column() {
    let row = Row::new(&[span(0, 3, "a\nb")], 0xffffffff);
    assert_eq!(placed(&row), [("a", 0, 1, false), ("b", 2, 1, false)]);
    assert!(!row.text.contains('\n'));
}

#[test]
fn an_underline_takes_its_own_colour_and_a_span_may_have_both_lines() {
    let row = Row::new(
        &[GridSpan {
            underline: Some(Underline::Curly),
            underline_color: Some("#ff0000".into()),
            line_through: true,
            ..span(1, 2, "no")
        }],
        0xffffffff,
    );
    assert_eq!(row.rules[0].kind, Rule::Under(Underline::Curly));
    assert_eq!(row.rules[1].kind, Rule::Through);
    assert_ne!(row.rules[0].color, row.rules[1].color);
}

#[test]
fn two_scalar_flags_and_variation_sequences_stay_in_one_wide_cell() {
    let row = Row::new(
        &[span(0, 2, "🇨🇴"), span(2, 2, "❤️"), span(4, 2, "éß")],
        0xffffffff,
    );
    assert_eq!(
        placed(&row),
        [
            ("🇨🇴", 0, 2, true),
            ("❤️", 2, 2, true),
            ("é", 4, 1, false),
            ("ß", 5, 1, false)
        ]
    );
    for last in [None, Some(0), Some(1), Some(2), Some(3)] {
        for byte in (0..=row.text.len()).rev() {
            assert_eq!(row.glyph_cluster(byte, last), row.cluster_at(byte));
        }
    }
}
