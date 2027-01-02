use config_schema::weapon::WeaponConfig;
use serde_json::{json, Value};
use weapon_runtime::{
    Aim::{Ads, Hip},
    Controller, Gains, Mode,
    Observation::*,
    Reader,
};
const PACKAGE: &str = "com.tencent.tmgp.pubgmhd";
const EXAMPLE: &str = include_str!("../../../examples/weapons/profiles.json");

fn cfg() -> Value {
    let mut c: Value = serde_json::from_str(EXAMPLE).unwrap();
    c["enabled"] = json!(true);
    c["weapons"][0]["sensitivity"] =
        json!({"x":2.,"y":3.,"hip_multiplier":1.,"ads_multiplier":0.5,"recoil_multiplier":0.});
    c["weapons"][1]["sensitivity"]["x"] = json!(0.5);
    c
}
fn pair() -> (Controller, Reader) {
    Controller::new(PACKAGE, &cfg().to_string()).unwrap()
}
fn detect(c: &mut Controller, t: u64, obs: weapon_runtime::Observation<'_>) {
    let token = c.begin(t).unwrap();
    assert!(c.complete(token, obs, t));
}
#[test]
fn example_is_opt_in_and_package_bound() {
    let (mut c, mut r) = Controller::new(PACKAGE, EXAMPLE).unwrap();
    assert_eq!(c.mode(), Mode::Disabled);
    assert!(c.manual("m416", Ads, 0).is_err());
    assert!(c.begin(1).is_none());
    assert_eq!(r.sample(10), Gains::default());
    assert!(Controller::new("other.game", EXAMPLE).is_err());
}
#[test]
fn reject_invalid_and_ambiguous_profiles() {
    for (path, v) in [
        ("/version", json!(2)),
        ("/weapons/1/id", json!("m416")),
        ("/weapons/0/sensitivity/x", json!(0.)),
        ("/weapons/0/sensitivity/recoil_multiplier", json!(-1)),
        ("/weapons/0/templates", json!(["../file.png"])),
        ("/weapons/0/manual_key", json!(68)),
        ("/recognition/transition_ms", json!(0)),
        ("/recognition/result_ttl_ms", json!(1)),
        (
            "/hud",
            json!({"primary":{"x":0.99,"y":0,"width":0.1,"height":0.2},"secondary":{"x":0,"y":0,"width":1,"height":1}}),
        ),
    ] {
        let mut vcfg = cfg();
        vcfg["hud"] = Value::Null;
        vcfg["weapons"][0]["manual_key"] = json!(22);
        *vcfg.pointer_mut(path).unwrap() = v;
        assert!(
            WeaponConfig::parse(&vcfg.to_string(), PACKAGE).is_err(),
            "{path}"
        );
    }
    let mut bad = cfg();
    for i in 0..=1 {
        bad["weapons"][i]["manual_key"] = json!(43)
    }
    assert!(WeaponConfig::parse(&bad.to_string(), PACKAGE).is_err());
    assert!(WeaponConfig::parse(&"x".repeat(config_schema::MAX_BYTES + 1), PACKAGE).is_err());
}
#[test]
fn refresh_does_not_restart_ramp_and_ads_does_not_scale_recoil() {
    let (mut c, mut r) = pair();
    detect(&mut c, 0, Weapon("m416", Hip));
    assert_eq!(r.sample(0), Gains::default());
    assert_eq!(
        r.sample(30000),
        Gains {
            x: 1.5,
            y: 2.,
            recoil: 0.5
        }
    );
    detect(&mut c, 30000, Weapon("m416", Hip));
    assert_eq!(
        r.sample(60000),
        Gains {
            x: 2.,
            y: 3.,
            recoil: 0.
        }
    );
    detect(&mut c, 60000, Weapon("m416", Ads));
    assert_eq!(
        r.sample(80000),
        Gains {
            x: 1.5,
            y: 2.25,
            recoil: 0.
        }
    );
    assert_eq!(
        r.sample(100000),
        Gains {
            x: 1.,
            y: 1.5,
            recoil: 0.
        }
    );
}
#[test]
fn interrupted_ramp_is_continuous() {
    let (mut c, mut r) = pair();
    c.manual("m416", Hip, 0).unwrap();
    let g = r.sample(30000);
    c.manual("akm", Hip, 30000).unwrap();
    assert_eq!(r.sample(30000), g);
    assert_eq!(r.sample(60000).x, 1.);
    assert_eq!(r.sample(90000).x, 0.5);
    assert_eq!(r.sample(10_000_000).x, 0.5);
    c.set_automatic(false, 10_000_000);
    assert_eq!(r.sample(10_050_000).x, 0.75);
    assert_eq!(r.sample(10_100_000), Gains::default());
}
#[test]
fn only_latest_ticket_in_this_session_can_publish() {
    let (mut c, mut r) = pair();
    let stale = c.begin(0).unwrap();
    let current = c.begin(1).unwrap();
    assert!(!c.complete(stale, Weapon("akm", Hip), 1));
    let foreign = pair().0.begin(1).unwrap();
    assert!(!c.complete(foreign, Unknown, 1));
    assert!(c.complete(current, Weapon("m416", Hip), 2));
    assert!(!c.complete(current, Empty, 3));
    assert_eq!(r.sample(60002).x, 2.);
    let pending = c.begin(60002).unwrap();
    c.manual("akm", Hip, 60003).unwrap();
    assert!(!c.complete(pending, Unknown, 60004));
    assert!(c.begin(60005).is_none());
    assert_eq!(r.sample(120003).x, 0.5);
}
#[test]
fn unknown_empty_and_throwable_fade_to_global() {
    for result in [Unknown, Empty, Throwable, Weapon("missing", Ads)] {
        let (mut c, mut r) = pair();
        detect(&mut c, 0, Weapon("m416", Hip));
        assert_eq!(r.sample(60000).x, 2.);
        detect(&mut c, 70000, result);
        assert_eq!(r.sample(120000).x, 1.5);
        assert_eq!(r.sample(170000), Gains::default());
    }
}
#[test]
fn expiration_uses_capture_time_even_without_polling() {
    let (mut c, mut r) = pair();
    let t = c.begin(0).unwrap();
    assert!(c.complete(t, Weapon("m416", Hip), 250000));
    assert_eq!(r.sample(2_550_000).x, 1.5);
    assert_eq!(r.sample(2_600_000), Gains::default());
    let t = c.begin(3_000_000).unwrap();
    assert!(!c.complete(t, Weapon("m416", Hip), 5_500_000));
    assert_eq!(r.sample(6_000_000), Gains::default());
}
#[test]
fn reload_is_transactional_and_id_based() {
    let (mut c, mut r) = pair();
    c.manual("m416", Hip, 0).unwrap();
    assert_eq!(r.sample(60000).x, 2.);
    assert!(c.reload("{}", 60000).is_err());
    assert_eq!(r.sample(100000).x, 2.);
    let mut updated = cfg();
    updated["weapons"][0]["sensitivity"]["x"] = json!(3.);
    updated["weapons"].as_array_mut().unwrap().reverse();
    c.reload(&updated.to_string(), 100000).unwrap();
    assert_eq!(r.sample(130000).x, 2.5);
    assert_eq!(r.sample(160000).x, 3.);
    updated["weapons"][3]["enabled"] = json!(false);
    c.reload(&updated.to_string(), 160000).unwrap();
    assert_eq!(r.sample(260000), Gains::default());
    assert_eq!(c.mode(), Mode::Automatic);
}
#[test]
fn reload_cannot_revive_or_extend_a_stale_observation() {
    let (mut c, mut r) = pair();
    detect(&mut c, 0, Weapon("m416", Hip));
    let old = c.begin(1000).unwrap();
    let mut updated = cfg();
    updated["recognition"]["result_ttl_ms"] = json!(5000);
    c.reload(&updated.to_string(), 2000).unwrap();
    assert!(!c.complete(old, Weapon("akm", Hip), 3000));
    assert_eq!(r.sample(62000).x, 2.);
    assert_eq!(r.sample(2_600_000), Gains::default());
    c.reload(&updated.to_string(), 2_600_000).unwrap();
    assert_eq!(r.sample(3_000_000), Gains::default());
}
#[test]
fn clear_discards_queued_snapshots_and_outstanding_tokens() {
    let (mut c, mut r) = pair();
    detect(&mut c, 0, Weapon("m416", Hip));
    let old = c.begin(1).unwrap();
    r.clear();
    assert!(!c.complete(old, Weapon("akm", Hip), 2));
    assert_eq!(r.sample(90000), Gains::default());
    detect(&mut c, 90000, Weapon("akm", Hip));
    assert_eq!(r.sample(150000).x, 0.5);
}
#[test]
fn dropping_the_controller_fades_even_a_manual_override() {
    let (mut c, mut r) = pair();
    c.manual("m416", Hip, 0).unwrap();
    assert_eq!(r.sample(60000).x, 2.);
    drop(c);
    assert_eq!(r.sample(60001).x, 2.);
    assert_eq!(r.sample(160001), Gains::default());
}

#[test]
fn reader_expires_while_a_real_producer_is_parked() {
    use std::sync::mpsc::sync_channel;
    let (mut c, mut r) = pair();
    let (ready, start) = sync_channel(0);
    let (resume, wait) = sync_channel(0);
    let worker = std::thread::spawn(move || {
        detect(&mut c, 0, Weapon("m416", Hip));
        ready.send(()).unwrap();
        // Bound the wait so an accidental blocking reader fails instead of hanging CI.
        wait.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        c
    });
    start.recv().unwrap();
    assert_eq!(r.sample(60000).x, 2.);
    for i in 61..2600 {
        assert!(r.sample(i * 1000).x >= 1.);
    }
    assert_eq!(r.sample(2_600_000), Gains::default());
    resume.send(()).unwrap();
    let mut c = worker.join().unwrap();
    detect(&mut c, 2_601_000, Weapon("akm", Hip));
    assert_eq!(r.sample(2_661_000).x, 0.5);
}

fn live() -> (weapon_runtime::Manual, Reader) {
    let mut profile =
        config_schema::Profile::parse(include_str!("../../../examples/training.json")).unwrap();
    profile.package = PACKAGE.into();
    let mut data = cfg();
    data["hotkeys"] = json!({"next":66,"previous":65,"reset":67,"ads":273});
    weapon_runtime::Manual::new(&profile, &data.to_string(), 0).unwrap()
}
#[test]
fn physical_switch_supersedes_capture_and_manual_wins() {
    let (mut m, mut r) = live();
    assert!(m.select("@start", 0));
    let (_, token, ms) = m.vision_state(0);
    assert_eq!(ms, 180);
    assert!(!m.observe(token, "akm", 1, 180000));
    assert!(m.observe(token, "m416", 5, 190000));
    assert!(!m.observe(token, "akm", 0, 195000));
    assert_eq!(r.sample(260000).x, 2.);
    let old = m.vision_state(260000).1;
    m.edge(2, true, 270000);
    assert!(!m.observe(old, "akm", 0, 280000));
    assert_eq!(r.sample(380000).x, 1.);
    let current = m.vision_state(380000).1;
    assert!(m.observe(current, "akm", 5, 460000));
    assert_eq!(r.sample(530000).x, 0.5);
    let old = m.vision_state(530000).1;
    m.edge(66, true, 530000);
    let id = m.status().0.to_owned();
    assert!(m.select("@start", 540000));
    assert!(!m.vision_state(540000).0);
    assert!(!m.observe(old, "m416", 0, 750000));
    assert!(m.select("@stop", 780000));
    assert_eq!(m.status().0, id);
    assert!(m.select("@auto", 800000));
    assert!(m.vision_state(800000).0);
    m.edge(67, true, 810000);
    assert!(!m.vision_state(810000).0);
    assert_eq!(m.status().0, "");
}

#[test]
fn ads_does_not_extend_capture_ttl_and_revocation_fades() {
    let (mut m, mut r) = live();
    assert!(m.select("@auto", 0));
    let token = m.vision_state(0).1;
    assert!(m.observe(token, "m416", 10, 200000));
    assert_eq!(r.sample(270000).x, 2.);
    m.edge(273, true, 2520000);
    assert_eq!(r.sample(2600000).y, 1.5);
    assert!((r.sample(2740000).y - 1.25).abs() < 0.00001);
    assert_eq!(r.sample(2790000), Gains::default());
    m.expire(2790000);
    assert_eq!(m.status().0, "");
    let token = m.vision_state(2800000).1;
    assert!(!m.observe(token, "m416", 2500, 5500000));
    assert!(m.observe(token, "m416", 1, 5500000));
    assert_eq!(r.sample(5580000).y, 1.5);
    assert!(m.select("@stop", 5600000));
    assert_eq!(r.sample(5650000).y, 1.25);
    assert_eq!(r.sample(5700000), Gains::default());
}

#[test]
fn wheel_reload_and_ads_invalidate_inflight_results() {
    let (mut m, _reader) = live();
    m.select("@auto", 0);
    for (i, key) in [
        input_types::WHEEL_UP,
        input_types::WHEEL_DOWN,
        19,
        273,
        2,
        3,
        4,
        5,
        6,
    ]
    .into_iter()
    .enumerate()
    {
        let t = (i as u64 + 1) * 500000;
        let old = m.vision_state(t).1;
        m.edge(key, true, t);
        m.edge(key, false, t + 100);
        let (_, rev, wait) = m.vision_state(t + 100);
        assert_ne!(old, rev);
        assert_eq!(wait, 180);
        assert!(!m.observe(old, "akm", 0, t + 210000));
        assert!(m.observe(rev, "akm", 10, t + 211000));
    }
}
