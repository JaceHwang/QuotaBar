//! Bundled PNG visual asset loader and crop/cache registry (`unsafe_code = "deny"`).
//!
//! Loads `quotabar-icon.png`, `quota-icon-{light,dark}.png`, and
//! `NotificationCharacters/{attention,bank,neutral,recovery}.png` from the installed `assets/`
//! directory (falling back to `CARGO_MANIFEST_DIR/assets` during tests), preserving exact
//! v1.7.x WPF crop rectangles for character illustrations.

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::png_codec::{RgbaImage, decode_png};
use crate::view_model::BubbleArtwork;

/// Exact source-canvas whitespace crop rectangles matching `CharacterNotificationBubble.cs`.
#[must_use]
pub const fn character_crop_rect(artwork: BubbleArtwork) -> (u32, u32, u32, u32) {
    match artwork {
        BubbleArtwork::Attention => (159, 172, 906, 970),
        BubbleArtwork::Bank => (78, 169, 1040, 980),
        BubbleArtwork::Neutral => (272, 235, 710, 890),
        BubbleArtwork::Recovery => (256, 135, 957, 882),
    }
}

/// Resolves the `assets/` directory next to the running executable or crate manifest.
#[must_use]
pub fn assets_directory() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join("assets");
        if candidate.is_dir() {
            return candidate;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn load_png_asset(relative: &str) -> Option<RgbaImage> {
    let path = assets_directory().join(relative);
    let bytes = std::fs::read(path).ok()?;
    decode_png(&bytes).ok()
}

/// Returns the cached `QuotaBar` circular application logo (`quotabar-icon.png`, pre-scaled to 168px).
#[must_use]
pub fn application_logo() -> Option<&'static RgbaImage> {
    static CACHE: OnceLock<Option<RgbaImage>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            load_png_asset("quotabar-icon.png").map(|img| img.resize_high_quality(168, 168))
        })
        .as_ref()
}

/// Returns the cached floating/menu `QuotaBar` icon (`quota-icon-light.png` or `quota-icon-dark.png`).
#[must_use]
pub fn quota_icon(dark: bool) -> Option<&'static RgbaImage> {
    static LIGHT: OnceLock<Option<RgbaImage>> = OnceLock::new();
    static DARK: OnceLock<Option<RgbaImage>> = OnceLock::new();
    let slot = if dark { &DARK } else { &LIGHT };
    let rel = if dark {
        "quota-icon-dark.png"
    } else {
        "quota-icon-light.png"
    };
    slot.get_or_init(|| load_png_asset(rel).map(|img| img.resize_high_quality(96, 96)))
        .as_ref()
}

/// Returns the cached, whitespace-cropped notification character mascot artwork.
#[must_use]
pub fn character_artwork(artwork: BubbleArtwork) -> Option<&'static RgbaImage> {
    static ATTENTION: OnceLock<Option<RgbaImage>> = OnceLock::new();
    static BANK: OnceLock<Option<RgbaImage>> = OnceLock::new();
    static NEUTRAL: OnceLock<Option<RgbaImage>> = OnceLock::new();
    static RECOVERY: OnceLock<Option<RgbaImage>> = OnceLock::new();
    let slot = match artwork {
        BubbleArtwork::Attention => &ATTENTION,
        BubbleArtwork::Bank => &BANK,
        BubbleArtwork::Neutral => &NEUTRAL,
        BubbleArtwork::Recovery => &RECOVERY,
    };
    slot.get_or_init(|| {
        let rel = format!("NotificationCharacters/{}.png", artwork.asset_name());
        let raw = load_png_asset(&rel)?;
        let (cx, cy, cw, ch) = character_crop_rect(artwork);
        let cropped = raw.crop(cx, cy, cw, ch);
        // Pre-scale proportionally into a high-DPI 240px bounding box for fast, crisp blits.
        let max_dim = cropped.width.max(cropped.height).max(1);
        let scale = 240.0 / f64::from(max_dim);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tw = (f64::from(cropped.width) * scale).round().max(1.0) as u32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let th = (f64::from(cropped.height) * scale).round().max(1.0) as u32;
        Some(cropped.resize_high_quality(tw, th))
    })
    .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_all_bundled_visual_assets() {
        let Some(logo) = application_logo() else {
            unreachable!("quotabar-icon.png must decode");
        };
        assert_eq!(logo.width, 168);
        assert_eq!(logo.height, 168);
        assert!(quota_icon(false).is_some());
        assert!(quota_icon(true).is_some());
        for art in [
            BubbleArtwork::Attention,
            BubbleArtwork::Bank,
            BubbleArtwork::Neutral,
            BubbleArtwork::Recovery,
        ] {
            let Some(img) = character_artwork(art) else {
                unreachable!("character artwork must decode");
            };
            assert!(img.width > 50 && img.height > 50);
        }
    }
}
