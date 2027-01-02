#![forbid(unsafe_code)]
//! Local, allocation-free matching on borrowed ROIs. Decode and rebuild the
//! bank on a background thread; the input engine has no dependency on vision.
mod builtin;
mod catalog;
mod features;
mod frame;
pub use builtin::catalog;
use builtin::Builtin;
mod matcher;
use config_schema::weapon::{HudLayout, Vision, WeaponConfig};
pub use frame::{Frame, Image, HEIGHT, WIDTH};
use matcher::Bank;
pub use matcher::{Decision, Label, Reject};
use std::path::Path;

pub const MAX_TEMPLATES: usize = 256;
pub trait WeaponRecognizer: Send + Sync {
    fn recognize(&self, icon: Frame<'_>) -> Decision<'_>;
}
pub struct Recognizer {
    settings: Vision,
    builtin: Option<Builtin>,
    icons: Bank,
    aligned: Bank,
    slots: Bank,
    gold: [Option<Label>; 2],
    aims: Bank,
    count: usize,
}
#[derive(Debug)]
pub struct HudResult<'a> {
    pub slot: Decision<'a>,
    pub held: Decision<'a>,
    pub aim: Option<Decision<'a>>,
}
impl Recognizer {
    pub fn new(settings: Vision) -> Result<Self, String> {
        settings.validate()?;
        Ok(Self {
            builtin: if settings.builtin {
                Builtin::new(|_| true)
            } else {
                None
            },
            settings,
            icons: Bank::default(),
            aligned: Bank::default(),
            slots: Bank::default(),
            gold: [None, None],
            aims: Bank::default(),
            count: 0,
        })
    }
    /// Calibration guard. Do this once off the capture path. A template that
    /// cannot win against another class even on itself is not safe to deploy.
    pub fn check_calibration(&self) -> Result<(), String> {
        if self.settings.gold_strip {
            if self.gold.iter().any(Option::is_none) {
                return Err("请分别录入两个槽位的黄色顶边".into());
            }
        } else if !self.slots.contains(&Label::Primary)
            || !self.slots.contains(&Label::Secondary)
            || !self.slots.verify(&self.settings)
        {
            return Err(
                "一、二号高亮标记太相似或缺失，请框选能区分槽位的高亮区域并重新录入".into(),
            );
        }
        if !self.icons.verify(&self.settings) || !self.aligned.verify(&self.settings) {
            return Err("不同枪械模板过于相似，请移除重复样本并重新框选".into());
        }
        Ok(())
    }
    pub fn template_count(&self) -> usize {
        self.count
    }
    pub fn add(&mut self, label: Label, frame: Frame<'_>) -> Result<(), String> {
        if self.count >= MAX_TEMPLATES {
            return Err("模板总数超过 256".into());
        }
        if self.settings.gold_strip && matches!(label, Label::Primary | Label::Secondary) {
            let (side, _) = frame
                .gold()
                .filter(|&(_, purity)| purity >= 0.84)
                .ok_or("请横向框住两个槽的顶边，保证只有一侧高亮，避开文字和图标")?;
            if self.gold[side].as_ref().is_some_and(|v| *v != label)
                || self.gold[1 - side].as_ref() == Some(&label)
            {
                return Err("两个槽的顶边标记冲突，请用同一选框分别录入一、二号位".into());
            }
            self.gold[side] = Some(label);
            self.count += 1;
            return Ok(());
        }
        match &label {
            Label::Weapon(id) if id.is_empty() || id.len() > 48 => {
                return Err("枪械标识无效".into())
            }
            Label::Primary | Label::Secondary => self.slots.add(label, frame, None)?,
            Label::Hip | Label::Ads => self.aims.add(label, frame, None)?,
            _ => self.icons.add(
                label,
                frame,
                self.settings.align_icons.then_some(&mut self.aligned),
            )?,
        }
        self.count += 1;
        Ok(())
    }
    /// Build an entire replacement before committing it. A missing competing
    /// class would inflate the score margin, so never install a partial bank.
    pub fn load(json: &str, package: &str, root: &Path) -> Result<Self, String> {
        let cfg = WeaponConfig::parse(json, package)?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let mut bank = Self::new(cfg.vision.clone())?;
        if cfg.vision.builtin {
            bank.builtin = Builtin::new(|id| cfg.weapons.iter().any(|w| w.enabled && w.id == id));
        }
        let mut have_weapon = bank.builtin.is_some();
        let mut load = |label: Label, paths: &[String]| -> Result<(), String> {
            for name in paths {
                let path = root
                    .join(name)
                    .canonicalize()
                    .map_err(|e| format!("{name}: {e}"))?;
                if !path.starts_with(&root) {
                    return Err("模板路径超出目录".into());
                }
                let image = Image::template(&path).map_err(|e| format!("{name}: {e}"))?;
                bank.add(label.clone(), image.frame())
                    .map_err(|e| format!("{name}: {e}"))?;
            }
            Ok(())
        };
        for w in cfg.weapons.into_iter().filter(|w| w.enabled) {
            have_weapon |= !w.templates.is_empty();
            load(Label::Weapon(w.id), &w.templates)?;
        }
        if !have_weapon {
            return Err("没有已启用的内置型号或自定义 PNG 模板".into());
        }
        let s = cfg.vision.states;
        for (label, paths) in [
            (Label::Empty, s.empty),
            (Label::Throwable, s.throwable),
            (Label::Primary, s.primary),
            (Label::Secondary, s.secondary),
            (Label::Ads, s.ads),
            (Label::Hip, s.hip),
        ] {
            load(label, &paths)?;
        }
        Ok(bank)
    }
    pub fn reload(&mut self, json: &str, package: &str, root: &Path) -> Result<(), String> {
        *self = Self::load(json, package, root)?;
        Ok(())
    }
    /// Never infer the held slot from which icon happened to score highest.
    pub fn hud(&self, frame: Frame<'_>, layout: &HudLayout) -> HudResult<'_> {
        let marker = layout.active_marker.and_then(|r| frame.crop(r));
        let slot = if let Some(marker) = marker {
            if self.settings.gold_strip {
                match marker.gold() {
                    Some((side, score))
                        if score >= 0.84 && self.gold.iter().all(Option::is_some) =>
                    {
                        Decision {
                            label: self.gold[side].as_ref(),
                            score,
                            runner_up: 1. - score,
                            rejection: None,
                        }
                    }
                    _ => Decision::reject(Reject::MissingMarker),
                }
            } else if self.slots.contains(&Label::Primary) && self.slots.contains(&Label::Secondary)
            {
                self.slots.classify(marker, &self.settings, false)
            } else {
                Decision::reject(Reject::MissingMarker)
            }
        } else {
            Decision::reject(Reject::MissingMarker)
        };
        let selected = match slot.label {
            Some(Label::Primary) => Some(layout.primary),
            Some(Label::Secondary) => Some(layout.secondary),
            _ => None,
        };
        let held = match selected {
            Some(roi) => frame.crop(roi).map_or_else(
                || Decision::reject(Reject::InvalidRoi),
                |f| self.recognize(f),
            ),
            None => Decision::reject(Reject::MissingMarker),
        };
        let aim = layout.ads_marker.map(|roi| {
            if !self.aims.contains(&Label::Hip) || !self.aims.contains(&Label::Ads) {
                return Decision::reject(Reject::MissingMarker);
            }
            frame.crop(roi).map_or_else(
                || Decision::reject(Reject::InvalidRoi),
                |f| self.aims.classify(f, &self.settings, false),
            )
        });
        HudResult { slot, held, aim }
    }
}
impl WeaponRecognizer for Recognizer {
    fn recognize(&self, icon: Frame<'_>) -> Decision<'_> {
        let Some(bank) = &self.builtin else {
            return self.custom(icon);
        };
        let builtin = bank.classify(icon, &self.settings);
        if self.icons.is_empty() {
            return builtin;
        }
        let custom = self.custom(icon);
        // Explicit negative templates and ambiguity veto fallback. No cross-bank
        // score comparison: overlap and descriptor distances have different units.
        match (custom.label, builtin.label) {
            (Some(Label::Empty | Label::Throwable), _) => custom,
            (Some(a), Some(b)) if a != b => Decision::reject(Reject::Ambiguous),
            (Some(_), _) if builtin.rejection == Some(Reject::Disabled) => builtin,
            (Some(_), _) => custom,
            _ if custom.rejection == Some(Reject::Ambiguous) => custom,
            _ => builtin,
        }
    }
}
impl Recognizer {
    fn custom(&self, icon: Frame<'_>) -> Decision<'_> {
        if self.settings.align_icons {
            let d = self.aligned.classify(icon, &self.settings, true);
            // Retry only a near miss, never override ambiguous or invalid input.
            if d.rejection != Some(Reject::LowScore)
                || d.score < self.settings.min_score - 0.12
                || d.score - d.runner_up < self.settings.min_margin
            {
                return d;
            }
            let raw = self.icons.classify(icon, &self.settings, false);
            return if raw.label.is_some() { raw } else { d };
        }
        self.icons.classify(icon, &self.settings, false)
    }
}
mod worker;
pub use worker::{Report, Worker};

/// Offline calibration only. A perturbation reuses the original image and
/// moves all ROIs together, so these trials are not independent screenshots.
#[derive(Default, Debug, PartialEq)]
pub struct Probe {
    pub correct: u32,
    pub wrong: u32,
    pub rejected: u32,
    pub no_slot: u32,
    pub outside: u32,
}
impl Recognizer {
    pub fn probe(&self, frame: Frame<'_>, layout: &HudLayout, expected: &str) -> Probe {
        let mut p = Probe::default();
        for y in -2..=2 {
            for x in -2..=2 {
                let mut shifted = layout.clone();
                let mut valid = true;
                for r in [
                    Some(&mut shifted.primary),
                    Some(&mut shifted.secondary),
                    shifted.active_marker.as_mut(),
                    shifted.ads_marker.as_mut(),
                ]
                .into_iter()
                .flatten()
                {
                    frame.shift(r, x, y);
                    valid &= frame.crop(*r).is_some();
                }
                if !valid {
                    p.outside += 1;
                    continue;
                }
                let h = self.hud(frame, &shifted);
                p.no_slot += u32::from(h.slot.label.is_none());
                match h.held.label {
                    Some(Label::Weapon(id)) if id == expected => p.correct += 1,
                    Some(Label::Weapon(_)) => p.wrong += 1,
                    _ if expected.is_empty() => p.correct += 1,
                    _ => p.rejected += 1,
                }
            }
        }
        p
    }
}
