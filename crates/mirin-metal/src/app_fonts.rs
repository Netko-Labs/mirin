//! Fonts an app bundles: the files `MIRIN_METAL_FONT_FILES` lists (absolute
//! paths, separated as `PATH` is), registered with the text system as the
//! host starts, before the first window. Texts are set in one by family
//! through `MIRIN_METAL_FONT` (the words' family, `render::sans_family`) and
//! `MIRIN_METAL_DISPLAY_FONT` (the display cut, `fonts.rs`), which take a
//! family the app registered as they take an installed one. The driver sets
//! them from `spawnNativeHost({ fonts, font, displayFont })`; a host from
//! before ignores them, and texts keep the families they had.
//!
//! A file that is missing, unreadable or not a font is passed over, said on
//! stderr: the app still starts, in the installed families.

use std::borrow::Cow;
use std::path::Path;
use std::sync::OnceLock;

/// The families of the fonts the app registered, in its spelling; empty
/// until `register` ran, and when the app bundles none.
static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();

/// The families the app registered (`register`).
pub(crate) fn families() -> &'static [String] {
    FAMILIES.get().map(Vec::as_slice).unwrap_or(&[])
}

/// Register the fonts `MIRIN_METAL_FONT_FILES` lists with `cx`'s text system.
pub(crate) fn register(cx: &sumi::App) {
    let Some(list) = std::env::var_os("MIRIN_METAL_FONT_FILES") else {
        return;
    };
    let mut fonts: Vec<Cow<'static, [u8]>> = Vec::new();
    let mut families = Vec::new();
    for path in std::env::split_paths(&list) {
        match read_font(&path) {
            Ok((bytes, names)) => {
                fonts.push(Cow::Owned(bytes));
                for name in names {
                    if !families.contains(&name) {
                        families.push(name);
                    }
                }
            }
            Err(why) => eprintln!("mirin-metal: font {} not registered: {why}", path.display()),
        }
    }
    if fonts.is_empty() {
        return;
    }
    let count = fonts.len();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("mirin-metal: the app's fonts were not registered: {error}");
        return;
    }
    crate::trace::log(format_args!(
        "app fonts: {count} file(s), families {families:?}"
    ));
    let _ = FAMILIES.set(families);
}

/// A font file's bytes and the families its first face is named in.
fn read_font(path: &Path) -> Result<(Vec<u8>, Vec<String>), String> {
    if !path.is_absolute() {
        return Err("not an absolute path".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let names = family_names(&bytes).ok_or_else(|| "not a font the host reads".to_owned())?;
    Ok((bytes, names))
}

/// The family names a font's first face gives (its typographic family,
/// then its family), or `None` when the bytes aren't a font.
pub(crate) fn family_names(bytes: &[u8]) -> Option<Vec<String>> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    let mut names: Vec<String> = Vec::new();
    for id in [
        ttf_parser::name_id::TYPOGRAPHIC_FAMILY,
        ttf_parser::name_id::FAMILY,
    ] {
        for name in face.names() {
            if name.name_id != id || !name.is_unicode() {
                continue;
            }
            if let Some(text) = name.to_string() {
                if !text.is_empty() && !names.contains(&text) {
                    names.push(text);
                }
            }
        }
    }
    (!names.is_empty()).then_some(names)
}

/// What fontconfig matches for `pattern`, with the app's own families first:
/// a family the app registered is found by its name though fontconfig has
/// never heard of it.
pub(crate) fn with_app_families(
    pattern: &str,
    app: &[String],
    fontconfig: impl Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let wanted = pattern.trim();
    match app
        .iter()
        .find(|family| family.eq_ignore_ascii_case(wanted))
    {
        Some(family) => vec![family.clone()],
        None => fontconfig(pattern),
    }
}

#[cfg(test)]
mod tests {
    use super::{family_names, read_font, with_app_families};
    use std::path::Path;

    fn fontconfig(_: &str) -> Vec<String> {
        vec!["Noto Sans".to_owned()]
    }

    #[test]
    fn an_app_family_is_found_by_its_name_whatever_fontconfig_says() {
        let app = vec!["Bricolage Grotesque".to_owned()];
        assert_eq!(
            with_app_families(" bricolage grotesque ", &app, fontconfig),
            vec!["Bricolage Grotesque".to_owned()]
        );
        assert_eq!(
            with_app_families("Inter", &app, fontconfig),
            vec!["Noto Sans".to_owned()]
        );
        assert_eq!(
            crate::fonts::pick_display(Some("Bricolage Grotesque"), "Inter", |p| {
                with_app_families(p, &app, fontconfig)
            }),
            "Bricolage Grotesque"
        );
        assert_eq!(
            crate::fonts::pick_sans(Some("Bricolage Grotesque"), |p| {
                with_app_families(p, &app, fontconfig)
            }),
            Some("Bricolage Grotesque".to_owned())
        );
    }

    #[test]
    fn what_is_not_a_font_is_passed_over() {
        assert_eq!(family_names(b"not a font"), None);
        assert!(read_font(Path::new("relative.ttf")).is_err());
        assert!(read_font(Path::new("/nonexistent/mirin/font.ttf")).is_err());
    }

    #[test]
    fn a_font_names_its_families() {
        // Any installed TrueType face will do; the test passes over a machine with none.
        let Some(path) = [
            "/usr/share/fonts/google-noto-vf/NotoSans[wght].ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        ]
        .into_iter()
        .map(Path::new)
        .find(|path| path.exists()) else {
            return;
        };
        let (_, names) = read_font(path).expect("an installed font reads");
        assert!(!names.is_empty());
    }
}
