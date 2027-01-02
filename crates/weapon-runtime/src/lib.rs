#![forbid(unsafe_code)]
//! One controller per engine session. All timestamps use its monotonic clock (µs).
//! The control thread owns strings and JSON; only Copy values reach the engine.
mod manual;
mod transition;
use config_schema::weapon::WeaponConfig;
pub use manual::Manual;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use transition::Snapshot;
pub use transition::{Gains, Reader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    Unknown,
    Hip,
    Ads,
}
#[derive(Debug, Clone, Copy)]
pub enum Observation<'a> {
    Weapon(&'a str, Aim),
    Unknown,
    Empty,
    Throwable,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Automatic,
    Manual,
    Disabled,
}

/// Opaque one-shot token. A result from a different session must never match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u64);

#[derive(Clone, Copy)]
struct Selection {
    index: usize,
    aim: Aim,
    // None is an explicit manual override, not a recognition with infinite TTL.
    observation: Option<(u64, u64)>,
}

pub struct Controller {
    config: WeaponConfig,
    epoch: Arc<AtomicU64>,
    seen_epoch: u64,
    output: triple_buffer::Input<Snapshot>,
    selection: Option<Selection>,
    pending: Option<(Ticket, u64)>,
    paused: bool,
    last_publish: u64,
}

impl Controller {
    pub fn new(package: &str, json: &str) -> Result<(Self, Reader), String> {
        let config = WeaponConfig::parse(json, package)?;
        Ok(Self::from_config(config))
    }
    fn from_config(config: WeaponConfig) -> (Self, Reader) {
        let epoch = Arc::new(AtomicU64::new(0));
        let (output, input) = triple_buffer::triple_buffer(&Snapshot::default());
        let reader = Reader::new(input, epoch.clone());
        let mut writer = Self {
            config,
            epoch,
            seen_epoch: 0,
            output,
            selection: None,
            pending: None,
            paused: false,
            last_publish: 0,
        };
        writer.publish(None, 0);
        (writer, reader)
    }

    // clear/F10 invalidates both the current selection and in-flight results.
    fn sync_epoch(&mut self) {
        let current = self.epoch.load(Ordering::Acquire);
        if current != self.seen_epoch {
            self.seen_epoch = current;
            self.selection = None;
            self.pending = None;
        }
    }
    pub fn mode(&mut self) -> Mode {
        self.sync_epoch();
        if !self.config.enabled || self.paused {
            Mode::Disabled
        } else if self.selection.is_some_and(|s| s.observation.is_none()) {
            Mode::Manual
        } else {
            Mode::Automatic
        }
    }
    fn index(&self, id: &str) -> Option<usize> {
        self.config
            .weapons
            .iter()
            .position(|w| w.enabled && w.id == id)
    }
    fn expiry(&self, captured: u64) -> u64 {
        captured.saturating_add(u64::from(self.config.recognition.result_ttl_ms) * 1000)
    }
    /// Fully validate first. Preserve the selection by stable ID across reordering,
    /// and never renew the lifetime of a previous observation on a config edit.
    pub fn reload(&mut self, json: &str, now: u64) -> Result<(), String> {
        let next = WeaponConfig::parse(json, &self.config.package)?;
        self.sync_epoch();
        let old = std::mem::replace(&mut self.config, next);
        self.pending = None;
        let selected = self.selection.and_then(|mut s| {
            if let Some((t, old_expiry)) = s.observation {
                let expires = old_expiry.min(self.expiry(t));
                if expires <= now {
                    return None;
                }
                s.observation = Some((t, expires));
            }
            s.index = self.index(&old.weapons[s.index].id)?;
            Some(s)
        });
        self.selection = None;
        self.publish(selected, now);
        Ok(())
    }

    pub fn manual(&mut self, id: &str, aim: Aim, now: u64) -> Result<(), String> {
        self.sync_epoch();
        if !self.config.enabled {
            return Err("枪械配置未启用".into());
        }
        let index = self.index(id).ok_or("枪械不存在或已禁用")?;
        self.paused = false;
        self.pending = None;
        self.publish(
            Some(Selection {
                index,
                aim,
                observation: None,
            }),
            now,
        );
        Ok(())
    }

    /// Both transitions invalidate the old request and leave manual mode.
    pub fn set_automatic(&mut self, enabled: bool, now: u64) {
        self.sync_epoch();
        self.paused = !enabled;
        self.pending = None;
        self.publish(None, now);
    }

    pub fn begin(&mut self, captured_us: u64) -> Option<Ticket> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if self.mode() != Mode::Automatic
            || captured_us < self.last_publish
            || self.pending.is_some_and(|(_, ts)| ts > captured_us)
        {
            return None;
        }
        let ticket = Ticket(NEXT.fetch_add(1, Ordering::Relaxed));
        self.pending = Some((ticket, captured_us));
        Some(ticket)
    }

    /// A rejected ticket cannot cancel a newer request. An accepted unknown
    /// observation *does* cancel the old weapon and starts a smooth fallback.
    pub fn complete(&mut self, ticket: Ticket, result: Observation<'_>, now: u64) -> bool {
        self.sync_epoch();
        let Some((pending, captured)) = self.pending else {
            return false;
        };
        if ticket != pending {
            return false;
        }
        self.pending = None;
        if now < captured || now >= self.expiry(captured) {
            return false;
        }
        let next = match result {
            Observation::Weapon(id, aim) => self.index(id).map(|index| Selection {
                index,
                aim,
                observation: Some((captured, self.expiry(captured))),
            }),
            _ => None,
        };
        self.publish(next, now);
        true
    }

    fn publish(&mut self, next: Option<Selection>, now: u64) {
        let r = self.config.recognition;
        let enabled = self.config.enabled && !self.paused;
        let next = next.filter(|_| enabled);
        let base = if enabled {
            Gains::from_profile(self.config.default, Aim::Unknown)
        } else {
            Gains::default()
        };
        let (target, duration, expires) = if let Some(s) = next {
            let aim_only = self
                .selection
                .is_some_and(|o| o.index == s.index && o.aim != s.aim);
            (
                Gains::from_profile(self.config.weapons[s.index].sensitivity, s.aim),
                if aim_only {
                    r.aim_transition_ms
                } else {
                    r.transition_ms
                },
                s.observation.map(|(_, expiry)| expiry),
            )
        } else {
            (base, r.fallback_ms, None)
        };
        self.last_publish = now.max(self.last_publish);
        self.selection = next;
        self.output.write(Snapshot {
            epoch: self.seen_epoch,
            at: self.last_publish,
            target,
            base,
            ramp_us: u64::from(duration) * 1000,
            return_us: u64::from(r.fallback_ms) * 1000,
            expires,
            disconnected: false,
        });
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.output.write(Snapshot {
            epoch: self.seen_epoch,
            disconnected: true,
            return_us: u64::from(self.config.recognition.fallback_ms) * 1000,
            ..Default::default()
        });
    }
}
