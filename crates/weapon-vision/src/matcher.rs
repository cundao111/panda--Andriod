use super::{Frame, HEIGHT, WIDTH};
use config_schema::weapon::Vision;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label {
    Weapon(String),
    Empty,
    Throwable,
    Primary,
    Secondary,
    Hip,
    Ads,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    NoTemplates,
    Disabled,
    InsufficientDetail,
    LowScore,
    Ambiguous,
    MissingMarker,
    InvalidRoi,
}
#[derive(Debug, Clone, Copy)]
pub struct Decision<'a> {
    pub label: Option<&'a Label>,
    /// Similarity and runner-up from a *different* class, not probabilities.
    pub score: f32,
    pub runner_up: f32,
    pub rejection: Option<Reject>,
}
impl Decision<'_> {
    pub(crate) fn reject(reason: Reject) -> Self {
        Self {
            label: None,
            score: 0.,
            runner_up: 0.,
            rejection: Some(reason),
        }
    }
}

type Rows = [u128; HEIGHT];
struct Signature {
    body: Rows,
    edge: Rows,
    expanded: Rows,
    aligned: bool,
    area: u32,
    perimeter: u32,
}
impl Signature {
    fn extract(frame: Frame<'_>, align: bool) -> Option<Self> {
        let mut gray = [0; WIDTH * HEIGHT];
        let (low, high) = frame.normalize(&mut gray)?;
        if high.saturating_sub(low) < 32 {
            return None;
        }
        let cutoff = low as u32 + ((high - low) as u32 * 3 / 5);
        let mut body = [0u128; HEIGHT];
        let mut area = 0;
        for (row, pixels) in body.iter_mut().zip(gray.as_chunks::<WIDTH>().0) {
            // Pack a bright silhouette into one 128-bit word per row.
            for &v in pixels {
                *row = (*row << 1) | u128::from(v as u32 >= cutoff);
            }
            area += row.count_ones();
        }
        if align {
            Self::align(&mut body)?;
            area = body.iter().map(|v| v.count_ones()).sum();
        }
        if !(56..=3900).contains(&area) {
            return None;
        }
        let mut edge = [0; HEIGHT];
        let mut perimeter = 0;
        for y in 0..HEIGHT {
            let line = body[y];
            let interior = (line << 1)
                & (line >> 1)
                & if y > 0 && y + 1 < HEIGHT {
                    body[y - 1] & body[y + 1]
                } else {
                    0
                };
            edge[y] = line & !interior;
            perimeter += edge[y].count_ones();
        }
        if perimeter < 24 || perimeter * 100 > area * 91 {
            return None;
        }
        let expanded = std::array::from_fn(|y| {
            let band = body[y.saturating_sub(1)] | body[y] | body[(y + 1).min(HEIGHT - 1)];
            band | (band << 1) | (band >> 1)
        });
        Some(Self {
            expanded,
            body,
            edge,
            aligned: align,
            area,
            perimeter,
        })
    }

    /// Align on foreground mass, not the crop border. The lower left of the
    /// selected icon overlaps the ammunition counter in this HUD layout.
    fn align(body: &mut Rows) -> Option<()> {
        let mut mass = 0;
        let mut sx = 0;
        let mut sy = 0;
        for (y, word) in body.iter_mut().enumerate() {
            if y >= HEIGHT * 3 / 5 {
                *word &= u128::MAX >> 42;
            }
            // Remove isolated compression speckles without eroding thin barrels.
            *word &= (*word << 1) | (*word >> 1);
            let mut bits = *word;
            while bits != 0 {
                mass += 1;
                sx += bits.trailing_zeros() as i32;
                sy += y as i32;
                bits &= bits - 1;
            }
        }
        if !(160..=3300).contains(&mass) {
            return None;
        }
        let dx = 56 - (sx + mass / 2) / mass;
        let dy = 20 - (sy + mass / 2) / mass;
        if dx.abs() > 24 || dy.abs() > 15 {
            return None;
        }
        let orig = *body;
        for (y, line) in body.iter_mut().enumerate() {
            let bits = orig.get((y as i32 - dy) as usize).copied().unwrap_or(0);
            *line = if dx < 0 { bits >> -dx } else { bits << dx };
        }
        Some(())
    }
    fn score(&self, other: &Self, shifts: &[(Rows, Rows); 5]) -> f32 {
        let total = (self.area + other.area) as f32;
        let outer = self.area.max(other.area) as f32;
        let edge_sum = (self.perimeter + other.perimeter) as f32;
        let mut best = 0f32;
        let mut alignment = (0i32, 0usize, 0usize);
        // Count pixels shifted off the canvas as misses. Otherwise clipping could
        // improve a match. Full search avoids dropping a close second candidate.
        for (dx, (body, edge)) in (-2i32..=2).zip(shifts) {
            for dy in -2i32..=2 {
                let a = dy.max(0) as usize;
                let b = (-dy).max(0) as usize;
                let mut hits = 0;
                let mut edges = 0;
                for ((&x, &y), (&u, &v)) in body[a..]
                    .iter()
                    .zip(&other.body[b..])
                    .zip(edge[a..].iter().zip(&other.edge[b..]))
                {
                    hits += (x & y).count_ones();
                    edges += (u & v).count_ones();
                }
                let score = 1.6 * hits as f32 / total + 0.4 * edges as f32 / edge_sum;
                let value = score.min(hits as f32 / outer + 0.06);
                if value > best {
                    best = value;
                    alignment = (dx, a, b);
                }
            }
        }
        // Global overlap can hide a missing grip or sight. After alignment,
        // allow a one-pixel halo for antialiasing, but count unmatched material
        // in *both* directions, including any pixels shifted off the canvas.
        if best < 0.5 {
            return best;
        }
        let (dx, a, b) = alignment;
        let shift = |word: u128| if dx < 0 { word >> -dx } else { word << dx };
        let (mut q, mut t) = (0, 0);
        for i in 0..HEIGHT - a.max(b) {
            q += (shift(self.body[i + a]) & other.expanded[i + b]).count_ones();
            t += (shift(self.expanded[i + a]) & other.body[i + b]).count_ones();
        }
        let missing = (1. - q as f32 / self.area as f32).max(1. - t as f32 / other.area as f32);
        let coverage = (1.0 - 2.0 * missing).max(0.);
        let raw = best.min(coverage);
        if self.aligned {
            // Small, compressed HUD glyphs lose exact edges. Respect the
            // bidirectional coverage cap and only blend near a plausible match.
            let weight = ((raw - 0.70) * 4.).clamp(0., 0.36);
            raw + weight * (coverage - raw)
        } else {
            raw
        }
    }
}

#[derive(Default)]
pub(crate) struct Bank(Vec<(Label, Vec<Signature>)>);
impl Bank {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn add(
        &mut self,
        label: Label,
        image: Frame<'_>,
        aligned: Option<&mut Bank>,
    ) -> Result<(), String> {
        let err = "图标过小、对比度不足或轮廓无效";
        let raw = Signature::extract(image, false).ok_or(err)?;
        if let Some(bank) = aligned {
            let shifted = Signature::extract(image, true).ok_or(err)?;
            bank.insert(label.clone(), shifted);
        }
        self.insert(label, raw);
        Ok(())
    }
    fn insert(&mut self, label: Label, signature: Signature) {
        if let Some((_, images)) = self.0.iter_mut().find(|(l, _)| *l == label) {
            images.push(signature)
        } else {
            self.0.push((label, vec![signature]))
        }
    }
    pub fn contains(&self, label: &Label) -> bool {
        self.0.iter().any(|(l, _)| l == label)
    }
    pub fn classify(&self, frame: Frame<'_>, settings: &Vision, align: bool) -> Decision<'_> {
        if self.0.is_empty() {
            return Decision::reject(Reject::NoTemplates);
        }
        let Some(s) = Signature::extract(frame, align) else {
            return Decision::reject(Reject::InsufficientDetail);
        };
        self.compare(&s, settings)
    }
    pub fn verify(&self, settings: &Vision) -> bool {
        self.0.iter().all(|(label, templates)| {
            templates
                .iter()
                .all(|sample| self.compare(sample, settings).label == Some(label))
        })
    }
    fn compare(&self, s: &Signature, settings: &Vision) -> Decision<'_> {
        let (mut best, mut second, mut winner) = (0f32, 0f32, None);
        // Every template uses the same five horizontal positions. Compute them once
        // on the recognition thread, keeping the original iteration and tie order.
        let shifts = std::array::from_fn(|i| {
            let dx = i as i32 - 2;
            let shift = |word: u128| if dx < 0 { word >> -dx } else { word << dx };
            (s.body.map(shift), s.edge.map(shift))
        });
        for (label, samples) in &self.0 {
            let score = samples
                .iter()
                .map(|image| s.score(image, &shifts))
                .fold(0f32, f32::max);
            if score > best {
                second = best;
                best = score;
                winner = Some(label)
            } else {
                second = second.max(score)
            }
        }
        let rejection = if best < settings.min_score {
            Some(Reject::LowScore)
        } else if best - second < settings.min_margin {
            Some(Reject::Ambiguous)
        } else {
            None
        };
        Decision {
            label: winner.filter(|_| rejection.is_none()),
            score: best,
            runner_up: second,
            rejection,
        }
    }
}
