use config_schema::weapon::Roi;
use std::{fs::File, io::BufReader, path::Path};

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 48;
const MAX_PIXELS: usize = 16 * 1024 * 1024;

/// Checked borrowed image. Stride includes row padding, in bytes.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    data: &'a [u8],
    width: usize,
    height: usize,
    stride: usize,
    channels: usize,
}
impl<'a> Frame<'a> {
    pub fn gray(data: &'a [u8], width: usize, height: usize, stride: usize) -> Option<Self> {
        Self::new(data, width, height, stride, 1)
    }
    pub fn rgba(data: &'a [u8], width: usize, height: usize, stride: usize) -> Option<Self> {
        Self::new(data, width, height, stride, 4)
    }
    fn new(
        data: &'a [u8],
        width: usize,
        height: usize,
        stride: usize,
        channels: usize,
    ) -> Option<Self> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return None;
        }
        let row = width * channels;
        let need = stride.checked_mul(height - 1)?.checked_add(row)?;
        (stride >= row && need <= data.len()).then_some(Self {
            data,
            width,
            height,
            stride,
            channels,
        })
    }
    pub fn crop(self, roi: Roi) -> Option<Self> {
        let axis = |start: f32, extent: f32, total: usize| {
            let end = start + extent;
            if !(0.0..1.0).contains(&start) || extent <= 0. || !(start..=1.).contains(&end) {
                return None;
            }
            let lo = (start * total as f32).round() as usize;
            let hi = (end * total as f32).round() as usize;
            (hi > lo && hi <= total).then_some((lo, hi - lo))
        };
        let (x, w) = axis(roi.x, roi.width, self.width)?;
        let (y, h) = axis(roi.y, roi.height, self.height)?;
        Self::new(
            self.data.get(y * self.stride + x * self.channels..)?,
            w,
            h,
            self.stride,
            self.channels,
        )
    }
    #[inline]
    fn pixel(self, x: usize, y: usize) -> u32 {
        let i = y * self.stride + x * self.channels;
        let p = &self.data[i..];
        if self.channels == 1 {
            return p[0] as u32;
        }
        let gray = if self.channels < 3 {
            p[0] as u32
        } else {
            (77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32 + 128) >> 8
        };
        // Composite transparent PNG pixels over black, ignoring hidden RGB.
        if self.channels == 3 {
            gray
        } else {
            (gray * p[self.channels - 1] as u32 + 127) / 255
        }
    }

    /// Resample only the requested ROI, preserving aspect ratio. Letterbox
    /// pixels are excluded from contrast statistics. No intermediate full frame.
    pub(crate) fn normalize(self, out: &mut [u8; WIDTH * HEIGHT]) -> Option<(u8, u8)> {
        self.normalize_at(out, WIDTH)
    }

    pub(crate) fn normalize_at(
        self,
        out: &mut [u8; WIDTH * HEIGHT],
        width: usize,
    ) -> Option<(u8, u8)> {
        if width > WIDTH {
            return None;
        }
        let height = width * HEIGHT / WIDTH;
        let scale = (width as f32 / self.width as f32).min(height as f32 / self.height as f32);
        let w = ((self.width as f32 * scale).round() as usize).min(WIDTH);
        let h = ((self.height as f32 * scale).round() as usize).min(HEIGHT);
        if self.width < 8 || self.height < 8 || w < 8 || h < 8 {
            return None;
        }
        let axis = |n: usize, k: usize, total: usize| {
            let p = (((k as f32 + 0.5) * n as f32 / total as f32 - 0.5).max(0.) * 256.) as usize;
            (p >> 8, ((p >> 8) + 1).min(n - 1), (p & 255) as u32)
        };
        let mut hist = [0usize; 256];
        out.fill(0);
        let offset = (HEIGHT - h) / 2 * WIDTH + (WIDTH - w) / 2;
        if self.width == w && self.height == h {
            // Pixel centers already coincide. Respect cropped row strides and PNG alpha.
            for y in 0..h {
                let start = offset + y * WIDTH;
                for (x, dst) in out[start..start + w].iter_mut().enumerate() {
                    *dst = self.pixel(x, y) as u8;
                    hist[*dst as usize] += 1;
                }
            }
        } else {
            let mut xs = [(0, 0, 0); WIDTH];
            for (i, item) in xs[..w].iter_mut().enumerate() {
                *item = axis(self.width, i, w)
            }
            // Consecutive source rows have different parity. Keep both horizontal
            // interpolations at 8 fractional bits and round only after vertical mixing.
            let mut rows = [[0u32; WIDTH]; 2];
            let mut tags = [usize::MAX; 2];
            for y in 0..h {
                let (a, b, dy) = axis(self.height, y, h);
                for row in [a, b] {
                    let slot = row & 1;
                    if tags[slot] != row {
                        tags[slot] = row;
                        for (v, &(x, z, dx)) in rows[slot][..w].iter_mut().zip(&xs) {
                            *v = self.pixel(x, row) * (256 - dx) + self.pixel(z, row) * dx;
                        }
                    }
                }
                let start = offset + y * WIDTH;
                for (i, dst) in out[start..start + w].iter_mut().enumerate() {
                    *dst =
                        ((rows[a & 1][i] * (256 - dy) + rows[b & 1][i] * dy + 32768) >> 16) as u8;
                    hist[*dst as usize] += 1;
                }
            }
        }
        let quantile = |percent| {
            let mut count = 0;
            for (i, n) in hist.iter().enumerate() {
                count += n;
                if count * 100 >= w * h * percent {
                    return i as u8;
                }
            }
            255
        };
        Some((quantile(15usize), quantile(99usize)))
    }
}

/// Decoding is for loading templates and offline fixtures, never mouse dispatch.
pub struct Image {
    data: Vec<u8>,
    width: usize,
    height: usize,
    channels: usize,
}
impl Image {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        Self::decode(path.as_ref(), MAX_PIXELS)
    }
    pub(crate) fn template(path: &Path) -> Result<Self, String> {
        Self::decode(path, 1024 * 1024)
    }
    fn decode(path: &Path, limit: usize) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > limit as u64 * 5 {
            return Err("PNG 文件过大或无效".into());
        }
        let mut decoder = png::Decoder::new(BufReader::new(file));
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        decoder.set_limits(png::Limits {
            bytes: 16 * 1024 * 1024,
        });
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let info = reader.info();
        let (width, height) = (info.width as usize, info.height as usize);
        if width > 16384
            || height > 16384
            || width * height > limit
            || info.animation_control.is_some()
        {
            return Err("需要尺寸有效的静态 PNG".into());
        }
        let n = reader
            .output_buffer_size()
            .filter(|&n| n <= 4 * limit)
            .ok_or("PNG 解码尺寸过大")?;
        let mut data = vec![0; n];
        let frame = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
        reader.finish().map_err(|e| e.to_string())?;
        let channels = frame.color_type.samples();
        if frame.bit_depth != png::BitDepth::Eight || width * height * channels != n {
            return Err("无效的 PNG 格式".into());
        }
        Ok(Self {
            data,
            width,
            height,
            channels,
        })
    }
    pub fn frame(&self) -> Frame<'_> {
        Frame {
            data: &self.data,
            width: self.width,
            height: self.height,
            stride: self.width * self.channels,
            channels: self.channels,
        }
    }
}

impl Image {
    pub fn gray(data: Vec<u8>, width: usize, height: usize) -> Option<Self> {
        if data.len() > MAX_PIXELS || data.len() != width.checked_mul(height)? {
            return None;
        }
        Frame::gray(&data, width, height, width)?;
        Some(Self {
            data,
            width,
            height,
            channels: 1,
        })
    }
}

impl Frame<'_> {
    /// Compare the top border of two adjacent slots. Count supported columns per row,
    /// requiring a luminance drop below the line as well as a saturated accent.
    pub(crate) fn gold(&self) -> Option<(usize, f32)> {
        if self.channels < 3 || self.width < 32 || self.height < 4 || self.width < self.height * 3 {
            return None;
        }
        let mut hits = [0u32; 2];
        let n = self.width.min(256) / 2;
        let rows = self.height.min(48);
        for (side, count) in hits.iter_mut().enumerate() {
            let mut strong = 0;
            for row in 0..rows {
                let y = row * self.height / rows;
                let mut line = 0;
                for col in 0..n {
                    let x = (side * n + col) * self.width / (2 * n);
                    let i = y * self.stride + x * self.channels;
                    let (r, g, b) = (self.data[i], self.data[i + 1], self.data[i + 2]);
                    let chroma = r.min(g).saturating_sub(b);
                    if (self.channels != 4 || self.data[i + 3] > 160)
                        && r >= 80
                        && g >= 75
                        && chroma >= 10
                        && r.abs_diff(g) <= 84
                    {
                        let edge = self
                            .pixel(x, y)
                            .saturating_sub(self.pixel(x, (y + 3).min(self.height - 1)));
                        if edge > 16 {
                            line += 1;
                        }
                        if chroma >= 50 && r >= 160 {
                            strong += 1
                        }
                    }
                }
                *count = (*count).max(line);
            }
            if strong < 3 {
                *count = 0
            }
        }
        let side = usize::from(hits[1] > hits[0]);
        if hits[side] * 100 < n as u32 * 30 {
            return None;
        }
        Some((side, hits[side] as f32 / (hits[0] + hits[1]) as f32))
    }
}

impl Frame<'_> {
    pub(crate) fn shift(self, r: &mut Roi, x: i32, y: i32) {
        r.x += x as f32 / self.width as f32;
        r.y += y as f32 / self.height as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Scalar four-tap reference, including last-row buffers without trailing padding.
    #[test]
    fn resampling_is_bit_exact_for_padded_icons_and_alpha() {
        for (w, h) in [
            (8, 8),
            (73, 24),
            (96, 36),
            (128, 48),
            (128, 32),
            (165, 56),
            (271, 90),
            (48, 96),
            (450, 35),
        ] {
            for channels in 1..=4 {
                let stride = w * channels + 17;
                let data: Vec<u8> = (0..stride * h - 17)
                    .map(|i| ((i * 89) ^ (i >> 6)) as u8)
                    .collect();
                let f = Frame::new(&data, w, h, stride, channels).unwrap();
                let scale = (WIDTH as f32 / w as f32).min(HEIGHT as f32 / h as f32);
                let (nx, ny) = (
                    (w as f32 * scale).round() as usize,
                    (h as f32 * scale).round() as usize,
                );
                let axis = |k: usize, n: usize, m: usize| {
                    let p =
                        (((k as f32 + 0.5) * n as f32 / m as f32 - 0.5).max(0.) * 256.) as usize;
                    (p / 256, (p / 256 + 1).min(n - 1), (p % 256) as u32)
                };
                let mut expected = [0; WIDTH * HEIGHT];
                let mut actual = [255; WIDTH * HEIGHT];
                let mut values = Vec::new();
                for j in 0..ny {
                    let (a, b, dy) = axis(j, h, ny);
                    for i in 0..nx {
                        let (x, z, dx) = axis(i, w, nx);
                        let row = |y| f.pixel(x, y) * (256 - dx) + f.pixel(z, y) * dx;
                        let v = ((row(a) * (256 - dy) + row(b) * dy + 32768) >> 16) as u8;
                        expected[((HEIGHT - ny) / 2 + j) * WIDTH + (WIDTH - nx) / 2 + i] = v;
                        values.push(v);
                    }
                }
                values.sort_unstable();
                let q = |p: usize| values[(p * values.len()).div_ceil(100) - 1];
                assert_eq!(f.normalize(&mut actual), Some((q(15), q(99))));
                assert_eq!(actual, expected, "{w}x{h} channels={channels}");
            }
        }
    }
}
