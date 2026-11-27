//! Windows desktop sampling and local dominant-color extraction.
use crate::engine::{Lamp, Rgb};
use crate::ui::win32::*;
use std::{ffi::c_void, ptr, slice};

const SIZE: i32 = 256;

pub struct Capture {
    dc: Handle,
    bitmap: Handle,
    previous: Handle,
    pixels: *mut u32,
}

impl Capture {
    pub fn new() -> Option<Self> {
        // BITMAPINFOHEADER, top-down 32-bit BGRX.
        let info = [40, SIZE, -SIZE, 32 << 16 | 1, 0, 0, 0, 0, 0, 0];
        unsafe {
            let dc = CreateCompatibleDC(0);
            if dc == 0 {
                return None;
            }
            let mut pixels: *mut c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(dc, info.as_ptr().cast(), 0, &mut pixels, 0, 0);
            let previous = if bitmap != 0 {
                SelectObject(dc, bitmap)
            } else {
                0
            };
            if previous == 0 || previous == -1 || pixels.is_null() {
                DeleteDC(dc);
                if bitmap != 0 {
                    DeleteObject(bitmap);
                }
                return None;
            }
            let pixels = pixels.cast::<u32>();
            ptr::write_bytes(pixels, 0, (SIZE * SIZE) as usize);
            Some(Self {
                dc,
                bitmap,
                previous,
                pixels,
            })
        }
    }

    pub fn colors(&mut self, region: Rect, lamps: &[Lamp], radius: f32) -> Option<Vec<Rgb>> {
        let w = region.w();
        let h = region.h();
        let max = w.max(h);
        if w <= 0 || h <= 0 {
            return None;
        }
        let scale =
            |side| ((i64::from(side) * i64::from(SIZE) / i64::from(max)) as i32).clamp(1, side);
        let (width, height) = (scale(w), scale(h));
        unsafe {
            let desktop = GetDC(0);
            if desktop == 0 {
                return None;
            }
            let ok = StretchBlt(
                self.dc,
                0,
                0,
                width,
                height,
                desktop,
                region.left,
                region.top,
                w,
                h,
                0x00cc0020,
            ); // SRCCOPY excludes the layered selection overlay.
            GdiFlush();
            ReleaseDC(0, desktop);
            if ok == 0 {
                return None;
            }
            let pixels = slice::from_raw_parts(self.pixels, (SIZE * SIZE) as usize);
            Some(
                lamps
                    .iter()
                    .map(|lamp| {
                        let x = (lamp.x.clamp(0., 1.) * (width - 1) as f32).round() as i32;
                        let y = (lamp.y.clamp(0., 1.) * (height - 1) as f32).round() as i32;
                        let r = (radius * width.min(height) as f32).round().max(1.) as i32;
                        dominant(pixels, width, height, x, y, r)
                    })
                    .collect(),
            )
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

fn at_full_value(rgb: [u32; 3], max: u32) -> [u32; 3] {
    rgb.map(|channel| (channel * 255 + max / 2) / max.max(1))
}

fn dominant(pixels: &[u32], width: i32, height: i32, x: i32, y: i32, radius: i32) -> Rgb {
    // Vote and average by chromaticity so shadows do not dim the audio-driven output.
    let mut buckets = [[0u32; 4]; 13];
    for py in (y - radius).max(0)..=(y + radius).min(height - 1) {
        for px in (x - radius).max(0)..=(x + radius).min(width - 1) {
            if (px - x).pow(2) + (py - y).pow(2) > radius.pow(2) {
                continue;
            }
            let pixel = pixels[(py * SIZE + px) as usize];
            let [b, g, r, _] = pixel.to_le_bytes().map(i32::from);
            let max = r.max(g).max(b);
            let chroma = max - r.min(g).min(b);
            let bucket = if chroma * 255 < 16 * max || max == 0 {
                12
            } else {
                let hue = if max == r {
                    g - b
                } else if max == g {
                    2 * chroma + b - r
                } else {
                    4 * chroma + r - g
                };
                ((2 * hue + chroma / 2).rem_euclid(12 * chroma) / chroma) as usize
            };
            let [r, g, b] = if bucket == 12 {
                [255; 3]
            } else {
                at_full_value([r as u32, g as u32, b as u32], max as u32)
            };
            let entry = &mut buckets[bucket];
            entry[0] += 1;
            entry[1] += r;
            entry[2] += g;
            entry[3] += b;
        }
    }
    let [_, r, g, b] = buckets.into_iter().max_by_key(|entry| entry[0]).unwrap();
    at_full_value([r, g, b], r.max(g).max(b)).map(|channel| channel as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_hue_uses_a_clipped_circle_and_groups_shades() {
        let mut pixels = vec![0x0000ff; (SIZE * SIZE) as usize];
        pixels[0] = 0xff0000;
        pixels[1] = 0x800000;
        assert_eq!(dominant(&pixels, 4, 4, 0, 0, 1), [255, 0, 0]);
        assert_eq!(dominant(&pixels, 4, 4, 3, 3, 1), [0, 0, 255]);
        pixels[0] = 0x000000;
        pixels[1] = 0xd0d0d0;
        assert_eq!(dominant(&pixels, 4, 4, 0, 0, 1), [255; 3]);
        pixels[0] = 0x402000;
        pixels[1] = 0xc06000;
        assert_eq!(dominant(&pixels, 4, 4, 0, 0, 1), [255, 128, 0]);
    }
}
