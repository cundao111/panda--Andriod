//! Deterministic virtual-time replay. Does not access hardware or run a game.
#[path = "sight_stress/weapons.rs"]
mod weapons;
use config_schema::{Action, Binding, Profile, Step};
use input_capture::Decoder;
use input_types::*;
use mapping_engine::Engine;
use touch_injector::{Dispatcher, Display, Encoder, Frame, FrameSink};

#[derive(Default)]
struct Probe {
    live: [Option<u16>; CONTACTS],
    encoder: Encoder,
    frames: u64,
    moves: u64,
    position: Point,
    taps: u64,
    lifts: u64,
    // 0 normal, 1 awaiting centered DOWN, 2 awaiting first MOVE.
    edge: u8,
    running: bool,
}
impl FrameSink for Probe {
    fn submit(&mut self, frame: Frame<'_>) -> bool {
        self.frames += 1;
        for t in frame.changes() {
            assert!(t.at.valid());
            let i = t.slot as usize;
            // All secondary points in this fixture are to the left of x=0.4.
            assert_eq!(i == 0, t.at.x > 0.4, "view ownership changed");
            if self.running && self.edge != 0 {
                assert_eq!(i, 0, "another finger interrupted a recenter");
                assert_eq!(
                    t.phase,
                    if self.edge == 1 {
                        Phase::Down
                    } else {
                        Phase::Move
                    }
                );
            }
            match t.phase {
                Phase::Down => {
                    assert!(!self.live.contains(&Some(t.tracking)));
                    assert_eq!(self.live[i].replace(t.tracking), None);
                    if i == 0 {
                        assert_eq!(t.at, Point::new(0.7, 0.5));
                        self.edge = 2;
                    } else {
                        self.taps += 1
                    }
                }
                Phase::Move => {
                    assert_eq!(self.live[i], Some(t.tracking));
                    if i == 0 {
                        self.position = t.at;
                        self.moves += 1;
                        self.edge = 0;
                    }
                }
                Phase::Up => {
                    assert_eq!(self.live[i].take(), Some(t.tracking));
                    if i == 0 && self.running {
                        self.edge = 1;
                        self.lifts += 1;
                    }
                }
            }
        }
        let mut syn = 0;
        let ok = self.encoder.encode_frame(
            frame,
            Display {
                width: 2400,
                height: 1080,
                rotation: 0,
            },
            |kind, code, value| {
                assert_eq!(syn, 0, "payload after SYN_REPORT");
                if kind == 0 {
                    assert_eq!((code, value), (0, 0));
                    syn += 1
                }
            },
        );
        assert!(ok && syn == 1);
        true
    }
}
fn binding(key: u16, action: Action) -> Binding {
    Binding {
        key,
        at: Point::new(0.1, 0.2),
        modifiers: vec![],
        params: Default::default(),
        action,
    }
}
fn run(case: &str, ms: u64, radius: f32) -> u64 {
    let mut sight = binding(
        41,
        Action::Sight {
            sx: 1.,
            sy: 1.,
            dead: 0.,
            smooth: 0.,
            accel: 0.,
            radius,
            idle: 150,
        },
    );
    sight.at = Point::new(0.7, 0.5);
    let mut keys = vec![sight, binding(12, Action::ExitVehicle)];
    let click = match case {
        "control" | "switch" => None,
        "repeat" | "mixed" | "flood" | "keytap" | "vision" | "capture" => {
            Some(Action::Repeat { ms: 1, interval: 1 })
        }
        "exit" | "keyexit" => Some(Action::Macro {
            repeat: true,
            steps: vec![
                Step::KeyDown { key: 12 },
                Step::Wait { ms: 1 },
                Step::KeyUp { key: 12 },
                Step::Wait { ms: 1 },
            ],
        }),
        "mode" => Some(Action::Macro {
            repeat: true,
            steps: vec![
                Step::Mode { locked: true },
                Step::Down {
                    finger: 0,
                    at: Point::new(0.1, 0.2),
                },
                Step::Wait { ms: 1 },
                Step::Up { finger: 0 },
                Step::Wait { ms: 1 },
            ],
        }),
        _ => unreachable!(),
    };
    if let Some(action) = click {
        keys.push(binding(33, action))
    }
    let profile = Profile {
        package: "stress.local".into(),
        version: 1,
        width: 1000,
        height: 1000,
        rotation: 0,
        tuning: Default::default(),
        bindings: keys,
    };
    let (mut e, mut writer) = if matches!(case, "switch" | "mixed" | "flood" | "vision") {
        let (e, w) = Engine::with_weapons(profile, weapons::CONFIG).unwrap();
        (e, Some(w))
    } else {
        (Engine::new(profile).unwrap(), None)
    };
    let shortcuts = matches!(case, "keytap" | "keyexit");
    if shortcuts || case == "capture" {
        e.enable_manual(weapons::CONFIG, 0).unwrap()
    }
    let mut trace = weapons::Trace::default();
    let flood = match case {
        "flood" => Some(weapons::Flood::start(writer.take().unwrap())),
        "vision" => {
            let mut w = writer.take().unwrap();
            // A millisecond of virtual replay can take less than one real microsecond.
            // Avoid expiring an in-flight result due solely to accelerated time.
            w.reload(
                &weapons::CONFIG.replace(r#""result_ttl_ms":100"#, r#""result_ttl_ms":60000"#),
                0,
            )
            .unwrap();
            Some(weapons::Flood::vision(w))
        }
        _ => None,
    };
    let timed = matches!(case, "repeat" | "vision" | "capture");
    let mut latency = [0u64; 2001];
    let mut peak_step = 0;
    let mut max_ns = 0u128;
    let mut over_ms = 0u64;
    let mut d = Dispatcher::default();
    let mut p = Probe::default();
    let mut decoder = Decoder::default();
    for pressed in [true, false] {
        d.dispatch(&mut p, |out| {
            e.event(
                Event {
                    device: 0,
                    input: Input::Key(41, pressed),
                },
                0,
                out,
            )
        });
    }
    p.running = true;
    for j in 0..ms {
        // Rotate the velocity vector once per 200 reports at 1000 Hz.
        let angle = (j % 200) as f32 * std::f32::consts::TAU / 200.;
        let (y, x) = angle.sin_cos();
        let (dx, dy) = ((3. * x).round() as i32, (3. * y).round() as i32);
        // Include switch observations, stale result rejection and key edges in
        // the timed step. Exclude trajectory generation and assertions below.
        let start = timed.then(std::time::Instant::now);
        let now = (j + 1) * 1000;
        if case == "capture" {
            d.dispatch(&mut p, |out| weapons::capture(&mut e, j, now, out));
        }
        if shortcuts && j % 20 == 0 {
            d.dispatch(&mut p, |out| trace.hotkeys(&mut e, j, now, out));
        }
        if let Some(c) = &mut writer {
            trace.step(c, j, now)
        }
        if let Some(f) = &flood {
            f.step(now)
        }
        if j == 50 || j == ms - 50 {
            d.dispatch(&mut p, |out| {
                e.event(
                    Event {
                        device: 0,
                        input: Input::Key(33, j == 50),
                    },
                    now,
                    out,
                )
            });
        }
        let previous = p.position;
        let lifts = p.lifts;
        for (ty, code, value) in [(2, 0, dx), (2, 1, dy), (0, 0, 0)] {
            decoder.feed(ty, code, value, (0, 0), |input| {
                d.dispatch(&mut p, |out| {
                    e.device_event(Event { device: 1, input }, (1, 2), now, out)
                });
            })
        }
        d.dispatch(&mut p, |out| e.tick(now, out));
        if let Some(start) = start {
            let ns = start.elapsed().as_nanos();
            if ns > max_ns {
                max_ns = ns;
                peak_step = j;
            }
            over_ms += u64::from(ns >= 1000000);
            latency[(ns / 50).min(2000) as usize] += 1;
        }
        assert!(
            e.locked() && !d.failed() && p.live[0].is_some() && p.edge == 0,
            "case={case} report={j}"
        );
        assert_eq!(p.moves, j + 1);
        assert_eq!(p.lifts, e.recenters(), "unexplained lift at {j}");
        if shortcuts || writer.is_some() {
            let target = trace.expected(j, dx, dy, radius);
            assert_eq!(p.lifts, trace.lifts, "unexpected recenter at {j}");
            assert!(
                (p.position.x - target.x).abs() < 1e-6 && (p.position.y - target.y).abs() < 1e-6,
                "wrong view delta at {j} expected {target:?} got {:?}",
                p.position
            );
        }
        if flood.is_some() || case == "capture" {
            let origin = if j == 0 || lifts != p.lifts {
                Point::new(0.7, 0.5)
            } else {
                previous
            };
            for (step, pixels) in [(p.position.x - origin.x, dx), (p.position.y - origin.y, dy)] {
                assert!(
                    (step - pixels as f32 * 0.001).abs() <= pixels.abs() as f32 * 0.00025 + 1e-6,
                    "jump at {j}"
                );
            }
        }
    }
    assert_eq!(e.rejected(), 0);
    assert!(p.live[1..].iter().all(Option::is_none));
    if !matches!(case, "control" | "switch") {
        assert_eq!(p.taps, (ms - 100) / 2)
    }
    if let Some(f) = flood {
        let publications = f.finish();
        println!("concurrent publications={publications}");
        if case == "vision" && ms >= 180000 {
            assert!(publications >= 3, "insufficient concurrent worker coverage")
        }
    }
    if timed {
        let mut n = 0;
        for (i, b) in latency.iter().enumerate() {
            n += b;
            if n * 100 >= ms * 99 {
                println!(
                    "input case={case} radius={radius} p99_bucket_ns={} over_100us={} max_ns={max_ns} peak_step={peak_step} at_least_1ms={over_ms}",
                    i * 50,
                    latency[2000]
                );
                break;
            }
        }
    }
    if shortcuts || writer.is_some() {
        println!(
            "selections={} reference_lifts={} unexpected_lifts=0",
            trace.selections, trace.lifts
        );
    }
    p.running = false;
    d.dispatch(&mut p, |out| e.clear(out));
    assert!(!d.failed() && p.live.iter().all(Option::is_none));
    println!("{case:7} radius={radius} reports={ms} taps={} view_moves={} recenter={} frames={} remaining=0",p.taps,p.moves,p.lifts,p.frames);
    p.lifts
}
fn main() {
    let ms = std::env::args()
        .nth(1)
        .map(|n| n.parse::<u64>().expect("expected an even report count"))
        .unwrap_or(180000);
    assert!((1000..=10_000_000).contains(&ms) && ms % 2 == 0);
    for r in [0.28, 0.019] {
        let control = run("control", ms, r);
        assert_eq!(control == 0, r > 0.2);
        for action in ["repeat", "exit", "mode"] {
            assert_eq!(run(action, ms, r), control, "extra lift while clicking")
        }
        let switching = run("switch", ms, r);
        assert_eq!(run("mixed", ms, r), switching);
        for case in ["keytap", "keyexit"] {
            assert_eq!(
                run(case, ms, r),
                switching,
                "manual shortcut interrupted sight"
            );
        }
        run("flood", ms, r);
        run("vision", ms, r);
        run("capture", ms, r);
    }
    weapons::measure();
}
