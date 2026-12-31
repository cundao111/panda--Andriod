//! Decode evdev reports. Special keys 768 and 769 represent wheel pulses.
use input_types::*;
#[derive(Default)]
pub struct Decoder {
    dx: i32,
    dy: i32,
    axes: [f32; 4],
    changed: u8,
    dropped: bool,
}
impl Decoder {
    pub fn feed(
        &mut self,
        ty: u16,
        code: u16,
        value: i32,
        range: (i32, i32),
        mut send: impl FnMut(Input),
    ) {
        if ty == 0 && code == 3 {
            *self = Self {
                dropped: true,
                ..Self::default()
            };
            send(Input::Reset);
            return;
        }
        if self.dropped {
            if ty == 0 && code == 0 {
                self.dropped = false
            }
            return;
        }
        match (ty, code) {
            (0, 0) => {
                if self.dx != 0 || self.dy != 0 {
                    send(Input::Move(self.dx, self.dy));
                    self.dx = 0;
                    self.dy = 0
                }
                for i in 0..2 {
                    if self.changed & (1 << i) != 0 {
                        let j = i as usize * 2;
                        send(Input::Stick(i, self.axes[j], self.axes[j + 1]))
                    }
                }
                self.changed = 0;
            }
            (1, _) if value == 0 || value == 1 => send(Input::Key(code, value == 1)),
            (2, 0) => self.dx = self.dx.saturating_add(value),
            (2, 1) => self.dy = self.dy.saturating_add(value),
            (2, 8 | 6) => {
                let k = if code == 8 { WHEEL_UP } else { 770 } + u16::from(value < 0);
                for _ in 0..value.unsigned_abs().min(64) {
                    send(Input::Key(k, true));
                    send(Input::Key(k, false))
                }
            }
            (3, 16 | 17) => {
                let k = if code == 16 { 546 } else { 544 };
                send(Input::Key(k, value < 0));
                send(Input::Key(k + 1, value > 0));
            }
            (3, _) if range.1 > range.0 => {
                let normalized = ((value as f32 - range.0 as f32)
                    / (range.1 as f32 - range.0 as f32))
                    .clamp(0., 1.);
                match code {
                    0 | 1 | 3 | 4 => {
                        let i = if code < 2 { code } else { code - 1 };
                        self.axes[i as usize] = normalized * 2. - 1.;
                        self.changed |= 1 << (i / 2)
                    }
                    2 | 10 => send(Input::Key(312, normalized > 0.5)),
                    5 | 9 => send(Input::Key(313, normalized > 0.5)),
                    _ => (),
                }
            }
            _ => (),
        }
    }
}
#[cfg(any(target_os = "linux", target_os = "android"))]
mod linux;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub use linux::Devices;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_and_loss() {
        let mut d = Decoder::default();
        let mut v = vec![];
        for (ty, k, n) in [
            (2, 0, 1),
            (2, 0, 5),
            (2, 1, -2),
            (0, 0, 0),
            (0, 3, 0),
            (1, 1, 1),
            (0, 0, 0),
            (2, 8, -1),
            (3, 2, 255),
            (3, 0, 0),
            (0, 0, 0),
        ] {
            d.feed(ty, k, n, (0, 255), |e| v.push(e))
        }
        assert_eq!(
            v,
            [
                Input::Move(6, -2),
                Input::Reset,
                Input::Key(769, true),
                Input::Key(769, false),
                Input::Key(312, true),
                Input::Stick(0, -1., 0.)
            ]
        )
    }
}
