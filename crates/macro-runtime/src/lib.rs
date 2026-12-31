#![forbid(unsafe_code)]
use config_schema::Step;
use input_types::{Phase, Point, CONTACTS};
#[derive(Default, Clone)]
pub struct Task {
    pc: usize,
    loop_start: usize,
    left: u16,
    pub signal: Option<Step>,
    at: u64,
    waiting: bool,
    positions: [Point; CONTACTS],
}
impl Task {
    pub fn start(now: u64) -> Self {
        Self {
            at: now,
            ..Default::default()
        }
    }
    // Returns the next absolute deadline. The caller owns all contacts.
    pub fn poll(
        &mut self,
        steps: &[Step],
        repeat: bool,
        pressed: bool,
        now: u64,
        mut send: impl FnMut(u8, Phase, Point) -> bool,
    ) -> Option<u64> {
        if repeat && !pressed {
            return None;
        }
        if self.waiting && !pressed {
            self.waiting = false;
            self.at = now
        }
        for _ in 0..64 {
            if now < self.at {
                return Some(self.at);
            }
            if self.pc == steps.len() {
                if !repeat {
                    return None;
                }
                self.pc = 0;
            }
            let step = *steps.get(self.pc)?;
            match step {
                Step::Loop { count } => {
                    self.left = count;
                    self.loop_start = self.pc + 1;
                }
                Step::EndLoop if self.left > 1 => {
                    self.left -= 1;
                    self.pc = self.loop_start;
                    continue;
                }
                Step::EndLoop => (),
                Step::KeyDown { .. } | Step::KeyUp { .. } | Step::Restore | Step::Mode { .. } => {
                    self.signal = Some(step);
                    self.pc += 1;
                    return Some(now);
                }
                Step::Wait { ms } => self.at += u64::from(ms) * 1000,
                Step::Release if pressed => {
                    self.waiting = true;
                    self.pc += 1;
                    return Some(u64::MAX);
                }
                Step::Release => (),
                Step::Down { finger, at } => {
                    *self.positions.get_mut(finger as usize)? = at;
                    if !send(finger, Phase::Down, at) {
                        return None;
                    }
                }
                Step::Up { finger } => {
                    if !send(finger, Phase::Up, *self.positions.get(finger as usize)?) {
                        return None;
                    }
                }
                Step::PairSlide {
                    first,
                    second,
                    to,
                    other,
                    ms,
                } => {
                    let end = self.at + u64::from(ms) * 1000;
                    let t = if now >= end {
                        1.0
                    } else {
                        (now - self.at) as f32 / (end - self.at) as f32
                    };
                    for (finger, dst) in [(first, to), (second, other)] {
                        let start = self.positions.get_mut(finger as usize)?;
                        if !send(finger, Phase::Move, start.lerp(dst, t)) {
                            return None;
                        }
                        if now >= end {
                            *start = dst
                        }
                    }
                    if now < end {
                        return Some(end.min(now + 2000));
                    }
                    self.at = end;
                }
                Step::Slide { finger, to, ms } => {
                    let from = self.positions.get_mut(finger as usize)?;
                    let end = self.at + u64::from(ms) * 1000;
                    let p = if now >= end {
                        to
                    } else {
                        from.lerp(to, (now - self.at) as f32 / (end - self.at) as f32)
                    };
                    if !send(finger, Phase::Move, p) {
                        return None;
                    }
                    if now < end {
                        return Some(end.min(now + 2000));
                    }
                    *from = to;
                    self.at = end;
                }
            }
            self.pc += 1;
        }
        Some(now + 1000)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slide_then_release() {
        let steps = [
            Step::Down {
                finger: 0,
                at: Point::default(),
            },
            Step::Slide {
                finger: 0,
                to: Point::new(1., 1.),
                ms: 10,
            },
            Step::Release,
            Step::Up { finger: 0 },
        ];
        let mut t = Task::start(0);
        let mut out = Vec::new();
        for now in [0, 5000, 10000, 16000] {
            t.poll(&steps, false, now < 16000, now, |_, p, x| {
                out.push((p, x));
                true
            });
        }
        assert_eq!(out[2].1, Point::new(0.5, 0.5));
        assert_eq!(out.last().unwrap().0, Phase::Up);
    }
}
