//! 32-bit premultiplied BGRA DIB canvas for per-pixel alpha `UpdateLayeredWindow` rendering.
//!
//! Supports rounded rectangles, borders, circles, triangles, progress bars, mood battery icons,
//! and `ClearType` GDI text composited cleanly into the alpha channel.

#![allow(clippy::many_single_char_names)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use quotabar_policy::QuotaMood;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, DrawTextW,
    GdiFlush, GetDC, HBITMAP, HDC, HFONT, HGDIOBJ, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::view_model::RgbColor;
use crate::win32::platform::to_wide;

/// Top-down 32-bit premultiplied BGRA DIB surface backed by a GDI memory DC.
pub struct LayeredSurface {
    hdc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl LayeredSurface {
    /// Allocates a new top-down 32-bit BGRA surface of size `width x height`.
    #[must_use]
    pub fn new(width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        // SAFETY: Acquiring screen DC with null HWND.
        let screen_dc = unsafe { GetDC(null_mut()) };
        if screen_dc.is_null() {
            return None;
        }
        // SAFETY: Creating a memory DC compatible with the screen DC.
        let hdc = unsafe { CreateCompatibleDC(screen_dc) };
        // SAFETY: Releasing screen DC immediately.
        unsafe { ReleaseDC(null_mut(), screen_dc) };
        if hdc.is_null() {
            return None;
        }

        // SAFETY: `BITMAPINFO` is a plain POD struct valid when zeroed.
        let mut bmi: BITMAPINFO = unsafe { zeroed() };
        bmi.bmiHeader.biSize = u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40);
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // Top-down origin at (0, 0).
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        // SAFETY: `bmi` is properly initialized and `bits` receives the DIB pixel buffer pointer.
        let bitmap = unsafe {
            CreateDIBSection(
                hdc,
                &raw const bmi,
                DIB_RGB_COLORS,
                &raw mut bits,
                null_mut(),
                0,
            )
        };
        if bitmap.is_null() || bits.is_null() {
            // SAFETY: Cleaning up memory DC on failure.
            unsafe { DeleteDC(hdc) };
            return None;
        }
        // SAFETY: Selecting newly created DIB into our owned memory DC.
        let old_bitmap = unsafe { SelectObject(hdc, bitmap) };

        let mut surface = Self {
            hdc,
            bitmap,
            old_bitmap,
            bits: bits.cast::<u8>(),
            width: w,
            height: h,
        };
        surface.clear(0, 0, 0, 0);
        Some(surface)
    }

    /// Surface width in pixels.
    #[must_use]
    pub const fn width(&self) -> i32 {
        self.width
    }

    /// Surface height in pixels.
    #[must_use]
    pub const fn height(&self) -> i32 {
        self.height
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        let len = usize::try_from(self.width)
            .unwrap_or(0)
            .saturating_mul(usize::try_from(self.height).unwrap_or(0))
            .saturating_mul(4);
        // SAFETY: `self.bits` points to `width * height * 4` bytes allocated by `CreateDIBSection`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    /// Clears the entire surface to premultiplied `(r, g, b, a)`.
    pub fn clear(&mut self, r: u8, g: u8, b: u8, a: u8) {
        let (pr, pg, pb) = premul(r, g, b, a);
        let (chunks, _) = self.pixels_mut().as_chunks_mut::<4>();
        for chunk in chunks {
            chunk[0] = pb;
            chunk[1] = pg;
            chunk[2] = pr;
            chunk[3] = a;
        }
    }

    /// Alpha-blends a single pixel `(x, y)` with straight RGBA `(r, g, b, a)`.
    pub fn blend_pixel(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height || a == 0 {
            return;
        }
        let idx = (usize::try_from(y).unwrap_or(0) * usize::try_from(self.width).unwrap_or(0)
            + usize::try_from(x).unwrap_or(0))
            * 4;
        let pixels = self.pixels_mut();
        if idx + 3 >= pixels.len() {
            return;
        }
        if a == 255 {
            pixels[idx] = b;
            pixels[idx + 1] = g;
            pixels[idx + 2] = r;
            pixels[idx + 3] = 255;
            return;
        }
        let sa = u32::from(a);
        let inv = 255 - sa;
        let (sr, sg, sb) = premul(r, g, b, a);
        let db = u32::from(pixels[idx]);
        let dg = u32::from(pixels[idx + 1]);
        let dr = u32::from(pixels[idx + 2]);
        let da = u32::from(pixels[idx + 3]);

        pixels[idx] = u8::try_from((u32::from(sb) + (db * inv) / 255).min(255)).unwrap_or(255);
        pixels[idx + 1] = u8::try_from((u32::from(sg) + (dg * inv) / 255).min(255)).unwrap_or(255);
        pixels[idx + 2] = u8::try_from((u32::from(sr) + (dr * inv) / 255).min(255)).unwrap_or(255);
        pixels[idx + 3] = u8::try_from((sa + (da * inv) / 255).min(255)).unwrap_or(255);
    }

    /// Draws a solid anti-aliased rounded rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_round_rect(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: RgbColor,
        alpha: u8,
    ) {
        if w <= 0 || h <= 0 || alpha == 0 {
            return;
        }
        let r = radius.max(0).min(w / 2).min(h / 2);
        let rf = f64::from(r);
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let cov = round_rect_coverage(
                    f64::from(px - x) + 0.5,
                    f64::from(py - y) + 0.5,
                    f64::from(w),
                    f64::from(h),
                    rf,
                );
                if cov > 0.0 {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws a 1px rounded rectangle border.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_round_rect(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: RgbColor,
        alpha: u8,
    ) {
        if w <= 2 || h <= 2 || alpha == 0 {
            return;
        }
        let r = radius.max(0).min(w / 2).min(h / 2);
        let rf = f64::from(r);
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let lx = f64::from(px - x) + 0.5;
                let ly = f64::from(py - y) + 0.5;
                let dist = round_rect_sdf(lx, ly, f64::from(w), f64::from(h), rf);
                if (-1.25..=0.5).contains(&dist) {
                    let edge = (1.0 - (dist + 0.35).abs()).clamp(0.0, 1.0);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let a = (f64::from(alpha) * edge).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws an anti-aliased filled circle.
    pub fn fill_circle(&mut self, cx: f64, cy: f64, radius: f64, color: RgbColor, alpha: u8) {
        #[allow(clippy::cast_possible_truncation)]
        let x0 = (cx - radius - 1.0).floor() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let y0 = (cy - radius - 1.0).floor() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let x1 = (cx + radius + 1.0).ceil() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let y1 = (cy + radius + 1.0).ceil() as i32;
        for py in y0.max(0)..y1.min(self.height) {
            for px in x0.max(0)..x1.min(self.width) {
                let dx = (f64::from(px) + 0.5) - cx;
                let dy = (f64::from(py) + 0.5) - cy;
                let d = (dx * dx + dy * dy).sqrt() - radius;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws a horizontal 1px divider line.
    pub fn draw_hline(&mut self, x: i32, y: i32, w: i32, color: RgbColor, alpha: u8) {
        for px in x.max(0)..(x + w).min(self.width) {
            self.blend_pixel(px, y, color.r, color.g, color.b, alpha);
        }
    }

    /// Draws the `QuotaBar` vector battery mood mascot inside `(x, y, size, size)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_mood_icon(
        &mut self,
        x: i32,
        y: i32,
        size: i32,
        mood: QuotaMood,
        show_character: bool,
        celebrating: bool,
        dark: bool,
    ) {
        let accent = match mood {
            QuotaMood::Good | QuotaMood::Recovered => RgbColor::new(46, 179, 89),
            QuotaMood::Low => RgbColor::new(240, 148, 36),
            QuotaMood::Exhausted => RgbColor::new(224, 62, 62),
            QuotaMood::Unavailable => RgbColor::new(138, 144, 158),
        };
        let cx = f64::from(x) + f64::from(size) * 0.5;
        let cy = f64::from(y) + f64::from(size) * 0.5;
        if !show_character {
            // Classic QuotaBar ring icon.
            let ring_bg = if dark {
                RgbColor::new(38, 44, 58)
            } else {
                RgbColor::new(236, 240, 248)
            };
            self.fill_circle(cx, cy, f64::from(size) * 0.44, accent, 255);
            self.fill_circle(cx, cy, f64::from(size) * 0.28, ring_bg, 255);
            return;
        }
        // Battery character body + cap + expressive eyes.
        let bw = (size * 72) / 100;
        let bh = (size * 68) / 100;
        let bx = x + (size - bw) / 2;
        let by = y + (size - bh) / 2 + 2;
        let cap_w = (bw * 44) / 100;
        self.fill_round_rect(bx + (bw - cap_w) / 2, by - 3, cap_w, 4, 2, accent, 255);
        self.fill_round_rect(bx, by, bw, bh, 5, accent, 255);
        let eye = RgbColor::new(255, 255, 255);
        let eye_y = f64::from(by) + f64::from(bh) * 0.44;
        self.fill_circle(f64::from(bx) + f64::from(bw) * 0.34, eye_y, 1.8, eye, 255);
        self.fill_circle(f64::from(bx) + f64::from(bw) * 0.66, eye_y, 1.8, eye, 255);
        if celebrating {
            let gold = RgbColor::new(255, 212, 64);
            self.fill_circle(f64::from(x + 3), f64::from(y + 4), 2.2, gold, 255);
            self.fill_circle(f64::from(x + size - 3), f64::from(y + 5), 1.8, gold, 255);
        }
    }

    /// Draws UTF-16 text into `(x, y, w, h)` using GDI `DrawTextW`, preserving alpha on layered surfaces.
    ///
    /// Because GDI `DrawTextW` clears the alpha byte of touched pixels to 0, we snapshot the
    /// bounding region before `DrawTextW` and restore opaque premultiplied alpha for drawn glyphs.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        font: HFONT,
        color: RgbColor,
        flags: u32,
    ) {
        if text.is_empty() || w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0).min(self.width);
        let y0 = y.max(0).min(self.height);
        let x1 = (x + w).max(0).min(self.width);
        let y1 = (y + h).max(0).min(self.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let rw = usize::try_from(x1 - x0).unwrap_or(0);
        let rh = usize::try_from(y1 - y0).unwrap_or(0);
        let stride = usize::try_from(self.width).unwrap_or(0) * 4;
        let mut before = vec![0_u8; rw * rh * 4];
        {
            let pixels = self.pixels_mut();
            for row in 0..rh {
                let src_off = (usize::try_from(y0).unwrap_or(0) + row) * stride
                    + usize::try_from(x0).unwrap_or(0) * 4;
                let dst_off = row * rw * 4;
                before[dst_off..dst_off + rw * 4]
                    .copy_from_slice(&pixels[src_off..src_off + rw * 4]);
                // Temporarily tag alpha as 0xFE so any pixel touched by GDI (which sets alpha to 0)
                // can be distinguished accurately.
                for px in 0..rw {
                    pixels[src_off + px * 4 + 3] = 0xFE;
                }
            }
        }

        // SAFETY: Selecting valid font into our owned memory DC.
        let old_font = unsafe { SelectObject(self.hdc, font) };
        // SAFETY: Setting transparent background mode on our memory DC.
        unsafe { SetBkMode(self.hdc, i32::try_from(TRANSPARENT).unwrap_or(1)) };
        // SAFETY: Setting text foreground color on our memory DC.
        unsafe { SetTextColor(self.hdc, color.to_colorref()) };
        let wide = to_wide(text);
        let mut rect = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        // SAFETY: `wide` is NUL-terminated and `rect` is a valid mutable `RECT`.
        let _ = unsafe {
            DrawTextW(
                self.hdc,
                wide.as_ptr(),
                i32::try_from(wide.len().saturating_sub(1)).unwrap_or(0),
                &raw mut rect,
                flags,
            )
        };
        // SAFETY: Restoring previous font on our memory DC.
        unsafe { SelectObject(self.hdc, old_font) };
        // SAFETY: Flushing GDI batch before reading DIB pixels directly.
        unsafe { GdiFlush() };

        let pixels = self.pixels_mut();
        for row in 0..rh {
            let src_off = (usize::try_from(y0).unwrap_or(0) + row) * stride
                + usize::try_from(x0).unwrap_or(0) * 4;
            let dst_off = row * rw * 4;
            for px in 0..rw {
                let p = src_off + px * 4;
                let b = dst_off + px * 4;
                if pixels[p + 3] == 0xFE {
                    // Untouched pixel: restore original alpha byte.
                    pixels[p + 3] = before[b + 3];
                } else {
                    // GDI wrote anti-aliased RGB into this pixel and cleared alpha to 0.
                    // Restore opaque alpha (`255`) so the glyph is crisp and premultiplied.
                    pixels[p + 3] = 255;
                }
            }
        }
    }

    /// Commits this premultiplied BGRA surface to a `WS_EX_LAYERED` window via `UpdateLayeredWindow`.
    pub(crate) fn present_to_layered_window(&self, hwnd: HWND, x: i32, y: i32, master_alpha: u8) {
        let dst_pt = POINT { x, y };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let src_pt = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: u8::try_from(AC_SRC_OVER).unwrap_or(0),
            BlendFlags: 0,
            SourceConstantAlpha: master_alpha,
            AlphaFormat: u8::try_from(AC_SRC_ALPHA).unwrap_or(1),
        };
        // SAFETY: `hwnd` is a layered window and `self.hdc` holds our valid 32-bit BGRA DIB.
        let _ = unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &raw const dst_pt,
                &raw const size,
                self.hdc,
                &raw const src_pt,
                0,
                &raw const blend,
                ULW_ALPHA,
            )
        };
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        // SAFETY: Restoring original GDI bitmap before deleting owned resources.
        unsafe { SelectObject(self.hdc, self.old_bitmap) };
        // SAFETY: Deleting DIB bitmap created by `CreateDIBSection`.
        unsafe { DeleteObject(self.bitmap) };
        // SAFETY: Deleting memory DC created by `CreateCompatibleDC`.
        unsafe { DeleteDC(self.hdc) };
    }
}

fn premul(r: u8, g: u8, b: u8, a: u8) -> (u8, u8, u8) {
    let fa = u32::from(a);
    let pr = u8::try_from((u32::from(r) * fa) / 255).unwrap_or(0);
    let pg = u8::try_from((u32::from(g) * fa) / 255).unwrap_or(0);
    let pb = u8::try_from((u32::from(b) * fa) / 255).unwrap_or(0);
    (pr, pg, pb)
}

fn round_rect_sdf(px: f64, py: f64, w: f64, h: f64, r: f64) -> f64 {
    let hx = w * 0.5 - r;
    let hy = h * 0.5 - r;
    let qx = (px - w * 0.5).abs() - hx;
    let qy = (py - h * 0.5).abs() - hy;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

fn round_rect_coverage(px: f64, py: f64, w: f64, h: f64, r: f64) -> f64 {
    (0.5 - round_rect_sdf(px, py, w, h, r)).clamp(0.0, 1.0)
}

/// Suppresses unused import warning if `null` is not needed in certain configurations.
const _: *const u16 = null();
