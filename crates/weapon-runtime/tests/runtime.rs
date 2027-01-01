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
