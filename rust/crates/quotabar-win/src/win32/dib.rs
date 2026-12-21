//! 32-bit premultiplied BGRA DIB canvas for per-pixel alpha `UpdateLayeredWindow` and
//! flicker-free double-buffered `BitBlt` rendering.
//!
//! Provides anti-aliased rounded rectangles, vertical/horizontal gradients, soft drop shadows,
//! circles, triangles, anti-aliased lines and quadratic Beziers, high-quality RGBA PNG blitting,
//! `ClearType` GDI text rendering/measurement, and PNG export for CI visual verification.

#![allow(
    clippy::many_single_char_names,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::similar_names
)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DT_CALCRECT, DT_NOPREFIX, DT_SINGLELINE,
    DeleteDC, DeleteObject, DrawTextW, GdiFlush, GetDC, HBITMAP, HDC, HFONT, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::png_codec::{RgbaImage, encode_png};
use crate::theme::{lerp_rgb, quota_spectrum_color};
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
    text_mask: Option<Box<Self>>,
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
            text_mask: None,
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

    fn pixels(&self) -> &[u8] {
        let len = usize::try_from(self.width)
            .unwrap_or(0)
            .saturating_mul(usize::try_from(self.height).unwrap_or(0))
            .saturating_mul(4);
        // SAFETY: `self.bits` points to `width * height * 4` bytes allocated by `CreateDIBSection`.
        unsafe { std::slice::from_raw_parts(self.bits, len) }
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        let len = usize::try_from(self.width)
            .unwrap_or(0)
            .saturating_mul(usize::try_from(self.height).unwrap_or(0))
            .saturating_mul(4);
        // SAFETY: `self.bits` points to `width * height * 4` bytes allocated by `CreateDIBSection`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    /// Encodes the current DIB pixels into a straight-alpha RGBA PNG byte stream.
    ///
    /// # Errors
    /// Returns an error if PNG encoding fails.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        // SAFETY: Flushing pending GDI operations before reading DIB pixel buffer.
        unsafe { GdiFlush() };
        let w = u32::try_from(self.width).map_err(|_| "Invalid surface width".to_owned())?;
        let h = u32::try_from(self.height).map_err(|_| "Invalid surface height".to_owned())?;
        let bgra = self.pixels();
        let mut rgba = vec![0_u8; bgra.len()];
        let (src_chunks, _) = bgra.as_chunks::<4>();
        let (dst_chunks, _) = rgba.as_chunks_mut::<4>();
        for (src, dst) in src_chunks.iter().zip(dst_chunks.iter_mut()) {
            let a = src[3];
            if a == 0 {
                dst[0] = 0;
                dst[1] = 0;
                dst[2] = 0;
                dst[3] = 0;
            } else if a == 255 {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            } else {
                let af = u32::from(a);
                dst[0] = ((u32::from(src[2]) * 255 + af / 2) / af).min(255) as u8;
                dst[1] = ((u32::from(src[1]) * 255 + af / 2) / af).min(255) as u8;
                dst[2] = ((u32::from(src[0]) * 255 + af / 2) / af).min(255) as u8;
                dst[3] = a;
            }
        }
        encode_png(w, h, &rgba)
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

        pixels[idx] = (u32::from(sb) + (db * inv + 127) / 255).min(255) as u8;
        pixels[idx + 1] = (u32::from(sg) + (dg * inv + 127) / 255).min(255) as u8;
        pixels[idx + 2] = (u32::from(sr) + (dr * inv + 127) / 255).min(255) as u8;
        pixels[idx + 3] = (sa + (da * inv + 127) / 255).min(255) as u8;
    }

    /// Blits a decoded straight-alpha RGBA image into `(dst_x, dst_y, dst_w, dst_h)`,
    /// with optional circular clip and master opacity.
    pub fn blit_rgba(
        &mut self,
        img: &RgbaImage,
        dst_x: i32,
        dst_y: i32,
        dst_w: i32,
        dst_h: i32,
        circle_clip: bool,
        master_alpha: u8,
    ) {
        if dst_w <= 0 || dst_h <= 0 || master_alpha == 0 {
            return;
        }
        let scaled = img.resize_high_quality(
            u32::try_from(dst_w).unwrap_or(1),
            u32::try_from(dst_h).unwrap_or(1),
        );
        let cx = f64::from(dst_w) * 0.5;
        let cy = f64::from(dst_h) * 0.5;
        let radius = cx.min(cy);
        let sw = usize::try_from(scaled.width).unwrap_or(1);

        for ly in 0..dst_h {
            let py = dst_y + ly;
            if py < 0 || py >= self.height {
                continue;
            }
            for lx in 0..dst_w {
                let px = dst_x + lx;
                if px < 0 || px >= self.width {
                    continue;
                }
                let mut cov = 1.0_f64;
                if circle_clip {
                    let dx = (f64::from(lx) + 0.5) - cx;
                    let dy = (f64::from(ly) + 0.5) - cy;
                    let d = (dx * dx + dy * dy).sqrt() - radius;
                    cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov <= 0.0 {
                        continue;
                    }
                }
                let idx =
                    (usize::try_from(ly).unwrap_or(0) * sw + usize::try_from(lx).unwrap_or(0)) * 4;
                if idx + 3 < scaled.rgba.len() {
                    let sa = scaled.rgba[idx + 3];
                    if sa == 0 {
                        continue;
                    }
                    let a = (f64::from(sa) * (f64::from(master_alpha) / 255.0) * cov).round() as u8;
                    self.blend_pixel(
                        px,
                        py,
                        scaled.rgba[idx],
                        scaled.rgba[idx + 1],
                        scaled.rgba[idx + 2],
                        a,
                    );
                }
            }
        }
    }

    /// Blits a decoded RGBA image preserving its aspect ratio inside `(dst_x, dst_y, box_w, box_h)`.
    pub fn blit_rgba_contain(
        &mut self,
        img: &RgbaImage,
        dst_x: i32,
        dst_y: i32,
        box_w: i32,
        box_h: i32,
        master_alpha: u8,
    ) {
        if box_w <= 0 || box_h <= 0 || img.width == 0 || img.height == 0 {
            return;
        }
        let scale =
            (f64::from(box_w) / f64::from(img.width)).min(f64::from(box_h) / f64::from(img.height));
        let tw = (f64::from(img.width) * scale).round().max(1.0) as i32;
        let th = (f64::from(img.height) * scale).round().max(1.0) as i32;
        let ox = dst_x + (box_w - tw) / 2;
        let oy = dst_y + (box_h - th) / 2;
        self.blit_rgba(img, ox, oy, tw, th, false, master_alpha);
    }

    /// Draws a soft multi-step rounded rectangle drop shadow.
    pub fn draw_round_rect_shadow(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        offset_y: i32,
        spread: i32,
        max_alpha: u8,
    ) {
        if w <= 0 || h <= 0 || max_alpha == 0 || spread <= 0 {
            return;
        }
        let r = radius.max(0).min(w / 2).min(h / 2);
        let rf = f64::from(r);
        let sf = f64::from(spread);
        let sy = y + offset_y;
        let x0 = (x - spread).max(0);
        let y0 = (sy - spread).max(0);
        let x1 = (x + w + spread).min(self.width);
        let y1 = (sy + h + spread).min(self.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let d = round_rect_sdf(
                    f64::from(px - x) + 0.5,
                    f64::from(py - sy) + 0.5,
                    f64::from(w),
                    f64::from(h),
                    rf,
                );
                if d < sf {
                    let t = if d <= 0.0 {
                        1.0
                    } else {
                        let u = 1.0 - (d / sf);
                        u * u
                    };
                    let a = (f64::from(max_alpha) * t).round() as u8;
                    self.blend_pixel(px, py, 0, 0, 0, a);
                }
            }
        }
    }

    /// Draws a solid anti-aliased rounded rectangle.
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
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws an anti-aliased rounded rectangle filled with a vertical 2-stop gradient.
    pub fn fill_round_rect_vgradient(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        top: RgbColor,
        bottom: RgbColor,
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
        let hf = f64::from(h.max(1));
        for py in y0..y1 {
            let t = f64::from(py - y) / hf;
            let color = lerp_rgb(top, bottom, t);
            for px in x0..x1 {
                let cov = round_rect_coverage(
                    f64::from(px - x) + 0.5,
                    f64::from(py - y) + 0.5,
                    f64::from(w),
                    f64::from(h),
                    rf,
                );
                if cov > 0.0 {
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws the 4-stop `QuotaBar` spectrum progress bar clipped to `percent%` inside `(x, y, w, h)`.
    pub fn fill_spectrum_progress(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        percent: i32,
        track: RgbColor,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_round_rect(x, y, w, h, radius, track, 255);
        let pct = percent.clamp(0, 100);
        let fill_w = (f64::from(w) * f64::from(pct) / 100.0).round() as i32;
        if fill_w <= 0 {
            return;
        }
        let fill_w = fill_w.min(w);
        let r = radius.max(0).min(fill_w / 2).min(h / 2);
        let rf = f64::from(r);
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + fill_w).min(self.width);
        let y1 = (y + h).min(self.height);
        let wf = f64::from(w.max(1));
        for py in y0..y1 {
            for px in x0..x1 {
                let cov = round_rect_coverage(
                    f64::from(px - x) + 0.5,
                    f64::from(py - y) + 0.5,
                    f64::from(fill_w),
                    f64::from(h),
                    rf,
                );
                if cov > 0.0 {
                    let t = f64::from(px - x) / wf;
                    let c = quota_spectrum_color(t);
                    let a = (255.0 * cov).round() as u8;
                    self.blend_pixel(px, py, c.r, c.g, c.b, a);
                }
            }
        }
    }

    /// Draws a 1px anti-aliased rounded rectangle border.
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
        self.stroke_round_rect_thick(x, y, w, h, radius, 1.0, color, alpha);
    }

    /// Draws an anti-aliased rounded rectangle border of thickness `thickness` pixels.
    pub fn stroke_round_rect_thick(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        thickness: f64,
        color: RgbColor,
        alpha: u8,
    ) {
        if w <= 2 || h <= 2 || alpha == 0 || thickness <= 0.0 {
            return;
        }
        let r = radius.max(0).min(w / 2).min(h / 2);
        let rf = f64::from(r);
        let half = thickness * 0.5;
        let center_offset = -half;
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let lx = f64::from(px - x) + 0.5;
                let ly = f64::from(py - y) + 0.5;
                let dist = round_rect_sdf(lx, ly, f64::from(w), f64::from(h), rf);
                let band = (dist - center_offset).abs() - half;
                let cov = (0.5 - band).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws an anti-aliased filled circle.
    pub fn fill_circle(&mut self, cx: f64, cy: f64, radius: f64, color: RgbColor, alpha: u8) {
        if radius <= 0.0 || alpha == 0 {
            return;
        }
        let x0 = (cx - radius - 1.0).floor() as i32;
        let y0 = (cy - radius - 1.0).floor() as i32;
        let x1 = (cx + radius + 1.0).ceil() as i32;
        let y1 = (cy + radius + 1.0).ceil() as i32;
        for py in y0.max(0)..y1.min(self.height) {
            for px in x0.max(0)..x1.min(self.width) {
                let dx = (f64::from(px) + 0.5) - cx;
                let dy = (f64::from(py) + 0.5) - cy;
                let d = (dx * dx + dy * dy).sqrt() - radius;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws an anti-aliased filled ellipse.
    pub fn fill_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, color: RgbColor, alpha: u8) {
        if rx <= 0.0 || ry <= 0.0 || alpha == 0 {
            return;
        }
        let x0 = (cx - rx - 1.0).floor() as i32;
        let y0 = (cy - ry - 1.0).floor() as i32;
        let x1 = (cx + rx + 1.0).ceil() as i32;
        let y1 = (cy + ry + 1.0).ceil() as i32;
        let inv_min = 1.0 / rx.min(ry);
        for py in y0.max(0)..y1.min(self.height) {
            for px in x0.max(0)..x1.min(self.width) {
                let nx = ((f64::from(px) + 0.5) - cx) / rx;
                let ny = ((f64::from(py) + 0.5) - cy) / ry;
                let len = (nx * nx + ny * ny).sqrt();
                let d = (len - 1.0) / inv_min;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws an anti-aliased circle stroke of thickness `thickness`.
    pub fn stroke_circle(
        &mut self,
        cx: f64,
        cy: f64,
        radius: f64,
        thickness: f64,
        color: RgbColor,
        alpha: u8,
    ) {
        if radius <= 0.0 || thickness <= 0.0 || alpha == 0 {
            return;
        }
        let half = thickness * 0.5;
        let x0 = (cx - radius - half - 1.0).floor() as i32;
        let y0 = (cy - radius - half - 1.0).floor() as i32;
        let x1 = (cx + radius + half + 1.0).ceil() as i32;
        let y1 = (cy + radius + half + 1.0).ceil() as i32;
        for py in y0.max(0)..y1.min(self.height) {
            for px in x0.max(0)..x1.min(self.width) {
                let dx = (f64::from(px) + 0.5) - cx;
                let dy = (f64::from(py) + 0.5) - cy;
                let d = ((dx * dx + dy * dy).sqrt() - radius).abs() - half;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws an anti-aliased line segment with rounded caps.
    pub fn draw_line_aa(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        thickness: f64,
        color: RgbColor,
        alpha: u8,
    ) {
        if thickness <= 0.0 || alpha == 0 {
            return;
        }
        let half = thickness * 0.5;
        let min_x = (x0.min(x1) - half - 1.0).floor() as i32;
        let min_y = (y0.min(y1) - half - 1.0).floor() as i32;
        let max_x = (x0.max(x1) + half + 1.0).ceil() as i32;
        let max_y = (y0.max(y1) + half + 1.0).ceil() as i32;
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;
        for py in min_y.max(0)..max_y.min(self.height) {
            for px in min_x.max(0)..max_x.min(self.width) {
                let fx = f64::from(px) + 0.5;
                let fy = f64::from(py) + 0.5;
                let t = if len_sq > 1e-6 {
                    (((fx - x0) * vx + (fy - y0) * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = x0 + vx * t;
                let cy = y0 + vy * t;
                let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() - half;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let a = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }

    /// Draws an anti-aliased quadratic Bezier curve using short line segments.
    pub fn draw_quad_bezier_aa(
        &mut self,
        p0: (f64, f64),
        p1: (f64, f64),
        p2: (f64, f64),
        thickness: f64,
        color: RgbColor,
        alpha: u8,
    ) {
        let steps = 12;
        let mut prev = p0;
        for i in 1..=steps {
            let t = f64::from(i) / f64::from(steps);
            let mt = 1.0 - t;
            let nx = mt * mt * p0.0 + 2.0 * mt * t * p1.0 + t * t * p2.0;
            let ny = mt * mt * p0.1 + 2.0 * mt * t * p1.1 + t * t * p2.1;
            self.draw_line_aa(prev.0, prev.1, nx, ny, thickness, color, alpha);
            prev = (nx, ny);
        }
    }

    /// Draws an anti-aliased filled triangle.
    pub fn fill_triangle(
        &mut self,
        p0: (f64, f64),
        p1: (f64, f64),
        p2: (f64, f64),
        color: RgbColor,
        alpha: u8,
    ) {
        if alpha == 0 {
            return;
        }
        let min_x = (p0.0.min(p1.0).min(p2.0) - 1.0).floor() as i32;
        let min_y = (p0.1.min(p1.1).min(p2.1) - 1.0).floor() as i32;
        let max_x = (p0.0.max(p1.0).max(p2.0) + 1.0).ceil() as i32;
        let max_y = (p0.1.max(p1.1).max(p2.1) + 1.0).ceil() as i32;

        // Ensure counter-clockwise orientation for signed edge distances.
        let cross = (p1.0 - p0.0) * (p2.1 - p0.1) - (p1.1 - p0.1) * (p2.0 - p0.0);
        if cross.abs() < 1e-6 {
            return;
        }
        let (a, b, c) = if cross > 0.0 {
            (p0, p1, p2)
        } else {
            (p0, p2, p1)
        };
        let edge_dist = |p: (f64, f64), e0: (f64, f64), e1: (f64, f64)| -> f64 {
            let ex = e1.0 - e0.0;
            let ey = e1.1 - e0.1;
            let len = (ex * ex + ey * ey).sqrt().max(1e-6);
            ((p.0 - e0.0) * ey - (p.1 - e0.1) * ex) / len
        };
        for py in min_y.max(0)..max_y.min(self.height) {
            for px in min_x.max(0)..max_x.min(self.width) {
                let p = (f64::from(px) + 0.5, f64::from(py) + 0.5);
                let d = edge_dist(p, a, b)
                    .max(edge_dist(p, b, c))
                    .max(edge_dist(p, c, a));
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let al = (f64::from(alpha) * cov).round() as u8;
                    self.blend_pixel(px, py, color.r, color.g, color.b, al);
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

    /// Draws a vertical 1px divider line.
    pub fn draw_vline(&mut self, x: i32, y: i32, h: i32, color: RgbColor, alpha: u8) {
        for py in y.max(0)..(y + h).min(self.height) {
            self.blend_pixel(x, py, color.r, color.g, color.b, alpha);
        }
    }

    /// Measures single-line UTF-16 text width in pixels using GDI `DrawTextW(..., DT_CALCRECT)`.
    #[must_use]
    pub(crate) fn measure_text_width(&self, text: &str, font: HFONT) -> i32 {
        if text.is_empty() {
            return 0;
        }
        // SAFETY: Selecting valid font into our owned memory DC.
        let old_font = unsafe { SelectObject(self.hdc, font) };
        let wide = to_wide(text);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: Measuring UTF-16 string bounds using `DT_CALCRECT`.
        let _ = unsafe {
            DrawTextW(
                self.hdc,
                wide.as_ptr(),
                i32::try_from(wide.len().saturating_sub(1)).unwrap_or(0),
                &raw mut rect,
                DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
            )
        };
        // SAFETY: Restoring previous font on our memory DC.
        unsafe { SelectObject(self.hdc, old_font) };
        (rect.right - rect.left).max(0)
    }

    /// Draws UTF-16 text into `(x, y, w, h)` using GDI `DrawTextW`, preserving alpha on layered surfaces.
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
        let mask_width = x1 - x0;
        let mask_height = y1 - y0;
        let mut mask = match self.text_mask.take() {
            Some(mask) if mask.width >= mask_width && mask.height >= mask_height => mask,
            cached => {
                let width = cached
                    .as_ref()
                    .map_or(mask_width, |mask| mask.width.max(mask_width));
                let height = cached
                    .as_ref()
                    .map_or(mask_height, |mask| mask.height.max(mask_height));
                let Some(mask) = Self::new(width, height) else {
                    return;
                };
                Box::new(mask)
            }
        };
        mask.clear(0, 0, 0, 0);

        // SAFETY: Selecting valid font into our owned memory DC.
        let old_font = unsafe { SelectObject(mask.hdc, font) };
        // SAFETY: Setting transparent background mode on our memory DC.
        unsafe { SetBkMode(mask.hdc, i32::try_from(TRANSPARENT).unwrap_or(1)) };
        // SAFETY: Setting text foreground color on our memory DC.
        unsafe { SetTextColor(mask.hdc, 0x00FF_FFFF) };
        let wide = to_wide(text);
        let mut rect = RECT {
            left: x - x0,
            top: y - y0,
            right: x + w - x0,
            bottom: y + h - y0,
        };
        // SAFETY: `wide` is NUL-terminated and `rect` is a valid mutable `RECT`.
        let _ = unsafe {
            DrawTextW(
                mask.hdc,
                wide.as_ptr(),
                i32::try_from(wide.len().saturating_sub(1)).unwrap_or(0),
                &raw mut rect,
                flags | DT_NOPREFIX,
            )
        };
        // SAFETY: Restoring previous font on our memory DC.
        unsafe { SelectObject(mask.hdc, old_font) };
        // SAFETY: Flushing GDI batch before reading DIB pixels directly.
        unsafe { GdiFlush() };

        let stride = usize::try_from(mask.width).unwrap_or(0) * 4;
        for (y, pixels) in (y0..y1).zip(mask.pixels().chunks_exact(stride)) {
            for (x, bgra) in (x0..x1).zip(pixels.as_chunks::<4>().0) {
                let sum = u16::from(bgra[0]) + u16::from(bgra[1]) + u16::from(bgra[2]);
                let coverage = ((sum + 1) / 3) as u8;
                if coverage > 0 {
                    self.blend_pixel(x, y, color.r, color.g, color.b, coverage);
                }
            }
        }
        self.text_mask = Some(mask);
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

    /// Blits this double-buffered surface onto a standard window's `WM_PAINT` device context.
    pub(crate) fn blit_to_hdc(&self, dst_hdc: HDC, dst_x: i32, dst_y: i32) {
        // SAFETY: `dst_hdc` is a valid paint DC and `self.hdc` holds our owned DIB.
        let _ = unsafe {
            BitBlt(
                dst_hdc,
                dst_x,
                dst_y,
                self.width,
                self.height,
                self.hdc,
                0,
                0,
                SRCCOPY,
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
    let pr = ((u32::from(r) * fa + 127) / 255) as u8;
    let pg = ((u32::from(g) * fa + 127) / 255) as u8;
    let pb = ((u32::from(b) * fa + 127) / 255) as u8;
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

const _: *const u16 = null();
