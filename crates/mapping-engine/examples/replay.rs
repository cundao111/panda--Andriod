//! Host CPU benchmark. Synthetic timestamps, no device, OS injection or frame rendering.
use config_schema::Profile;
use input_types::{Event, Input, Phase, Sink, Touch, CONTACTS};
use mapping_engine::Engine;
use std::{hint::black_box, time::Instant};
#[derive(Default)]
struct Counter {
    active: [Option<u16>; CONTACTS],
    total: u64,
}
impl Sink for Counter {
    fn emit(&mut self, t: Touch) {
        let p = &mut self.active[t.slot as usize];
        match t.phase {
            Phase::Down => assert!(p.replace(t.tracking).is_none()),
            Phase::Move => assert_eq!(*p, Some(t.tracking)),
            Phase::Up => assert_eq!(p.take(), Some(t.tracking)),
        }
        self.total += 1;
    }
}
fn main() {
    let config = Profile::parse(include_str!("../../../examples/training.json")).unwrap();
    let mut e = Engine::new(config).unwrap();
    let mut out = Counter::default();
    for k in [17, 41, 272, 42, 16, 33] {
        e.event(
            Event {
                device: 0,
                input: Input::Key(k, true),
            },
            0,
            &mut out,
        );
    }
    let mut samples = Vec::with_capacity(600000);
    for i in 0..610000u64 {
        let input = black_box(Event {
            device: 1,
            input: Input::Move(if i % 32 < 16 { 3 } else { -3 }, 1),
        });
        let before = Instant::now();
        e.event(input, i * 1000, black_box(&mut out));
        let ns = before.elapsed().as_nanos() as u64;
        if i >= 10000 {
            samples.push(ns)
        }
    }
    e.clear(&mut out);
    assert_eq!(e.rejected(), 0);
    assert!(out.active.iter().all(Option::is_none));
    samples.sort_unstable();
    println!(
        "600000 synthetic reports | {} touch events incl. warmup | ns P50={} P95={} P99={} max={}",
        out.total,
        samples[300000],
        samples[570000],
        samples[594000],
        samples.last().unwrap()
    );
}
