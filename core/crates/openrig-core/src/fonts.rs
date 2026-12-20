//! Font set-up shared by every OpenRig app: OS symbol fallbacks and a current emoji font.
//!
//! egui's bundled fonts are `Ubuntu-Light` / `Hack` for text, then the 2015 Noto Emoji cut and
//! `emoji-icon-font`. That leaves two gaps this module fills:
//! - UI symbols (arrows, carets, transport, warning glyphs) come from the OS's own symbol fonts,
//!   right after the text font, so they match the platform and never draw as tofu boxes (`□`).
//! - Emoji newer than 2015 (🤟, 🫶, 🥹 ... in supporters' shout-outs) come from a bundled,
//!   current Noto Emoji ([`EMOJI_FONT`], built by `core/assets/fonts/make_emoji_font.py`). It
//!   goes last, so it only draws what no other font has: every icon and emoji that rendered
//!   before keeps its look.
//! - The invisible characters inside emoji sequences (ZWJ, variation selectors, skin tones, tags)
//!   take no room. egui does no shaping, so `👍🏽` and `👨‍🎤` arrive as separate characters;
//!   [`MARKS_FONT`] sits right after the text font so no OS symbol font draws them as squares
//!   (Windows' Segoe UI Symbol has visible skin-tone swatches).

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontTweak};
use std::path::PathBuf;
use std::sync::Arc;

use crate::meta::LicenseNotice;

/// Names of the bundled fonts in egui's font definitions.
const EMOJI_FONT: &str = "openrig_noto_emoji";
const MARKS_FONT: &str = "openrig_noto_emoji_marks";
/// Google's Noto Emoji v3.002 (monochrome, all emoji through Unicode 15.1), trimmed for egui.
const NOTO_EMOJI: &[u8] = include_bytes!("../../../assets/fonts/NotoEmoji-Regular.ttf");
/// Its zero-width joiners, variation selectors, skin-tone modifiers and tags only (2 KB).
const NOTO_EMOJI_MARKS: &[u8] = include_bytes!("../../../assets/fonts/NotoEmoji-Marks.ttf");
const NOTO_EMOJI_OFL: &str = include_str!("../../../assets/fonts/OFL-NotoEmoji.txt");

/// Installs the OpenRig font set on `ctx` (called once by [`crate::theme::apply`]).
pub(crate) fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Right after the primary text font (index 1), so text keeps Ubuntu-Light / Hack metrics:
    // the invisible emoji marks, then the OS symbol fonts (crisp OS glyphs for missing symbols,
    // ahead of egui's emoji fonts).
    fonts.font_data.insert(
        MARKS_FONT.to_owned(),
        Arc::new(FontData::from_static(NOTO_EMOJI_MARKS)),
    );
    let mut early = vec![MARKS_FONT.to_owned()];
    for (name, path) in system_fallback_candidates() {
        if let Ok(bytes) = std::fs::read(&path) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            early.push(name.to_owned());
        }
    }

    // Same scale egui gives its own Noto Emoji, so old and new emoji sit at one size.
    fonts.font_data.insert(
        EMOJI_FONT.to_owned(),
        Arc::new(FontData::from_static(NOTO_EMOJI).tweak(FontTweak {
            scale: 0.81,
            ..Default::default()
        })),
    );

    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            let pos = 1.min(list.len());
            for (offset, name) in early.iter().enumerate() {
                list.insert(pos + offset, name.clone());
            }
            list.push(EMOJI_FONT.to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

/// Licence notices for the fonts core bundles, listed in the About & Credits card after the app's
/// own notices.
pub fn license_notices() -> Vec<LicenseNotice> {
    vec![LicenseNotice::new(
        "Noto Emoji (SIL Open Font License 1.1)",
        NOTO_EMOJI_OFL.trim(),
    )]
}

/// OS fonts with clean arrows (`→`, `↔`), carets (`▾`, `▴`), drag handles (`⋮`), transport icons
/// (`●`, `▶`, `■`) and warning glyphs (`⚠`). Missing files are skipped.
fn system_fallback_candidates() -> Vec<(&'static str, PathBuf)> {
    let mut candidates: Vec<(&'static str, PathBuf)> = Vec::new();
    #[cfg(windows)]
    {
        let sys_root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let fonts_dir = sys_root.join("Fonts");
        candidates.push(("openrig_segoe_ui", fonts_dir.join("segoeui.ttf")));
        candidates.push(("openrig_segoe_sym", fonts_dir.join("seguisym.ttf")));
    }
    #[cfg(target_os = "macos")]
    {
        // Present on every macOS since 10.x: arrows, carets, transport and ⌘⌥⇧ glyphs.
        candidates.push((
            "openrig_apple_symbols",
            PathBuf::from("/System/Library/Fonts/Apple Symbols.ttf"),
        ));
        candidates.push((
            "openrig_arial_unicode",
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
        ));
    }
    #[cfg(target_os = "android")]
    {
        // On every Android: Roboto (arrows, punctuation) and Noto's symbol subsets (transport,
        // warning and box glyphs).
        candidates.push((
            "openrig_android_roboto",
            PathBuf::from("/system/fonts/Roboto-Regular.ttf"),
        ));
        candidates.push((
            "openrig_android_noto_sym",
            PathBuf::from("/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf"),
        ));
        candidates.push((
            "openrig_android_noto_sym2",
            PathBuf::from("/system/fonts/NotoSansSymbols-Regular-Subsetted2.ttf"),
        ));
    }
    #[cfg(all(not(windows), not(target_os = "macos"), not(target_os = "android")))]
    {
        for (name, path) in [
            (
                "openrig_dejavu_deb",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ),
            (
                "openrig_dejavu_fed",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            ),
            ("openrig_dejavu_arch", "/usr/share/fonts/TTF/DejaVuSans.ttf"),
            (
                "openrig_noto_sym_deb",
                "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
            ),
            (
                "openrig_noto_sym2_deb",
                "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
            ),
            (
                "openrig_noto_sym_fed",
                "/usr/share/fonts/google-noto/NotoSansSymbols-Regular.ttf",
            ),
            (
                "openrig_noto_sym_arch",
                "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf",
            ),
            (
                "openrig_noto_sym2_arch",
                "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
            ),
        ] {
            candidates.push((name, PathBuf::from(path)));
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Emoji newer than egui's 2015 Noto Emoji resolve in both families.
    #[test]
    fn current_emoji_resolve_in_every_family() {
        let ctx = egui::Context::default();
        install(&ctx);
        // `set_fonts` applies on the next frame.
        let _ = ctx.run(Default::default(), |_| {});
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let id = egui::FontId::new(14.0, family);
            assert!(ctx.fonts(|f| f.has_glyph(&id, '\u{1F91F}')), "🤟 missing");
            assert!(ctx.fonts(|f| f.has_glyph(&id, '\u{1FAF6}')), "🫶 missing");
            // Unfused skin tones and joiners take no room instead of drawing tofu-like squares.
            for c in ['\u{1F3FD}', '\u{200D}', '\u{FE0F}'] {
                assert_eq!(
                    ctx.fonts(|f| f.glyph_width(&id, c)),
                    0.0,
                    "U+{:X} has width",
                    c as u32
                );
            }
        }
    }

    #[test]
    fn emoji_licence_is_bundled() {
        let notices = license_notices();
        assert!(notices[0].text.contains("SIL Open Font License"));
        assert!(notices[0].text.contains("Copyright 2013 Google LLC"));
    }
}
