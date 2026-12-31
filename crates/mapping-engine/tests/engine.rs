use config_schema::*;
use input_types::*;
use mapping_engine::*;
fn make(actions: Vec<(u16, Action)>) -> Engine {
    Engine::new(Profile {
        version: 1,
        package: "local.test".into(),
        width: 1000,
        height: 1000,
        rotation: 0,
        tuning: Default::default(),
        bindings: actions
            .into_iter()
            .map(|(key, action)| Binding {
                key,
                at: Point::new(0.5, 0.5),
                modifiers: vec![],
                action,
                params: Default::default(),
            })
            .collect(),
    })
    .unwrap()
}
fn send(e: &mut Engine, dev: u8, input: Input, now: u64, v: &mut Vec<Touch>) {
    e.event(Event { device: dev, input }, now, v)
}
fn sight() -> Action {
    Action::Sight {
        sx: 1.,
        sy: 1.,
        radius: 0.1,
        dead: 0.,
        smooth: 0.,
        accel: 0.,
        idle: 150,
    }
}
fn pad() -> Action {
    Action::Pad {
        keys: [17, 30, 31, 32],
        radius: 0.15,
    }
}
fn macro_action() -> Action {
    Action::Macro {
        repeat: true,
        steps: vec![
            Step::Down {
                finger: 0,
                at: Point::new(0.2, 0.2),
            },
            Step::Down {
                finger: 1,
                at: Point::new(0.3, 0.4),
            },
            Step::Wait { ms: 5 },
            Step::Up { finger: 0 },
            Step::Up { finger: 1 },
        ],
    }
}
fn check(v: &[Touch]) -> usize {
    let mut slots = [None; CONTACTS];
    let mut max = 0;
    for t in v {
        assert!(t.at.valid());
        let i = t.slot as usize;
        match t.phase {
            Phase::Down => {
                assert_eq!(slots[i], None);
                assert!(!slots.contains(&Some(t.tracking)));
                slots[i] = Some(t.tracking)
            }
            Phase::Up => assert_eq!(slots[i].take(), Some(t.tracking)),
            Phase::Move => assert_eq!(slots[i], Some(t.tracking)),
        }
        max = max.max(slots.iter().flatten().count())
    }
    assert!(slots.iter().all(Option::is_none));
    max
}
#[test]
fn shared_key_two_devices() {
    let mut e = make(vec![(42, Action::Hold)]);
    let mut v = vec![];
    for d in [0, 1] {
        send(&mut e, d, Input::Key(42, true), 0, &mut v)
    }
    send(&mut e, 1, Input::Gone, 1, &mut v);
    assert_eq!(v.len(), 1);
    send(&mut e, 0, Input::Key(42, false), 2, &mut v);
    assert_eq!(v.len(), 2);
    check(&v);
}
#[test]
fn pad_move_and_release() {
    let mut e = make(vec![(17, pad())]);
    let mut v = vec![];
    for (k, p) in [(17, true), (32, true), (17, false), (32, false)] {
        send(&mut e, 1, Input::Key(k, p), 1, &mut v)
    }
    assert!(v[1].at.y < 0.5 && v[1].at.x > 0.5);
    assert_eq!(v[2].at.y, 0.5);
    assert_eq!(check(&v), 1);
}
#[test]
fn view_idle_and_recenter() {
    let mut e = make(vec![(41, sight())]);
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    for i in 1..=2 {
        send(&mut e, 0, Input::Move(80, 0), i, &mut v)
    }
    assert_eq!(v[2].phase, Phase::Up);
    e.tick(150001, &mut v);
    assert_eq!(v.last().unwrap().phase, Phase::Move);
    e.tick(150002, &mut v);
    check(&v);
}
#[test]
fn exhaustion_never_steals() {
    let mut a: Vec<_> = (1..=9).map(|i| (i, Action::Hold)).collect();
    a.push((10, macro_action()));
    a.push((11, Action::Hold));
    let mut e = make(a);
    let mut v = vec![];
    for i in 1..=11 {
        send(&mut e, 1, Input::Key(i, true), 100, &mut v)
    }
    assert_eq!(e.rejected(), 1);
    assert_eq!(v.len(), 10);
    e.clear(&mut v);
    assert_eq!(check(&v), 10);
}
#[test]
fn simultaneous_macro_pad_view_and_fire() {
    let mut e = make(vec![
        (17, pad()),
        (41, sight()),
        (
            272,
            Action::Fire {
                recoil: vec![10, 20],
            },
        ),
        (30, macro_action()),
    ]);
    let mut v = vec![];
    for k in [17, 41, 272, 30] {
        send(&mut e, 1, Input::Key(k, true), 0, &mut v)
    }
    send(&mut e, 1, Input::Move(5, 2), 1000, &mut v);
    for t in 1..=20 {
        e.tick(t * 5000, &mut v)
    }
    send(&mut e, 1, Input::Gone, 105000, &mut v);
    e.tick(501000, &mut v);
    assert_eq!(check(&v), 5)
}
#[test]
fn cancel_cast() {
    let target = Point::new(0.7, 0.1);
    let mut e = make(vec![(
        18,
        Action::Cast {
            target,
            radius: 0.2,
            cancel: 1,
        },
    )]);
    let mut v = vec![];
    for i in [
        Input::Key(18, true),
        Input::Move(19, 30),
        Input::Key(1, true),
        Input::Key(18, false),
    ] {
        send(&mut e, 1, i, 0, &mut v)
    }
    assert_eq!(v.last().unwrap().at, target);
    check(&v);
}
#[test]
fn randomized_resets() {
    let mut e = make(vec![
        (17, pad()),
        (41, sight()),
        (
            33,
            Action::Repeat {
                ms: 10,
                interval: 5,
            },
        ),
        (18, macro_action()),
        (19, Action::Hold),
        (20, Action::Tap { ms: 25 }),
    ]);
    let mut v = vec![];
    let mut r = 44u64;
    for t in 0..50000 {
        r = r.wrapping_mul(6364136223846793005).wrapping_add(1);
        let i = match r % 21 {
            0 => Input::Reset,
            1 => Input::Gone,
            2..=6 => Input::Move(r as i8 as i32, 20),
            _ => Input::Key(
                [17, 30, 31, 32, 41, 33, 18, 19, 20, 68][(r >> 32) as usize % 10],
                r & 32 != 0,
            ),
        };
        send(&mut e, (r % 4) as u8, i, t * 1000, &mut v);
    }
    e.clear(&mut v);
    check(&v);
}
#[test]
fn original_source_removed_with_key_still_held() {
    let mut e = make(vec![(42, Action::Hold)]);
    let mut v = vec![];
    for d in [0, 1] {
        send(&mut e, d, Input::Key(42, true), 0, &mut v)
    }
    send(&mut e, 0, Input::Gone, 1, &mut v);
    assert_eq!(v.len(), 1);
    send(&mut e, 1, Input::Key(42, false), 2, &mut v);
    check(&v);
}
#[test]
fn f10_releases_and_never_replays_stale_keys() {
    let mut e = make(vec![(17, pad()), (33, macro_action())]);
    let mut v = vec![];
    for k in [17, 33, 68] {
        send(&mut e, 0, Input::Key(k, true), 0, &mut v)
    }
    assert!(!e.enabled());
    assert_eq!(check(&v), 3);
    let n = v.len();
    send(&mut e, 0, Input::Key(68, true), 1, &mut v);
    e.tick(200000, &mut v);
    assert_eq!(v.len(), n);
}
#[test]
fn chord_releases_on_modifier_and_cursor_suspends_mouse() {
    let profile = Profile::parse(include_str!("../../../examples/training.json")).unwrap();
    let mut e = Engine::new(profile).unwrap();
    let mut v = vec![];
    send(&mut e, 0, Input::Key(16, true), 0, &mut v);
    assert!(v.is_empty());
    send(&mut e, 0, Input::Key(42, true), 1, &mut v);
    send(&mut e, 0, Input::Key(42, false), 2, &mut v);
    assert_eq!(check(&v), 2);
    send(&mut e, 0, Input::Key(41, true), 3, &mut v);
    assert!(e.capture_mouse());
    send(&mut e, 0, Input::Key(56, true), 4, &mut v);
    assert!(!e.capture_mouse());
    send(&mut e, 0, Input::Key(56, false), 5, &mut v);
    assert!(e.capture_mouse());
}
#[test]
fn stick_deadzone_and_detach() {
    let mut e = make(vec![(
        304,
        Action::Stick {
            axis: 1,
            radius: 0.2,
            dead: 0.15,
            invert: true,
        },
    )]);
    let mut v = vec![];
    send(&mut e, 5, Input::Stick(1, 0.01, 0.03), 1, &mut v);
    assert!(v.is_empty());
    send(&mut e, 5, Input::Stick(1, 0., 1.), 2, &mut v);
    assert_eq!(v[0].at.y, 0.3);
    send(&mut e, 5, Input::Gone, 3, &mut v);
    assert_eq!(check(&v), 1);
}
#[test]
fn reservation_lasts_across_delay_and_is_returned() {
    let mut actions: Vec<_> = (1..=9).map(|k| (k, Action::Hold)).collect();
    let Action::Macro { mut steps, .. } = macro_action() else {
        unreachable!()
    };
    steps.insert(0, Step::Wait { ms: 20 });
    actions.push((
        15,
        Action::Macro {
            steps,
            repeat: false,
        },
    ));
    let mut e = make(actions);
    let mut out = vec![];
    send(&mut e, 0, Input::Key(15, true), 1, &mut out);
    for k in 1..=9 {
        send(&mut e, 0, Input::Key(k, true), 2, &mut out)
    }
    assert_eq!(out.len(), 8);
    assert_eq!(e.rejected(), 1);
    e.tick(20001, &mut out);
    assert_eq!(out.len(), 10);
    e.tick(25001, &mut out);
    send(&mut e, 0, Input::Key(9, false), 26000, &mut out);
    send(&mut e, 0, Input::Key(9, true), 26001, &mut out);
    assert_eq!(out.len(), 13);
    e.clear(&mut out);
    assert_eq!(check(&out), 10);
}
