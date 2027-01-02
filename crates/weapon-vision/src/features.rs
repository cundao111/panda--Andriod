use super::{HEIGHT, WIDTH};
pub const DIM: usize = 16 * 3 + 8 + 2;
pub type Features = [u8; DIM];
type Rows = [u128; HEIGHT];

/// The largest connected bright component rejects isolated ammunition text and
/// small compression artefacts. A row queue never contains a row twice.
fn main_component(mut points: Rows) -> Option<Rows> {
    let total: u32 = points.iter().map(|x| x.count_ones()).sum();
    if !(90..=4100).contains(&total) {
        return None;
    }
    let mut largest = 0;
    let mut best = [0; HEIGHT];
    let mut remaining = total;
    for y in 0..HEIGHT {
        while points[y] != 0 && remaining > largest {
            let mut part = [0u128; HEIGHT];
            part[y] = points[y] & points[y].wrapping_neg();
            let mut pending = 1u64 << y;
            let mut count = 0;
            while pending != 0 {
                let row = pending.trailing_zeros() as usize;
                pending &= pending - 1;
                let mut line = part[row] & points[row];
                loop {
                    let next = line | (((line >> 1) | (line << 1)) & points[row]);
                    if next == line {
                        break;
                    }
                    line = next;
                }
                part[row] |= line;
                points[row] &= !line;
                count += line.count_ones();
                let near = line | (line >> 1) | (line << 1);
                for adj in [row.wrapping_sub(1), row + 1] {
                    if adj < HEIGHT && points[adj] & near != 0 {
                        part[adj] |= points[adj] & near;
                        pending |= 1u64 << adj;
                    }
                }
            }
            remaining -= count;
            if count > largest {
                largest = count;
                best = part;
            }
        }
    }
    (largest >= 88 && largest * 2 >= total).then_some(best)
}

pub fn describe(gray: &[u8; WIDTH * HEIGHT], cut: u8) -> Option<Features> {
    let mut rows = [0u128; HEIGHT];
    for (r, line) in rows.iter_mut().zip(gray.chunks_exact(WIDTH)) {
        for &v in line.iter().rev() {
            *r = (*r << 1) | u128::from(v >= cut);
        }
    }
    let rows = main_component(rows)?;
    let mask = rows.iter().fold(0, |a, b| a | b);
    let l = mask.trailing_zeros() as usize;
    let w = WIDTH - mask.leading_zeros() as usize - l;
    let top = rows.iter().position(|&v| v != 0)?;
    let h = rows.iter().rposition(|&v| v != 0)? + 1 - top;
    if w < 32 || h < 6 || w * 10 < h * 9 {
        return None;
    }
    let mut n = [0u32; 16];
    let mut sy = [0u32; 16];
    let mut sy2 = [0u32; 16];
    let mut yn = [0u32; 8];
    let mut count = 0;
    for (y, &line) in rows[top..top + h].iter().enumerate() {
        let mut bits = line >> l;
        let z = (2 * y + 1) * 80 / h;
        yn[z / 20] += bits.count_ones();
        count += bits.count_ones();
        while bits != 0 {
            let x = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let i = (2 * x + 1) * 8 / w;
            n[i] += 1;
            sy[i] += z as u32;
            sy2[i] += (z * z) as u32;
        }
    }
    let mut out = [0; DIM];
    for i in 0..16 {
        let m = n[i].max(1);
        let mean = sy[i] as f32 / m as f32;
        out[i] = (n[i] * 1024 / count).min(255) as u8;
        out[16 + i] = mean as u8;
        out[32 + i] = ((sy2[i] as f32 / m as f32 - mean * mean).max(0.).sqrt() * 2.) as u8;
    }
    for i in 0..8 {
        out[48 + i] = (yn[i] * 512 / count).min(255) as u8;
    }
    out[56] = (h * 256 / w).min(255) as u8;
    out[57] = (count as usize * 255 / (w * h)) as u8;
    Some(out)
}
pub fn diff(a: &Features, b: &Features) -> u32 {
    let d = |i: usize| a[i].abs_diff(b[i]) as u32;
    let mut s = 0;
    for i in 0..16 {
        s += d(i) + d(i + 16) + d(i + 32);
    }
    for i in 48..56 {
        s += d(i);
    }
    s + d(56) * 6 + d(57) * 3
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translations_and_disconnected_bright_marks_have_the_same_descriptor() {
        let sample = |dx: usize, dy: usize| {
            let mut g = [15u8; WIDTH * HEIGHT];
            for y in 12..25 {
                for x in 15..86 {
                    if x < 65 || y < 18 {
                        g[(dy + y) * WIDTH + dx + x] = 221;
                    }
                }
            }
            g[0] = 230;
            describe(&g, 128).unwrap()
        };
        assert_eq!(sample(0, 0), sample(31, 18));
    }
}
