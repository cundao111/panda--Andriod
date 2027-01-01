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
        };
        manual.apply(now);
        Ok((manual, reader))
    }
    fn apply(&mut self, now: u64) {
        self.writer.sync_epoch();
        let selection = self.current.map(|i| Selection {
            index: self.active[i],
            aim: if self.ads { Aim::Ads } else { Aim::Hip },
            observation: None,
        });
        self.writer.paused = selection.is_none();
        self.writer.publish(selection, now);
    }
    pub fn reset(&mut self) {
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
        self.current = next;
        self.apply(now);
        true
    }
    /// Called only on aggregate physical edges across all keyboards.
    pub fn edge(&mut self, key: u16, down: bool, now: u64) {
        if key == 0 {
            return;
        }
        let h = self.writer.config.hotkeys;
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
        self.apply(now);
    }
    pub fn device_reset(&mut self, counts: &[u8], now: u64) {
        let h = self.writer.config.hotkeys;
        if self.ads && (h.toggle_ads || counts[h.ads as usize] == 0) {
            self.ads = false;
            self.apply(now);
        }
    }
}
