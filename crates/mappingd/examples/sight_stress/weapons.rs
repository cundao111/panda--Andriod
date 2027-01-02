//! Synthetic coefficients selected for exact binary fractions, not game settings.
use input_types::Point;
use std::{
    hint::black_box,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Barrier,
    },
    thread,
    time::Instant,
};
use weapon_runtime::{Aim, Controller, Observation};

pub const CONFIG: &str = r#"{"version":1,"package":"stress.local","enabled":true,
"recognition":{"transition_ms":8,"aim_transition_ms":4,"fallback_ms":8,
"poll_interval_ms":100,"result_ttl_ms":100},
"hotkeys":{"previous":65,"next":66,"reset":67,"ads":273},
"weapons":[
{"id":"a","name":"A","manual_key":87,"enabled":true,"sensitivity":{"x":1.25,"y":0.75,"hip_multiplier":1,"ads_multiplier":0.5,"recoil_multiplier":1}},
{"id":"b","name":"B","manual_key":88,"enabled":true,"sensitivity":{"x":0.75,"y":1.25,"hip_multiplier":1,"ads_multiplier":1,"recoil_multiplier":1}}
]}"#;

fn submit(c: &mut Controller, now: u64, result: Observation<'_>) {
    let token = c.begin(now).unwrap();
    assert!(c.complete(token, result, now));
}
#[derive(Default)]
pub struct Trace {
    x: f32,
    y: f32,
    pub lifts: u64,
    pub selections: u64,
}
impl Trace {
    // One cycle includes rapid changes, invalid edits, a stale result, an
    // interrupted worker (no new result for 120ms) and an explicit override.
    pub fn step(&mut self, c: &mut Controller, ms: u64, now: u64) {
        use Observation::{Throwable, Unknown, Weapon};
        let t = ms % 400;
        if t % 20 != 0 {
            return;
        }
        match t {
            0..=180 => {
                let id = if t % 40 == 0 { "a" } else { "b" };
                submit(c, now, Weapon(id, Aim::Hip));
                self.selections += 1;
            }
            200 => {
                c.manual("a", Aim::Hip, now).unwrap();
                self.selections += 1;
            }
            220 => c.manual("a", Aim::Ads, now).unwrap(),
            240 => {
                c.set_automatic(true, now);
                submit(c, now, Throwable);
            }
            260 => {
                let stale = c.begin(now).unwrap();
                c.reload(CONFIG, now).unwrap();
                submit(c, now, Weapon("b", Aim::Hip));
                assert!(!c.complete(stale, Weapon("a", Aim::Hip), now));
                self.selections += 1;
            }
            300 => assert!(c.reload("{}", now).is_err()),
            380 => submit(c, now, Unknown),
            _ => (),
        }
    }
    // Reproduce the same trajectory through the production evdev shortcut path.
    pub fn hotkeys(
        &mut self,
        e: &mut mapping_engine::Engine,
        ms: u64,
        now: u64,
        out: &mut impl input_types::Sink,
    ) {
        use input_types::{Event, Input};
        let t = ms % 400;
        if t % 20 != 0 {
            return;
        }
        let mut edge = |k, down| {
            e.device_event(
                Event {
                    device: 2,
                    input: Input::Key(k, down),
                },
                (1, 1),
                now,
                out,
            )
        };
        match t {
            0..=200 => {
                let k = match t % 80 {
                    0 => 87,
                    20 => 66,
                    40 => 65,
                    _ => 88,
                };
                edge(k, true);
                edge(k, false);
                self.selections += 1;
            }
            220 => edge(273, true),
            240 => {
                edge(273, false);
                edge(67, true);
                edge(67, false)
            }
            260 => {
                assert!(e.select_weapon("b", now));
                self.selections += 1;
            }
            360 => assert!(e.select_weapon("", now)),
            _ => {}
        }
    }
    // Independent piecewise reference trajectory. Never read engine gains or
    // use the engine's recenter counter to decide if a lift was necessary.
    pub fn expected(&mut self, j: u64, x: i32, y: i32, radius: f32) -> Point {
        let t = j % 400;
        let a = (1.25, 0.75);
        let b = (0.75, 1.25);
        let ads = (0.625, 0.375);
        let base = (1., 1.);
        let (from, to, dt, length) = match t {
            0..=19 => (base, a, t, 8),
            20..=219 if t % 40 < 20 => (b, a, t % 20, 8),
            20..=219 => (a, b, t % 20, 8),
            220..=239 => (a, ads, t - 220, 4),
            240..=259 => (ads, base, t - 240, 8),
            260..=359 => (base, b, t - 260, 8),
            _ => (b, base, t - 360, 8),
        };
        let f = dt.min(length) as f32 / length as f32;
        let vx = x as f32 * (from.0 + (to.0 - from.0) * f) * 0.001;
        let vy = y as f32 * (from.1 + (to.1 - from.1) * f) * 0.001;
        if (self.x + vx).abs() > radius || (self.y + vy).abs() > radius {
            self.x = 0.;
            self.y = 0.;
            self.lifts += 1;
        }
        self.x += vx;
        self.y += vy;
        Point::new(0.7 + self.x, 0.5 + self.y)
    }
}

// A real producer races the input consumer. No synchronization or waiting
// inside the consumer's event processing, even if the producer stalls.
pub struct Flood {
    clock: Arc<AtomicU64>,
    handle: thread::JoinHandle<(Controller, u64)>,
}
impl Flood {
    pub fn start(mut c: Controller) -> Self {
        let clock = Arc::new(AtomicU64::new(0));
        let time = clock.clone();
        let gate = Arc::new(Barrier::new(2));
        let ready = gate.clone();
        let handle = thread::spawn(move || {
            let mut writes = 0u64;
            ready.wait();
            loop {
                let now = time.load(Ordering::Acquire);
                if now == u64::MAX {
                    break;
                }
                c.manual(if writes % 2 == 0 { "a" } else { "b" }, Aim::Hip, now)
                    .unwrap();
                writes += 1;
            }
            (c, writes)
        });
        gate.wait();
        Self { clock, handle }
    }
    pub fn step(&self, now: u64) {
        self.clock.store(now, Ordering::Release)
    }
    pub fn finish(self) -> u64 {
        self.step(u64::MAX);
        self.handle.join().unwrap().1
    }
}
pub fn measure() {
    let (c, mut reader) = Controller::new("stress.local", CONFIG).unwrap();
    let flood = Flood::start(c);
    let mut samples = Vec::with_capacity(200000);
    for j in 0..201000 {
        let now = j * 1000;
        flood.step(now);
        let start = Instant::now();
        let g = black_box(reader.sample(now));
        let elapsed = start.elapsed().as_nanos();
        // All complete snapshots and their interpolations satisfy this invariant.
        assert!((g.x + g.y - 2.).abs() < 0.00001 && g.recoil == 1.);
        if j >= 1000 {
            samples.push(elapsed)
        }
    }
    let writes = flood.finish();
    samples.sort_unstable();
    println!("reader (host, wall time) samples={} publications={writes} p50={}ns p99={}ns p999={}ns max={}ns",
        samples.len(),samples[100000],samples[198000],samples[199800],samples[199999]);
}

impl Flood {
    /// Saturate one real CPU worker with ROI matching and publish only confirmed
    /// results to the very same controller used by Engine::with_weapons.
    pub fn vision(mut c: Controller) -> Self {
        use weapon_vision::{Frame, Label, Recognizer, WeaponRecognizer, HEIGHT, WIDTH};
        let clock = Arc::new(AtomicU64::new(0));
        let time = clock.clone();
        let gate = Arc::new(Barrier::new(2));
        let ready = gate.clone();
        let builtin = std::env::args().any(|arg| arg == "--builtin");
        let mut recognizer = Recognizer::new(config_schema::weapon::Vision {
            builtin,
            ..Default::default()
        })
        .unwrap();
        let mut samples = Vec::new();
        for (id, left) in [("a", 12), ("b", 72)] {
            let mut icon = [18u8; WIDTH * HEIGHT];
            for y in 7..41 {
                icon[y * WIDTH + left..y * WIDTH + left + 33].fill(230);
            }
            let frame = Frame::gray(&icon, WIDTH, HEIGHT, WIDTH).unwrap();
            for _ in 0..16 {
                recognizer.add(Label::Weapon(id.into()), frame).unwrap()
            }
            samples.push(icon);
        }
        samples.push([19; WIDTH * HEIGHT]);
        let handle = thread::spawn(move || {
            let mut count = 0;
            let mut accepted = 0;
            ready.wait();
            loop {
                let before = time.load(Ordering::Acquire);
                if before == u64::MAX {
                    break;
                }
                let ticket = c.begin(before).unwrap();
                let index = count % 3;
                let result = recognizer
                    .recognize(Frame::gray(&samples[index], WIDTH, HEIGHT, WIDTH).unwrap());
                let obs = match result.label {
                    Some(Label::Weapon(id)) => {
                        assert_eq!(id, ["a", "b"][index]);
                        Observation::Weapon(id, Aim::Hip)
                    }
                    None if index == 2 => Observation::Unknown,
                    _ => panic!("wrong icon on the background thread"),
                };
                let after = time.load(Ordering::Acquire);
                if after == u64::MAX {
                    break;
                }
                if c.complete(ticket, obs, after) {
                    accepted += 1;
                }
                count += 1;
            }
            println!("vision worker completed={count} published={accepted}");
            (c, accepted)
        });
        gate.wait();
        Self { clock, handle }
    }
}

/// Exercise the exact daemon entry points, including light and heavy stale-frame races.
pub fn capture(
    e: &mut mapping_engine::Engine,
    ms: u64,
    now: u64,
    out: &mut impl input_types::Sink,
) {
    use input_types::{Event, Input};
    let trigger = match (ms / 500) % 4 {
        0 => 2,
        1 => 3,
        2 => input_types::WHEEL_UP,
        _ => input_types::WHEEL_DOWN,
    };
    let key = |e: &mut mapping_engine::Engine, k, out: &mut _| {
        for v in [true, false] {
            e.event(
                Event {
                    device: 2,
                    input: Input::Key(k, v),
                },
                now,
                out,
            )
        }
    };
    match ms % 500 {
        0 => {
            assert!(e.select_weapon("@auto", now));
            let stale = e.vision_state(now).unwrap().1;
            key(e, trigger, out);
            assert!(!e.observe_weapon(stale, "a", 0, now));
        }
        179 => {
            let rev = e.vision_state(now).unwrap().1;
            assert!(!e.observe_weapon(rev, "a", 0, now));
        }
        235 => {
            let rev = e.vision_state(now).unwrap().1;
            let id = match (ms / 500) % 3 {
                0 => "a",
                1 => "b",
                _ => "",
            };
            assert!(e.observe_weapon(rev, id, 5, now));
            assert_eq!(e.manual_status().unwrap().0, id);
            assert!(!e.observe_weapon(rev, "b", 0, now));
        }
        360 => {
            assert!(e.vision_state(now).unwrap().0);
            assert_eq!(e.manual_status().unwrap().0, "");
        }
        380 => {
            let stale = e.vision_state(now).unwrap().1;
            key(e, 87, out);
            assert!(!e.observe_weapon(stale, "b", 0, now));
            assert!(e.select_weapon("@stop", now));
            assert_eq!(e.manual_status().unwrap().0, "a");
        }
        440 => {
            assert!(e.select_weapon("", now));
        }
        _ => {}
    }
}
