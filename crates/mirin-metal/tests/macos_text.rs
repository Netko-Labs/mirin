//! Exercise the host's actual platform selection without opening a window.
//! The fallback text system can measure labels and still draw no glyphs.

#[cfg(target_os = "macos")]
fn main() {
    use sumi::{font, point, px, RenderGlyphParams};

    let platform = sumi_platform::current_platform(true);
    let text = platform.text_system();
    let font_id = text
        .font_id(&font(".SystemUIFont"))
        .expect("macOS provides a system font");
    let params = RenderGlyphParams {
        font_id,
        glyph_id: text
            .glyph_for_char(font_id, 'A')
            .expect("the system font covers the Latin alphabet"),
        font_size: px(28.0),
        subpixel_variant: point(0, 0),
        scale_factor: 2.0,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    };
    let bounds = text.glyph_raster_bounds(&params).expect("glyph bounds");
    let (_, pixels) = text.rasterize_glyph(&params, bounds).expect("glyph bitmap");
    assert!(
        pixels.iter().any(|&coverage| coverage > 0),
        "the macOS host must draw visible text"
    );
}

#[cfg(not(target_os = "macos"))]
fn main() {}
