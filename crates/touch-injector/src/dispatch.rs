//! Synchronous single-writer queue. A dispatch owns both state and backend until
//! the complete input report/timer pass (including recentering) has finished.
use input_types::{Phase, Point, Sink, Touch, CONTACTS};

/// One boundary on the wire: one DOWN/UP, or concurrent updates of distinct fingers.
#[derive(Clone, Copy)]
pub struct Frame<'a>(&'a [Touch]);
impl<'a> Frame<'a> {
    pub fn changes(self) -> &'a [Touch] {
        self.0
    }
}
pub trait FrameSink {
    /// False latches the dispatcher. The caller must cancel/reset the device
    /// before using another dispatcher; partial gestures are never replayed.
    fn submit(&mut self, frame: Frame<'_>) -> bool;
}

#[derive(Default)]
pub struct Dispatcher {
    active: [Option<u16>; CONTACTS],
    failed: bool,
}
impl Dispatcher {
    pub fn failed(&self) -> bool {
        self.failed
    }
    pub fn dispatch<B: FrameSink>(&mut self, backend: &mut B, f: impl FnOnce(&mut Batch<'_, B>)) {
        // Keep processing controls such as F10 in an already-read device
        // buffer. Batch suppresses every output after the first failure.
        let mut batch = Batch {
            state: self,
            backend,
            moves: [EMPTY; CONTACTS],
            len: 0,
            mask: 0,
        };
        f(&mut batch);
        batch.flush();
    }
}

const EMPTY: Touch = Touch {
    slot: 0,
    tracking: 0,
    at: Point::new(0., 0.),
    phase: Phase::Move,
};
pub struct Batch<'a, B: FrameSink> {
    state: &'a mut Dispatcher,
    backend: &'a mut B,
    moves: [Touch; CONTACTS],
    len: usize,
    mask: u16,
}
impl<B: FrameSink> Batch<'_, B> {
    fn flush(&mut self) {
        if self.len != 0
            && !self.state.failed
            && !self.backend.submit(Frame(&self.moves[..self.len]))
        {
            self.state.failed = true;
        }
        self.len = 0;
        self.mask = 0;
    }
}
impl<B: FrameSink> Sink for Batch<'_, B> {
    fn emit(&mut self, t: Touch) {
        if self.state.failed {
            return;
        }
        let i = t.slot as usize;
        if i >= CONTACTS || !t.at.valid() {
            self.state.failed = true;
            return;
        }
        let live = &self.state.active;
        let legal = match t.phase {
            Phase::Down => live[i].is_none() && !live.contains(&Some(t.tracking)),
            Phase::Move | Phase::Up => live[i] == Some(t.tracking),
        };
        if !legal {
            self.state.failed = true;
            return;
        }
        // Preserve intermediate positions on the same finger, and never merge
        // across a lifecycle edge. No other writer can run during a flush.
        let bit = 1u16 << i;
        if t.phase != Phase::Move || self.mask & bit != 0 {
            self.flush();
        }
        if self.state.failed {
            return;
        }
        if t.phase == Phase::Move {
            self.moves[self.len] = t;
            self.len += 1;
            self.mask |= bit;
        } else if self.backend.submit(Frame(std::slice::from_ref(&t))) {
            self.state.active[i] = (t.phase == Phase::Down).then_some(t.tracking);
        } else {
            self.state.failed = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Display, Encoder};
    #[derive(Default)]
    struct Capture {
        enc: Encoder,
        packets: Vec<Vec<(u16, u16, i32)>>,
    }
    impl FrameSink for Capture {
        fn submit(&mut self, f: Frame<'_>) -> bool {
            let mut packet = vec![];
            assert!(self.enc.encode_frame(
                f,
                Display {
                    width: 1001,
                    height: 1001,
                    rotation: 0
                },
                |t, c, v| packet.push((t, c, v))
            ));
            self.packets.push(packet);
            true
        }
    }
    fn t(slot: u8, tracking: u16, phase: Phase) -> Touch {
        Touch {
            slot,
            tracking,
            phase,
            at: Point::new(0.2, 0.3),
        }
    }
    #[test]
    fn moves_share_one_syn_but_edges_are_distinct() {
        let mut d = Dispatcher::default();
        let mut c = Capture::default();
        d.dispatch(&mut c, |out| {
            out.emit(t(1, 51, Phase::Down));
            out.emit(t(0, 50, Phase::Down));
            out.emit(t(1, 51, Phase::Move));
            out.emit(t(0, 50, Phase::Move));
            out.emit(t(0, 50, Phase::Up));
            out.emit(t(0, 52, Phase::Down));
            out.emit(t(0, 52, Phase::Move));
            out.emit(t(1, 51, Phase::Up));
            out.emit(t(0, 52, Phase::Up));
        });
        assert!(!d.failed());
        assert_eq!(c.packets.len(), 8);
        for packet in &c.packets {
            assert_eq!(packet.last(), Some(&(0, 0, 0)));
            assert_eq!(packet.iter().filter(|e| e.0 == 0).count(), 1);
        }
        assert_eq!(
            c.packets[2],
            [
                (3, 47, 1),
                (3, 53, 200),
                (3, 54, 300),
                (3, 47, 0),
                (3, 53, 200),
                (3, 54, 300),
                (0, 0, 0)
            ]
        );
        assert_eq!(c.packets[3], [(3, 47, 0), (3, 57, -1), (0, 0, 0)]);
        assert_eq!(c.packets[4][1], (3, 57, 52));
        let buttons: Vec<_> = c
            .packets
            .iter()
            .flatten()
            .filter(|e| e.1 == 330)
            .map(|e| e.2)
            .collect();
        assert_eq!(buttons, [1, 0]);
    }
    #[test]
    fn stale_or_duplicate_identity_stops_dispatch() {
        for invalid in [
            t(1, 1, Phase::Down),
            t(0, 2, Phase::Up),
            t(0, 2, Phase::Move),
            t(0, 3, Phase::Down),
            t(10, 4, Phase::Down),
        ] {
            let mut d = Dispatcher::default();
            let mut c = Capture::default();
            d.dispatch(&mut c, |out| {
                out.emit(t(0, 1, Phase::Down));
                out.emit(invalid);
                out.emit(t(0, 1, Phase::Up));
            });
            assert!(d.failed());
            assert_eq!(c.packets.len(), 1);
        }
    }
}
