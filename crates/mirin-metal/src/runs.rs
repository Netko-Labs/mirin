//! Styled runs in an `input` (`InputProps::runs`): the driver says how parts
//! of the text are drawn (a color, a weight, italic, a wash behind them, an
//! underline, a strikethrough) and which paragraphs are drawn at another
//! size, and a run can take presses (`press`). The text stays the driver's
//! value; runs only change how it is drawn, so the caret, the selection and
//! every edit work as they do in plain text. An app that formats Markdown as
//! it is typed (a note's `**bold**` drawn bold, its markers faded) is the use.
//!
//! Runs are UTF-16 offsets into the value, as the selection is. Where runs
//! overlap the later one wins, attribute by attribute; a composition's
//! underline is drawn over them all.

use std::ops::Range;

use sumi::{px, rgba, FontStyle, HighlightStyle, Hsla, Pixels, StrikethroughStyle, UnderlineStyle};

use crate::tree::{parse_color, InputRun};

/// Runs past this many are not drawn (the driver is a trust boundary).
pub(crate) const MAX_RUNS: usize = 8192;
/// A run's `size` is kept inside this range.
const SIZE_RANGE: (f32, f32) = (4.0, 200.0);

/// In the host binary while its fields draw styled runs (a driver's check).
pub(crate) const RUNS_MARKER: &str = "MIRIN_METAL_RUNS";

/// The char index of each UTF-16 offset of a buffer: where each char starts
/// in UTF-16 units, and one past the end.
pub(crate) struct Units(Vec<usize>);

impl Units {
    pub(crate) fn new(buffer: &str) -> Self {
        let mut units = Vec::with_capacity(buffer.len() + 1);
        let mut at = 0;
        for ch in buffer.chars() {
            units.push(at);
            at += ch.len_utf16();
        }
        units.push(at);
        Self(units)
    }

    /// The char at UTF-16 `offset` (clamped; inside a char, that char).
    pub(crate) fn char_at(&self, offset: usize) -> usize {
        self.0
            .partition_point(|&unit| unit <= offset)
            .saturating_sub(1)
    }

    /// Where char `index` starts, in UTF-16 units (clamped).
    pub(crate) fn offset_of(&self, index: usize) -> usize {
        self.0[index.min(self.0.len() - 1)]
    }

    /// A run's chars.
    fn chars(&self, run: &InputRun) -> Range<usize> {
        let start = self.char_at(run.start);
        start..self.char_at(run.end.max(run.start)).max(start)
    }
}

/// How a field's text is drawn: its highlights (sorted, apart), each
/// paragraph's size (`None`: the field's own; empty: none is sized), and
/// the stretches drawn in another family (sorted, apart; `true` monospace,
/// `false` the body font).
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Styled {
    pub(crate) highlights: Vec<(Range<usize>, HighlightStyle)>,
    pub(crate) sizes: Vec<Option<Pixels>>,
    pub(crate) families: Vec<(Range<usize>, bool)>,
}

/// The runs of a field holding `buffer`, drawn as `text` whose buffer chars
/// start at `bytes` (`Display::buffer_bytes`), with `over` (a composition's
/// underline) drawn on top.
pub(crate) fn style(
    runs: &[InputRun],
    buffer: &str,
    text: &str,
    bytes: &[usize],
    over: Option<(Range<usize>, HighlightStyle)>,
) -> Styled {
    let units = Units::new(buffer);
    let byte = |index: usize| bytes[index.min(bytes.len() - 1)];
    let mut layers = Vec::new();
    let mut sized = Vec::new();
    let mut families = Vec::new();
    for run in runs.iter().take(MAX_RUNS) {
        let chars = units.chars(run);
        let range = byte(chars.start)..byte(chars.end);
        if let Some(mono) = run.mono.filter(|_| !range.is_empty()) {
            families.push((range.clone(), mono));
        }
        if let Some(size) = run.size.filter(|size| size.is_finite()) {
            sized.push((range.clone(), size.clamp(SIZE_RANGE.0, SIZE_RANGE.1)));
        }
        let look = highlight(run);
        if !range.is_empty() && look != HighlightStyle::default() {
            layers.push((range, look));
        }
    }
    layers.extend(over);
    trace_once();
    Styled {
        highlights: flatten(&layers),
        sizes: paragraph_sizes(text, &sized),
        families: crate::runs::families::flatten(&families),
    }
}

/// Say once, in the trace, that this host draws runs.
pub(crate) fn trace_once() {
    thread_local!(static TRACED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if !TRACED.with(|traced| traced.replace(true)) {
        crate::trace::log(format_args!("{RUNS_MARKER}: a field drew styled runs"));
    }
}

/// The run (its index) that takes a press on buffer char `index`: the last
/// pressable run holding it.
pub(crate) fn pressed(runs: &[InputRun], buffer: &str, index: usize) -> Option<usize> {
    let units = Units::new(buffer);
    runs.iter()
        .take(MAX_RUNS)
        .enumerate()
        .rev()
        .find(|(_, run)| run.press && units.chars(run).contains(&index))
        .map(|(at, _)| at)
}

/// A run's text color as GPUI takes it: opaque, with its alpha as a fade.
/// GPUI blends a highlight's color over the field's text color, so a
/// translucent run (a Markdown marker at `#1d1d1f55` over `#1d1d1f` text)
/// would come out at the text's full ink; a fade multiplies the alpha in
/// after the blend instead.
fn ink(color: u32) -> (Hsla, Option<f32>) {
    let alpha = (color & 0xff) as f32 / 255.0;
    let opaque = rgba(color | 0xff).into();
    (opaque, (alpha < 1.0).then_some(1.0 - alpha))
}

fn highlight(run: &InputRun) -> HighlightStyle {
    let parsed = |value: &Option<String>| value.as_deref().and_then(parse_color);
    let (color, fade_out) = parsed(&run.color).map(ink).unzip();
    HighlightStyle {
        color,
        background_color: parsed(&run.background).map(|color| rgba(color).into()),
        font_weight: run.weight.map(crate::fonts::font_weight),
        font_style: run.italic.then_some(FontStyle::Italic),
        underline: run.underline.then_some(UnderlineStyle {
            thickness: px(1.0),
            color: None,
            wavy: false,
        }),
        strikethrough: run.strikethrough.then_some(StrikethroughStyle {
            thickness: px(1.0),
            color: None,
        }),
        fade_out: fade_out.flatten(),
    }
}

/// `top` over `base`, attribute by attribute; a color and its fade (`ink`)
/// travel together.
fn merge(base: HighlightStyle, top: HighlightStyle) -> HighlightStyle {
    let (color, fade_out) = if top.color.is_some() {
        (top.color, top.fade_out)
    } else {
        (base.color, top.fade_out.or(base.fade_out))
    };
    HighlightStyle {
        color,
        fade_out,
        font_weight: top.font_weight.or(base.font_weight),
        font_style: top.font_style.or(base.font_style),
        background_color: top.background_color.or(base.background_color),
        underline: top.underline.or(base.underline),
        strikethrough: top.strikethrough.or(base.strikethrough),
    }
}

/// `highlights` (sorted, apart) with the words in `selected` drawn in
/// `color` on top of everything else there: a field's `selectionTextColor`.
pub(crate) fn with_selected_words(
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    selected: Range<usize>,
    color: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if selected.is_empty() {
        return highlights;
    }
    let mut layers = highlights;
    layers.push((
        selected,
        HighlightStyle {
            color: Some(color),
            ..HighlightStyle::default()
        },
    ));
    flatten(&layers)
}

/// `highlights` (sorted, apart) with each of `words` drawn in its color on
/// top of the runs there, later ones on top: the words of a field's
/// highlights that have a `textColor` (find's matches on a deep wash).
pub(crate) fn with_words(
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    words: &[(Range<usize>, Hsla)],
) -> Vec<(Range<usize>, HighlightStyle)> {
    if words.iter().all(|(range, _)| range.is_empty()) {
        return highlights;
    }
    let mut layers = highlights;
    layers.extend(
        words
            .iter()
            .filter(|(range, _)| !range.is_empty())
            .map(|(range, color)| {
                (
                    range.clone(),
                    HighlightStyle {
                        color: Some(*color),
                        ..HighlightStyle::default()
                    },
                )
            }),
    );
    flatten(&layers)
}

/// Overlapping layers as GPUI takes highlights: sorted ranges that don't
/// overlap, each the layers over it merged in order (a later one on top).
pub(crate) fn flatten(
    layers: &[(Range<usize>, HighlightStyle)],
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut edges: Vec<usize> = layers
        .iter()
        .flat_map(|(range, _)| [range.start, range.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for pair in edges.windows(2) {
        let piece = pair[0]..pair[1];
        let mut look = None;
        for (range, style) in layers {
            if range.start <= piece.start && piece.end <= range.end {
                look = Some(merge(look.unwrap_or_default(), *style));
            }
        }
        let Some(look) = look else {
            continue;
        };
        match out.last_mut() {
            Some((last, style)) if last.end == piece.start && *style == look => {
                last.end = piece.end;
            }
            _ => out.push((piece, look)),
        }
    }
    out
}

/// Each paragraph of `text` (between newlines) at the largest size of the
/// sized runs over it (or starting in it, when it is empty); `[]` when no
/// run is sized.
fn paragraph_sizes(text: &str, sized: &[(Range<usize>, f32)]) -> Vec<Option<Pixels>> {
    if sized.is_empty() {
        return Vec::new();
    }
    let mut sizes = Vec::new();
    let mut start = 0;
    for paragraph in text.split('\n') {
        let end = start + paragraph.len();
        let size = sized
            .iter()
            .filter(|(range, _)| {
                (range.start < end && range.end > start)
                    || (start <= range.start && range.start <= end)
            })
            .map(|(_, size)| *size)
            .fold(None, |most: Option<f32>, size| {
                Some(most.map_or(size, |most| most.max(size)))
            });
        sizes.push(size.map(px));
        start = end + 1;
    }
    sizes
}

pub(crate) mod families;

#[cfg(test)]
mod tests;
