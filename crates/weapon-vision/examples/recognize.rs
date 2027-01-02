//! PNG replay. Does not read a display, inject input or modify profiles.
use config_schema::weapon::WeaponConfig;
use std::{path::Path, time::Instant};
use weapon_vision::{Decision, Image, Recognizer, WeaponRecognizer};
fn show(field: &str, d: Decision<'_>) {
    println!(
        "  {field}: {:?} score={:.4} runner_up={:.4} reason={:?}",
        d.label, d.score, d.runner_up, d.rejection
    );
}
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() < 5 || !matches!(args[1].as_str(), "icon" | "hud" | "eval") {
        return Err("usage: recognize icon|hud|eval CONFIG.json TEMPLATE_ROOT IMAGE.png [...] or MANIFEST.json".into());
    }
    let json = std::fs::read_to_string(&args[2]).map_err(|e| e.to_string())?;
    let raw: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let package = raw["package"].as_str().ok_or("missing package")?;
    let cfg = WeaponConfig::parse(&json, package)?;
    let r = Recognizer::load(&json, package, Path::new(&args[3]))?;
    println!(
        "loaded {} custom templates, builtin={}",
        r.template_count(),
        cfg.vision.builtin
    );
    if args[1] == "eval" {
        if args.len() != 5 {
            return Err("expected one evaluation manifest".into());
        }
        return evaluate(&r, &cfg, Path::new(&args[4]));
    }
    for name in &args[4..] {
        let img = Image::open(name).map_err(|e| format!("{name}: {e}"))?;
        let frame = img.frame();
        let start = Instant::now();
        if args[1] == "hud" {
            let h = r.hud(frame, cfg.hud.as_ref().ok_or("missing hud configuration")?);
            println!(
                "{name} match_ms={:.4}",
                start.elapsed().as_secs_f64() * 1000.
            );
            show("slot", h.slot);
            show("held", h.held);
            if let Some(d) = h.aim {
                show("aim", d)
            }
        } else {
            let decision = r.recognize(frame);
            println!(
                "{name} match_ms={:.4}",
                start.elapsed().as_secs_f64() * 1000.
            );
            show("icon", decision);
        }
    }
    Ok(())
}

/// An explicit manifest separates evaluation samples from the template bank.
/// Null expected ID means any gun selection would be a false positive.
fn evaluate(r: &Recognizer, cfg: &WeaponConfig, manifest: &Path) -> Result<(), String> {
    use weapon_vision::Label;
    let bytes = std::fs::read(manifest).map_err(|e| e.to_string())?;
    let list: Vec<serde_json::Value> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if list.is_empty() {
        return Err("empty test manifest".into());
    }
    let (mut hits, mut wrong, mut missed, mut fp, mut neg) = (0, 0, 0, 0, 0);
    let mut times = Vec::with_capacity(list.len());
    for row in &list {
        let file = row["file"].as_str().ok_or("missing file")?;
        let expected = match row.get("expected") {
            Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(s))
                if cfg.weapons.iter().any(|w| {
                    w.enabled
                        && w.id == *s
                        && (!w.templates.is_empty()
                            || cfg.vision.builtin
                                && weapon_vision::catalog().any(|(id, _)| id == w.id))
                }) =>
            {
                Some(s.as_str())
            }
            _ => {
                return Err(format!(
                    "invalid expected ID or missing reference for {file}"
                ))
            }
        };
        let image = Image::open(manifest.parent().unwrap_or(Path::new(".")).join(file))
            .map_err(|e| format!("{file}: {e}"))?;
        let start = Instant::now();
        let d = match row.get("hud") {
            None | Some(serde_json::Value::Bool(false)) => r.recognize(image.frame()),
            Some(serde_json::Value::Bool(true)) => {
                r.hud(
                    image.frame(),
                    cfg.hud.as_ref().ok_or("missing hud configuration")?,
                )
                .held
            }
            _ => return Err("hud must be boolean".into()),
        };
        times.push(start.elapsed().as_nanos());
        let actual = match d.label {
            Some(Label::Weapon(id)) => Some(id.as_str()),
            _ => None,
        };
        match (expected, actual) {
            (None, None) => neg += 1,
            (None, Some(_)) => fp += 1,
            (Some(_), None) => missed += 1,
            (Some(x), Some(y)) if x == y => hits += 1,
            _ => wrong += 1,
        }
        if expected != actual {
            println!("{file}: expected={expected:?} actual={actual:?} score={:.4} runner_up={:.4} reject={:?}",d.score,d.runner_up,d.rejection)
        }
    }
    times.sort_unstable();
    println!("samples={} correct={hits} wrong={wrong} rejected_known={missed} safe_negative={neg} false_positive={fp} p99_ns={}",
        list.len(),times[(times.len()*99).div_ceil(100)-1]);
    if wrong + fp > 0 {
        return Err("incorrect gun selected".into());
    }
    Ok(())
}
