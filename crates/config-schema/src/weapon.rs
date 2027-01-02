//! Separate from Profile so parameter changes never require a layout reload.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sensitivity {
    pub x: f32,
    pub y: f32,
    pub hip_multiplier: f32,
    pub ads_multiplier: f32,
    pub recoil_multiplier: f32,
}

impl Default for Sensitivity {
    fn default() -> Self {
        Self {
            x: 1.,
            y: 1.,
            hip_multiplier: 1.,
            ads_multiplier: 1.,
            recoil_multiplier: 1.,
        }
    }
}
impl Sensitivity {
    fn valid(self) -> bool {
        [self.x, self.y, self.hip_multiplier, self.ads_multiplier]
            .into_iter()
            .all(|v| (0.1..=5.).contains(&v))
            && (0.0..=5.).contains(&self.recoil_multiplier)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponProfile {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub sensitivity: Sensitivity,
    #[serde(default)]
    pub templates: Vec<String>,
    pub manual_key: Option<u16>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recognition {
    pub trigger_delay_ms: u32,
    pub poll_interval_ms: u32,
    pub result_ttl_ms: u32,
    pub transition_ms: u32,
    pub aim_transition_ms: u32,
    pub fallback_ms: u32,
}
impl Default for Recognition {
    fn default() -> Self {
        Self {
            trigger_delay_ms: 180,
            poll_interval_ms: 1500,
            result_ttl_ms: 2500,
            transition_ms: 60,
            aim_transition_ms: 40,
            fallback_ms: 100,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct DebugOptions {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub save_roi: bool,
    pub max_saved_images: Option<u16>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roi {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
impl Roi {
    fn valid(self) -> bool {
        self.x >= 0.
            && self.y >= 0.
            && self.width > 0.
            && self.height > 0.
            && self.x < 1.
            && self.y < 1.
            && self.x + self.width <= 1.
            && self.y + self.height <= 1.
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HudLayout {
    pub primary: Roi,
    pub secondary: Roi,
    pub active_marker: Option<Roi>,
    pub ads_marker: Option<Roi>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponConfig {
    pub version: u8,
    pub package: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub recognition: Recognition,
    #[serde(default)]
    pub default: Sensitivity,
    pub weapons: Vec<WeaponProfile>,
    #[serde(default)]
    pub hotkeys: Hotkeys,
    pub initial: Option<String>,
    pub hud: Option<HudLayout>,
    #[serde(default)]
    pub vision: Vision,
    #[serde(default)]
    pub debug: DebugOptions,
}

/// Explicit visual evidence for slot, aim and non-weapon states.
/// Paths are relative to a private template directory, never part of the layout.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StateTemplates {
    pub primary: Vec<String>,
    pub secondary: Vec<String>,
    pub hip: Vec<String>,
    pub ads: Vec<String>,
    pub empty: Vec<String>,
    pub throwable: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Vision {
    pub builtin: bool,
    pub align_icons: bool,
    pub gold_strip: bool,
    pub min_score: f32,
    pub min_margin: f32,
    pub states: StateTemplates,
}
impl Default for Vision {
    fn default() -> Self {
        Self {
            builtin: false,
            align_icons: false,
            gold_strip: false,
            min_score: 0.84,
            min_margin: 0.055,
            states: StateTemplates::default(),
        }
    }
}
impl Vision {
    pub fn validate(&self) -> Result<(), String> {
        if !(0.6..=1.).contains(&self.min_score) || !(0.01..=0.5).contains(&self.min_margin) {
            return Err("图标匹配分数或候选分差无效".into());
        }
        let s = &self.states;
        for paths in [
            &s.primary,
            &s.secondary,
            &s.hip,
            &s.ads,
            &s.empty,
            &s.throwable,
        ] {
            if paths.len() > 16 || paths.iter().any(|p| !valid_template(p)) {
                return Err("状态图标模板数量或路径无效".into());
            }
        }
        Ok(())
    }
}

fn valid_template(path: &str) -> bool {
    path.len() <= 128
        && path.strip_suffix(".png").is_some_and(|stem| {
            stem.split('/').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
        })
}

impl WeaponConfig {
    pub fn parse(data: &str, package: &str) -> Result<Self, String> {
        if data.len() > super::MAX_BYTES {
            return Err("枪械配置过大".into());
        }
        let cfg: Self = serde_json::from_str(data).map_err(|e| e.to_string())?;
        if cfg.version != 1 || !super::valid_package(package) || cfg.package != package {
            return Err("枪械配置版本或应用包名不匹配".into());
        }
        cfg.vision.validate()?;
        if cfg.vision.builtin && package != "com.tencent.tmgp.pubgmhd" {
            return Err("内置特征库仅适用于和平精英".into());
        }
        let r = cfg.recognition;
        if !(1..=2000).contains(&r.trigger_delay_ms)
            || !(100..=30000).contains(&r.poll_interval_ms)
            || !(r.poll_interval_ms..=60000).contains(&r.result_ttl_ms)
            || [r.transition_ms, r.aim_transition_ms, r.fallback_ms]
                .iter()
                .any(|v| !(1..=2000).contains(v))
        {
            return Err("识别间隔、有效期或过渡时间无效".into());
        }
        if let Some(h) = &cfg.hud {
            if !h.primary.valid()
                || !h.secondary.valid()
                || [h.active_marker, h.ads_marker]
                    .into_iter()
                    .flatten()
                    .any(|r| !r.valid())
            {
                return Err("HUD 区域越界或为空".into());
            }
        }
        if cfg
            .debug
            .max_saved_images
            .is_some_and(|v| !(1..=100).contains(&v))
            || !cfg.default.valid()
            || cfg.weapons.len() > 128
        {
            return Err("默认倍率、图片上限或枪械数量无效".into());
        }
        let h = cfg.hotkeys;
        let keys = [h.previous, h.next, h.reset, h.ads];
        if keys
            .iter()
            .enumerate()
            .any(|(i, &k)| k != 0 && (!super::key(k) || keys[..i].contains(&k)))
            || matches!(h.ads, input_types::WHEEL_UP | input_types::WHEEL_DOWN)
        {
            return Err("快捷键重复或无效，F10 保留，开镜不能使用滚轮".into());
        }
        if cfg
            .initial
            .as_ref()
            .is_some_and(|id| !cfg.weapons.iter().any(|w| w.enabled && &w.id == id))
        {
            return Err("启动枪械不存在或已停用".into());
        }
        for (i, w) in cfg.weapons.iter().enumerate() {
            if w.id.is_empty()
                || w.id.len() > 48
                || !w
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                || w.name.trim().is_empty()
                || w.name.len() > 128
                || !w.sensitivity.valid()
                || w.templates.len() > 16
                || w.templates.iter().any(|t| !valid_template(t))
                || w.manual_key
                    .is_some_and(|k| !super::key(k) || keys.contains(&k))
                || cfg.weapons[..i].iter().any(|other| {
                    other.id == w.id || (w.manual_key.is_some() && other.manual_key == w.manual_key)
                })
            {
                return Err(format!(
                    "第 {} 项枪械的标识、名称、倍率、快捷键或模板路径无效或重复",
                    i + 1
                ));
            }
        }
        Ok(cfg)
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    pub previous: u16,
    pub next: u16,
    pub reset: u16,
    pub ads: u16,
    pub toggle_ads: bool,
}
impl WeaponConfig {
    pub fn for_layout(data: &str, profile: &super::Profile) -> Result<Self, String> {
        use super::Action;
        let cfg = Self::parse(data, &profile.package)?;
        if !cfg.enabled {
            return Ok(cfg);
        }
        if !cfg.weapons.iter().any(|w| w.enabled) {
            return Err("请至少启用一把枪械".into());
        }
        let t = &profile.tuning;
        let h = cfg.hotkeys;
        for k in [h.previous, h.next, h.reset, h.ads]
            .into_iter()
            .chain(
                cfg.weapons
                    .iter()
                    .filter(|w| w.enabled)
                    .filter_map(|w| w.manual_key),
            )
            .filter(|&k| k != 0)
        {
            // ADS can observe a mapped hold/tap, but must not shadow a mode key.
            let conflict = [
                t.walk,
                t.sprint,
                t.precision,
                t.layout_key,
                t.hide_key,
                t.zoom_key,
                t.cursor_click,
            ]
            .contains(&k)
                || (k == 272 && t.cursor)
                || (t.zoom_key != 0
                    && matches!(k, input_types::WHEEL_UP | input_types::WHEEL_DOWN))
                || profile.bindings.iter().any(|b| {
                    (b.key == k
                        && !(k == h.ads && matches!(b.action, Action::Hold | Action::Tap { .. })))
                        || b.modifiers.contains(&k)
                        || b.params.recoil_key == k
                        || match &b.action {
                            Action::Pad { keys, .. } => keys.contains(&k),
                            Action::Cast { cancel, .. } => *cancel == k,
                            _ => false,
                        }
                });
            if conflict {
                return Err(format!("扫描码 {k} 与当前布局冲突，请更换快捷键"));
            }
        }
        Ok(cfg)
    }
}
