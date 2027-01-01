#![forbid(unsafe_code)]
use input_types::{Point, CONTACTS, KEYS};
use serde::{Deserialize, Serialize};
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_BINDINGS: usize = 128;
pub const STEPS: usize = 256;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tuning {
    pub walk: u16,
    pub sprint: u16,
    pub precision: u16,
    pub precision_percent: u8,
    pub layout_key: u16,
    pub hide_key: u16,
    pub zoom_key: u16,
    pub stop_at_edge: bool,
    pub quick_turn: bool,
    pub cursor: bool,
    pub cursor_speed: u16,
    pub stick_cursor: bool,
    pub cursor_click: u16,
    pub calibrations: Vec<Calibration>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    pub vendor: u16,
    pub product: u16,
    pub center: [f32; 4],
    pub span: [f32; 4],
    #[serde(default)]
    pub thresholds: Option<[f32; 2]>,
    #[serde(default)]
    pub buttons: Vec<[u16; 2]>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub random: f32,
    pub burst: u16,
    pub direction: u8,
    pub fire_ms: u32,
    pub fire_gap: u32,
    pub recoil_key: u16,
    pub bounds: Option<[f32; 4]>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u8,
    pub package: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub rotation: u8,
    #[serde(default)]
    pub tuning: Tuning,
    pub bindings: Vec<Binding>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub key: u16,
    pub at: Point,
    #[serde(default)]
    pub modifiers: Vec<u16>,
    #[serde(default)]
    pub params: Options,
    pub action: Action,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Hold,
    Order {
        points: Vec<Point>,
        ms: u32,
        interval: u32,
        all: bool,
    },
    Look {
        radius: f32,
        ring: bool,
    },
    Menu,
    ExitVehicle,
    Hero {
        radius: f32,
    },
    Tap {
        ms: u32,
    },
    Repeat {
        ms: u32,
        interval: u32,
    },
    Pad {
        keys: [u16; 4],
        radius: f32,
    },
    Stick {
        axis: u8,
        radius: f32,
        dead: f32,
        #[serde(default)]
        invert: bool,
    },
    Sight {
        sx: f32,
        sy: f32,
        radius: f32,
        dead: f32,
        smooth: f32,
        accel: f32,
        idle: u32,
    },
    Cursor,
    Fire {
        recoil: Vec<i16>,
    },
    Cast {
        cancel: u16,
        target: Point,
        radius: f32,
    },
    Macro {
        steps: Vec<Step>,
        #[serde(default)]
        repeat: bool,
    },
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Down {
        finger: u8,
        at: Point,
    },
    Up {
        finger: u8,
    },
    Slide {
        finger: u8,
        to: Point,
        ms: u32,
    },
    PairSlide {
        first: u8,
        second: u8,
        to: Point,
        other: Point,
        ms: u32,
    },
    Wait {
        ms: u32,
    },
    Release,
    KeyDown {
        key: u16,
    },
    KeyUp {
        key: u16,
    },
    Restore,
    Mode {
        locked: bool,
    },
    Loop {
        count: u16,
    },
    EndLoop,
}
fn duration(n: u32) -> bool {
    (1..=60000).contains(&n)
}
fn radius(r: f32) -> bool {
    r > 0.0 && r <= 1.0
}
pub mod weapon;
fn valid_package(package: &str) -> bool {
    !package.is_empty()
        && package.len() <= 255
        && package.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}
fn key(k: u16) -> bool {
    k > 0 && (k as usize) < KEYS && k != 68
}
fn validate_steps(steps: &[Step], repeat: bool) -> bool {
    if steps.is_empty() || steps.len() > STEPS {
        return false;
    }
    let mut active = [false; CONTACTS];
    let mut timed = false;
    let mut release = false;
    let mut in_loop = false;
    let mut held = [false; KEYS];
    for s in steps {
        match *s {
            Step::Down { finger, at }
                if at.valid() && active.get(finger as usize) == Some(&false) =>
            {
                active[finger as usize] = true
            }
            Step::Up { finger } if active.get(finger as usize) == Some(&true) => {
                active[finger as usize] = false
            }
            Step::Wait { ms } if duration(ms) => timed = true,
            Step::Slide { finger, to, ms }
                if to.valid() && duration(ms) && active.get(finger as usize) == Some(&true) =>
            {
                timed = true
            }
            Step::PairSlide {
                first,
                second,
                to,
                other,
                ms,
            } if first != second
                && duration(ms)
                && to.valid()
                && other.valid()
                && active.get(first as usize) == Some(&true)
                && active.get(second as usize) == Some(&true) =>
            {
                timed = true
            }
            Step::Release if !repeat && !release && !in_loop => release = true,
            Step::KeyDown { key: k } if key(k) && !held[k as usize] => held[k as usize] = true,
            Step::KeyUp { key: k } if key(k) && held[k as usize] => held[k as usize] = false,
            Step::Restore => held.fill(false),
            Step::Mode { .. } => (),
            Step::Loop { count }
                if !in_loop
                    && (1..=999).contains(&count)
                    && !active.contains(&true)
                    && !held.contains(&true) =>
            {
                in_loop = true
            }
            Step::EndLoop if in_loop && !active.contains(&true) && !held.contains(&true) => {
                in_loop = false
            }
            _ => return false,
        }
    }
    (timed || !repeat) && !active.contains(&true) && !held.contains(&true) && !in_loop
}
impl Profile {
    pub fn parse(data: &str) -> Result<Self, String> {
        if data.len() > MAX_BYTES {
            return Err("layout too large".into());
        }
        let p: Self = serde_json::from_str(data).map_err(|e| e.to_string())?;
        p.validate()?;
        Ok(p)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 || !valid_package(&self.package) {
            return Err("invalid version or package".into());
        }
        if !(2..=16384).contains(&self.width)
            || !(2..=16384).contains(&self.height)
            || self.rotation > 3
            || self.bindings.len() > MAX_BINDINGS
        {
            return Err("invalid display or binding count".into());
        }
        if self
            .bindings
            .iter()
            .filter(|b| matches!(b.action, Action::Sight { .. }))
            .count()
            > 1
        {
            return Err("每套布局只能有一个视角开关".into());
        }
        let t = &self.tuning;
        let shortcuts = [t.layout_key, t.hide_key, t.zoom_key, t.cursor_click];
        if shortcuts
            .iter()
            .enumerate()
            .any(|(i, k)| *k != 0 && (!key(*k) || shortcuts[..i].contains(k)))
            || [t.walk, t.sprint, t.precision]
                .iter()
                .any(|k| *k != 0 && !key(*k))
            || matches!(t.zoom_key, input_types::WHEEL_UP | input_types::WHEEL_DOWN)
            || t.precision_percent > 100
            || t.cursor_speed > 500
            || t.calibrations.len() > 16
        {
            return Err("无效的快捷键或速度设置".into());
        }
        for c in &t.calibrations {
            if !c.center.iter().all(|v| (-1.0..=1.0).contains(v))
                || !c.span.iter().all(|v| (0.1..=2.0).contains(v))
                || c.thresholds
                    .is_some_and(|v| v.iter().any(|t| !(0.05..=0.95).contains(t)))
                || c.buttons.len() > 64
                || c.buttons.iter().any(|[a, b]| !key(*a) || !key(*b))
            {
                return Err("手柄校准数据无效".into());
            }
        }
        for (i, b) in self.bindings.iter().enumerate() {
            let opt = &b.params;
            if b.key == t.cursor_click
                || b.key == t.layout_key
                || b.key == t.hide_key
                || opt.burst > 999
                || opt.direction > 3
                || !(0.0..=0.3).contains(&opt.random)
                || opt.fire_ms > 60000
                || opt.fire_gap > 60000
                || (opt.recoil_key != 0 && !key(opt.recoil_key))
                || opt.bounds.is_some_and(|[l, u, r, d]| {
                    !(0.0 <= l
                        && l < b.at.x
                        && b.at.x < r
                        && r <= 1.0
                        && 0.0 <= u
                        && u < b.at.y
                        && b.at.y < d
                        && d <= 1.0)
                })
            {
                return Err(format!("第 {} 项的快捷键、范围或参数无效", i + 1));
            }
            let valid = b.at.valid()
                && key(b.key)
                && b.modifiers.len() <= 4
                && b.modifiers.iter().enumerate().all(|(j, k)| {
                    key(*k)
                        && *k != b.key
                        && !b.modifiers[..j].contains(k)
                        && ![t.hide_key, t.layout_key].contains(k)
                })
                && match &b.action {
                    Action::Hold | Action::Cursor | Action::Menu | Action::ExitVehicle => true,
                    Action::Look { radius: r, .. } | Action::Hero { radius: r } => radius(*r),
                    Action::Order {
                        points,
                        ms,
                        interval,
                        ..
                    } => {
                        !points.is_empty()
                            && points.len() <= 64
                            && points.iter().all(|p| p.valid())
                            && duration(*ms)
                            && duration(*interval)
                    }
                    Action::Tap { ms } => duration(*ms),
                    Action::Repeat { ms, interval } => duration(*ms) && duration(*interval),
                    Action::Pad { keys, radius: r } => {
                        radius(*r)
                            && keys[0] == b.key
                            && keys.iter().enumerate().all(|(j, k)| {
                                key(*k)
                                    && !keys[..j].contains(k)
                                    && ![t.hide_key, t.layout_key].contains(k)
                            })
                    }
                    Action::Stick {
                        axis,
                        radius: r,
                        dead,
                        ..
                    } => *axis < 2 && radius(*r) && (0.0..1.0).contains(dead),
                    Action::Sight {
                        sx,
                        sy,
                        radius: r,
                        dead,
                        smooth,
                        accel,
                        idle,
                    } => {
                        radius(*r)
                            && [*sx, *sy].iter().all(|s| s.abs() <= 50.)
                            && (0.0..=100.).contains(dead)
                            && (0.0..=0.99).contains(smooth)
                            && (0.0..=10.).contains(accel)
                            && *idle <= 60000
                    }
                    Action::Cast {
                        cancel,
                        target,
                        radius: r,
                    } => key(*cancel) && *cancel != b.key && target.valid() && radius(*r),
                    Action::Fire { recoil } => {
                        recoil.len() <= 600 && recoil.iter().all(|v| (-100..=100).contains(v))
                    }
                    Action::Macro { steps, repeat } => {
                        validate_steps(steps, *repeat)
                            && steps.iter().all(|step| match step {
                                Step::KeyDown { key: k } => {
                                    self.bindings.iter().any(|a| {
                                        a.key == *k && !matches!(a.action, Action::Macro { .. })
                                    }) && !self.bindings.iter().any(|a| {
                                        matches!(a.action, Action::Macro { .. })
                                            && (a.key == *k || a.modifiers.contains(k))
                                    })
                                }
                                _ => true,
                            })
                    }
                };
            if self.bindings[..i].iter().any(|old| {
                old.key == b.key
                    && old.modifiers.len() == b.modifiers.len()
                    && old.modifiers.iter().all(|k| b.modifiers.contains(k))
                    && !matches!(old.action, Action::Stick { .. })
                    && !matches!(b.action, Action::Stick { .. })
            }) {
                return Err(format!("扫描码 {} 已绑定，可使用宏或修饰键", b.key));
            }
            if !valid {
                return Err(format!("invalid binding {}", i + 1));
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_sequences() {
        assert!(!validate_steps(&[Step::Wait { ms: 0 }], true));
        assert!(!validate_steps(&[Step::Up { finger: 12 }], false));
        assert!(!validate_steps(
            &[
                Step::Down {
                    finger: 0,
                    at: Point::default()
                },
                Step::Wait { ms: 1 }
            ],
            true
        ));
        assert!(!validate_steps(
            &[Step::Release, Step::Wait { ms: 50 }],
            true
        ));
    }
    #[test]
    fn validates_import() {
        let data = r#"{"version":1,"package":"a.b","width":1080,"height":2400,"bindings":[]}"#;
        let p = Profile::parse(data).unwrap();
        assert!(Profile::parse(&serde_json::to_string(&p).unwrap()).is_ok());
        for s in ["../a", "a..b", "", "a b"] {
            assert!(Profile::parse(&data.replace("a.b", s)).is_err())
        }
    }
}
pub mod legacy;
