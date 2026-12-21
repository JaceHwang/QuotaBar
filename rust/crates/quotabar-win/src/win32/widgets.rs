//! Custom-painted high-craft Win32 UI widgets and vector iconography ported 1:1 from
//! `QuotaBar` v1.7.1-beta.2 WPF (`TactileButtonVisuals.cs`, `SettingsVisual.cs`, `QuotaMoodView.cs`,
//! `SettingsGuideIllustration.cs`, `DetailWindow.cs`).

#![allow(
    clippy::many_single_char_names,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::similar_names,
    clippy::too_many_lines
)]

use quotabar_policy::{NotificationCategory, QuotaMood};
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject, HFONT,
};

use crate::theme::{TactileButtonState, TactileButtonVariant, TactilePalette, UiTheme};
use crate::view_model::{RgbColor, clamped_span};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::create_ui_font;

/// Integer bounding rectangle for hit-testing custom-painted controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiRect {
    /// Left X in physical pixels.
    pub x: i32,
    /// Top Y in physical pixels.
    pub y: i32,
    /// Width in physical pixels.
    pub w: i32,
    /// Height in physical pixels.
    pub h: i32,
}

impl UiRect {
    /// Creates a new `UiRect`.
    #[must_use]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Empty zero-sized rect.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        }
    }

    /// Returns whether point `(px, py)` lies inside this rectangle.
    #[must_use]
    pub const fn contains(self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && px <= self.x + self.w
            && py >= self.y
            && py <= self.y + self.h
    }
}

/// Draws a rounded card container matching `SettingsVisual.Card` (`radius=9`, subtle border).
pub fn draw_card(surface: &mut LayeredSurface, rect: UiRect, radius: i32, theme: &UiTheme) {
    surface.fill_round_rect(rect.x, rect.y, rect.w, rect.h, radius, theme.card_bg, 255);
    surface.stroke_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        theme.card_border,
        theme.card_border_alpha,
    );
}

/// Draws a tactile button matching `TactileButtonVisuals.cs` across all 5 variants and 4 states.
pub fn draw_tactile_button(
    surface: &mut LayeredSurface,
    rect: UiRect,
    label: &str,
    font: HFONT,
    variant: TactileButtonVariant,
    state: TactileButtonState,
    dark: bool,
    scale: f64,
) {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let p = TactilePalette::resolve(variant, dark, state);
    let disabled = state == TactileButtonState::Disabled;
    let alpha: u8 = if disabled { 140 } else { 255 };
    let y_off = if state == TactileButtonState::Pressed && !disabled {
        s(1.0).max(1)
    } else {
        0
    };
    let bx = rect.x;
    let by = rect.y + y_off;
    let radius = s(10.0).min(rect.h / 2);

    match variant {
        TactileButtonVariant::Primary
        | TactileButtonVariant::Secondary
        | TactileButtonVariant::Tertiary => {
            if p.shadow_alpha > 0 && !disabled {
                surface.draw_round_rect_shadow(
                    bx + s(1.0),
                    by,
                    rect.w - s(2.0),
                    rect.h,
                    radius,
                    s(2.0).max(1),
                    s(4.0).max(2),
                    p.shadow_alpha / 2,
                );
            }
            surface
                .fill_round_rect_vgradient(bx, by, rect.w, rect.h, radius, p.top, p.bottom, alpha);
            if p.highlight_alpha > 0 && state != TactileButtonState::Pressed {
                let hi = ((u32::from(p.highlight_alpha) * u32::from(alpha)) / 255) as u8;
                surface.draw_hline(
                    bx + radius / 2,
                    by + 1,
                    (rect.w - radius).max(2),
                    RgbColor::new(255, 255, 255),
                    hi,
                );
            }
            if p.shade_alpha > 0 && state != TactileButtonState::Pressed {
                let sh = ((u32::from(p.shade_alpha) * u32::from(alpha)) / 255) as u8;
                surface.draw_hline(
                    bx + radius / 2,
                    by + rect.h - 2,
                    (rect.w - radius).max(2),
                    RgbColor::new(0, 0, 0),
                    sh,
                );
            }
            if p.edge_alpha > 0 {
                let ea = ((u32::from(p.edge_alpha) * u32::from(alpha)) / 255) as u8;
                surface.stroke_round_rect(bx, by, rect.w, rect.h, radius, p.edge, ea);
            }
        }
        TactileButtonVariant::Ghost => {
            let fill_a = match state {
                TactileButtonState::Hover => 20,
                TactileButtonState::Pressed => 42,
                _ => 0,
            };
            if fill_a > 0 {
                surface.fill_round_rect(
                    bx,
                    by,
                    rect.w,
                    rect.h,
                    radius,
                    RgbColor::new(128, 128, 128),
                    fill_a,
                );
            }
        }
        TactileButtonVariant::Text => {}
    }

    if !label.is_empty() {
        let fg = if disabled {
            match variant {
                TactileButtonVariant::Primary => RgbColor::new(236, 240, 248),
                TactileButtonVariant::Secondary
                | TactileButtonVariant::Tertiary
                | TactileButtonVariant::Ghost
                | TactileButtonVariant::Text => {
                    if dark {
                        RgbColor::new(152, 158, 170)
                    } else {
                        RgbColor::new(124, 130, 142)
                    }
                }
            }
        } else {
            p.foreground
        };
        if variant == TactileButtonVariant::Text {
            let text_w = surface.measure_text_width(label, font);
            let arrow_shift = if state == TactileButtonState::Hover {
                s(2.0)
            } else {
                0
            };
            let display = format!("{label} →");
            surface.draw_text(
                &display,
                bx + arrow_shift,
                by,
                rect.w,
                rect.h,
                font,
                fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            let ul_y = by + rect.h / 2 + s(8.0);
            surface.draw_hline(bx, ul_y, text_w.min(rect.w), fg, 190);
        } else {
            surface.draw_text(
                label,
                bx + s(6.0),
                by,
                (rect.w - s(12.0)).max(8),
                rect.h,
                font,
                fg,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
    }
}

/// Draws a pill toggle switch matching `SettingsVisual.Toggle` (`38×22`, `#30BC58` ON / `#949BA5` OFF).
pub fn draw_toggle_switch(
    surface: &mut LayeredSurface,
    x: i32,
    y: i32,
    checked: bool,
    enabled: bool,
    theme: &UiTheme,
    scale: f64,
) -> UiRect {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let w = s(38.0);
    let h = s(22.0);
    let radius = h / 2;
    let track_color = if checked {
        theme.toggle_on
    } else {
        theme.toggle_off
    };
    let alpha = if enabled { 255 } else { 128 };
    surface.fill_round_rect(x, y, w, h, radius, track_color, alpha);
    let margin = s(2.0).max(2);
    let thumb_r = f64::from(h - margin * 2) * 0.5;
    let cx = if checked {
        f64::from(x + w - margin) - thumb_r
    } else {
        f64::from(x + margin) + thumb_r
    };
    let cy = f64::from(y) + f64::from(h) * 0.5;
    surface.fill_circle(cx, cy + 0.8 * scale, thumb_r, RgbColor::new(0, 0, 0), 32);
    surface.fill_circle(cx, cy, thumb_r, RgbColor::new(255, 255, 255), alpha);
    UiRect::new(x, y, w, h)
}

/// Draws a modern rounded square checkbox matching `NotificationMatrixSettingsView`.
/// Draws a checkbox. A missing selection is shown as a horizontal mark.
pub fn draw_checkbox(
    surface: &mut LayeredSurface,
    x: i32,
    y: i32,
    size: i32,
    selection: Option<bool>,
    enabled: bool,
    dark: bool,
    scale: f64,
) -> UiRect {
    let checked = selection != Some(false);
    let radius = (4.5 * scale).round() as i32;
    let alpha = if enabled { 255 } else { 110 };
    let fill = if checked {
        if dark {
            RgbColor::new(66, 72, 86)
        } else {
            RgbColor::new(236, 238, 243)
        }
    } else if dark {
        RgbColor::new(40, 44, 52)
    } else {
        RgbColor::new(250, 251, 253)
    };
    let border = if dark {
        RgbColor::new(98, 106, 122)
    } else {
        RgbColor::new(196, 202, 214)
    };
    surface.fill_round_rect(x, y, size, size, radius, fill, alpha);
    surface.stroke_round_rect(x, y, size, size, radius, border, alpha);
    if checked {
        let ink = if dark {
            RgbColor::new(242, 245, 252)
        } else {
            RgbColor::new(36, 42, 54)
        };
        let fx = f64::from(x);
        let fy = f64::from(y);
        let sz = f64::from(size);
        let stroke = (1.8 * scale).max(1.4);
        if selection.is_none() {
            surface.draw_line_aa(
                fx + sz * 0.25,
                fy + sz * 0.5,
                fx + sz * 0.75,
                fy + sz * 0.5,
                stroke,
                ink,
                alpha,
            );
            return UiRect::new(x, y, size, size);
        }
        surface.draw_line_aa(
            fx + sz * 0.24,
            fy + sz * 0.52,
            fx + sz * 0.43,
            fy + sz * 0.72,
            stroke,
            ink,
            alpha,
        );
        surface.draw_line_aa(
            fx + sz * 0.43,
            fy + sz * 0.72,
            fx + sz * 0.77,
            fy + sz * 0.30,
            stroke,
            ink,
            alpha,
        );
    }
    UiRect::new(x, y, size, size)
}

/// Draws the exact `QuotaMoodView.cs` cute outlined battery character inside `(x, y, size, size)`.
pub fn draw_mood_mascot(
    surface: &mut LayeredSurface,
    x: i32,
    y: i32,
    size: i32,
    mood: QuotaMood,
    stars: bool,
    dark: bool,
) {
    let sc = f64::from(size) / 20.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let ink = if dark {
        RgbColor::new(245, 245, 245)
    } else {
        RgbColor::new(26, 59, 54)
    };
    let face_ink = RgbColor::new(26, 59, 54);
    let fill = match mood {
        QuotaMood::Good => RgbColor::new(122, 224, 168),
        QuotaMood::Recovered => RgbColor::new(192, 150, 245),
        QuotaMood::Low => RgbColor::new(255, 201, 92),
        QuotaMood::Exhausted => RgbColor::new(250, 145, 143),
        QuotaMood::Unavailable => RgbColor::new(166, 166, 166),
    };

    // Battery cap (8, 1, 4, 3).
    surface.fill_round_rect(
        (ox + 8.0 * sc).round() as i32,
        (oy + 1.0 * sc).round() as i32,
        (4.0 * sc).round().max(2.0) as i32,
        (3.0 * sc).round().max(2.0) as i32,
        (1.0 * sc).round().max(1.0) as i32,
        ink,
        255,
    );

    // Arms (drawn behind/beside body).
    if mood == QuotaMood::Recovered {
        surface.draw_line_aa(
            ox + 4.0 * sc,
            oy + 11.0 * sc,
            ox + 1.8 * sc,
            oy + 7.5 * sc,
            (1.6 * sc).max(1.2),
            ink,
            255,
        );
        surface.draw_line_aa(
            ox + 16.0 * sc,
            oy + 11.0 * sc,
            ox + 18.2 * sc,
            oy + 7.5 * sc,
            (1.6 * sc).max(1.2),
            ink,
            255,
        );
        surface.fill_circle(ox + 1.8 * sc, oy + 7.5 * sc, 1.2 * sc, ink, 255);
        surface.fill_circle(ox + 18.2 * sc, oy + 7.5 * sc, 1.2 * sc, ink, 255);
    } else {
        surface.fill_circle(ox + 3.5 * sc, oy + 12.5 * sc, 1.5 * sc, ink, 255);
        surface.fill_circle(ox + 16.5 * sc, oy + 12.5 * sc, 1.5 * sc, ink, 255);
    }

    // Feet (6, 16.5, 2.8, 2) & (11, 16.5, 2.8, 2).
    surface.fill_round_rect(
        (ox + 6.0 * sc).round() as i32,
        (oy + 16.5 * sc).round() as i32,
        (2.8 * sc).round().max(2.0) as i32,
        (2.0 * sc).round().max(2.0) as i32,
        (0.8 * sc).round().max(1.0) as i32,
        ink,
        255,
    );
    surface.fill_round_rect(
        (ox + 11.0 * sc).round() as i32,
        (oy + 16.5 * sc).round() as i32,
        (2.8 * sc).round().max(2.0) as i32,
        (2.0 * sc).round().max(2.0) as i32,
        (0.8 * sc).round().max(1.0) as i32,
        ink,
        255,
    );

    // Body (4, 3, 12, 14) with ink outline and white highlight.
    let bx = (ox + 4.0 * sc).round() as i32;
    let by = (oy + 3.0 * sc).round() as i32;
    let bw = (12.0 * sc).round().max(6.0) as i32;
    let bh = (14.0 * sc).round().max(6.0) as i32;
    let br = (3.2 * sc).round().max(2.0) as i32;
    surface.fill_round_rect(bx, by, bw, bh, br, fill, 255);
    surface.stroke_round_rect_thick(bx, by, bw, bh, br, (1.2 * sc).max(1.0), ink, 255);
    surface.fill_round_rect(
        (ox + 5.5 * sc).round() as i32,
        (oy + 4.2 * sc).round() as i32,
        (1.6 * sc).round().max(1.0) as i32,
        (6.0 * sc).round().max(2.0) as i32,
        (0.8 * sc).round().max(1.0) as i32,
        RgbColor::new(255, 255, 255),
        105,
    );

    // Face expression.
    if mood == QuotaMood::Unavailable {
        let qfont = create_ui_font((10.5 * sc).round().max(8.0) as i32, true, false);
        surface.draw_text(
            "?",
            bx,
            by,
            bw,
            bh,
            qfont,
            face_ink,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        // SAFETY: Deleting temporary GDI font created above.
        unsafe { DeleteObject(qfont) };
    } else {
        for ex in [7.2_f64, 11.2_f64] {
            match mood {
                QuotaMood::Recovered => {
                    draw_star_5pt(
                        surface,
                        ox + (ex + 0.8) * sc,
                        oy + 8.6 * sc,
                        2.0 * sc,
                        RgbColor::new(255, 215, 0),
                    );
                }
                QuotaMood::Exhausted => {
                    surface.draw_line_aa(
                        ox + ex * sc,
                        oy + 8.8 * sc,
                        ox + (ex + 1.6) * sc,
                        oy + 9.9 * sc,
                        (1.1 * sc).max(1.0),
                        face_ink,
                        255,
                    );
                }
                _ => {
                    surface.fill_ellipse(
                        ox + (ex + 0.8) * sc,
                        oy + 8.6 * sc,
                        0.85 * sc,
                        0.95 * sc,
                        face_ink,
                        255,
                    );
                }
            }
        }
        if mood == QuotaMood::Recovered {
            surface.fill_ellipse(
                ox + 10.0 * sc,
                oy + 12.5 * sc,
                2.0 * sc,
                1.6 * sc,
                face_ink,
                255,
            );
            surface.fill_ellipse(
                ox + 10.0 * sc,
                oy + 13.2 * sc,
                1.1 * sc,
                0.55 * sc,
                RgbColor::new(255, 127, 80),
                255,
            );
        } else {
            let cy = if mood == QuotaMood::Good { 14.3 } else { 10.8 };
            surface.draw_quad_bezier_aa(
                (ox + 8.3 * sc, oy + 12.0 * sc),
                (ox + 10.0 * sc, oy + cy * sc),
                (ox + 11.7 * sc, oy + 12.0 * sc),
                (1.05 * sc).max(1.0),
                face_ink,
                255,
            );
        }
    }

    if stars || mood == QuotaMood::Recovered {
        let star_color = RgbColor::new(255, 198, 0);
        for (sx, sy) in [(2.0_f64, 4.0_f64), (18.0, 7.0), (17.5, 17.0)] {
            draw_star_4pt(surface, ox + sx * sc, oy + sy * sc, 2.0 * sc, star_color);
        }
    }
}

/// Draws a 4-point diamond sparkle star.
pub fn draw_star_4pt(surface: &mut LayeredSurface, cx: f64, cy: f64, r: f64, color: RgbColor) {
    let mid = r * 0.35;
    let pts = [
        (cx, cy - r),
        (cx + mid, cy - mid),
        (cx + r, cy),
        (cx + mid, cy + mid),
        (cx, cy + r),
        (cx - mid, cy + mid),
        (cx - r, cy),
        (cx - mid, cy - mid),
    ];
    for i in 0..pts.len() {
        let next = pts[(i + 1) % pts.len()];
        surface.fill_triangle((cx, cy), pts[i], next, color, 240);
    }
}

/// Draws a 5-point star (used for recovered mood eyes).
pub fn draw_star_5pt(surface: &mut LayeredSurface, cx: f64, cy: f64, r: f64, color: RgbColor) {
    let mut pts = [(0.0_f64, 0.0_f64); 10];
    for (i, slot) in pts.iter_mut().enumerate() {
        let angle = -std::f64::consts::FRAC_PI_2 + (i as f64) * std::f64::consts::PI / 5.0;
        let rad = if i % 2 == 0 { r } else { r * 0.44 };
        *slot = (cx + angle.cos() * rad, cy + angle.sin() * rad);
    }
    for i in 0..10 {
        surface.fill_triangle((cx, cy), pts[i], pts[(i + 1) % 10], color, 255);
    }
}

/// Draws the instructional iPhone Bark illustration matching `BarkPhoneIllustration` in `SettingsGuideIllustration.cs`.
pub fn draw_bark_phone_illustration(
    surface: &mut LayeredSurface,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f64,
) {
    let sx = f64::from(w) / 112.0;
    let sy = f64::from(h) / 150.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let px = |v: f64| -> i32 { (ox + v * sx).round() as i32 };
    let py = |v: f64| -> i32 { (oy + v * sy).round() as i32 };
    let pw = |v: f64| -> i32 { (v * sx).round().max(1.0) as i32 };
    let ph = |v: f64| -> i32 { (v * sy).round().max(1.0) as i32 };

    // Phone shell.
    surface.fill_round_rect(
        px(13.0),
        py(2.0),
        pw(86.0),
        ph(146.0),
        pw(15.0),
        RgbColor::new(255, 255, 255),
        255,
    );
    surface.stroke_round_rect_thick(
        px(13.0),
        py(2.0),
        pw(86.0),
        ph(146.0),
        pw(15.0),
        (2.8 * scale).max(2.0),
        RgbColor::new(32, 39, 49),
        255,
    );
    // Notch.
    surface.fill_round_rect(
        px(37.0),
        py(4.0),
        pw(38.0),
        ph(7.0),
        ph(3.5),
        RgbColor::new(16, 18, 22),
        255,
    );
    // Red Bark badge + mini white bell.
    surface.fill_round_rect(
        px(24.0),
        py(24.0),
        pw(20.0),
        ph(20.0),
        pw(5.0),
        RgbColor::new(247, 71, 100),
        255,
    );
    draw_bark_bell_icon(
        surface,
        px(26.0),
        py(26.0),
        pw(16.0),
        RgbColor::new(255, 255, 255),
    );

    let f_bark = create_ui_font(ph(12.0).max(9), true, false);
    let f_demo = create_ui_font(ph(9.5).max(8), false, false);
    let f_btn = create_ui_font(ph(10.0).max(8), true, false);
    surface.draw_text(
        "Bark",
        px(48.0),
        py(25.0),
        pw(42.0),
        ph(18.0),
        f_bark,
        RgbColor::new(20, 24, 34),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        "DEMO",
        px(24.0),
        py(50.0),
        pw(60.0),
        ph(14.0),
        f_demo,
        RgbColor::new(124, 130, 142),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    // Gray skeleton message box.
    surface.fill_round_rect(
        px(23.0),
        py(68.0),
        pw(66.0),
        ph(34.0),
        pw(5.0),
        RgbColor::new(239, 243, 248),
        255,
    );
    for i in 0..3 {
        let ly = oy + (76.0 + f64::from(i) * 8.0) * sy;
        surface.draw_line_aa(
            ox + 28.0 * sx,
            ly,
            ox + (82.0 - f64::from(i) * 8.0) * sx,
            ly,
            (2.0 * sy).max(1.5),
            RgbColor::new(205, 211, 220),
            255,
        );
    }
    // Blue TEST pill button.
    surface.fill_round_rect(
        px(23.0),
        py(112.0),
        pw(66.0),
        ph(23.0),
        pw(5.0),
        RgbColor::new(0, 139, 253),
        255,
    );
    surface.draw_text(
        "TEST",
        px(23.0),
        py(112.0),
        pw(66.0),
        ph(23.0),
        f_btn,
        RgbColor::new(255, 255, 255),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(f_bark) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(f_demo) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(f_btn) };
}

/// Draws the 5 Settings sidebar navigation icons (0=Account, 1=Display, 2=Reminders, 3=Mobile, 4=About).
pub fn draw_nav_icon(
    surface: &mut LayeredSurface,
    index: usize,
    x: i32,
    y: i32,
    size: i32,
    color: RgbColor,
) {
    let sc = f64::from(size) / 16.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.35 * sc).max(1.1);
    match index {
        0 => {
            // Person outline.
            surface.stroke_circle(ox + 8.0 * sc, oy + 4.3 * sc, 3.0 * sc, st, color, 255);
            surface.draw_quad_bezier_aa(
                (ox + 2.2 * sc, oy + 14.5 * sc),
                (ox + 8.0 * sc, oy + 7.5 * sc),
                (ox + 13.8 * sc, oy + 14.5 * sc),
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 2.2 * sc,
                oy + 14.5 * sc,
                ox + 13.8 * sc,
                oy + 14.5 * sc,
                st,
                color,
                255,
            );
        }
        1 => {
            // Monitor.
            surface.stroke_round_rect_thick(
                (ox + 1.0 * sc).round() as i32,
                (oy + 2.0 * sc).round() as i32,
                (14.0 * sc).round() as i32,
                (10.0 * sc).round() as i32,
                (2.0 * sc).round().max(1.0) as i32,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 8.0 * sc,
                oy + 12.0 * sc,
                ox + 8.0 * sc,
                oy + 14.8 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 4.8 * sc,
                oy + 14.8 * sc,
                ox + 11.2 * sc,
                oy + 14.8 * sc,
                st,
                color,
                255,
            );
        }
        2 => {
            // Bell / reminders icon (matches macOS/Windows latest reminders nav).
            draw_bark_bell_icon(surface, x, y, size, color);
        }
        3 => {
            // Smartphone.
            surface.stroke_round_rect_thick(
                (ox + 3.8 * sc).round() as i32,
                (oy + 1.0 * sc).round() as i32,
                (8.4 * sc).round() as i32,
                (14.0 * sc).round() as i32,
                (2.0 * sc).round().max(1.0) as i32,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 6.8 * sc,
                oy + 12.4 * sc,
                ox + 9.2 * sc,
                oy + 12.4 * sc,
                st,
                color,
                255,
            );
        }
        _ => {
            // Info circle (i).
            surface.stroke_circle(ox + 8.0 * sc, oy + 8.0 * sc, 6.6 * sc, st, color, 255);
            surface.fill_circle(ox + 8.0 * sc, oy + 4.8 * sc, 0.9 * sc, color, 255);
            surface.draw_line_aa(
                ox + 8.0 * sc,
                oy + 7.2 * sc,
                ox + 8.0 * sc,
                oy + 11.8 * sc,
                st,
                color,
                255,
            );
        }
    }
}

/// Draws a crisp bell outline (used in Bark badge, Reminders nav, and Bark phone illustration).
pub fn draw_bark_bell_icon(
    surface: &mut LayeredSurface,
    x: i32,
    y: i32,
    size: i32,
    color: RgbColor,
) {
    let sc = f64::from(size) / 16.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.35 * sc).max(1.1);
    surface.draw_quad_bezier_aa(
        (ox + 4.2 * sc, oy + 9.8 * sc),
        (ox + 4.0 * sc, oy + 3.0 * sc),
        (ox + 8.0 * sc, oy + 3.0 * sc),
        st,
        color,
        255,
    );
    surface.draw_quad_bezier_aa(
        (ox + 8.0 * sc, oy + 3.0 * sc),
        (ox + 12.0 * sc, oy + 3.0 * sc),
        (ox + 11.8 * sc, oy + 9.8 * sc),
        st,
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 4.2 * sc,
        oy + 9.8 * sc,
        ox + 2.8 * sc,
        oy + 11.8 * sc,
        st,
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 11.8 * sc,
        oy + 9.8 * sc,
        ox + 13.2 * sc,
        oy + 11.8 * sc,
        st,
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 2.8 * sc,
        oy + 11.8 * sc,
        ox + 13.2 * sc,
        oy + 11.8 * sc,
        st,
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 6.8 * sc,
        oy + 13.6 * sc,
        ox + 9.2 * sc,
        oy + 13.6 * sc,
        st,
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 8.0 * sc,
        oy + 1.6 * sc,
        ox + 8.0 * sc,
        oy + 3.0 * sc,
        st,
        color,
        255,
    );
}

/// Draws a large person-inside-circle avatar outline for Settings Account page.
pub fn draw_account_circle_icon(
    surface: &mut LayeredSurface,
    x: i32,
    y: i32,
    size: i32,
    color: RgbColor,
) {
    let sc = f64::from(size) / 32.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.6 * sc).max(1.2);
    surface.stroke_circle(ox + 16.0 * sc, oy + 16.0 * sc, 14.5 * sc, st, color, 255);
    surface.stroke_circle(ox + 16.0 * sc, oy + 11.2 * sc, 4.8 * sc, st, color, 255);
    surface.draw_quad_bezier_aa(
        (ox + 6.0 * sc, oy + 26.2 * sc),
        (ox + 16.0 * sc, oy + 17.0 * sc),
        (ox + 26.0 * sc, oy + 26.2 * sc),
        st,
        color,
        255,
    );
}

/// Draws a Beta shield-with-check vector icon matching `SettingsWindow.cs`.
pub fn draw_shield_icon(surface: &mut LayeredSurface, x: i32, y: i32, size: i32, color: RgbColor) {
    let sc = f64::from(size) / 18.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.5 * sc).max(1.2);
    let pts = [
        (ox + 9.0 * sc, oy + 1.5 * sc),
        (ox + 15.5 * sc, oy + 4.2 * sc),
        (ox + 15.5 * sc, oy + 9.2 * sc),
        (ox + 9.0 * sc, oy + 16.8 * sc),
        (ox + 2.5 * sc, oy + 9.2 * sc),
        (ox + 2.5 * sc, oy + 4.2 * sc),
    ];
    for i in 0..pts.len() {
        let next = pts[(i + 1) % pts.len()];
        surface.draw_line_aa(pts[i].0, pts[i].1, next.0, next.1, st, color, 255);
    }
    surface.draw_line_aa(
        ox + 5.5 * sc,
        oy + 9.0 * sc,
        ox + 8.0 * sc,
        oy + 11.6 * sc,
        st,
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 8.0 * sc,
        oy + 11.6 * sc,
        ox + 12.8 * sc,
        oy + 6.8 * sc,
        st,
        color,
        255,
    );
}

/// Draws an eye reveal icon matching `BarkSettingsView.cs`.
pub fn draw_eye_icon(surface: &mut LayeredSurface, x: i32, y: i32, size: i32, color: RgbColor) {
    let sc = f64::from(size) / 18.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.4 * sc).max(1.1);
    surface.draw_quad_bezier_aa(
        (ox + 1.5 * sc, oy + 9.0 * sc),
        (ox + 9.0 * sc, oy + 2.0 * sc),
        (ox + 16.5 * sc, oy + 9.0 * sc),
        st,
        color,
        255,
    );
    surface.draw_quad_bezier_aa(
        (ox + 1.5 * sc, oy + 9.0 * sc),
        (ox + 9.0 * sc, oy + 16.0 * sc),
        (ox + 16.5 * sc, oy + 9.0 * sc),
        st,
        color,
        255,
    );
    surface.stroke_circle(ox + 9.0 * sc, oy + 9.0 * sc, 2.8 * sc, st, color, 255);
}

/// Draws a crisp pushpin icon for the Detail Card header.
pub fn draw_pin_icon(
    surface: &mut LayeredSurface,
    x: i32,
    y: i32,
    size: i32,
    filled: bool,
    color: RgbColor,
) {
    let sc = f64::from(size) / 16.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.3 * sc).max(1.1);
    // Pin head bar.
    surface.draw_line_aa(
        ox + 5.0 * sc,
        oy + 3.0 * sc,
        ox + 11.0 * sc,
        oy + 3.0 * sc,
        st * 1.15,
        color,
        255,
    );
    if filled {
        surface.fill_round_rect(
            (ox + 5.5 * sc).round() as i32,
            (oy + 3.5 * sc).round() as i32,
            (5.0 * sc).round().max(3.0) as i32,
            (5.5 * sc).round().max(3.0) as i32,
            (1.0 * sc).round().max(1.0) as i32,
            color,
            255,
        );
    } else {
        surface.draw_line_aa(
            ox + 6.0 * sc,
            oy + 3.2 * sc,
            ox + 5.6 * sc,
            oy + 8.8 * sc,
            st,
            color,
            255,
        );
        surface.draw_line_aa(
            ox + 10.0 * sc,
            oy + 3.2 * sc,
            ox + 10.4 * sc,
            oy + 8.8 * sc,
            st,
            color,
            255,
        );
    }
    // Pin collar & needle.
    surface.draw_line_aa(
        ox + 3.8 * sc,
        oy + 9.0 * sc,
        ox + 12.2 * sc,
        oy + 9.0 * sc,
        st * 1.1,
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 8.0 * sc,
        oy + 9.2 * sc,
        ox + 8.0 * sc,
        oy + 14.0 * sc,
        st,
        color,
        255,
    );
}

/// Draws a crisp gear icon for Detail Card footer Settings button.
pub fn draw_gear_icon(surface: &mut LayeredSurface, x: i32, y: i32, size: i32, color: RgbColor) {
    let cx = f64::from(x) + f64::from(size) * 0.5;
    let cy = f64::from(y) + f64::from(size) * 0.5;
    let r_outer = f64::from(size) * 0.34;
    let r_inner = f64::from(size) * 0.16;
    let st = (f64::from(size) / 11.0).max(1.1);
    surface.stroke_circle(cx, cy, r_outer, st, color, 255);
    surface.stroke_circle(cx, cy, r_inner, st, color, 255);
    for i in 0..8 {
        let a = f64::from(i) * std::f64::consts::FRAC_PI_4;
        let x0 = cx + a.cos() * (r_outer + st * 0.3);
        let y0 = cy + a.sin() * (r_outer + st * 0.3);
        let x1 = cx + a.cos() * (r_outer + f64::from(size) * 0.13);
        let y1 = cy + a.sin() * (r_outer + f64::from(size) * 0.13);
        surface.draw_line_aa(x0, y0, x1, y1, st * 1.15, color, 255);
    }
}

/// Draws the stylized X logo for the Detail Card `Tibo` footer link.
pub fn draw_x_logo(surface: &mut LayeredSurface, x: i32, y: i32, size: i32, color: RgbColor) {
    let sc = f64::from(size) / 14.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    surface.draw_line_aa(
        ox + 2.0 * sc,
        oy + 1.8 * sc,
        ox + 11.8 * sc,
        oy + 12.2 * sc,
        (2.1 * sc).max(1.4),
        color,
        255,
    );
    surface.draw_line_aa(
        ox + 11.8 * sc,
        oy + 1.8 * sc,
        ox + 2.0 * sc,
        oy + 12.2 * sc,
        (1.4 * sc).max(1.1),
        color,
        255,
    );
}

/// Draws a simplified GitHub mark (circle + ears) for the Detail Card footer link.
pub fn draw_github_logo(surface: &mut LayeredSurface, x: i32, y: i32, size: i32, color: RgbColor) {
    let cx = f64::from(x) + f64::from(size) * 0.5;
    let cy = f64::from(y) + f64::from(size) * 0.5;
    let r = f64::from(size) * 0.44;
    let st = (f64::from(size) / 10.5).max(1.1);
    surface.stroke_circle(cx, cy, r, st, color, 255);
    surface.fill_circle(cx, cy + r * 0.1, r * 0.42, color, 255);
    surface.fill_triangle(
        (cx - r * 0.42, cy - r * 0.15),
        (cx - r * 0.38, cy - r * 0.52),
        (cx - r * 0.10, cy - r * 0.30),
        color,
        255,
    );
    surface.fill_triangle(
        (cx + r * 0.42, cy - r * 0.15),
        (cx + r * 0.38, cy - r * 0.52),
        (cx + r * 0.10, cy - r * 0.30),
        color,
        255,
    );
}

/// Draws crisp icons for Detail Card info rows (plan, clock, bank temple, coins, refresh).
pub fn draw_detail_row_icon(
    surface: &mut LayeredSurface,
    kind: DetailRowIconKind,
    x: i32,
    y: i32,
    size: i32,
    color: RgbColor,
) {
    let sc = f64::from(size) / 16.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.25 * sc).max(1.0);
    match kind {
        DetailRowIconKind::Plan => {
            surface.stroke_round_rect_thick(
                (ox + 2.0 * sc).round() as i32,
                (oy + 2.0 * sc).round() as i32,
                (12.0 * sc).round() as i32,
                (12.0 * sc).round() as i32,
                (3.0 * sc).round().max(2.0) as i32,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 4.8 * sc,
                oy + 8.0 * sc,
                ox + 11.2 * sc,
                oy + 8.0 * sc,
                st,
                color,
                255,
            );
        }
        DetailRowIconKind::Clock => {
            surface.stroke_circle(ox + 8.0 * sc, oy + 8.0 * sc, 6.2 * sc, st, color, 255);
            surface.draw_line_aa(
                ox + 8.0 * sc,
                oy + 4.5 * sc,
                ox + 8.0 * sc,
                oy + 8.2 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 8.0 * sc,
                oy + 8.2 * sc,
                ox + 10.8 * sc,
                oy + 9.6 * sc,
                st,
                color,
                255,
            );
        }
        DetailRowIconKind::Bank => {
            // Classical temple roof + 3 pillars + base.
            surface.draw_line_aa(
                ox + 2.0 * sc,
                oy + 6.0 * sc,
                ox + 8.0 * sc,
                oy + 2.2 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 8.0 * sc,
                oy + 2.2 * sc,
                ox + 14.0 * sc,
                oy + 6.0 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 2.0 * sc,
                oy + 6.2 * sc,
                ox + 14.0 * sc,
                oy + 6.2 * sc,
                st,
                color,
                255,
            );
            for px in [4.2, 8.0, 11.8] {
                surface.draw_line_aa(
                    ox + px * sc,
                    oy + 7.2 * sc,
                    ox + px * sc,
                    oy + 12.2 * sc,
                    st,
                    color,
                    255,
                );
            }
            surface.draw_line_aa(
                ox + 2.0 * sc,
                oy + 13.4 * sc,
                ox + 14.0 * sc,
                oy + 13.4 * sc,
                st,
                color,
                255,
            );
        }
        DetailRowIconKind::Credits => {
            // Stacked coins ellipse lines.
            surface.stroke_circle(
                ox + 8.0 * sc,
                oy + 5.4 * sc,
                4.6 * sc,
                st * 0.85,
                color,
                255,
            );
            surface.draw_quad_bezier_aa(
                (ox + 3.4 * sc, oy + 8.5 * sc),
                (ox + 8.0 * sc, oy + 11.0 * sc),
                (ox + 12.6 * sc, oy + 8.5 * sc),
                st,
                color,
                255,
            );
            surface.draw_quad_bezier_aa(
                (ox + 3.4 * sc, oy + 11.2 * sc),
                (ox + 8.0 * sc, oy + 13.7 * sc),
                (ox + 12.6 * sc, oy + 11.2 * sc),
                st,
                color,
                255,
            );
        }
        DetailRowIconKind::Refresh => {
            surface.stroke_circle(ox + 8.0 * sc, oy + 8.0 * sc, 5.4 * sc, st, color, 255);
            surface.draw_line_aa(
                ox + 11.5 * sc,
                oy + 3.2 * sc,
                ox + 13.6 * sc,
                oy + 5.8 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 13.6 * sc,
                oy + 5.8 * sc,
                ox + 10.8 * sc,
                oy + 6.4 * sc,
                st,
                color,
                255,
            );
        }
    }
}

/// Visual icon category for Detail Card rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailRowIconKind {
    /// Subscription plan badge.
    Plan,
    /// Reset countdown clock.
    Clock,
    /// Bank credit temple.
    Bank,
    /// Credits coin stack.
    Credits,
    /// Last updated refresh arrow.
    Refresh,
}

/// Draws a circular category symbol inside Message Center cards.
pub fn draw_message_category_icon(
    surface: &mut LayeredSurface,
    category: NotificationCategory,
    x: i32,
    y: i32,
    size: i32,
    color: RgbColor,
) {
    let sc = f64::from(size) / 18.0;
    let ox = f64::from(x);
    let oy = f64::from(y);
    let st = (1.3 * sc).max(1.1);
    surface.stroke_circle(ox + 9.0 * sc, oy + 9.0 * sc, 7.2 * sc, st, color, 230);
    match category {
        NotificationCategory::QuotaLow | NotificationCategory::QuotaExhausted => {
            surface.draw_line_aa(
                ox + 9.0 * sc,
                oy + 4.8 * sc,
                ox + 9.0 * sc,
                oy + 10.2 * sc,
                st * 1.15,
                color,
                255,
            );
            surface.fill_circle(ox + 9.0 * sc, oy + 12.8 * sc, 1.0 * sc, color, 255);
        }
        NotificationCategory::BankExpiring72h | NotificationCategory::BankExpiring24h => {
            surface.draw_line_aa(
                ox + 9.0 * sc,
                oy + 5.2 * sc,
                ox + 9.0 * sc,
                oy + 9.2 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 9.0 * sc,
                oy + 9.2 * sc,
                ox + 12.0 * sc,
                oy + 10.6 * sc,
                st,
                color,
                255,
            );
        }
        NotificationCategory::QuotaRecovered => {
            surface.draw_line_aa(
                ox + 5.8 * sc,
                oy + 9.2 * sc,
                ox + 8.0 * sc,
                oy + 11.6 * sc,
                st * 1.1,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 8.0 * sc,
                oy + 11.6 * sc,
                ox + 12.6 * sc,
                oy + 6.6 * sc,
                st * 1.1,
                color,
                255,
            );
        }
        NotificationCategory::UpdateAvailable => {
            surface.draw_line_aa(
                ox + 9.0 * sc,
                oy + 5.2 * sc,
                ox + 9.0 * sc,
                oy + 13.0 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 6.2 * sc,
                oy + 8.0 * sc,
                ox + 9.0 * sc,
                oy + 5.2 * sc,
                st,
                color,
                255,
            );
            surface.draw_line_aa(
                ox + 11.8 * sc,
                oy + 8.0 * sc,
                ox + 9.0 * sc,
                oy + 5.2 * sc,
                st,
                color,
                255,
            );
        }
    }
}

/// Draws a small downward chevron for custom dropdown boxes.
pub fn draw_chevron_down(
    surface: &mut LayeredSurface,
    cx: f64,
    cy: f64,
    size: f64,
    color: RgbColor,
) {
    let half = size * 0.5;
    surface.draw_line_aa(
        cx - half,
        cy - half * 0.35,
        cx,
        cy + half * 0.45,
        1.4,
        color,
        255,
    );
    surface.draw_line_aa(
        cx,
        cy + half * 0.45,
        cx + half,
        cy - half * 0.35,
        1.4,
        color,
        255,
    );
}

/// Draws a small right/down disclosure chevron for collapsible cards.
pub fn draw_disclosure_chevron(
    surface: &mut LayeredSurface,
    cx: f64,
    cy: f64,
    size: f64,
    expanded: bool,
    color: RgbColor,
) {
    if expanded {
        draw_chevron_down(surface, cx, cy, size, color);
    } else {
        let half = size * 0.5;
        surface.draw_line_aa(
            cx - half * 0.35,
            cy - half,
            cx + half * 0.45,
            cy,
            1.4,
            color,
            255,
        );
        surface.draw_line_aa(
            cx + half * 0.45,
            cy,
            cx - half * 0.35,
            cy + half,
            1.4,
            color,
            255,
        );
    }
}

/// Draws a slim modern rounded scrollbar thumb matching `SettingsVisual.ApplyScrollbars`.
pub fn draw_slim_scrollbar(
    surface: &mut LayeredSurface,
    track_x: i32,
    track_y: i32,
    track_h: i32,
    content_h: i32,
    scroll_y: i32,
    theme: &UiTheme,
    scale: f64,
) {
    if content_h <= track_h || track_h <= 20 {
        return;
    }
    let thumb_w = (6.0 * scale).round().max(4.0) as i32;
    let min_thumb = (28.0 * scale).round() as i32;
    let thumb_h = clamped_span(
        (f64::from(track_h) * f64::from(track_h) / f64::from(content_h)).round() as i32,
        min_thumb,
        track_h,
    );
    let max_scroll = (content_h - track_h).max(1);
    let travel = (track_h - thumb_h).max(1);
    let thumb_y = track_y
        + ((f64::from(scroll_y.clamp(0, max_scroll)) / f64::from(max_scroll)) * f64::from(travel))
            .round() as i32;
    surface.fill_round_rect(
        track_x,
        thumb_y,
        thumb_w,
        thumb_h,
        thumb_w / 2,
        theme.muted,
        165,
    );
}
