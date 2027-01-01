//! Read-only adapter for plaintext legacy JSON. No proprietary code or services.
//! Explicit key names take precedence over ambiguous numeric keyboard codes.
use super::*;
use serde_json::{json, Value as V};
type R<T> = Result<T, String>;
fn num(v: &V) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}
fn float(v: &V) -> Option<f32> {
    v.as_f64().map(|n| n as f32).filter(|n| n.is_finite())
}
fn list(v: &V) -> &[V] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn norm(v: &V) -> String {
    v.as_str()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '_', '-'], "")
}
const ABC: [u16; 26] = [
    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45,
    21, 44,
];
fn named(raw: &str) -> Option<u16> {
    let name = raw.trim().to_ascii_uppercase();
    let s = name.strip_prefix("KEYCODE_").unwrap_or(&name);
    if s.len() == 1 {
        let b = s.as_bytes()[0];
        if b.is_ascii_uppercase() {
            return Some(ABC[(b - b'A') as usize]);
        }
        if b.is_ascii_digit() {
            return Some(if b == b'0' { 11 } else { (b - b'0') as u16 + 1 });
        }
    }
    if let Some(f) = s.strip_prefix('F').and_then(|f| f.parse::<u16>().ok()) {
        if (1..=12).contains(&f) {
            return Some(if f < 11 { f + 58 } else { f + 76 });
        }
    }
    Some(match s {
        "ESC" | "ESCAPE" => 1,
        "TAB" => 15,
        "SPACE" | "空格" => 57,
        "ENTER" | "RETURN" => 28,
        "DEL" | "BACKSPACE" => 14,
        "CTRL" | "CTRL_LEFT" => 29,
        "CTRL_RIGHT" => 97,
        "SHIFT" | "SHIFT_LEFT" => 42,
        "SHIFT_RIGHT" => 54,
        "ALT" | "ALT_LEFT" => 56,
        "ALT_RIGHT" => 100,
        "GRAVE" | "~" | "`" => 41,
        "DPAD_UP" | "UP" => 103,
        "DPAD_DOWN" | "DOWN" => 108,
        "DPAD_LEFT" | "LEFT" => 105,
        "DPAD_RIGHT" | "RIGHT" => 106,
        "MOUSE_LEFT" | "MOUSE_LEFT_BUTTON" | "LMB" | "鼠标左键" => 272,
        "MOUSE_RIGHT" | "MOUSE_RIGHT_BUTTON" | "RMB" | "鼠标右键" => 273,
        "MOUSE_MIDDLE" | "MMB" => 274,
        "WHEEL_UP" => 768,
        "WHEEL_DOWN" => 769,
        "BUTTON_A" => 304,
        "BUTTON_B" => 305,
        "BUTTON_X" => 307,
        "BUTTON_Y" => 308,
        "BUTTON_L1" => 310,
        "BUTTON_R1" => 311,
        "BUTTON_L2" => 312,
        "BUTTON_R2" => 313,
        "BUTTON_THUMBL" => 317,
        "BUTTON_THUMBR" => 318,
        "BUTTON_START" => 315,
        "BUTTON_SELECT" => 314,
        _ => return None,
    })
}
fn code(v: &V, scan: bool) -> R<u16> {
    if let Some(k) = v
        .as_str()
        .filter(|s| s.parse::<u16>().is_err())
        .and_then(named)
    {
        return Ok(k);
    }
    let n = num(v).ok_or("缺少键码")?;
    if scan || matches!(n,272..=279|304..=318|544..=547|768..=771) {
        return u16::try_from(n)
            .ok()
            .filter(|k| key(*k))
            .ok_or("无效扫描码".into());
    }
    Ok(match n {
        7 => 11,
        8..=16 => n as u16 - 6,
        19 => 103,
        20 => 108,
        21 => 105,
        22 => 106,
        29..=54 => ABC[(n - 29) as usize],
        55 => 51,
        56 => 52,
        57 => 56,
        58 => 100,
        59 => 42,
        60 => 54,
        61 => 15,
        62 => 57,
        66 => 28,
        67 => 14,
        68 => 41,
        69 => 12,
        70 => 13,
        71 => 26,
        72 => 27,
        73 => 43,
        74 => 39,
        75 => 40,
        76 => 53,
        92 => 104,
        93 => 109,
        96 => 304,
        97 => 305,
        99 => 307,
        100 => 308,
        102..=105 => n as u16 + 208,
        106 => 317,
        107 => 318,
        108 => 315,
        109 => 314,
        111 => 1,
        112 => 111,
        113 => 29,
        114 => 97,
        115 => 58,
        122 => 102,
        123 => 107,
        124 => 110,
        131..=140 => n as u16 - 72,
        141 => 87,
        142 => 88,
        _ => return Err(format!("未知 Android 键码 {n}，可改选 Linux 扫描码")),
    })
}
#[derive(Clone, Copy)]
struct Source {
    w: u32,
    h: u32,
    scan: bool,
}
impl Source {
    fn point(&self, v: &V) -> R<Point> {
        let x = float(&v["x"])
            .or_else(|| float(&v[0]))
            .ok_or("缺少横坐标")?;
        let y = float(&v["y"])
            .or_else(|| float(&v[1]))
            .ok_or("缺少纵坐标")?;
        let p = if x > 1. || y > 1. {
            Point::new(x / self.w as f32, y / self.h as f32)
        } else {
            Point::new(x, y)
        };
        if !p.valid() {
            return Err("坐标越界，请检查原始分辨率".into());
        }
        Ok(p)
    }
    fn commands(&self, cmds: &[V]) -> R<Action> {
        if cmds.len() > STEPS {
            return Err("宏指令超过上限".into());
        }
        let mut steps = Vec::new();
        let mut repeat = false;
        for cmd in cmds {
            let text = norm(&cmd["command"]);
            let op = if !text.is_empty() {
                text.as_str()
            } else {
                [
                    "",
                    "size",
                    "click",
                    "multiclick",
                    "slide",
                    "delay",
                    "longpress",
                    "multipress",
                    "release",
                    "entershootingmode",
                    "exitshootingmode",
                    "loop",
                    "endloop",
                    "key",
                    "keydown",
                    "keyup",
                    "keyrestore",
                ]
                .get(num(&cmd["type"]).unwrap_or(0) as usize)
                .copied()
                .unwrap_or("")
            };
            let time = num(&cmd["time"]).unwrap_or(0);
            let ms = |default| -> R<u32> {
                if time == 0 {
                    Ok(default)
                } else {
                    u32::try_from(time)
                        .ok()
                        .filter(|t| duration(*t))
                        .ok_or("时长越界".into())
                }
            };
            let pts = list(&cmd["points"]);
            match op {
                "size" => continue,
                "click" | "multiclick" | "longpress" | "multipress" => {
                    if !(1..=CONTACTS).contains(&pts.len()) {
                        return Err("点击缺少有效触点".into());
                    }
                    for (i, p) in pts.iter().enumerate() {
                        steps.push(Step::Down {
                            finger: i as u8,
                            at: self.point(p)?,
                        });
                    }
                    steps.push(if time == -1 {
                        Step::Release
                    } else {
                        Step::Wait {
                            ms: ms(if op.ends_with("press") { 500 } else { 45 })?,
                        }
                    });
                    for i in (0..pts.len()).rev() {
                        steps.push(Step::Up { finger: i as u8 })
                    }
                }
                "slide" if pts.len() == 2 => {
                    steps.push(Step::Down {
                        finger: 0,
                        at: self.point(&pts[0])?,
                    });
                    if let Some(hold) = num(&cmd["time2"]).filter(|n| *n > 0) {
                        steps.push(Step::Wait {
                            ms: u32::try_from(hold).map_err(|_| "停留时间越界")?,
                        })
                    }
                    steps.push(Step::Slide {
                        finger: 0,
                        to: self.point(&pts[1])?,
                        ms: ms(150)?,
                    });
                    steps.push(Step::Up { finger: 0 });
                }
                "delay" => steps.push(Step::Wait { ms: ms(1)? }),
                "release" => steps.push(Step::Release),
                "entershootingmode" | "exitshootingmode" => steps.push(Step::Mode {
                    locked: op == "entershootingmode",
                }),
                "loop" => {
                    let count = num(&cmd["args"]).unwrap_or(time);
                    if count == -1 && steps.is_empty() && !repeat {
                        repeat = true
                    } else {
                        steps.push(Step::Loop {
                            count: u16::try_from(count).map_err(|_| "循环次数无效")?,
                        })
                    }
                }
                "endloop" if repeat && std::ptr::eq(cmd, cmds.last().unwrap()) => (),
                "endloop" => steps.push(Step::EndLoop),
                "key" | "keydown" | "keyup" => {
                    let key = code(&cmd["args"], self.scan)?;
                    if op != "keyup" {
                        steps.push(Step::KeyDown { key })
                    }
                    if op == "key" {
                        steps.push(Step::Wait { ms: ms(45)? })
                    }
                    if op != "keydown" {
                        steps.push(Step::KeyUp { key })
                    }
                }
                "keyrestore" => steps.push(Step::Restore),
                _ => return Err(format!("未识别的宏指令 {op}")),
            }
        }
        if repeat
            && !cmds
                .last()
                .is_some_and(|s| norm(&s["command"]) == "endloop" || num(&s["type"]) == Some(12))
        {
            return Err("按住循环缺少结束指令".into());
        }
        Ok(Action::Macro { steps, repeat })
    }
    fn binding(&self, b: &V, mode: &V, root: &V, notes: &mut Vec<String>) -> R<Binding> {
        let pos = list(&b["keyPosList"]);
        let path = list(&b["path"]);
        let cmds = list(&b["commands"]);
        let mut kind = norm(&b["specialClass"]);
        if kind.is_empty() && num(&b["type"]).is_none() {
            kind = norm(&b["type"])
        }
        if let Some((_, suffix)) = kind.rsplit_once('.') {
            kind = suffix.to_string()
        }
        let mut k = if kind == "compass" || kind == "wasd" {
            17
        } else if kind == "fire" && num(&b["keyCode"]).unwrap_or(0) == 0 {
            272
        } else if kind.starts_with("joystick") && num(&b["keyCode"]).unwrap_or(0) == 0 {
            if kind == "joystickright" {
                318
            } else {
                317
            }
        } else if let Some(v) = b["keyName"].as_str().and_then(named) {
            v
        } else if !b["scanCode"].is_null() {
            code(&b["scanCode"], true)?
        } else {
            code(&b["keyCode"], self.scan)?
        };
        let mut modifiers = vec![];
        let m = if b["modifier"].is_null() {
            &b["keyCodeModifier"]
        } else {
            &b["modifier"]
        };
        if !m.is_null() && !matches!(num(m), Some(0 | -1)) {
            modifiers.push(code(m, self.scan)?)
        }
        let at = if let Some(p) = pos.first() {
            self.point(p)?
        } else if !cmds.is_empty() && b["x"].is_null() {
            cmds.iter()
                .find_map(|s| list(&s["points"]).first())
                .map(|v| self.point(v))
                .transpose()?
                .unwrap_or(Point::new(0.5, 0.5))
        } else {
            self.point(b)?
        };
        let r = float(&b["radiusRatio"]).filter(|r| *r > 0.).unwrap_or(0.12);
        let total = num(&b["totalTime"])
            .and_then(|n| u32::try_from(n).ok())
            .filter(|ms| duration(*ms));
        let operate = num(&b["operate"]).unwrap_or_default();
        let mut params = Options::default();
        let action = if !cmds.is_empty() {
            self.commands(cmds)?
        } else if !path.is_empty() {
            if path.len() > STEPS - 3 {
                return Err("轨迹点过多".into());
            }
            let mut steps = vec![Step::Down { finger: 0, at }];
            for p in path {
                let to = if let (Some(x), Some(y)) = (float(&p["offsetX"]), float(&p["offsetY"])) {
                    let (dx, dy) = if x.abs() > 1. || y.abs() > 1. {
                        (x / self.w as f32, y / self.h as f32)
                    } else {
                        (x, y)
                    };
                    Point::new(at.x + dx, at.y + dy)
                } else {
                    self.point(p)?
                };
                let ms = num(&p["delay"])
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|v| duration(*v))
                    .unwrap_or((total.unwrap_or(300) / path.len() as u32).max(1));
                steps.push(Step::Slide { finger: 0, to, ms })
            }
            if operate == 2 {
                steps.push(Step::Release)
            }
            steps.push(Step::Up { finger: 0 });
            Action::Macro {
                steps,
                repeat: operate == 1,
            }
        } else {
            match kind.as_str() {
                "sight" | "aim" => {
                    let region = &mode["sightArea"];
                    if let (Some(l), Some(t), Some(right), Some(d)) = (
                        float(&region["left"]),
                        float(&region["top"]),
                        float(&region["right"]),
                        float(&region["bottom"]),
                    ) {
                        if l >= 0.
                            && l < at.x
                            && at.x < right
                            && right <= 1.
                            && t >= 0.
                            && t < at.y
                            && at.y < d
                            && d <= 1.
                        {
                            params.bounds = Some([l, t, right, d]);
                        }
                    }
                    let sx = float(&mode["sensitivity"])
                        .filter(|s| *s > 0.)
                        .unwrap_or(1.);
                    Action::Sight {
                        sx,
                        sy: float(&mode["sensitivityY"])
                            .filter(|s| *s > 0.)
                            .unwrap_or(sx),
                        dead: 0.,
                        smooth: 0.,
                        accel: 0.,
                        idle: 150,
                        radius: r,
                    }
                }
                "fire" => Action::Fire { recoil: vec![] },
                "repeat" | "multiply" => Action::Repeat {
                    ms: 35,
                    interval: total.unwrap_or(55),
                },
                "hold" | "normal" | "key" | "普通键" => Action::Hold,
                "tap" | "click" | "longpress" => Action::Tap {
                    ms: total.unwrap_or(if kind == "longpress" { 500 } else { 45 }),
                },
                "cursor" => Action::Cursor,
                "compass" | "wasd" => {
                    k = 17;
                    Action::Pad {
                        keys: [17, 30, 31, 32],
                        radius: r,
                    }
                }
                "look" | "freelook" => Action::Look {
                    radius: r,
                    ring: operate == 1,
                },
                "joystick" | "joystickright" | "joystickleft" => {
                    let right = kind == "joystickright";
                    Action::Stick {
                        axis: u8::from(right),
                        radius: r,
                        dead: 0.12,
                        invert: root[if right {
                            "handleInvertYRight"
                        } else {
                            "handleInvertYLeft"
                        }]
                        .as_bool()
                        .unwrap_or(false),
                    }
                }
                "cast" | "smartcast" if pos.len() == 2 => {
                    params.direction = match operate {
                        0 => 2,
                        1 => 1,
                        2 => 3,
                        _ => 0,
                    };
                    Action::Cast {
                        radius: r,
                        cancel: 1,
                        target: self.point(&pos[1])?,
                    }
                }
                "bag" | "map" | "bagandmap" => Action::Menu,
                "offcar" => Action::ExitVehicle,
                "mousemove" => Action::Hero { radius: r },
                "order" if !pos.is_empty() && pos.len() <= 64 => Action::Order {
                    points: pos.iter().map(|v| self.point(v)).collect::<R<_>>()?,
                    ms: 45,
                    interval: 90,
                    all: true,
                },
                _ if kind.is_empty() && pos.len() <= 1 => {
                    notes.push(format!(
                        "键 {k} 的动作编号 {} 按普通按住预览，请核对",
                        b["type"]
                    ));
                    Action::Hold
                }
                _ => return Err(format!("未识别的动作 {kind}，位置数 {}", pos.len())),
            }
        };
        if ["args", "args2", "args3"]
            .iter()
            .any(|s| !b[*s].is_null() && num(&b[*s]) != Some(0) && b[*s].as_str() != Some(""))
        {
            notes.push(format!("键 {k} 的附加参数需手动核对"));
        }
        Ok(Binding {
            key: k,
            modifiers,
            at,
            action,
            params,
        })
    }
}
pub fn convert(data: &str, package: &str, scan: bool, w: u32, h: u32) -> R<V> {
    if data.len() > 2 * 1024 * 1024 {
        return Err("旧版配置超过 2 MiB".into());
    }
    let root: V = serde_json::from_str(data.trim_start_matches('\u{feff}'))
        .map_err(|_| "需要明文 JSON 配置")?;
    let mut notes = Vec::new();
    match root["pkgName"].as_str().or(root["packageName"].as_str()) {
        Some(other) if !other.is_empty() && other != package => {
            return Err(format!("包名不符，原配置属于 {other}"))
        }
        None | Some("") => notes.push(format!("源文件没有包名，将使用 {package}")),
        _ => (),
    }
    let dim = |s: &str, fallback: u32| {
        root[s]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(fallback)
    };
    let src = Source {
        w: dim("width", w),
        h: dim("height", h),
        scan,
    };
    let modes = if root["modeList"].is_array() {
        list(&root["modeList"])
    } else {
        std::slice::from_ref(&root)
    };
    if !(1..=64).contains(&modes.len()) {
        return Err("模式数量应为 1–64".into());
    }
    let cur = num(&root["currentMode"]).unwrap_or(0);
    let selected = modes
        .iter()
        .position(|v| num(&v["mode"]) == Some(cur))
        .unwrap_or(cur as usize);
    let mut active = 0;
    let mut layouts = vec![];
    let mut skipped = 0;
    for (i, m) in modes.iter().enumerate() {
        let name = m["modeName"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.chars().take(28).collect::<String>())
            .unwrap_or_else(|| format!("导入布局 {}", i + 1));
        let keys = list(&m["keyList"]);
        if keys.len() > MAX_BINDINGS {
            return Err(format!("{name} 超过 128 个绑定"));
        }
        let mut profile = Profile {
            version: 1,
            package: package.into(),
            width: src.w,
            height: src.h,
            rotation: 0,
            tuning: Tuning {
                quick_turn: root["handleQuickTurn"].as_bool().unwrap_or(false),
                ..Default::default()
            },
            bindings: vec![],
        };
        profile.validate()?;
        let mut pending = vec![];
        for (idx, b) in keys.iter().enumerate() {
            match src.binding(b, m, &root, &mut notes) {
                Ok(binding) => pending.push((idx, binding)),
                Err(reason) => {
                    skipped += 1;
                    notes.push(format!("{name} 第 {} 项跳过 · {reason}", idx + 1))
                }
            }
        }
        // Resolve macro references only after their destination bindings are known.
        pending.sort_by_key(|(_, b)| matches!(b.action, Action::Macro { .. }));
        for (idx, b) in pending {
            profile.bindings.push(b);
            if let Err(e) = profile.validate() {
                profile.bindings.pop();
                skipped += 1;
                notes.push(format!("{name} 第 {} 项跳过 · {e}", idx + 1));
            }
        }
        if profile.bindings.is_empty() {
            notes.push(format!("{name} 没有可转换的键位"));
            continue;
        }
        for s in [
            "switchModeKeycode",
            "hideLayoutKeycode",
            "scrollZoomKeycode",
            "cursorClickKeycode",
        ] {
            if root[s].is_null() || matches!(num(&root[s]), Some(0 | -1)) {
                continue;
            }
            let mut t = profile.tuning.clone();
            if let Ok(k) = code(&root[s], scan) {
                match s {
                    "switchModeKeycode" => t.layout_key = k,
                    "hideLayoutKeycode" => t.hide_key = k,
                    "scrollZoomKeycode" => t.zoom_key = k,
                    _ => t.cursor_click = k,
                };
                std::mem::swap(&mut t, &mut profile.tuning);
                if profile.validate().is_ok() {
                    continue;
                }
                profile.tuning = t;
            }
            notes.push(format!("{name} 快捷键 {s} 无效或冲突，已跳过"));
        }
        if selected == i {
            active = layouts.len()
        }
        layouts.push(json!({"name":name,"profile":profile}));
    }
    if layouts.is_empty() {
        return Err(format!(
            "没有可导入的键位。{}",
            notes.iter().take(4).cloned().collect::<Vec<_>>().join("；")
        ));
    }
    let warnings = notes.len();
    notes.truncate(40);
    Ok(
        json!({"format":"flowmap.collection.1","packages":[{"package":package,"active":active,"layouts":layouts}],"warnings":warnings,"notes":notes,"skipped":skipped}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn single(keys: &str) -> R<V> {
        convert(
            &format!(r#"{{"pkgName":"game.test","keyList":[{keys}]}}"#),
            "game.test",
            false,
            2000,
            1000,
        )
    }
    #[test]
    fn multi_mode_and_coordinate_conversion() {
        let s = r#"{"pkgName":"game.test","currentMode":2,"switchModeKeycode":131,"modeList":[{"mode":1,"modeName":"步行","keyList":[{"keyCode":51,"keyPosList":[{"x":1000,"y":700}],"modifier":59}]},{"mode":2,"modeName":"瞄准","sensitivityY":1.5,"keyList":[{"keyCode":68,"specialClass":"sight","keyPosList":[{"x":0.5,"y":0.5}]}]}]}"#;
        assert!(convert(s, "wrong", false, 2000, 1000).is_err());
        let a = convert(s, "game.test", false, 2000, 1000).unwrap();
        let bundle = &a["packages"][0];
        assert_eq!(bundle["active"], 1);
        let p = Profile::parse(&bundle["layouts"][0]["profile"].to_string()).unwrap();
        assert_eq!(p.bindings[0].key, 17);
        assert_eq!(p.bindings[0].at, Point::new(0.5, 0.7));
        assert_eq!(p.bindings[0].modifiers, [42]);
        assert_eq!(p.tuning.layout_key, 59);
        assert_eq!(
            bundle["layouts"][1]["profile"]["bindings"][0]["action"]["sy"],
            1.5
        );
    }
    #[test]
    fn commands_and_path() {
        let a=single(r#"{"keyName":"F1","commands":[{"type":11,"args":"2"},{"type":3,"time":50,"points":[[0.1,0.1],[0.3,0.4]]},{"type":12},{"command":"delay","time":20}]},{"keyCode":62,"x":0.1,"y":0.4,"operate":2,"path":[{"offsetX":100,"offsetY":20,"delay":80}]}"#).unwrap();
        let p = Profile::parse(&a["packages"][0]["layouts"][0]["profile"].to_string()).unwrap();
        assert_eq!(p.bindings.len(), 2);
        assert!(matches!(&p.bindings[0].action,Action::Macro{steps,..} if steps.len()==8));
        assert!(
            matches!(&p.bindings[1].action,Action::Macro{steps,..} if matches!(steps[2],Step::Release))
        );
    }
    #[test]
    fn skipped_and_invalid_items() {
        let a=single(r#"{"keyName":"SPACE","x":0.1,"y":0.4},{"keyCode":62,"x":0.1,"y":0.1},{"keyName":"Y","x":-1,"y":0.4},{"keyCode":29,"commands":[{"type":777}]}"#).unwrap();
        assert_eq!(a["skipped"], 3);
        for s in [
            "",
            "null",
            "{",
            r#"{"modeList":[]}"#,
            r#"{"keyList":[{"keyCode":62,"x":2500,"y":15}]}"#,
        ] {
            assert!(convert(s, "game.test", false, 2000, 1000).is_err());
        }
    }
    #[test]
    fn numeric_type_requires_review_or_assignment() {
        let j=single(r#"{"type":93,"keyCode":62,"keyPosList":[{"x":0.2,"y":0.6}]},{"type":95,"specialClass":"compass","keyCode":0,"keyPosList":[{"x":0.1,"y":0.7}]}"#).unwrap();
        assert_eq!(j["warnings"], 1);
        assert_eq!(
            j["packages"][0]["layouts"][0]["profile"]["bindings"][1]["action"]["type"],
            "pad"
        );
    }
    #[test]
    fn android_or_linux_code_and_reserved_f10() {
        assert_eq!(code(&json!(30), true).unwrap(), 30);
        assert_eq!(code(&json!(30), false).unwrap(), 48);
        assert!(single(r#"{"keyName":"F10","x":0.3,"y":0.4}"#).is_err());
    }
}
