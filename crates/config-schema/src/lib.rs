#![forbid(unsafe_code)]
use input_types::{Point, CONTACTS, KEYS};
use serde::{Deserialize, Serialize};
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_BINDINGS: usize = 128;
pub const STEPS: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u8,
    pub package: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub rotation: u8,
    pub bindings: Vec<Binding>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub key: u16,
    pub at: Point,
    #[serde(default)]
    pub modifiers: Vec<u16>,
    pub action: Action,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Hold,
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
}
fn duration(n: u32) -> bool {
    (1..=60000).contains(&n)
}
fn radius(r: f32) -> bool {
    r > 0.0 && r <= 1.0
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
            Step::Release if !repeat && !release => release = true,
            _ => return false,
        }
    }
    timed && !active.contains(&true)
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
        if self.version != 1
            || self.package.is_empty()
            || self.package.len() > 255
            || !self
                .package
                .split('.')
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        {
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
        for (i, b) in self.bindings.iter().enumerate() {
            let valid = b.at.valid()
                && key(b.key)
                && b.modifiers.len() <= 4
                && b.modifiers.iter().all(|k| key(*k) && *k != b.key)
                && match &b.action {
                    Action::Hold | Action::Cursor => true,
                    Action::Tap { ms } => duration(*ms),
                    Action::Repeat { ms, interval } => duration(*ms) && duration(*interval),
                    Action::Pad { keys, radius: r } => {
                        radius(*r)
                            && keys[0] == b.key
                            && keys
                                .iter()
                                .enumerate()
                                .all(|(j, k)| key(*k) && !keys[..j].contains(k))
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
                            && duration(*idle)
                    }
                    Action::Cast {
                        cancel,
                        target,
                        radius: r,
                    } => key(*cancel) && *cancel != b.key && target.valid() && radius(*r),
                    Action::Fire { recoil } => {
                        recoil.len() <= 600 && recoil.iter().all(|v| (-100..=100).contains(v))
                    }
                    Action::Macro { steps, repeat } => validate_steps(steps, *repeat),
                };
            if self.bindings[..i].iter().any(|old| {
                old.key == b.key
                    && old.modifiers == b.modifiers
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
