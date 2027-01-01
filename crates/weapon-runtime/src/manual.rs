use super::{Aim, Controller, Reader, Selection};
use config_schema::{weapon::WeaponConfig, Profile};

/// Session-local physical shortcuts. Only setup parses JSON or builds tables.
/// Each accepted edge publishes a Copy snapshot without calling the UI or IPC.
pub struct Manual {
    writer: Controller,
    active: Vec<usize>,
    current: Option<usize>,
    direct: [Option<u8>; input_types::KEYS],
    ads: bool,
    automatic: bool,
    revision: u64,
    ready_at: u64,
    observed: Option<(u64, u64)>,
}

impl Manual {
    pub fn new(profile: &Profile, json: &str, now: u64) -> Result<(Self, Reader), String> {
        let cfg = WeaponConfig::for_layout(json, profile)?;
        if !cfg.enabled {
            return Err("枪械配置未启用".into());
        }
        let active: Vec<_> = cfg
            .weapons
            .iter()
            .enumerate()
            .filter_map(|(i, w)| w.enabled.then_some(i))
            .collect();
        let mut direct = [None; input_types::KEYS];
        // The schema caps this list at 128 and validates every key code.
        for (slot, &index) in active.iter().enumerate() {
            if let Some(key) = cfg.weapons[index].manual_key {
                direct[usize::from(key)] = Some(slot as u8);
            }
        }
        let current = active
            .iter()
            .position(|&i| Some(&cfg.weapons[i].id) == cfg.initial.as_ref());
        let (writer, reader) = Controller::from_config(cfg);
        let mut manual = Self {
            writer,
            active,
            direct,
            current,
            ads: false,
            automatic: false,
            revision: 0,
            ready_at: 0,
            observed: None,
        };
        manual.apply(now);
        Ok((manual, reader))
    }
    fn apply(&mut self, now: u64) {
        self.writer.sync_epoch();
        let selection = self.current.map(|i| Selection {
            index: self.active[i],
            aim: if self.ads { Aim::Ads } else { Aim::Hip },
            observation: self.observed,
        });
        self.writer.paused = !self.automatic && selection.is_none();
        self.writer.publish(selection, now);
    }
    fn invalidate(&mut self, now: u64) {
        // Acknowledgements advance by one. A key or mode change must never
        // look like an acknowledgement, even after a delayed IPC round trip.
        self.revision = self.revision.wrapping_add(2);
        self.ready_at =
            now.saturating_add(u64::from(self.writer.config.recognition.trigger_delay_ms) * 1000);
    }
    fn override_auto(&mut self, now: u64) {
        self.automatic = false;
        self.observed = None;
        self.invalidate(now);
    }
    /// A capture cannot cross a manual override, a new key edge or a previous result.
    pub fn vision_state(&self, now: u64) -> (bool, u64, u64) {
        (
            self.automatic,
            self.revision,
            self.ready_at.saturating_sub(now).div_ceil(1000),
        )
    }
    pub fn expire(&mut self, now: u64) {
        if self.observed.is_some_and(|(_, end)| now >= end) {
            // Reader already schedules the exact expiry, including while idle.
            self.observed = None;
            self.current = None;
        }
    }
    pub fn observe(&mut self, revision: u64, id: &str, age_ms: u64, now: u64) -> bool {
        let age = age_ms.saturating_mul(1000);
        let Some(captured) = now.checked_sub(age) else {
            return false;
        };
        if !self.automatic
            || self.revision != revision
            || captured < self.ready_at
            || now >= self.writer.expiry(captured)
        {
            return false;
        }
        self.revision = self.revision.wrapping_add(1);
        self.current = self
            .active
            .iter()
            .position(|&i| self.writer.config.weapons[i].id == id);
        self.observed = self
            .current
            .map(|_| (captured, self.writer.expiry(captured)));
        self.apply(now);
        true
    }
    pub fn reset(&mut self) {
        self.override_auto(0);
        self.ads = false;
        self.current = None;
        self.writer.sync_epoch();
    }
    pub fn status(&self) -> (&str, &str, bool) {
        match self.current {
            Some(i) => {
                let w = &self.writer.config.weapons[self.active[i]];
                (&w.id, &w.name, self.ads)
            }
            None => ("", "全局", false),
        }
    }
    pub fn select(&mut self, id: &str, now: u64) -> bool {
        if id == "@start" && self.revision != 0 {
            return true;
        }
        if id == "@auto" || id == "@start" {
            self.invalidate(now);
            self.automatic = true;
            self.observed = None;
            self.current = None;
            self.apply(now);
            return true;
        }
        if id == "@stop" {
            if !self.automatic {
                return true;
            }
            return self.select("", now);
        }
        let next = if id.is_empty() {
            None
        } else if let Some(i) = self
            .active
            .iter()
            .position(|&i| self.writer.config.weapons[i].id == id)
        {
            Some(i)
        } else {
            return false;
        };
        self.override_auto(now);
        self.current = next;
        self.apply(now);
        true
    }
    /// Called only on aggregate physical edges across all keyboards.
    pub fn edge(&mut self, key: u16, down: bool, now: u64) {
        if key == 0 {
            return;
        }
        self.expire(now);
        let h = self.writer.config.hotkeys;
        if self.automatic
            && (key == h.ads
                || (down
                    && matches!(
                        key,
                        2..=6 | 19 | input_types::WHEEL_UP | input_types::WHEEL_DOWN
                    )))
        {
            self.invalidate(now);
            // Ignore any image taken before this switch. Do not release a contact.
            if key != 19 && key != h.ads {
                self.current = None;
                self.observed = None;
                self.apply(now);
            }
        }
        if key == h.ads {
            if h.toggle_ads && !down {
                return;
            }
            self.ads = if h.toggle_ads { !self.ads } else { down };
        } else if !down {
            return;
        } else if key == h.reset {
            self.current = None
        } else if key == h.next {
            self.current = Some(self.current.map_or(0, |i| (i + 1) % self.active.len()))
        } else if key == h.previous {
            let n = self.active.len();
            self.current = Some((self.current.unwrap_or(0) + n - 1) % n)
        } else if let Some(&Some(i)) = self.direct.get(usize::from(key)) {
            self.current = Some(usize::from(i))
        } else {
            return;
        }
        if key != h.ads {
            self.override_auto(now);
        }
        self.apply(now);
    }
    pub fn device_reset(&mut self, counts: &[u8], now: u64) {
        self.expire(now);
        let h = self.writer.config.hotkeys;
        if self.ads && (h.toggle_ads || counts[h.ads as usize] == 0) {
            self.ads = false;
            self.apply(now);
        }
    }
}
