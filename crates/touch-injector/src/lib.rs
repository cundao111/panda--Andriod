use input_types::*;
mod dispatch;
pub use dispatch::{Batch, Dispatcher, Frame, FrameSink};
#[derive(Debug, Clone, Copy)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub rotation: u8,
}
impl Display {
    pub fn pixel(self, p: Point) -> (i32, i32) {
        let (x, y) = match self.rotation % 4 {
            1 => (1. - p.y, p.x),
            2 => (1. - p.x, 1. - p.y),
            3 => (p.y, 1. - p.x),
            _ => (p.x, p.y),
        };
        let scale = |v: f32, n: u32| (v.clamp(0., 1.) * n.saturating_sub(1) as f32).round() as i32;
        (scale(x, self.width), scale(y, self.height))
    }
}
#[derive(Default)]
pub struct Encoder {
    active: [Option<u16>; CONTACTS],
}
impl Encoder {
    pub fn encode(&mut self, t: Touch, d: Display, write: impl FnMut(u16, u16, i32)) -> bool {
        self.encode_changes(std::slice::from_ref(&t), d, write)
    }
    pub fn encode_frame(
        &mut self,
        frame: Frame<'_>,
        d: Display,
        write: impl FnMut(u16, u16, i32),
    ) -> bool {
        self.encode_changes(frame.changes(), d, write)
    }
    fn encode_changes(
        &mut self,
        changes: &[Touch],
        d: Display,
        mut write: impl FnMut(u16, u16, i32),
    ) -> bool {
        // Preflight the complete frame before exposing any part of it to write().
        for t in changes {
            let i = t.slot as usize;
            if i >= CONTACTS
                || !t.at.valid()
                || match t.phase {
                    Phase::Down => {
                        self.active[i].is_some() || self.active.contains(&Some(t.tracking))
                    }
                    Phase::Move | Phase::Up => self.active[i] != Some(t.tracking),
                }
            {
                return false;
            }
        }
        for t in changes {
            let i = t.slot as usize;
            if t.phase == Phase::Down {
                if self.active.iter().all(Option::is_none) {
                    write(1, 330, 1);
                }
                self.active[i] = Some(t.tracking);
            } else if t.phase == Phase::Up {
                self.active[i] = None;
                if self.active.iter().all(Option::is_none) {
                    write(1, 330, 0);
                }
            }
            write(3, 47, t.slot as i32);
            if t.phase == Phase::Up {
                write(3, 57, -1);
            } else {
                if t.phase == Phase::Down {
                    write(3, 57, t.tracking as i32);
                }
                let (x, y) = d.pixel(t.at);
                write(3, 53, x);
                write(3, 54, y);
            }
        }
        write(0, 0, 0);
        true
    }
}
#[cfg(any(target_os = "linux", target_os = "android"))]
mod linux;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub use linux::Uinput;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotations() {
        for (i, expected) in [(20, 60), (70, 40), (80, 140), (30, 160)]
            .into_iter()
            .enumerate()
        {
            let d = Display {
                width: 101,
                height: 201,
                rotation: i as u8,
            };
            assert_eq!(d.pixel(Point::new(0.2, 0.3)), expected);
        }
    }
    #[test]
    fn type_b() {
        let d = Display {
            width: 100,
            height: 60,
            rotation: 0,
        };
        let mut events = vec![];
        let mut enc = Encoder::default();
        for (slot, phase) in [
            (1, Phase::Down),
            (2, Phase::Down),
            (1, Phase::Up),
            (1, Phase::Up),
            (2, Phase::Up),
        ] {
            enc.encode(
                Touch {
                    slot,
                    tracking: slot as u16,
                    phase,
                    at: Point::new(1., 1.),
                },
                d,
                |t, c, v| events.push((t, c, v)),
            );
        }
        assert_eq!(events.iter().filter(|e| e.1 == 330).count(), 2);
        assert_eq!(events.iter().filter(|e| **e == (3, 57, -1)).count(), 2);
        assert_eq!(events.iter().filter(|e| e.0 == 0).count(), 4);
        assert!(events.contains(&(3, 53, 99)));
    }
}
