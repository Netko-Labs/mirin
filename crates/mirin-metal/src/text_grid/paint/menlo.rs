//! Grid cells in the system Menlo faces have identical advances for ASCII
//! letters and digits. Keep spaces, punctuation, Han fallback and every font
//! boundary in the line Core Text sees. A counter or log line with new
//! values then reuses Sumi's existing layout, with the actual glyph IDs
//! supplied at paint. Never retain a face or a template beyond this draw.

use std::sync::Arc;
use sumi::{px, FontId, FontRun, GlyphId, LineLayout, Pixels, WindowTextSystem};

const LETTERS: &str = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

pub(super) struct Alphabet {
    face: FontId,
    glyphs: [GlyphId; 128],
}

impl Alphabet {
    fn new(face: FontId, size: Pixels, system: &WindowTextSystem) -> Option<Self> {
        if system.get_font_for_id(face)?.family.as_ref() != "Menlo"
            || crate::app_fonts::families()
                .iter()
                .any(|s| s.eq_ignore_ascii_case("Menlo"))
        {
            return None;
        }
        let run = FontRun {
            font_id: face,
            len: LETTERS.len(),
        };
        let line = system.layout_grid_line(LETTERS, size, &[run]);
        let [run] = &line.runs[..] else { return None };
        if run.font_id != face || run.glyphs.len() != LETTERS.len() || line.width <= px(0.) {
            return None;
        }
        let step = line.width / LETTERS.len() as f32;
        let mut glyphs = [GlyphId(0); 128];
        for (index, glyph) in run.glyphs.iter().enumerate() {
            if glyph.index != index
                || glyph.id.0 == 0
                || glyph.is_emoji
                || glyph.position.y != px(0.)
                || (glyph.position.x - step * index as f32).abs() > px(0.001)
            {
                return None;
            }
            glyphs[LETTERS.as_bytes()[index] as usize] = glyph.id;
        }
        Some(Self { face, glyphs })
    }

    pub(super) fn lookup(&self, text: &str, index: usize, original: GlyphId) -> GlyphId {
        match text.as_bytes().get(index) {
            Some(&ch) if ch.is_ascii_alphanumeric() => self.glyphs[ch as usize],
            _ => original,
        }
    }
}

#[derive(Default)]
pub(super) struct Menlo {
    faces: Vec<Alphabet>,
    disabled: bool,
    pattern: String,
    validated: Option<Arc<LineLayout>>,
}

impl Menlo {
    pub(super) fn alphabet(&self, face: FontId) -> Option<&Alphabet> {
        self.faces.iter().find(|bank| bank.face == face)
    }

    pub(super) fn template(
        &mut self,
        text: &str,
        size: Pixels,
        runs: &[FontRun],
        system: &WindowTextSystem,
    ) -> Option<Arc<LineLayout>> {
        if self.disabled || !(8..=512).contains(&text.len()) || runs.len() > 96 {
            return None;
        }
        mask(text, &mut self.pattern)?;
        for run in runs {
            if self.alphabet(run.font_id).is_none() {
                let Some(bank) = Alphabet::new(run.font_id, size, system) else {
                    self.disabled = true;
                    return None;
                };
                self.faces.push(bank);
            }
        }
        let line = system.layout_grid_line(&self.pattern, size, runs);
        // The layout cache keys the exact masked bytes, face runs and
        // size. A shared layout already passed the same index checks.
        if self
            .validated
            .as_ref()
            .is_some_and(|last| Arc::ptr_eq(last, &line))
        {
            return Some(line);
        }
        // A substitution must never cross a ligature, move to a fallback
        // face or change the original byte indices.
        let mut indices = text.char_indices();
        for run in &line.runs {
            let bank = self.alphabet(run.font_id);
            for glyph in &run.glyphs {
                let (index, ch) = indices.next()?;
                if glyph.index != index
                    || (ch.is_ascii_alphanumeric()
                        && (glyph.id != bank?.glyphs[b'x' as usize]
                            || glyph.position.y != px(0.)
                            || glyph.is_emoji))
                {
                    return None;
                }
            }
        }
        if indices.next().is_some() {
            return None;
        }
        self.validated = Some(line.clone());
        Some(line)
    }
}

fn mask(text: &str, pattern: &mut String) -> Option<()> {
    pattern.clear();
    let mut changed = false;
    for ch in text.chars() {
        match ch {
            '0'..='9' | 'a'..='z' | 'A'..='Z' => {
                changed = true;
                pattern.push('x');
            }
            ' '..='~' | '\u{4e00}'..='\u{9fff}' => pattern.push(ch),
            _ => return None,
        }
    }
    changed.then_some(())
}

#[cfg(test)]
mod tests;
