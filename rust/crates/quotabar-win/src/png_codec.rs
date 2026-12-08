//! Minimal pure-Rust PNG decoder and encoder (`unsafe_code = "deny"`).
//!
//! Decodes 8-bit RGB, RGBA, grayscale, and grayscale+alpha non-interlaced PNG assets bundled with
//! `QuotaBar` (`quotabar-icon.png`, `quota-icon-*.png`, `NotificationCharacters/*.png`), and
//! encodes RGBA pixel buffers to standard PNG bytes for Windows visual screenshot verification.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Straight-alpha RGBA bitmap (`4` bytes per pixel, top-to-bottom row-major).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Straight RGBA pixel buffer (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    /// Returns a cropped sub-image clamped to image bounds.
    #[must_use]
    #[allow(clippy::similar_names)]
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Self {
        let sx = x.min(self.width);
        let sy = y.min(self.height);
        let cw = w.min(self.width.saturating_sub(sx)).max(1);
        let ch = h.min(self.height.saturating_sub(sy)).max(1);
        let src_w = usize::try_from(self.width).unwrap_or(0);
        let cw_u = usize::try_from(cw).unwrap_or(1);
        let ch_u = usize::try_from(ch).unwrap_or(1);
        let sx_u = usize::try_from(sx).unwrap_or(0);
        let sy_u = usize::try_from(sy).unwrap_or(0);
        let mut out = vec![0_u8; cw_u * ch_u * 4];
        for row in 0..ch_u {
            let src_start = ((sy_u + row) * src_w + sx_u) * 4;
            let dst_start = row * cw_u * 4;
            if src_start + cw_u * 4 <= self.rgba.len() {
                out[dst_start..dst_start + cw_u * 4]
                    .copy_from_slice(&self.rgba[src_start..src_start + cw_u * 4]);
            }
        }
        Self {
            width: cw,
            height: ch,
            rgba: out,
        }
    }

    /// Resizes this image using premultiplied-alpha area/bilinear filtering for crisp downscaling.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        clippy::similar_names,
        clippy::too_many_lines
    )]
    pub fn resize_high_quality(&self, dst_w: u32, dst_h: u32) -> Self {
        let dw = dst_w.max(1);
        let dh = dst_h.max(1);
        let sw = self.width.max(1);
        let sh = self.height.max(1);
        if dw == sw && dh == sh {
            return self.clone();
        }
        let sw_u = usize::try_from(sw).unwrap_or(1);
        let dw_u = usize::try_from(dw).unwrap_or(1);
        let dh_u = usize::try_from(dh).unwrap_or(1);
        let mut out = vec![0_u8; dw_u * dh_u * 4];

        let scale_x = f64::from(sw) / f64::from(dw);
        let scale_y = f64::from(sh) / f64::from(dh);

        // Use box-area averaging when downscaling (>= 1.5x) for smooth, alias-free icons/artwork.
        let use_box = scale_x >= 1.5 || scale_y >= 1.5;
        for dy in 0..dh_u {
            for dx in 0..dw_u {
                let (pr, pg, pb, a) = if use_box {
                    let x0 = (dx as f64 * scale_x).floor().max(0.0) as u32;
                    let y0 = (dy as f64 * scale_y).floor().max(0.0) as u32;
                    let x1 = (((dx + 1) as f64 * scale_x).ceil() as u32)
                        .min(sw)
                        .max(x0 + 1);
                    let y1 = (((dy + 1) as f64 * scale_y).ceil() as u32)
                        .min(sh)
                        .max(y0 + 1);
                    let mut sum_r = 0.0_f64;
                    let mut sum_g = 0.0_f64;
                    let mut sum_b = 0.0_f64;
                    let mut sum_a = 0.0_f64;
                    let mut count = 0.0_f64;
                    for sy in y0..y1 {
                        let row_off = usize::try_from(sy).unwrap_or(0) * sw_u;
                        for sx in x0..x1 {
                            let idx = (row_off + usize::try_from(sx).unwrap_or(0)) * 4;
                            if idx + 3 < self.rgba.len() {
                                let af = f64::from(self.rgba[idx + 3]) / 255.0;
                                sum_r += f64::from(self.rgba[idx]) * af;
                                sum_g += f64::from(self.rgba[idx + 1]) * af;
                                sum_b += f64::from(self.rgba[idx + 2]) * af;
                                sum_a += af;
                                count += 1.0;
                            }
                        }
                    }
                    if count > 0.0 {
                        (sum_r / count, sum_g / count, sum_b / count, sum_a / count)
                    } else {
                        (0.0, 0.0, 0.0, 0.0)
                    }
                } else {
                    let fx = ((dx as f64 + 0.5) * scale_x - 0.5).clamp(0.0, f64::from(sw - 1));
                    let fy = ((dy as f64 + 0.5) * scale_y - 0.5).clamp(0.0, f64::from(sh - 1));
                    let x0 = fx.floor() as u32;
                    let y0 = fy.floor() as u32;
                    let x1 = (x0 + 1).min(sw - 1);
                    let y1 = (y0 + 1).min(sh - 1);
                    let tx = fx - f64::from(x0);
                    let ty = fy - f64::from(y0);
                    let sample = |sx: u32, sy: u32| -> (f64, f64, f64, f64) {
                        let idx = (usize::try_from(sy).unwrap_or(0) * sw_u
                            + usize::try_from(sx).unwrap_or(0))
                            * 4;
                        if idx + 3 >= self.rgba.len() {
                            return (0.0, 0.0, 0.0, 0.0);
                        }
                        let af = f64::from(self.rgba[idx + 3]) / 255.0;
                        (
                            f64::from(self.rgba[idx]) * af,
                            f64::from(self.rgba[idx + 1]) * af,
                            f64::from(self.rgba[idx + 2]) * af,
                            af,
                        )
                    };
                    let c00 = sample(x0, y0);
                    let c10 = sample(x1, y0);
                    let c01 = sample(x0, y1);
                    let c11 = sample(x1, y1);
                    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
                    (
                        lerp(lerp(c00.0, c10.0, tx), lerp(c01.0, c11.0, tx), ty),
                        lerp(lerp(c00.1, c10.1, tx), lerp(c01.1, c11.1, tx), ty),
                        lerp(lerp(c00.2, c10.2, tx), lerp(c01.2, c11.2, tx), ty),
                        lerp(lerp(c00.3, c10.3, tx), lerp(c01.3, c11.3, tx), ty),
                    )
                };

                let dst = (dy * dw_u + dx) * 4;
                if a > 0.0001 {
                    out[dst] = (pr / a).clamp(0.0, 255.0).round() as u8;
                    out[dst + 1] = (pg / a).clamp(0.0, 255.0).round() as u8;
                    out[dst + 2] = (pb / a).clamp(0.0, 255.0).round() as u8;
                    out[dst + 3] = (a * 255.0).clamp(0.0, 255.0).round() as u8;
                }
            }
        }
        Self {
            width: dw,
            height: dh,
            rgba: out,
        }
    }
}

/// Decodes a standard 8-bit non-interlaced PNG image into straight-alpha RGBA pixels.
///
/// # Errors
/// Returns an error description if the PNG signature, chunks, header, or zlib stream is invalid
/// or uses an unsupported color type / bit depth / interlacing mode.
#[allow(clippy::too_many_lines, clippy::similar_names)]
pub fn decode_png(data: &[u8]) -> Result<RgbaImage, String> {
    if data.len() < 8 || data[..8] != PNG_SIGNATURE {
        return Err("Invalid PNG signature".to_owned());
    }
    let mut pos = 8_usize;
    let mut width = 0_u32;
    let mut height = 0_u32;
    let mut color_type = 0_u8;
    let mut idat = Vec::new();
    let mut seen_ihdr = false;

    while pos + 12 <= data.len() {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        let len_usize = usize::try_from(len).map_err(|_| "PNG chunk length overflow".to_owned())?;
        let chunk_type = &data[pos + 4..pos + 8];
        let payload_start = pos + 8;
        let payload_end = payload_start
            .checked_add(len_usize)
            .ok_or_else(|| "PNG chunk length overflow".to_owned())?;
        if payload_end + 4 > data.len() {
            return Err("Truncated PNG chunk".to_owned());
        }
        let payload = &data[payload_start..payload_end];
        match chunk_type {
            b"IHDR" => {
                if payload.len() != 13 {
                    return Err("Invalid PNG IHDR chunk length".to_owned());
                }
                width = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                height = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let bit_depth = payload[8];
                color_type = payload[9];
                let compression = payload[10];
                let filter = payload[11];
                let interlace = payload[12];
                if width == 0 || height == 0 {
                    return Err("PNG has zero dimension".to_owned());
                }
                if bit_depth != 8 || compression != 0 || filter != 0 || interlace != 0 {
                    return Err(format!(
                        "Unsupported PNG format (bit_depth={bit_depth}, interlace={interlace})"
                    ));
                }
                seen_ihdr = true;
            }
            b"IDAT" => idat.extend_from_slice(payload),
            b"IEND" => break,
            _ => {}
        }
        pos = payload_end + 4;
    }

    if !seen_ihdr {
        return Err("Missing PNG IHDR chunk".to_owned());
    }

    let bpp: usize = match color_type {
        0 => 1, // Grayscale
        2 => 3, // RGB
        4 => 2, // Grayscale + Alpha
        6 => 4, // RGBA
        other => return Err(format!("Unsupported PNG color type {other}")),
    };

    let w_usize = usize::try_from(width).map_err(|_| "PNG width overflow".to_owned())?;
    let h_usize = usize::try_from(height).map_err(|_| "PNG height overflow".to_owned())?;
    let stride = w_usize
        .checked_mul(bpp)
        .ok_or_else(|| "PNG stride overflow".to_owned())?;
    let expected_raw = h_usize
        .checked_mul(stride + 1)
        .ok_or_else(|| "PNG size overflow".to_owned())?;

    let mut decoder = ZlibDecoder::new(idat.as_slice());
    let mut raw = Vec::with_capacity(expected_raw);
    decoder
        .read_to_end(&mut raw)
        .map_err(|e| format!("PNG zlib decode failed: {e}"))?;
    if raw.len() < expected_raw {
        return Err("PNG decompressed image truncated".to_owned());
    }

    let mut prev_row = vec![0_u8; stride];
    let mut cur_row = vec![0_u8; stride];
    let mut rgba = vec![0_u8; w_usize * h_usize * 4];

    for y in 0..h_usize {
        let row_start = y * (stride + 1);
        let filter_type = raw[row_start];
        let src = &raw[row_start + 1..row_start + 1 + stride];
        unfilter_scanline(filter_type, src, &prev_row, &mut cur_row, bpp)?;

        let out_row = y * w_usize * 4;
        match color_type {
            0 => {
                for (x, &g) in cur_row.iter().enumerate().take(w_usize) {
                    let o = out_row + x * 4;
                    rgba[o] = g;
                    rgba[o + 1] = g;
                    rgba[o + 2] = g;
                    rgba[o + 3] = 255;
                }
            }
            2 => {
                for x in 0..w_usize {
                    let s = x * 3;
                    let o = out_row + x * 4;
                    rgba[o] = cur_row[s];
                    rgba[o + 1] = cur_row[s + 1];
                    rgba[o + 2] = cur_row[s + 2];
                    rgba[o + 3] = 255;
                }
            }
            4 => {
                for x in 0..w_usize {
                    let s = x * 2;
                    let g = cur_row[s];
                    let o = out_row + x * 4;
                    rgba[o] = g;
                    rgba[o + 1] = g;
                    rgba[o + 2] = g;
                    rgba[o + 3] = cur_row[s + 1];
                }
            }
            6 => {
                rgba[out_row..out_row + w_usize * 4].copy_from_slice(&cur_row);
            }
            _ => unreachable!(),
        }
        prev_row.copy_from_slice(&cur_row);
    }

    Ok(RgbaImage {
        width,
        height,
        rgba,
    })
}

fn unfilter_scanline(
    filter_type: u8,
    src: &[u8],
    prev: &[u8],
    out: &mut [u8],
    bpp: usize,
) -> Result<(), String> {
    match filter_type {
        0 => out.copy_from_slice(src),
        1 => {
            for i in 0..src.len() {
                let left = if i >= bpp { out[i - bpp] } else { 0 };
                out[i] = src[i].wrapping_add(left);
            }
        }
        2 => {
            for i in 0..src.len() {
                out[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..src.len() {
                let left = u16::from(if i >= bpp { out[i - bpp] } else { 0 });
                let up = u16::from(prev[i]);
                #[allow(clippy::cast_possible_truncation)]
                let avg = u16::midpoint(left, up) as u8;
                out[i] = src[i].wrapping_add(avg);
            }
        }
        4 => {
            for i in 0..src.len() {
                let a = if i >= bpp { out[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                out[i] = src[i].wrapping_add(paeth_predictor(a, b, c));
            }
        }
        other => return Err(format!("Unsupported PNG scanline filter {other}")),
    }
    Ok(())
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let ai = i32::from(a);
    let bi = i32::from(b);
    let ci = i32::from(c);
    let p = ai + bi - ci;
    let pa = (p - ai).abs();
    let pb = (p - bi).abs();
    let pc = (p - ci).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Encodes a straight-alpha RGBA image buffer (`width * height * 4` bytes) to a valid PNG byte stream.
///
/// # Errors
/// Returns an error if dimensions are zero, buffer length mismatches, or zlib compression fails.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("Cannot encode zero-dimension PNG".to_owned());
    }
    let w_usize = usize::try_from(width).map_err(|_| "Width overflow".to_owned())?;
    let h_usize = usize::try_from(height).map_err(|_| "Height overflow".to_owned())?;
    let expected = w_usize
        .checked_mul(h_usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "PNG buffer size overflow".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "RGBA length {} does not match {width}x{height}x4 ({expected})",
            rgba.len()
        ));
    }

    let stride = w_usize * 4;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    for y in 0..h_usize {
        encoder
            .write_all(&[0_u8])
            .map_err(|e| format!("PNG zlib write failed: {e}"))?;
        let row_start = y * stride;
        encoder
            .write_all(&rgba[row_start..row_start + stride])
            .map_err(|e| format!("PNG zlib write failed: {e}"))?;
    }
    let compressed = encoder
        .finish()
        .map_err(|e| format!("PNG zlib finish failed: {e}"))?;

    let mut out = Vec::with_capacity(64 + compressed.len());
    out.extend_from_slice(&PNG_SIGNATURE);

    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // 8-bit depth
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0; // Deflate
    ihdr[11] = 0; // Adaptive filter
    ihdr[12] = 0; // No interlace
    write_chunk(&mut out, *b"IHDR", &ihdr)?;
    write_chunk(&mut out, *b"IDAT", &compressed)?;
    write_chunk(&mut out, *b"IEND", &[])?;
    Ok(out)
}

fn write_chunk(out: &mut Vec<u8>, kind: [u8; 4], payload: &[u8]) -> Result<(), String> {
    let len = u32::try_from(payload.len()).map_err(|_| "PNG chunk exceeds u32".to_owned())?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(payload);
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(&kind);
    hasher.update(payload);
    out.extend_from_slice(&hasher.finalize().to_be_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_and_decode_round_trip() -> Result<(), String> {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, // row 0
            0, 0, 255, 64, 255, 255, 255, 0, // row 1
        ];
        let png = encode_png(2, 2, &pixels)?;
        let decoded = decode_png(&png)?;
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(decoded.rgba, pixels);
        Ok(())
    }
}
