//! Exact visual design tokens ported 1:1 from `QuotaBar` v1.7.1-beta.2 WPF (`SettingsVisual.cs`,
//! `TactileButtonVisuals.cs`, `DetailVisual.cs`, `Ui.cs`) and aligned with macOS `AppKit`.

use crate::view_model::RgbColor;

/// Tactile button style variant matching `SettingsVisual.ButtonVariant`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TactileButtonVariant {
    /// Deep slate-navy elevated tactile pill (`#404859` -> `#273042`).
    Primary,
    /// White/dark-charcoal elevated tactile pill.
    Secondary,
    /// Subtle light-gray/dark-gray pill (selected nav, compact chips, skip).
    Tertiary,
    /// Transparent rest surface with hover/press tint (sign out, eye reveal, pin, close).
    Ghost,
    /// Underlined text link with trailing ` →` arrow (release notes).
    Text,
}

/// Interactive visual state for a custom-painted tactile button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TactileButtonState {
    /// Resting state.
    Normal,
    /// Pointer hovering over button.
    Hover,
    /// Mouse button pressed down.
    Pressed,
    /// Disabled / non-interactive.
    Disabled,
}

/// Tactile button fill, edge, highlight, and shadow colors.
#[derive(Debug, Clone, Copy)]
pub struct TactilePalette {
    /// Top linear gradient stop.
    pub top: RgbColor,
    /// Bottom linear gradient stop.
    pub bottom: RgbColor,
    /// Outer 1px border color.
    pub edge: RgbColor,
    /// Outer 1px border alpha.
    pub edge_alpha: u8,
    /// Top 1px inner highlight alpha (white).
    pub highlight_alpha: u8,
    /// Bottom 1px inner shade alpha (black).
    pub shade_alpha: u8,
    /// Drop shadow opacity (`0..=255`).
    pub shadow_alpha: u8,
    /// Foreground text/icon color.
    pub foreground: RgbColor,
}

impl TactilePalette {
    /// Resolves exact `TactileButtonVisuals.cs` colors for `(variant, dark, state)`.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub const fn resolve(
        variant: TactileButtonVariant,
        dark: bool,
        state: TactileButtonState,
    ) -> Self {
        let (
            base_top,
            base_bottom,
            hover_top,
            hover_bottom,
            edge,
            edge_a,
            hi_a,
            sh_a,
            lift_a,
            fg,
        ): (
            RgbColor,
            RgbColor,
            RgbColor,
            RgbColor,
            RgbColor,
            u8,
            u8,
            u8,
            u8,
            RgbColor,
        ) =
            match (variant, dark) {
                (TactileButtonVariant::Primary, _) => (
                    RgbColor::new(0x40, 0x48, 0x59),
                    RgbColor::new(0x27, 0x30, 0x42),
                    RgbColor::new(0x50, 0x58, 0x68),
                    RgbColor::new(0x35, 0x3D, 0x4D),
                    RgbColor::new(0x12, 0x16, 0x1F),
                    255,
                    0x2E,
                    0x38,
                    70,
                    RgbColor::new(255, 255, 255),
                ),
                (TactileButtonVariant::Secondary, true) => (
                    RgbColor::new(0x4A, 0x4A, 0x4A),
                    RgbColor::new(0x35, 0x35, 0x35),
                    RgbColor::new(0x56, 0x56, 0x56),
                    RgbColor::new(0x40, 0x40, 0x40),
                    RgbColor::new(0x20, 0x20, 0x20),
                    255,
                    0x2E,
                    0x38,
                    65,
                    RgbColor::new(255, 255, 255),
                ),
                (TactileButtonVariant::Tertiary, true) => (
                    RgbColor::new(0x3B, 0x3B, 0x3B),
                    RgbColor::new(0x2C, 0x2C, 0x2C),
                    RgbColor::new(0x47, 0x47, 0x47),
                    RgbColor::new(0x37, 0x37, 0x37),
                    RgbColor::new(0x1C, 0x1C, 0x1C),
                    255,
                    0x2E,
                    0x38,
                    55,
                    RgbColor::new(255, 255, 255),
                ),
                (TactileButtonVariant::Tertiary, false) => (
                    RgbColor::new(0xF3, 0xF4, 0xF6),
                    RgbColor::new(0xE7, 0xE9, 0xEC),
                    RgbColor::new(0xFA, 0xFA, 0xFB),
                    RgbColor::new(0xEF, 0xF0, 0xF2),
                    RgbColor::new(0x0F, 0x17, 0x2A),
                    0x22,
                    0xE6,
                    0x0F,
                    22,
                    RgbColor::new(48, 54, 64),
                ),
                (TactileButtonVariant::Secondary, false) => (
                    RgbColor::new(0xFF, 0xFF, 0xFF),
                    RgbColor::new(0xF4, 0xF5, 0xF7),
                    RgbColor::new(0xFF, 0xFF, 0xFF),
                    RgbColor::new(0xFA, 0xFB, 0xFC),
                    RgbColor::new(0x0F, 0x17, 0x2A),
                    0x28,
                    0xE6,
                    0x0F,
                    22,
                    RgbColor::new(48, 54, 64),
                ),
                (TactileButtonVariant::Ghost | TactileButtonVariant::Text, true) => (
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    0,
                    0,
                    0,
                    0,
                    RgbColor::new(255, 255, 255),
                ),
                (TactileButtonVariant::Ghost | TactileButtonVariant::Text, false) => (
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    RgbColor::new(0x80, 0x80, 0x80),
                    0,
                    0,
                    0,
                    0,
                    RgbColor::new(32, 32, 34),
                ),
            };

        let (top, bottom, shadow_alpha) = match state {
            TactileButtonState::Normal | TactileButtonState::Disabled => {
                (base_top, base_bottom, lift_a)
            }
            TactileButtonState::Hover => (hover_top, hover_bottom, lift_a.saturating_add(14)),
            TactileButtonState::Pressed => (base_bottom, base_top, 0),
        };

        Self {
            top,
            bottom,
            edge,
            edge_alpha: edge_a,
            highlight_alpha: hi_a,
            shade_alpha: sh_a,
            shadow_alpha,
            foreground: fg,
        }
    }
}

/// Shared UI theme palette matching `Ui.cs`, `SettingsVisual.cs`, and `DetailVisual.cs`.
#[derive(Debug, Clone, Copy)]
pub struct UiTheme {
    /// Dark theme flag.
    pub dark: bool,
    /// Main window background (`Ui.Surface`).
    pub surface: RgbColor,
    /// Left settings sidebar background (`#F0F2F5` / `#191B20`).
    pub sidebar_bg: RgbColor,
    /// Card surface background.
    pub card_bg: RgbColor,
    /// Card subtle 1px border color.
    pub card_border: RgbColor,
    /// Card subtle border alpha (`40` on 128,128,128).
    pub card_border_alpha: u8,
    /// Primary foreground text (`Ui.Foreground`).
    pub fg: RgbColor,
    /// Secondary / muted text (`SettingsVisual.Muted`).
    pub muted: RgbColor,
    /// Detail card border (`DetailPalette.Border`).
    pub detail_border: RgbColor,
    /// Detail progress track (`DetailPalette.Track`).
    pub track: RgbColor,
    /// Detail version badge / accent blue (`DetailPalette.Badge`).
    pub badge_blue: RgbColor,
    /// Account overview progress bar & expanded chart blue (`#0065D8`).
    pub chart_blue: RgbColor,
    /// Pill toggle switch ON fill (`#30BC58`).
    pub toggle_on: RgbColor,
    /// Pill toggle switch OFF fill (`#949BA5`).
    pub toggle_off: RgbColor,
    /// Beta tinted card fill (`#EFF5FF` / `#1F2736`).
    pub beta_card_bg: RgbColor,
    /// Beta tinted card border (`#A6C2F6`).
    pub beta_card_border: RgbColor,
    /// Bark brand icon red (`#F74764`).
    pub bark_red: RgbColor,
    /// Connection guide step circle green (`#087F5B`).
    pub step_green: RgbColor,
    /// Connection guide banner background (`#F4F7FD` / `#202630`).
    pub guide_banner_bg: RgbColor,
    /// Text input fill (`#FFFFFF` / `#26282E`).
    pub input_bg: RgbColor,
    /// Text input border.
    pub input_border: RgbColor,
    /// Message Center unread card surface (`#F3F3F3` / `#38393C`).
    pub unread_card_bg: RgbColor,
    /// Message Center selected card blue tint.
    pub selected_card_bg: RgbColor,
    /// Message Center selected card border blue (`#5A7CF6` / `#3084E0`).
    pub selected_border: RgbColor,
    /// Message Center unread dot blue (`#3084E0`).
    pub unread_dot: RgbColor,
}

impl UiTheme {
    /// Returns exact Light or Dark palette matching `QuotaBar` v1.7.1-beta.2.
    #[must_use]
    pub const fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                surface: RgbColor::new(30, 31, 35),
                sidebar_bg: RgbColor::new(25, 27, 32),
                card_bg: RgbColor::new(30, 31, 35),
                card_border: RgbColor::new(128, 128, 128),
                card_border_alpha: 48,
                fg: RgbColor::new(255, 255, 255),
                muted: RgbColor::new(170, 175, 187),
                detail_border: RgbColor::new(63, 63, 63),
                track: RgbColor::new(58, 58, 58),
                badge_blue: RgbColor::new(10, 132, 255),
                chart_blue: RgbColor::new(40, 132, 255),
                toggle_on: RgbColor::new(48, 188, 88),
                toggle_off: RgbColor::new(124, 132, 144),
                beta_card_bg: RgbColor::new(31, 39, 54),
                beta_card_border: RgbColor::new(98, 136, 206),
                bark_red: RgbColor::new(247, 71, 100),
                step_green: RgbColor::new(8, 127, 91),
                guide_banner_bg: RgbColor::new(32, 38, 48),
                input_bg: RgbColor::new(38, 40, 46),
                input_border: RgbColor::new(76, 82, 96),
                unread_card_bg: RgbColor::new(56, 57, 60),
                selected_card_bg: RgbColor::new(40, 52, 74),
                selected_border: RgbColor::new(90, 140, 248),
                unread_dot: RgbColor::new(48, 132, 224),
            }
        } else {
            Self {
                dark: false,
                surface: RgbColor::new(255, 255, 255),
                sidebar_bg: RgbColor::new(240, 242, 245),
                card_bg: RgbColor::new(255, 255, 255),
                card_border: RgbColor::new(128, 128, 128),
                card_border_alpha: 44,
                fg: RgbColor::new(32, 32, 34),
                muted: RgbColor::new(110, 116, 130),
                detail_border: RgbColor::new(208, 208, 208),
                track: RgbColor::new(231, 231, 231),
                badge_blue: RgbColor::new(0, 122, 255),
                chart_blue: RgbColor::new(0, 101, 216),
                toggle_on: RgbColor::new(48, 188, 88),
                toggle_off: RgbColor::new(148, 155, 165),
                beta_card_bg: RgbColor::new(239, 245, 255),
                beta_card_border: RgbColor::new(166, 194, 246),
                bark_red: RgbColor::new(247, 71, 100),
                step_green: RgbColor::new(8, 127, 91),
                guide_banner_bg: RgbColor::new(244, 247, 253),
                input_bg: RgbColor::new(255, 255, 255),
                input_border: RgbColor::new(196, 202, 212),
                unread_card_bg: RgbColor::new(243, 243, 243),
                selected_card_bg: RgbColor::new(242, 246, 255),
                selected_border: RgbColor::new(102, 134, 248),
                unread_dot: RgbColor::new(48, 132, 224),
            }
        }
    }
}

/// Computes `Ui.ReadableQuotaAccent(percent, dark)` matching `Ui.cs` for high-contrast card numbers.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn readable_quota_accent(percent: i32, dark: bool) -> RgbColor {
    let base = RgbColor::for_remaining_percent(percent);
    let adjust = |v: u8| -> u8 {
        if dark {
            (f64::from(v) * 0.8 + 255.0 * 0.2).round().clamp(0.0, 255.0) as u8
        } else {
            (f64::from(v) * 0.5).round().clamp(0.0, 255.0) as u8
        }
    };
    RgbColor::new(adjust(base.r), adjust(base.g), adjust(base.b))
}

/// Computes a vibrant, contrast-safe quota accent color for the floating bar and detail card.
///
/// Keeps greens (`100%`) and reds (`0%`) vibrant while gently toning down bright yellows/limes
/// on light backgrounds so every percentage stays legible without turning reds muddy.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn vibrant_quota_accent(percent: i32, dark: bool) -> RgbColor {
    let base = RgbColor::for_remaining_percent(percent);
    if dark {
        return base;
    }
    let lum = 0.2126 * f64::from(base.r) + 0.7152 * f64::from(base.g) + 0.0722 * f64::from(base.b);
    if lum <= 152.0 {
        return base;
    }
    let factor = (144.0 / lum).clamp(0.68, 1.0);
    RgbColor::new(
        (f64::from(base.r) * factor).round().clamp(0.0, 255.0) as u8,
        (f64::from(base.g) * factor).round().clamp(0.0, 255.0) as u8,
        (f64::from(base.b) * factor).round().clamp(0.0, 255.0) as u8,
    )
}

/// Samples the 4-stop horizontal spectrum gradient (`0%, 10%, 49%, 100%`) matching `DetailProgress`.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn quota_spectrum_color(t: f64) -> RgbColor {
    let pct = (t.clamp(0.0, 1.0) * 100.0).round() as i32;
    RgbColor::for_remaining_percent(pct)
}

/// Linearly interpolates two RGB colors with `t in 0.0..=1.0`.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn lerp_rgb(a: RgbColor, b: RgbColor, t: f64) -> RgbColor {
    let u = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (f64::from(x) + (f64::from(y) - f64::from(x)) * u)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    RgbColor::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}
