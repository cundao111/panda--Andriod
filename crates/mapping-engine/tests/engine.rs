use config_schema::*;
use input_types::*;
use mapping_engine::*;
fn make(actions: Vec<(u16, Action)>) -> Engine {
    Engine::new(profile(actions)).unwrap()
}
fn profile(actions: Vec<(u16, Action)>) -> Profile {
    Profile {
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
    }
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

fn sample(tuning: &str, bindings: &str) -> Result<Engine, String> {
    Engine::new(Profile::parse(&format!(
        r#"{{"version":1,"package":"test.app","width":1000,"height":1000,"tuning":{tuning},"bindings":[{bindings}]}}"#
    ))?)
}
fn drain(e: &mut Engine, v: &mut Vec<Touch>) {
    for _ in 0..1000 {
        let Some(now) = e.deadline() else { return };
        assert_ne!(now, u64::MAX, "unexpected wait for release");
        e.tick(now, v)
    }
    panic!("expected finite program")
}
#[test]
fn finite_burst_and_random_area() {
    let mut e=sample("{}",r#"{"key":22,"at":{"x":0.5,"y":0.5},"params":{"burst":3,"random":0.02},"action":{"type":"repeat","ms":20,"interval":10}}"#).unwrap();
    let mut v = vec![];
    send(&mut e, 0, Input::Key(22, true), 0, &mut v);
    send(&mut e, 0, Input::Key(22, false), 1, &mut v);
    assert_eq!(e.deadline(), Some(20000));
    drain(&mut e, &mut v);
    assert_eq!(v.len(), 6);
    assert_ne!(v[0].at, v[2].at);
    for t in &v {
        assert!((t.at.x - 0.5).hypot(t.at.y - 0.5) <= 0.02001)
    }
    assert_eq!(check(&v), 1)
}
#[test]
fn order_one_at_a_time_or_play_entire_sequence() {
    for all in [true, false] {
        let mut e=sample("{}", &format!(r#"{{"key":22,"at":{{"x":0.2,"y":0.2}},"action":{{"type":"order","ms":5,"interval":5,"all":{all},"points":[{{"x":0.2,"y":0.2}},{{"x":0.9,"y":0.3}}]}}}}"#)).unwrap();
        let mut v = vec![];
        for t in [0, 50000] {
            send(&mut e, 1, Input::Key(22, true), t, &mut v);
            send(&mut e, 1, Input::Key(22, false), t + 1, &mut v);
            drain(&mut e, &mut v);
        }
        assert_eq!(v.len(), if all { 8 } else { 4 });
        assert_eq!((v[0].at.x, v[2].at.x), (0.2, 0.9));
        assert_eq!(check(&v), 1)
    }
}
#[test]
fn walk_sprint_change_live_pad_without_releasing() {
    let mut e=sample(r#"{"walk":42,"sprint":56}"#,r#"{"key":17,"at":{"x":0.5,"y":0.5},"action":{"type":"pad","keys":[17,30,31,32],"radius":0.2}}"#).unwrap();
    let mut v = vec![];
    for (k, p) in [(17, true), (42, true), (42, false), (56, true), (17, false)] {
        send(&mut e, 1, Input::Key(k, p), 0, &mut v)
    }
    assert!(v[1].at.y > v[0].at.y && v[3].at.y < v[0].at.y);
    assert_eq!(v[1].tracking, v[3].tracking);
    assert_eq!(check(&v), 1);
}
const HOLD: &str = r#"{"key":57,"at":{"x":0.4,"y":0.2},"action":{"type":"hold"}}"#;
fn key_task(steps: &str) -> Result<Engine, String> {
    sample(
        "{}",
        &format!(
            r#"{HOLD},{{"key":30,"at":{{"x":0.1,"y":0.1}},"action":{{"type":"macro","steps":[{steps}]}}}}"#
        ),
    )
}
#[test]
fn macro_loop_restores_physical_hold_and_changes_mode() {
    let mut e=key_task(r#"{"op":"mode","locked":true},{"op":"loop","count":3},{"op":"key_down","key":57},{"op":"wait","ms":10},{"op":"restore"},{"op":"end_loop"}"#).unwrap();
    let mut v = vec![];
    send(&mut e, 1, Input::Key(30, true), 0, &mut v);
    assert!(e.locked());
    drain(&mut e, &mut v);
    assert_eq!(v.len(), 6);
    send(&mut e, 1, Input::Key(30, false), 50000, &mut v);
    send(&mut e, 2, Input::Key(57, true), 60000, &mut v);
    send(&mut e, 1, Input::Key(30, true), 60001, &mut v);
    drain(&mut e, &mut v);
    assert_eq!(v.len(), 7);
    send(&mut e, 2, Input::Gone, 100000, &mut v);
    assert_eq!(check(&v), 1)
}
#[test]
fn detaching_macro_source_clears_only_its_virtual_keys() {
    let mut e = key_task(r#"{"op":"key_down","key":57},{"op":"release"},{"op":"key_up","key":57}"#)
        .unwrap();
    let mut v = vec![];
    send(&mut e, 2, Input::Key(30, true), 0, &mut v);
    e.tick(0, &mut v);
    assert_eq!(e.deadline(), Some(u64::MAX));
    send(&mut e, 3, Input::Key(30, true), 2, &mut v);
    send(&mut e, 2, Input::Gone, 3, &mut v);
    assert_eq!(v.len(), 1);
    send(&mut e, 3, Input::Gone, 4, &mut v);
    assert_eq!(e.deadline(), None);
    assert_eq!(check(&v), 1);
}
#[test]
fn reject_recursive_keys_invalid_bounds_and_double_modifiers() {
    assert!(key_task(r#"{"op":"key_down","key":30},{"op":"restore"}"#).is_err());
    assert!(key_task(
        r#"{"op":"loop","count":3},{"op":"key_down","key":57},{"op":"end_loop"},{"op":"restore"}"#
    )
    .is_err());
    assert!(sample(
        "{}",
        &HOLD.replace("\"key\"", r#""params":{"bounds":[0,0,0.2,1]},"key""#)
    )
    .is_err());
    assert!(sample("{}", &HOLD.replace("\"key\"", r#""modifiers":[1,1],"key""#)).is_err());
}
#[test]
fn calibrated_buttons_triggers_and_stick() {
    let mut e=sample(r#"{"calibrations":[{"vendor":1,"product":2,"center":[0.2,0,0,0],"span":[0.5,1,1,1],"buttons":[[312,57]],"thresholds":[0.8,0.4]}]}"#,&format!(r#"{HOLD},{{"key":304,"at":{{"x":0.5,"y":0.5}},"action":{{"type":"stick","axis":0,"radius":0.3,"dead":0.1}}}}"#)).unwrap();
    let mut v = vec![];
    for input in [
        Input::Trigger(0, 0.6),
        Input::Stick(0, 0.2, 0.),
        Input::Trigger(0, 0.85),
        Input::Stick(0, 0.7, 0.),
        Input::Trigger(0, 0.1),
        Input::Gone,
    ] {
        e.device_event(Event { device: 2, input }, (1, 2), 1, &mut v);
    }
    assert_eq!(v.len(), 4);
    assert_eq!(v[1].at.x, 0.8);
    assert_eq!(check(&v), 2)
}
#[test]
fn dual_stick_direction_and_instant_cast() {
    for direction in [1, 2, 3] {
        let mut e=sample("{}", &format!(r#"{{"key":22,"at":{{"x":0.5,"y":0.5}},"params":{{"direction":{direction}}},"action":{{"type":"cast","cancel":1,"target":{{"x":0.1,"y":0.1}},"radius":0.2}}}}"#)).unwrap();
        let mut v = vec![];
        send(&mut e, 1, Input::Stick(0, 1., 0.), 0, &mut v);
        send(&mut e, 1, Input::Stick(1, -1., 0.), 0, &mut v);
        send(&mut e, 1, Input::Key(22, true), 1, &mut v);
        match direction {
            1 => assert_eq!(v[1].at.x, 0.7),
            2 => assert_eq!(v[1].at.x, 0.3),
            _ => assert_eq!(v[1].phase, Phase::Up),
        }
        send(&mut e, 1, Input::Key(22, false), 2, &mut v);
        assert_eq!(check(&v), 1)
    }
}
#[test]
fn pointer_zoom_and_layout_shortcuts() {
    let mut e = sample(
        r#"{"zoom_key":42,"hide_key":21,"layout_key":20,"cursor":true,"cursor_speed":200}"#,
        "",
    )
    .unwrap();
    let mut v = vec![];
    send(&mut e, 0, Input::Move(20, 10), 0, &mut v);
    assert_eq!(e.pointer(), Some(Point::new(0.54, 0.52)));
    for k in [21, 20, 42, WHEEL_UP] {
        send(&mut e, 0, Input::Key(k, true), 0, &mut v)
    }
    assert_eq!((e.hide_presses, e.layout_presses), (1, 1));
    assert_eq!(e.deadline(), Some(4000));
    drain(&mut e, &mut v);
    assert_eq!(check(&v), 2);
    send(&mut e, 0, Input::Key(272, true), 120000, &mut v);
    send(&mut e, 0, Input::Key(68, true), 120002, &mut v);
    assert!(e.pointer().is_none());
    check(&v);
}
#[test]
fn stick_cursor_drag_and_detach_stops_timer() {
    let mut e = sample(r#"{"stick_cursor":true,"cursor_click":304}"#, "").unwrap();
    let mut v = vec![];
    send(&mut e, 1, Input::Stick(1, 1., 0.), 0, &mut v);
    send(&mut e, 1, Input::Key(304, true), 10, &mut v);
    e.tick(8000, &mut v);
    assert!(v[1].at.x > v[0].at.x);
    send(&mut e, 1, Input::Gone, 9000, &mut v);
    assert_eq!(e.deadline(), None);
    assert_eq!(check(&v), 1)
}
#[test]
fn exit_restores_aim_and_manual_fire_stops_on_up() {
    let mut e=sample("{}",r#"{"key":12,"at":{"x":0.2,"y":0.3},"action":{"type":"exit_vehicle"}},
    {"key":272,"at":{"x":0.4,"y":0.4},"params":{"fire_ms":60,"fire_gap":20,"recoil_key":42},"action":{"type":"fire","recoil":[50,100]}}"#).unwrap();
    let mut v = vec![];
    for key in [12, 272, 42] {
        send(&mut e, 0, Input::Key(key, true), 0, &mut v)
    }
    assert!(e.locked());
    e.tick(50000, &mut v);
    assert!(v.last().unwrap().at.y > 0.4);
    e.tick(60000, &mut v);
    assert_eq!(v.last().unwrap().phase, Phase::Up);
    e.tick(80000, &mut v);
    assert_eq!(v.last().unwrap().phase, Phase::Down);
    send(&mut e, 0, Input::Key(272, false), 85000, &mut v);
    assert_eq!(e.deadline(), None);
    e.clear(&mut v);
    assert_eq!(check(&v), 2);
}
#[test]
fn precision_gain_clamp_then_idle_release() {
    let mut e=sample(r#"{"precision":42,"precision_percent":50,"stop_at_edge":true}"#,r#"{"key":41,"at":{"x":0.5,"y":0.5},"params":{"bounds":[0.4,0.4,0.6,0.6]},"action":{"type":"sight","sx":1,"sy":1,"radius":0.3,"dead":0,"smooth":0,"accel":0,"idle":50}}"#).unwrap();
    let mut v = vec![];
    for key in [41, 42] {
        send(&mut e, 1, Input::Key(key, true), 0, &mut v)
    }
    send(&mut e, 1, Input::Move(100, 0), 1, &mut v);
    assert_eq!(v[1].at.x, 0.55);
    send(&mut e, 1, Input::Move(200, 0), 2, &mut v);
    assert_eq!(v[2].at.x, 0.6);
    drain(&mut e, &mut v);
    assert_eq!(check(&v), 1)
}

#[test]
fn locked_vehicle_and_repeated_mode_do_not_lift_sight() {
    for via_macro in [false, true] {
        let steps = vec![
            Step::Mode { locked: true },
            Step::KeyDown { key: 12 },
            Step::Wait { ms: 1 },
            Step::KeyUp { key: 12 },
            Step::Wait { ms: 1 },
        ];
        let mut e = make(vec![
            (41, sight()),
            (12, Action::ExitVehicle),
            (
                33,
                Action::Macro {
                    steps,
                    repeat: true,
                },
            ),
        ]);
        let mut v = vec![];
        send(&mut e, 0, Input::Key(41, true), 0, &mut v);
        send(&mut e, 0, Input::Key(41, false), 1, &mut v);
        send(&mut e, 1, Input::Move(2, 1), 2, &mut v);
        let first = v[0];
        assert_eq!(first.slot, 0);
        for j in 1..=200 {
            let t = j * 1000;
            if !via_macro || j == 1 || j == 200 {
                send(
                    &mut e,
                    0,
                    Input::Key(if via_macro { 33 } else { 12 }, j % 2 == 1),
                    t,
                    &mut v,
                );
            }
            send(
                &mut e,
                1,
                Input::Move(if j % 2 == 1 { 1 } else { -1 }, 0),
                t,
                &mut v,
            );
            e.tick(t, &mut v);
        }
        assert!(e.locked());
        assert!(v.iter().any(|t| t.slot != 0));
        assert!(v[1..]
            .iter()
            .filter(|t| t.slot == 0)
            .all(|t| t.phase == Phase::Move && t.tracking == first.tracking));
        e.clear(&mut v);
        check(&v);
    }
}
#[test]
fn reset_and_unplug_have_different_lock_semantics() {
    let mut e = make(vec![
        (41, sight()),
        (33, Action::Repeat { ms: 1, interval: 1 }),
    ]);
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    send(&mut e, 0, Input::Key(41, false), 1, &mut v);
    send(&mut e, 1, Input::Move(3, 2), 2, &mut v);
    send(&mut e, 0, Input::Key(33, true), 3, &mut v);
    send(&mut e, 1, Input::Reset, 4, &mut v);
    assert!(e.locked());
    assert_eq!(v.last().unwrap().phase, Phase::Up);
    send(&mut e, 1, Input::Move(2, 0), 5, &mut v);
    assert_eq!(v[4].phase, Phase::Down);
    assert_eq!(v[4].slot, 0);
    assert_ne!(v[4].tracking, v[0].tracking);
    send(&mut e, 1, Input::Gone, 6, &mut v);
    assert!(!e.locked());
    send(&mut e, 0, Input::Key(33, false), 7, &mut v);
    assert_eq!(check(&v), 2);
}
#[test]
fn dedicated_slot_survives_idle_pressure_and_edge() {
    let mut a = vec![(41, sight())];
    a.extend((1..=10).map(|k| (k, Action::Hold)));
    let mut e = make(a);
    let mut v = vec![];
    for k in 1..=10 {
        send(&mut e, 0, Input::Key(k, true), 0, &mut v)
    }
    assert_eq!(v.len(), 9);
    assert!(v.iter().all(|t| t.slot > 0));
    assert_eq!(e.rejected(), 1);
    send(&mut e, 0, Input::Key(41, true), 2, &mut v);
    send(&mut e, 1, Input::Move(80, 0), 3, &mut v);
    send(&mut e, 0, Input::Key(1, false), 4, &mut v);
    let i = v.len();
    send(&mut e, 1, Input::Move(80, 0), 5, &mut v);
    assert_eq!(
        v[i..].iter().map(|t| (t.slot, t.phase)).collect::<Vec<_>>(),
        [(0, Phase::Up), (0, Phase::Down), (0, Phase::Move)]
    );
    assert_ne!(v[i].tracking, v[i + 1].tracking);
    e.tick(150005, &mut v);
    send(&mut e, 0, Input::Key(1, true), 150006, &mut v);
    assert_ne!(v.last().unwrap().slot, 0);
    send(&mut e, 1, Input::Move(1, 0), 150007, &mut v);
    assert_eq!(v.last().unwrap().slot, 0);
    e.clear(&mut v);
    assert_eq!(check(&v), 10);
}
#[test]
fn ten_finger_macro_cannot_reserve_sight() {
    let mut steps = vec![];
    for finger in 0..10 {
        steps.push(Step::Down {
            finger,
            at: Point::new(0.1, 0.1),
        })
    }
    steps.push(Step::Wait { ms: 100 });
    for finger in 0..10 {
        steps.push(Step::Up { finger })
    }
    let mut e = make(vec![
        (41, sight()),
        (
            33,
            Action::Macro {
                steps,
                repeat: false,
            },
        ),
    ]);
    let mut v = vec![];
    send(&mut e, 0, Input::Key(33, true), 0, &mut v);
    assert_eq!(e.rejected(), 1);
    assert!(v.is_empty());
    send(&mut e, 0, Input::Key(41, true), 1, &mut v);
    send(&mut e, 1, Input::Move(1, 0), 2, &mut v);
    assert_eq!(v[0].slot, 0);
    e.clear(&mut v);
    check(&v);
}

#[test]
fn saturated_burst_never_starts_late_after_key_release() {
    for during_gap in [false, true] {
        let mut actions = vec![(41, sight()), (33, Action::Repeat { ms: 1, interval: 1 })];
        actions.extend((1..=9).map(|i| (i, Action::Hold)));
        let mut layout = profile(actions);
        layout.bindings[1].params.burst = 3;
        let mut e = Engine::new(layout).unwrap();
        let mut v = vec![];
        for k in 1..=8 {
            send(&mut e, 0, Input::Key(k, true), 0, &mut v);
        }
        if !during_gap {
            send(&mut e, 0, Input::Key(9, true), 0, &mut v);
        }
        for down in [true, false] {
            send(&mut e, 0, Input::Key(33, down), 1, &mut v);
        }
        if during_gap {
            e.tick(1001, &mut v);
            send(&mut e, 0, Input::Key(9, true), 1002, &mut v);
            e.tick(2001, &mut v);
        }
        assert_eq!(e.rejected(), 1);
        assert_eq!(e.deadline(), None);
        send(&mut e, 0, Input::Key(9, false), 3001, &mut v);
        let n = v.len();
        e.tick(100000, &mut v);
        assert_eq!(v.len(), n);
        e.clear(&mut v);
        assert_eq!(check(&v), 9);
    }
}
#[test]
fn unplug_cannot_retoggle_a_held_sight_key() {
    let mut e = make(vec![(41, sight())]);
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    send(&mut e, 1, Input::Move(1, 1), 1, &mut v);
    send(&mut e, 1, Input::Reset, 2, &mut v);
    assert!(e.locked());
    send(&mut e, 1, Input::Gone, 3, &mut v);
    assert!(!e.locked());
    send(&mut e, 0, Input::Key(41, false), 4, &mut v);
    send(&mut e, 0, Input::Key(41, true), 5, &mut v);
    assert!(e.locked());
    check(&v);
}

const WEAPONS: &str = r#"{"package":"local.test","version":1,"enabled":true,"weapons":[
    {"id":"a","name":"A","enabled":true,"sensitivity":{"x":2,"y":3,"hip_multiplier":1,"ads_multiplier":0.5,"recoil_multiplier":2}},
    {"id":"b","name":"B","enabled":true,"sensitivity":{"x":0.5,"y":1,"hip_multiplier":1,"ads_multiplier":2,"recoil_multiplier":0.5}}
]}"#;

fn close_point(t: &Touch, x: f32, y: f32) {
    assert_eq!(t.phase, Phase::Move);
    assert!(
        (t.at.x - x).abs() < 0.000001 && (t.at.y - y).abs() < 0.000001,
        "{t:?} expected {x} {y}"
    );
}

#[test]
fn weapon_switch_keeps_filter_history_and_tracking() {
    use weapon_runtime::Aim;
    let mut action = sight();
    if let Action::Sight { smooth, .. } = &mut action {
        *smooth = 0.5
    }
    let (mut e, mut c) = Engine::with_weapons(profile(vec![(41, action)]), WEAPONS).unwrap();
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    send(&mut e, 1, Input::Move(8, 8), 1, &mut v);
    close_point(&v[1], 0.504, 0.504);
    c.manual("a", Aim::Hip, 1).unwrap();
    e.tick(30001, &mut v);
    assert_eq!(v.len(), 2);
    send(&mut e, 1, Input::Move(8, 8), 60001, &mut v);
    close_point(&v[2], 0.514, 0.518);
    c.manual("a", Aim::Ads, 60001).unwrap();
    send(&mut e, 1, Input::Move(8, 8), 100001, &mut v);
    close_point(&v[3], 0.523, 0.531);
    assert!(v.iter().all(|t| t.slot == 0 && t.tracking == v[0].tracking));
    assert_eq!(e.recenters(), 0);
    e.clear(&mut v);
    check(&v);
}
#[test]
fn changing_weapon_does_not_restart_fire_sequence_or_rescale_past_motion() {
    use weapon_runtime::Aim;
    let (mut e, mut c) = Engine::with_weapons(
        profile(vec![
            (41, sight()),
            (
                42,
                Action::Fire {
                    recoil: vec![10, 20, 30],
                },
            ),
        ]),
        WEAPONS,
    )
    .unwrap();
    let mut v = vec![];
    c.manual("a", Aim::Ads, 0).unwrap();
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    send(&mut e, 1, Input::Move(10, 10), 60000, &mut v);
    close_point(&v[1], 0.51, 0.515);
    send(&mut e, 0, Input::Key(42, true), 60000, &mut v);
    e.tick(110000, &mut v);
    close_point(&v[3], 0.5, 0.502);
    c.manual("b", Aim::Hip, 110000).unwrap();
    e.tick(160000, &mut v);
    close_point(&v[4], 0.5, 0.5035);
    send(&mut e, 1, Input::Move(10, 10), 170000, &mut v);
    close_point(&v[5], 0.515, 0.525);
    e.tick(210000, &mut v);
    close_point(&v[6], 0.5, 0.505);
    assert_eq!(v[1].tracking, v[5].tracking);
    assert_eq!(v[2].tracking, v[6].tracking);
    e.clear(&mut v);
    assert_eq!(check(&v), 2);
}
#[test]
fn switching_does_not_keep_an_idle_finger_alive_or_restore_before_f10() {
    use weapon_runtime::{Aim, Observation};
    let (mut e, mut c) = Engine::with_weapons(profile(vec![(41, sight())]), WEAPONS).unwrap();
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    send(&mut e, 1, Input::Move(10, 0), 1000, &mut v);
    let ticket = c.begin(2000).unwrap();
    assert!(c.complete(ticket, Observation::Weapon("a", Aim::Hip), 3000));
    e.tick(151000, &mut v);
    assert_eq!(check(&v), 1);
    let late = c.begin(151000).unwrap();
    for t in [152000, 153000] {
        send(&mut e, 0, Input::Key(68, true), t, &mut v);
    }
    assert!(!c.complete(late, Observation::Weapon("a", Aim::Hip), 154000));
    send(&mut e, 0, Input::Key(41, true), 155000, &mut v);
    send(&mut e, 1, Input::Move(10, 10), 220000, &mut v);
    close_point(v.last().unwrap(), 0.51, 0.51);
    e.clear(&mut v);
    check(&v);
}

#[test]
fn every_report_switches_while_all_nine_other_slots_are_held() {
    use weapon_runtime::Aim;
    let mut bindings = vec![(41, sight())];
    bindings.extend((10..19).map(|k| (k, Action::Hold)));
    let (mut e, mut c) = Engine::with_weapons(profile(bindings), WEAPONS).unwrap();
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    for k in 10..19 {
        send(&mut e, 0, Input::Key(k, true), 0, &mut v)
    }
    for i in 1..=20000 {
        let now = i * 1000;
        let from = v.len();
        c.manual(if i % 2 == 0 { "a" } else { "b" }, Aim::Hip, now)
            .unwrap();
        send(&mut e, 1, Input::Move(2, 1), now, &mut v);
        e.tick(now, &mut v);
        let changes = &v[from..];
        assert!(changes.iter().all(|t| t.slot == 0));
        assert!(matches!(
            changes,
            [Touch {
                phase: Phase::Move,
                ..
            }] | [
                Touch {
                    phase: Phase::Down,
                    ..
                },
                Touch {
                    phase: Phase::Move,
                    ..
                }
            ] | [
                Touch {
                    phase: Phase::Up,
                    ..
                },
                Touch {
                    phase: Phase::Down,
                    ..
                },
                Touch {
                    phase: Phase::Move,
                    ..
                }
            ]
        ));
    }
    assert_eq!(e.rejected(), 0);
    assert!(e.recenters() > 100);
    e.clear(&mut v);
    assert_eq!(check(&v), CONTACTS);
}

fn hot_config() -> String {
    WEAPONS.replace("\"version\":1",r#""version":1,"hotkeys":{"previous":65,"next":66,"reset":67,"ads":273,"toggle_ads":false}"#)
        .replace("\"name\":\"A\"",r#""name":"A","manual_key":87"#)
}
#[test]
fn manual_shortcuts_are_physical_edges_and_do_not_steal_view() {
    let mut e = make(vec![(41, sight())]);
    e.enable_manual(&hot_config(), 0).unwrap();
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    send(&mut e, 0, Input::Move(1, 1), 1, &mut v);
    for dev in [0, 0, 1] {
        send(&mut e, dev, Input::Key(66, true), 2, &mut v);
    }
    assert_eq!(e.manual_status(), Some(("a", "A", false)));
    for dev in [1, 0] {
        send(&mut e, dev, Input::Key(66, false), 3, &mut v);
    }
    send(&mut e, 0, Input::Move(4, 4), 60002, &mut v);
    close_point(&v[2], 0.509, 0.513);
    send(&mut e, 0, Input::Key(66, true), 60003, &mut v);
    assert_eq!(e.manual_status(), Some(("b", "B", false)));
    send(&mut e, 0, Input::Key(87, true), 60004, &mut v);
    assert_eq!(e.manual_status(), Some(("a", "A", false)));
    assert!(!e.select_weapon("unlisted", 60005));
    send(&mut e, 0, Input::Key(67, true), 60006, &mut v);
    send(&mut e, 0, Input::Move(4, 4), 160006, &mut v);
    close_point(&v[3], 0.513, 0.517);
    assert_eq!(e.manual_status(), Some(("", "全局", false)));
    assert!(v.iter().all(|t| t.slot == 0 && t.tracking == v[0].tracking));
    e.clear(&mut v);
    check(&v);
}
#[test]
fn manual_ads_preserves_shared_binding_and_releases_on_disconnect() {
    let mut e = make(vec![(41, sight()), (273, Action::Hold)]);
    e.enable_manual(&hot_config(), 0).unwrap();
    assert!(e.select_weapon("a", 0));
    let mut v = vec![];
    send(&mut e, 0, Input::Key(41, true), 0, &mut v);
    send(&mut e, 0, Input::Move(2, 2), 60000, &mut v);
    send(&mut e, 1, Input::Key(273, true), 61000, &mut v);
    assert_eq!(v[2].slot, 1);
    assert_eq!(e.manual_status(), Some(("a", "A", true)));
    send(&mut e, 0, Input::Move(2, 2), 101000, &mut v);
    close_point(&v[3], 0.506, 0.509);
    send(&mut e, 1, Input::Gone, 102000, &mut v);
    assert_eq!(e.manual_status(), Some(("a", "A", false)));
    assert_eq!(v[4].phase, Phase::Up);
    assert_eq!(v[4].slot, 1);
    e.clear(&mut v);
    check(&v);
}
#[test]
fn manual_startup_toggle_disabled_entries_and_f10() {
    let cfg = hot_config()
        .replace("\"toggle_ads\":false", "\"toggle_ads\":true")
        .replace("\"version\":1", r#""version":1,"initial":"a""#)
        .replace(
            "\"name\":\"B\",\"enabled\":true",
            r#""name":"B","enabled":false"#,
        );
    let mut e = make(vec![(41, sight())]);
    e.enable_manual(&cfg, 0).unwrap();
    let mut v = vec![];
    assert_eq!(e.manual_status(), Some(("a", "A", false)));
    for k in [65, 66, 273] {
        for down in [true, false] {
            send(&mut e, 1, Input::Key(k, down), 1000, &mut v)
        }
    }
    assert_eq!(e.manual_status(), Some(("a", "A", true)));
    assert!(!e.select_weapon("b", 2000));
    send(&mut e, 0, Input::Key(68, true), 3000, &mut v);
    assert!(!e.select_weapon("a", 4000));
    assert_eq!(e.manual_status(), Some(("", "全局", false)));
    assert!(v.is_empty());
}
#[test]
fn manual_shortcuts_reject_layout_and_reserved_conflicts() {
    let mut e = make(vec![(41, sight()), (17, pad())]);
    for key in [41, 17, 30, 68, 66, 273] {
        let c = hot_config().replace("\"manual_key\":87", &format!("\"manual_key\":{key}"));
        assert!(e.enable_manual(&c, 0).is_err(), "{key}");
    }
    assert!(e.manual_status().is_none());
    e.enable_manual(&hot_config(), 0).unwrap();
    assert!(e.select_weapon("a", 0));
    assert!(e.enable_manual("{}", 0).is_err());
    assert_eq!(e.manual_status(), Some(("a", "A", false)));
}
