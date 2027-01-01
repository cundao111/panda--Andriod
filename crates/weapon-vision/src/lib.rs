#![forbid(unsafe_code)]
//! Local, allocation-free matching on borrowed ROIs. Decode and rebuild the
//! bank on a background thread; the input engine has no dependency on vision.
mod frame;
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
    icons: Bank,
    slots: Bank,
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
            settings,
            icons: Bank::default(),
            slots: Bank::default(),
            aims: Bank::default(),
            count: 0,
        })
    }
    /// Calibration guard. Do this once off the capture path. A template that
    /// cannot win against another class even on itself is not safe to deploy.
    pub fn check_calibration(&self) -> Result<(), String> {
        if !self.slots.contains(&Label::Primary)
            || !self.slots.contains(&Label::Secondary)
            || !self.slots.verify(&self.settings)
        {
            return Err(
                "一、二号高亮标记太相似或缺失，请框选能区分槽位的高亮区域并重新录入".into(),
            );
        }
        if !self.icons.verify(&self.settings) {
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
        match &label {
            Label::Weapon(id) if id.is_empty() || id.len() > 48 => {
                return Err("枪械标识无效".into())
            }
            Label::Primary | Label::Secondary => &mut self.slots,
            Label::Hip | Label::Ads => &mut self.aims,
            _ => &mut self.icons,
        }
        .add(label, frame)?;
        self.count += 1;
        Ok(())
    }
    /// Build an entire replacement before committing it. A missing competing
    /// class would inflate the score margin, so never install a partial bank.
    pub fn load(json: &str, package: &str, root: &Path) -> Result<Self, String> {
        let cfg = WeaponConfig::parse(json, package)?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let mut bank = Self::new(cfg.vision.clone())?;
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
        let mut have_weapon = false;
        for w in cfg.weapons.into_iter().filter(|w| w.enabled) {
            have_weapon |= !w.templates.is_empty();
            load(Label::Weapon(w.id), &w.templates)?;
        }
        if !have_weapon {
            return Err("没有启用且已关联 PNG 模板的枪械".into());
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
        let slot =
            if !(self.slots.contains(&Label::Primary) && self.slots.contains(&Label::Secondary)) {
                Decision::reject(Reject::MissingMarker)
            } else if let Some(marker) = layout.active_marker.and_then(|r| frame.crop(r)) {
                self.slots.classify(marker, &self.settings)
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
                |f| self.aims.classify(f, &self.settings),
            )
        });
        HudResult { slot, held, aim }
    }
}
impl WeaponRecognizer for Recognizer {
    fn recognize(&self, icon: Frame<'_>) -> Decision<'_> {
        self.icons.classify(icon, &self.settings)
    }
}
mod worker;
pub use worker::{Report, Worker};
