use super::{Aim, Arc, AtomicU64, Ordering};
use config_schema::weapon::Sensitivity;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gains {
    pub x: f32,
    pub y: f32,
    pub recoil: f32,
}
impl Default for Gains {
    fn default() -> Self {
        Self {
            x: 1.,
            y: 1.,
            recoil: 1.,
        }
    }
}
impl Gains {
    pub(super) fn from_profile(s: Sensitivity, aim: Aim) -> Self {
        let factor = match aim {
            Aim::Unknown => 1.,
            Aim::Hip => s.hip_multiplier,
            Aim::Ads => s.ads_multiplier,
        };
        Self {
            x: s.x * factor,
            y: s.y * factor,
            recoil: s.recoil_multiplier,
        }
    }
    fn lerp(self, end: Self, t: f32) -> Self {
        Self {
            x: self.x + (end.x - self.x) * t,
            y: self.y + (end.y - self.y) * t,
            recoil: self.recoil + (end.recoil - self.recoil) * t,
        }
    }
}
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Snapshot {
    pub epoch: u64,
    pub at: u64,
    pub target: Gains,
    pub base: Gains,
    pub ramp_us: u64,
    pub return_us: u64,
    pub expires: Option<u64>,
    pub disconnected: bool,
}
#[derive(Default)]
struct Ramp {
    from: Gains,
    to: Gains,
    start: u64,
    duration: u64,
}
impl Ramp {
    fn at(&self, now: u64) -> Gains {
        let dt = now.saturating_sub(self.start);
        if dt >= self.duration {
            self.to
        } else {
            self.from.lerp(self.to, dt as f32 / self.duration as f32)
        }
    }
    fn set(&mut self, to: Gains, start: u64, duration: u64) {
        // Same-weapon polling refreshes expiry without restarting a ramp.
        if self.to != to {
            *self = Self {
                from: self.at(start),
                to,
                start,
                duration,
            };
        }
    }
}

/// The sole reader lives on the input thread. No locks, heap ownership
/// transfers, parsing, blocking IPC or retry loops in sample().
pub struct Reader {
    input: triple_buffer::Output<Snapshot>,
    epoch: Arc<AtomicU64>,
    active: Snapshot,
    ramp: Ramp,
    last: u64,
}
impl Reader {
    pub(super) fn new(input: triple_buffer::Output<Snapshot>, epoch: Arc<AtomicU64>) -> Self {
        Self {
            input,
            epoch,
            active: Snapshot::default(),
            ramp: Ramp::default(),
            last: 0,
        }
    }
    pub fn clear(&mut self) {
        let epoch = self.epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.active = Snapshot {
            epoch,
            ..Default::default()
        };
        self.ramp = Ramp::default();
    }
    fn expire(&mut self, now: u64) {
        if let Some(at) = self.active.expires.filter(|t| now >= *t) {
            self.ramp.set(self.active.base, at, self.active.return_us);
            self.active.expires = None;
        }
    }
    pub fn sample(&mut self, now: u64) -> Gains {
        let now = now.max(self.last);
        if self.input.update() {
            let next = *self.input.output_buffer_mut();
            if next.epoch == self.active.epoch {
                let start = if next.disconnected {
                    now
                } else {
                    next.at.clamp(self.last, now)
                };
                self.expire(start);
                self.active = next;
                self.ramp.set(
                    next.target,
                    start,
                    if next.disconnected {
                        next.return_us
                    } else {
                        next.ramp_us
                    },
                );
            }
        }
        // Use the actual expiry even when the mouse was stationary at that time.
        self.expire(now);
        self.last = now;
        self.ramp.at(now)
    }
}
