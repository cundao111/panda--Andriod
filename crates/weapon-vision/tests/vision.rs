#[path = "../examples/support/mod.rs"]
mod support;
use config_schema::weapon::{HudLayout, Roi};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use support::*;
use weapon_vision::*;

#[test]
fn rejects_blank_clipped_low_contrast_and_single_spot() {
    let r = bank(4);
    for data in [
        vec![0; WIDTH * HEIGHT],
        vec![255; WIDTH * HEIGHT],
        clean(2).into_iter().map(|v| v / 10 + 100).collect(),
        {
            let mut v = vec![0; WIDTH * HEIGHT];
            v[500] = 255;
            v
        },
        {
            let mut data = clean(1);
            for row in data.chunks_mut(WIDTH) {
                row[..70].fill(0)
            }
            data
        },
    ] {
        assert_eq!(r.recognize(frame(&data)).label, None)
    }
}

#[test]
fn separate_classes_must_win_but_same_class_variants_do_not_compete() {
    let mut r = bank(2);
    let image = clean(0);
    r.add(class(0), frame(&image)).unwrap();
    let d = r.recognize(frame(&image));
    assert_eq!(d.label, Some(&class(0)));
    assert!(d.score >= 0.999 && d.runner_up < 0.94);
    let mut near = image.clone();
    for y in 20..23 {
        near[y * WIDTH + 55..y * WIDTH + 60].fill(25)
    }
    r.add(class(7), frame(&near)).unwrap();
    let d = r.recognize(frame(&image));
    assert_eq!(d.rejection, Some(Reject::Ambiguous));
    assert_eq!(d.label, None);
}

#[test]
fn crop_checked_and_padded_rgba_matches() {
    let data = clean(5);
    let stride = (WIDTH * 2) * 4 + 37;
    let mut padded = vec![0; HEIGHT * stride];
    for (index, gray) in data.into_iter().enumerate() {
        let i = index / WIDTH * stride + (WIDTH + index % WIDTH) * 4;
        padded[i..i + 4].copy_from_slice(&[gray, gray, gray, 255]);
    }
    let f = Frame::rgba(&padded, WIDTH * 2, HEIGHT, stride).unwrap();
    let right = Roi {
        x: 0.5,
        y: 0.,
        width: 0.5,
        height: 1.,
    };
    assert_eq!(
        bank(8).recognize(f.crop(right).unwrap()).label,
        Some(&class(5))
    );
    for x in [-0.1, 0.51, f32::NAN, f32::INFINITY] {
        assert!(f.crop(Roi { x, ..right }).is_none())
    }
    assert!(f
        .crop(Roi {
            width: 0.001,
            ..right
        })
        .is_none());
    assert!(Frame::gray(&padded, 128, 3, usize::MAX).is_none());
    assert!(Frame::rgba(&padded, 128, 3, 128).is_none());
    assert!(Frame::gray(&[], usize::MAX, 2, 2).is_none());
}

#[test]
fn both_slots_present_must_have_independent_marker() {
    let mut r = bank(4);
    let roi = |i| Roi {
        x: 0.,
        y: i as f32 / 4.,
        width: 1.,
        height: 0.25,
    };
    let layout = HudLayout {
        primary: roi(0),
        secondary: roi(1),
        active_marker: Some(roi(2)),
        ads_marker: Some(roi(3)),
    };
    let mut bytes = [clean(1), clean(2), clean(4), clean(6)].concat();
    fn full(b: &[u8]) -> Frame<'_> {
        Frame::gray(b, WIDTH, HEIGHT * 4, WIDTH).unwrap()
    }
    assert_eq!(r.hud(full(&bytes), &layout).held.label, None);
    r.add(Label::Primary, frame(&clean(4))).unwrap();
    assert_eq!(r.hud(full(&bytes), &layout).held.label, None);
    r.add(Label::Secondary, frame(&clean(5))).unwrap();
    r.add(Label::Hip, frame(&clean(7))).unwrap();
    r.add(Label::Ads, frame(&clean(6))).unwrap();
    let h = r.hud(full(&bytes), &layout);
    assert_eq!(h.held.label, Some(&class(1)));
    assert_eq!(h.aim.unwrap().label, Some(&Label::Ads));
    let size = WIDTH * HEIGHT;
    bytes[2 * size..3 * size].copy_from_slice(&clean(5));
    assert_eq!(r.hud(full(&bytes), &layout).held.label, Some(&class(2)));
    bytes[2 * size..3 * size].fill(80);
    assert_eq!(r.hud(full(&bytes), &layout).held.label, None);
}

#[test]
fn empty_throwable_and_unknown_are_not_weapon_ids() {
    let mut r = bank(3);
    for (label, id) in [(Label::Empty, 9), (Label::Throwable, 8)] {
        let img = clean(id);
        r.add(label.clone(), frame(&img)).unwrap();
        assert_eq!(r.recognize(frame(&img)).label, Some(&label));
    }
    assert_eq!(r.recognize(frame(&clean(11))).label, None);
}
#[test]
fn png_loader_checks_paths_alpha_and_keeps_previous_bank_on_failure() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("flow-vision-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut png = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png, WIDTH as u32, HEIGHT as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        let rgba: Vec<_> = clean(1)
            .into_iter()
            .flat_map(|v| [255, 255, 255, v])
            .collect();
        writer.write_image_data(&rgba).unwrap();
    }
    fs::write(dir.join("valid.png"), &png).unwrap();
    fs::write(dir.join("bad.png"), &png[..24]).unwrap();
    let mut cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../examples/weapons/profiles.json")).unwrap();
    let pkg = cfg["package"].as_str().unwrap().to_owned();
    cfg["weapons"][0]["templates"] = serde_json::json!(["valid.png"]);
    let mut r = Recognizer::load(&cfg.to_string(), &pkg, &dir).unwrap();
    for path in ["bad.png", "missing.png", "../valid.png", "/valid.png"] {
        cfg["weapons"][0]["templates"] = serde_json::json!([path]);
        assert!(r.reload(&cfg.to_string(), &pkg, &dir).is_err());
        assert_eq!(
            r.recognize(frame(&clean(1))).label,
            Some(&Label::Weapon("m416".into()))
        );
    }
    fs::remove_dir_all(dir).unwrap()
}

#[test]
fn bounded_worker_drops_stale_images_and_obsolete_bank() {
    let mut w = Worker::spawn(bank(8)).unwrap();
    let img = |id| Arc::new(Image::gray(clean(id), WIDTH, HEIGHT).unwrap());
    let old = img(2);
    for _ in 0..10000 {
        w.submit(old.clone(), None);
    }
    w.replace(bank(3));
    assert!(w.poll().is_none());
    let latest = w.submit(img(1), None);
    let start = Instant::now();
    loop {
        if let Some(report) = w.poll() {
            assert_eq!(report.sequence, latest);
            assert_eq!(report.label, Some(class(1)));
            assert!(w.poll().is_none());
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::yield_now();
    }
    drop(w);
    assert_eq!(Arc::strong_count(&old), 1);
}
#[test]
fn thresholds_and_template_budget_are_enforced() {
    use config_schema::weapon::Vision;
    assert!(Recognizer::new(Vision {
        min_score: f32::NAN,
        ..Default::default()
    })
    .is_err());
    assert!(Recognizer::new(Vision {
        min_margin: 0.,
        ..Default::default()
    })
    .is_err());
    let mut r = bank(MAX_TEMPLATES);
    assert!(r.add(class(1), frame(&clean(1))).is_err());
}

#[test]
fn calibration_rejects_identical_slots_or_mislabeled_guns() {
    let mut r = bank(8);
    assert!(r.check_calibration().is_err());
    r.add(Label::Primary, frame(&clean(4))).unwrap();
    r.add(Label::Secondary, frame(&clean(6))).unwrap();
    r.check_calibration().unwrap();
    r.add(Label::Secondary, frame(&clean(4))).unwrap();
    assert!(r.check_calibration().is_err());
    let mut r = bank(8);
    r.add(Label::Primary, frame(&clean(4))).unwrap();
    r.add(Label::Secondary, frame(&clean(6))).unwrap();
    r.add(class(1), frame(&clean(0))).unwrap();
    assert!(r.check_calibration().is_err());
}

#[test]
fn calibrated_gold_rejects_ambiguous_and_unlit_slots_and_handles_padding() {
    use config_schema::weapon::Vision;
    let mut bank = Recognizer::new(Vision {
        align_icons: true,
        gold_strip: true,
        ..Default::default()
    })
    .unwrap();
    let (w, h, stride) = (320, 96, 320 * 4 + 28);
    let area = |x: usize, y: usize, width: usize, height: usize| Roi {
        x: x as f32 / w as f32,
        y: y as f32 / h as f32,
        width: width as f32 / w as f32,
        height: height as f32 / h as f32,
    };
    let marker = area(16, 6, 288, 10);
    let layout = HudLayout {
        primary: area(24, 24, 128, 48),
        secondary: area(168, 24, 128, 48),
        active_marker: Some(marker),
        ads_marker: None,
    };
    let image = |mask: usize| {
        let mut buf = vec![30u8; stride * h];
        for side in 0..2 {
            if mask & (1 << side) != 0 {
                for x in 24 + 144 * side..152 + 144 * side {
                    let i = 10 * stride + x * 4;
                    buf[i..i + 4].copy_from_slice(&[245, 206, 35, 255]);
                }
            }
            for (i, v) in clean(side).into_iter().enumerate() {
                let j = (24 + i / WIDTH) * stride + 4 * (24 + 144 * side + i % WIDTH);
                buf[j..j + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        buf
    };
    for i in 0..2 {
        let buf = image(1 << i);
        let f = Frame::rgba(&buf, w, h, stride).unwrap();
        bank.add(
            if i == 0 {
                Label::Primary
            } else {
                Label::Secondary
            },
            f.crop(marker).unwrap(),
        )
        .unwrap();
        bank.add(class(i), frame(&clean(i))).unwrap();
    }
    bank.check_calibration().unwrap();
    for (mask, id) in ["", "fixture_0", "fixture_1", ""].into_iter().enumerate() {
        let buf = image(mask);
        let f = Frame::rgba(&buf, w, h, stride).unwrap();
        let p = bank.probe(f, &layout, id);
        assert_eq!(p.correct, 25, "mask={mask}, {p:?}");
        assert_eq!(p.no_slot, if id.is_empty() { 25 } else { 0 });
        if mask == 1 {
            assert_eq!(bank.probe(f, &layout, "fixture_1").wrong, 25);
            assert!(bank.add(Label::Secondary, f.crop(marker).unwrap()).is_err());
        }
    }
}

#[test]
fn builtin_opt_in_package_scope_and_empty_personal_bank() {
    let mut cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../examples/weapons/profiles.json")).unwrap();
    let package = "com.tencent.tmgp.pubgmhd";
    let load =
        |c: &serde_json::Value, p| Recognizer::load(&c.to_string(), p, std::path::Path::new("."));
    assert!(load(&cfg, package).is_err());
    cfg["vision"] = serde_json::json!({"builtin":true});
    let mut r = load(&cfg, package).unwrap();
    assert_eq!(r.template_count(), 0);
    // No icon class may be used as a substitute for an active-slot marker.
    assert!(r.check_calibration().is_err());
    let mut other = cfg.clone();
    other["package"] = "app.other".into();
    assert!(load(&other, "app.other").is_err());
    for item in cfg["weapons"].as_array_mut().unwrap() {
        item["enabled"] = false.into();
    }
    assert!(r
        .reload(&cfg.to_string(), package, std::path::Path::new("."))
        .is_err());
    assert_eq!(
        r.recognize(frame(&[0; HEIGHT * WIDTH])).rejection,
        Some(Reject::InsufficientDetail)
    );
}

#[test]
fn builtin_rejects_noise_flat_fields_and_broken_components() {
    let r = Recognizer::new(config_schema::weapon::Vision {
        builtin: true,
        ..Default::default()
    })
    .unwrap();
    let mut state = 83495231u32;
    for n in 0..180 {
        let mut data = [0; HEIGHT * WIDTH];
        for (i, v) in data.iter_mut().enumerate() {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = i % WIDTH;
            let y = i / WIDTH;
            *v = match n % 6 {
                0 => (state >> 24) as u8,
                1 => 100 + (state % 28) as u8,
                2 => {
                    if x % 4 == 0 && y % 3 == 0 {
                        210
                    } else {
                        20
                    }
                }
                3 => {
                    if x > 18 && x < 100 && (14..26).contains(&y) {
                        220
                    } else {
                        30
                    }
                }
                4 => {
                    if (x as i32 - 60).pow(2) + (y as i32 - 24).pow(2) < 320 {
                        255
                    } else {
                        0
                    }
                }
                _ => n as u8,
            }
        }
        assert!(r.recognize(frame(&data)).label.is_none());
    }
}
