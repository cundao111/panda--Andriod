//! Deterministic held-out distortions, open-set rejects and wall-clock latency.
mod support;
use std::{hint::black_box, time::Instant};
use support::*;
use weapon_vision::{Frame, WeaponRecognizer};

fn test_image(id: usize, seed: usize) -> (Vec<u8>, usize, usize) {
    let (w, h) = [(96, 36), (128, 48), (160, 60), (192, 72), (256, 96)][seed % 5];
    let mut rng = (seed * 31 + id * 661 + 1987) as u32;
    let mut noise = || {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (rng >> 27) as i32 - 16
    };
    let dx = ((seed / 5) % 5) as i32 - 2;
    let dy = ((seed / 25) % 5) as i32 - 2;
    let scale = [0.98, 1., 1.02][(seed / 125) % 3];
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let px = ((x as f32 + 0.5) * 128. / w as f32 - 64.) / scale + 64. - dx as f32;
            let py = ((y as f32 + 0.5) * 48. / h as f32 - 24.) / scale + 24. - dy as f32;
            let bg = 18 + ((seed * 11) % 58) as i32 + ((x + y) % 17) as i32;
            let value = if glyph(id, px.floor() as i32, py.floor() as i32) {
                185 + (seed % 45) as i32
            } else {
                bg
            };
            data.push((value + noise()).clamp(0, 255) as u8);
        }
    }
    (data, w, h)
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--demo") {
        demo(std::env::args().nth(2).expect("new output directory")).unwrap();
        return;
    }
    let n = std::env::args()
        .nth(1)
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(5000);
    assert!((100..=100000).contains(&n));
    hud_replay(n, false);
    hud_replay(n, true);
    let align = std::env::args().nth(2).as_deref() == Some("--aligned");
    let settings = config_schema::weapon::Vision {
        align_icons: align,
        ..Default::default()
    };
    let bank = |count: usize| {
        let mut r = weapon_vision::Recognizer::new(settings.clone()).unwrap();
        for i in 0..count {
            r.add(class(i % 8), frame(&clean(i % 8))).unwrap()
        }
        r
    };
    let bank8 = bank(8);
    let (mut correct, mut wrong, mut rejected, mut false_positives) = (0, 0, 0, 0);
    for id in 0..8 {
        let expected = class(id);
        let mut hits = 0;
        for seed in 0..375 {
            let (data, w, h) = test_image(id, seed);
            let d = bank8.recognize(Frame::gray(&data, w, h, w).unwrap());
            match d.label {
                Some(l) if *l == expected => {
                    correct += 1;
                    hits += 1;
                }
                Some(_) => wrong += 1,
                None => rejected += 1,
            }
        }
        println!("fixture_{id}: correct={hits}/375");
    }
    for seed in 0..1500 {
        let id = if seed < 500 { 8 + seed % 4 } else { seed % 8 };
        let (mut data, w, h) = test_image(id, seed);
        if (500..1000).contains(&seed) {
            for row in data.chunks_mut(w) {
                row[w / 3..2 * w / 3].fill(35)
            }
        } else if seed >= 1000 {
            for v in &mut data {
                *v = 110 + *v / 12
            }
        }
        if bank8
            .recognize(Frame::gray(&data, w, h, w).unwrap())
            .label
            .is_some()
        {
            false_positives += 1
        }
    }
    println!("synthetic known=3000 correct={correct} wrong={wrong} rejected={rejected}; negatives=1500 accepted={false_positives}");
    // More demanding open-set check: remove the matching class entirely.
    let mut unseen = 0;
    for hidden in 0..8 {
        let mut r = weapon_vision::Recognizer::new(settings.clone()).unwrap();
        for i in 0..8 {
            if i != hidden {
                r.add(class(i), frame(&clean(i))).unwrap()
            }
        }
        let mut selected = 0;
        for seed in 0..375 {
            let (data, w, h) = test_image(hidden, seed);
            if r.recognize(Frame::gray(&data, w, h, w).unwrap())
                .label
                .is_some()
            {
                selected += 1
            }
        }
        println!("withheld_{hidden}: accepted={selected}/375");
        unseen += selected;
    }
    println!("withheld negatives=3000 accepted={unseen}");
    // A second rendered set, with noninteger offsets, softer edges and new sizes.
    let (mut hit, mut miss, mut bad) = (0, 0, 0);
    for id in 0..8 {
        let expected = class(id);
        for seed in 0..100 {
            let (w, h) = [(104, 39), (136, 51), (184, 69), (232, 87)][seed % 4];
            let mut data = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let dx = (seed % 9) as f32 * 0.42 - 1.68;
                    let dy = (seed / 9) as f32 * 0.31 - 1.7;
                    let mut fill = 0;
                    for (u, v) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let px = (x as f32 + u) * 128. / w as f32 + dx;
                        let py = (y as f32 + v) * 48. / h as f32 + dy;
                        fill += usize::from(glyph(id, px.floor() as i32, py.floor() as i32));
                    }
                    let bg = 28 + ((x * 55 / w + y * 35 / h + seed) % 90);
                    data.push(((bg * (4 - fill) + fill * 222) / 4) as u8);
                }
            }
            match bank8.recognize(Frame::gray(&data, w, h, w).unwrap()).label {
                Some(l) if *l == expected => hit += 1,
                None => miss += 1,
                _ => bad += 1,
            }
        }
    }
    println!("soft-edge holdout=800 correct={hit} wrong={bad} rejected={miss}");
    assert_eq!(bad, 0);
    assert!(hit >= 760);
    for count in [8, 32, 128, 256] {
        let r = bank(count);
        let sample = clean(5);
        let img = frame(&sample);
        let mut times = Vec::with_capacity(n);
        let runs = if count <= 32 { n } else { (n / 5).max(100) };
        for i in 0..runs + 50 {
            let start = Instant::now();
            let d = black_box(r.recognize(black_box(img)));
            let dt = start.elapsed().as_nanos();
            assert!(d.label.is_some());
            if i >= 50 {
                times.push(dt)
            }
        }
        times.sort_unstable();
        println!(
            "templates={count} n={runs} p50={}ns p95={}ns p99={}ns max={}ns",
            times[runs / 2],
            times[runs * 95 / 100],
            times[runs * 99 / 100],
            times[runs - 1]
        );
    }
    assert_eq!(
        wrong + false_positives + unseen,
        0,
        "false acceptance on deterministic fixtures"
    );
    assert!(correct >= 2850, "known fixture recall below 95%");
}

fn demo(dir: String) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    use std::{fs, path::Path};
    let root = Path::new(&dir);
    fs::create_dir(root)?;
    let save =
        |name: &str, bytes: &[u8], w: usize, h: usize| -> Result<(), Box<dyn std::error::Error>> {
            let mut enc = png::Encoder::new(fs::File::create(root.join(name))?, w as u32, h as u32);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()?.write_image_data(bytes)?;
            Ok(())
        };
    let mut cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../examples/weapons/profiles.json"))?;
    cfg["package"] = json!("fixture.local");
    for i in 0..8 {
        let name = format!("template_{i}.png");
        save(&name, &clean(i), 128, 48)?;
        if i < 4 {
            cfg["weapons"][i]["name"] = json!(format!("Shape {i}"));
            cfg["weapons"][i]["id"] = json!(format!("fixture_{i}"));
            cfg["weapons"][i]["templates"] = json!([name]);
        }
    }
    let roi = |i| json!({"x":0.0,"y":i as f32/4.0,"width":1.0,"height":0.25});
    cfg["hud"] =
        json!({"primary":roi(0),"secondary":roi(1),"active_marker":roi(2),"ads_marker":roi(3)});
    cfg["vision"] = json!({"states":{"primary":["template_4.png"],"secondary":["template_5.png"],"hip":["template_6.png"],"ads":["template_7.png"]}});
    fs::write(root.join("config.json"), serde_json::to_vec_pretty(&cfg)?)?;
    let mut tests = vec![];
    for i in 0..4 {
        let (v, w, h) = test_image(i, 62 + i);
        let name = format!("held_{i}.png");
        save(&name, &v, w, h)?;
        tests.push(json!({"file":name,"expected":format!("fixture_{i}")}));
    }
    for (i, marker) in [clean(4), clean(5), vec![19; 128 * 48]]
        .into_iter()
        .enumerate()
    {
        let file = format!("hud_{i}.png");
        save(
            &file,
            &[clean(0), clean(1), marker, clean(7)].concat(),
            128,
            192,
        )?;
        tests.push(json!({"file":file,"hud":true,"expected":(i<2).then(||format!("fixture_{i}"))}));
    }
    fs::write(root.join("cases.json"), serde_json::to_vec_pretty(&tests)?)?;
    Ok(())
}

/// Synthetic ImageReader-like layout. Both guns remain visible even when the
/// independent slot marker is obscured. Row padding must never enter the ROI.
fn hud_replay(runs: usize, gold: bool) {
    use config_schema::weapon::{HudLayout, Roi};
    use weapon_vision::{Label, HEIGHT, WIDTH};
    let (w, h) = (1920, 864);
    let pitch = w * 4 + 64;
    let mut surface = vec![0x55; pitch * h];
    let regions = [(870, 672), (1050, 672), (960, 752)];
    let roi = |(x, y): (usize, usize)| Roi {
        x: x as f32 / w as f32,
        y: y as f32 / h as f32,
        width: WIDTH as f32 / w as f32,
        height: HEIGHT as f32 / h as f32,
    };
    let layout = HudLayout {
        primary: roi(regions[0]),
        secondary: roi(regions[1]),
        active_marker: Some(if gold {
            Roi {
                x: 864. / w as f32,
                y: 650. / h as f32,
                width: 320. / w as f32,
                height: 12. / h as f32,
            }
        } else {
            roi(regions[2])
        }),
        ads_marker: None,
    };
    let mut r = if gold {
        let mut r = weapon_vision::Recognizer::new(config_schema::weapon::Vision {
            align_icons: true,
            gold_strip: true,
            ..Default::default()
        })
        .unwrap();
        for i in 0..32 {
            r.add(class(i % 8), frame(&clean(i % 8))).unwrap()
        }
        r
    } else {
        bank(32)
    };
    let stripe = |side: usize| {
        let mut strip = vec![50; 320 * 12 * 4];
        for x in 0..320 {
            if x / 160 == side {
                let i = 4 * (320 * 4 + x);
                strip[i..i + 4].copy_from_slice(&[238, 202, 62, 255]);
            }
        }
        strip
    };
    let borders = [stripe(0), stripe(1), stripe(2)];
    let markers = [clean(5), clean(7), vec![33; WIDTH * HEIGHT]];
    if gold {
        for (n, label) in [Label::Primary, Label::Secondary].into_iter().enumerate() {
            r.add(label, Frame::rgba(&borders[n], 320, 12, 320 * 4).unwrap())
                .unwrap();
        }
    } else {
        r.add(Label::Primary, frame(&markers[0])).unwrap();
        r.add(Label::Secondary, frame(&markers[1])).unwrap();
    }
    r.check_calibration().unwrap();
    let paint = |surface: &mut [u8], (x, y): (usize, usize), img: &[u8]| {
        for (dy, line) in img.as_chunks::<WIDTH>().0.iter().enumerate() {
            let at = (y + dy) * pitch + 4 * x;
            for (rgba, &v) in surface[at..at + 4 * WIDTH]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(line)
            {
                rgba.copy_from_slice(&[v, v, v, 255]);
            }
        }
    };
    paint(&mut surface, regions[0], &clean(0));
    paint(&mut surface, regions[1], &clean(1));
    let mut times = Vec::with_capacity(runs);
    let expected = [Some(class(0)), Some(class(1)), None];
    for i in 0..runs {
        let index = i % 3;
        if gold {
            for (y, line) in borders[index].as_chunks::<1280>().0.iter().enumerate() {
                let start = (650 + y) * pitch + 864 * 4;
                surface[start..start + 1280].copy_from_slice(line);
            }
        } else {
            paint(&mut surface, regions[2], &markers[index]);
        }
        let start = Instant::now();
        let f = Frame::rgba(black_box(&surface), w, h, pitch).unwrap();
        let result = black_box(r.hud(f, &layout));
        times.push(start.elapsed().as_nanos());
        assert_eq!(result.held.label, expected[index].as_ref());
    }
    times.sort_unstable();
    println!("hud_replay gold={gold} rgba=1920x864 stride={pitch} icons=32 markers=2 frames={runs} unknown={} wrong=0 p50={}ns p99={}ns max={}ns",runs/3,times[runs/2],times[runs*99/100],times[runs-1]);
}
