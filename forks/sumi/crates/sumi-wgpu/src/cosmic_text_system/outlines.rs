//! mirin: the last glyphs' outlines as the font's hinting left them. A glyph
//! is drawn at up to four places in part of a pixel, each a picture of its
//! own, and hinting it (the font's own program, most of the time a glyph
//! takes) gives the same outline for every one: a line of text that slides a
//! few pixels a letter hinted each of its glyphs four times.

use super::*;
use swash::{
    scale::{
        image::{Content, Image},
        outline::Outline,
    },
    zeno::{Mask, Origin, Scratch},
};

/// Outlines kept: the letters of a text or two at their sizes. Then all go.
const MOST: usize = 256;

/// What an outline depends on: the face at its weight, the glyph, and the
/// size in device pixels.
type Key = (FontId, u16, u32);

#[derive(Default)]
pub(super) struct Outlines {
    kept: HashMap<Key, Outline>,
    scratch: Scratch,
}

impl Outlines {
    pub(super) fn key(font: FontId, glyph: u16, size: f32) -> Key {
        (font, glyph, size.to_bits())
    }

    pub(super) fn keep(&mut self, key: Key, outline: Outline) {
        if self.kept.len() >= MOST {
            self.kept.clear();
        }
        self.kept.insert(key, outline);
    }

    /// The glyph's picture from its kept outline, as `swash::scale::Render`
    /// makes one from `Source::Outline`.
    pub(super) fn draw(&mut self, key: &Key, format: Format, offset: Vector) -> Option<Image> {
        let outline = self.kept.get(key)?;
        let mut image = Image::new();
        image.placement = Mask::with_scratch(outline.path(), &mut self.scratch)
            .format(format)
            .origin(Origin::BottomLeft)
            .offset(offset)
            .render_offset(offset)
            .inspect(|format, width, height| {
                image.data.resize(format.buffer_size(width, height), 0);
            })
            .render_into(&mut image.data[..], None);
        image.content = if format == Format::Alpha {
            Content::Mask
        } else {
            Content::SubpixelMask
        };
        image.source = Source::Outline;
        Some(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi::{GlyphId, px};

    /// Every letter at every place in a pixel, each drawn from the outline
    /// its first place left, is what the rasterizer draws of it alone.
    #[test]
    fn a_glyph_from_a_kept_outline_is_the_rasterizers_own() -> Result<()> {
        let font = Cow::Borrowed(
            include_bytes!("../../../../assets/fonts/lilex/Lilex-Regular.ttf").as_slice(),
        );
        let text_system = CosmicTextSystem::new_without_system_fonts("Lilex");
        text_system.add_fonts(vec![font])?;
        let font_id = text_system.font_id(&sumi::font("Lilex"))?;
        let mut state = text_system.state().write();
        let mut context = ScaleContext::new();
        let mut drawn = 0;
        let sizes = [(13.0, 1.0), (13.0, 1.5), (12.5, 1.25), (31.0, 2.0)];
        for ((size, scale), letter) in sizes.into_iter().cartesian_product(' '..='~') {
            let loaded = state.loaded_fonts[font_id.0].font().clone();
            let glyph = loaded.as_swash().charmap().map(letter);
            for (x, subpixel) in (0..SUBPIXEL_VARIANTS_X).cartesian_product([false, true]) {
                let params = RenderGlyphParams {
                    font_id,
                    glyph_id: GlyphId(glyph.into()),
                    font_size: px(size),
                    subpixel_variant: point(x, 0),
                    scale_factor: scale,
                    is_emoji: false,
                    subpixel_rendering: subpixel,
                    dilation: 0,
                };
                let ours = state.render_glyph_image(&params)?;
                let mut scaler = context
                    .builder(loaded.as_swash())
                    .size(size * scale)
                    .hint(true)
                    .build();
                let format = if subpixel {
                    Format::subpixel_bgra()
                } else {
                    Format::Alpha
                };
                let theirs = Render::new(&[Source::Bitmap(StrikeWith::ExactSize), Source::Outline])
                    .format(format)
                    .offset(Vector::new(
                        x as f32 / SUBPIXEL_VARIANTS_X as f32 / scale,
                        0.0,
                    ))
                    .render(&mut scaler, glyph)
                    .context("a picture")?;
                assert_eq!(ours.data, theirs.data, "{letter} at {size} x {scale}, {x}");
                let place = |image: &Image| {
                    let at = image.placement;
                    (at.left, at.top, at.width, at.height)
                };
                assert_eq!(place(&ours), place(&theirs), "{letter}");
                assert_eq!(ours.content, theirs.content, "{letter}");
                drawn += usize::from(!ours.data.is_empty());
            }
        }
        assert!(drawn > 2000, "{drawn}");
        assert!(state.outlines.kept.len() <= MOST);
        Ok(())
    }
}
