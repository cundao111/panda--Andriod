#![forbid(unsafe_code)]
use config_schema::{Action, Profile, Step};
const POINTER: usize = usize::MAX;
const WHEEL: usize = usize::MAX - 1;
fn random_point(at: Point, r: f32, seed: &mut u32, aspect: f32) -> Point {
    if r == 0.0 {
        return at;
    }
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    let angle = (*seed & 65535) as f32 / 65535.0 * std::f32::consts::TAU;
    let distance = r * (((*seed >> 16) as f32) / 65535.0).sqrt();
    offset(at, distance * angle.cos(), distance * angle.sin(), aspect)
}

use input_types::*;
use macro_runtime::Task;
use weapon_runtime::{Controller, Manual, Reader};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    binding: usize,
    finger: u8,
}
#[derive(Clone, Copy)]
struct Slot {
    owner: Owner,
    id: u16,
    at: Point,
}
#[derive(Default)]
struct Slots {
    // A layout with Sight dedicates slot zero even while idle or unlocked.
    // This is an ownership rule, not a synthetic finger held against the screen.
    sight: Option<Owner>,
    list: [Option<Slot>; CONTACTS],
    reserved: [Option<usize>; CONTACTS],
    seq: u16,
    rejected: u64,
    recenters: u64,
}
impl Slots {
    fn shared(&self) -> std::ops::Range<usize> {
        usize::from(self.sight.is_some())..CONTACTS
    }
    fn reserve(&mut self, binding: usize, need: usize) -> bool {
        let mut available = [0; CONTACTS];
        let mut found = 0;
        for i in self.shared() {
            if self.list[i].is_none() && self.reserved[i].is_none() {
                available[found] = i;
                found += 1;
            }
        }
        if found < need {
            return false;
        }
        for &slot in &available[..need] {
            self.reserved[slot] = Some(binding);
        }
        true
    }
    fn find(&self, o: Owner) -> Option<usize> {
        self.list
            .iter()
            .position(|s| s.is_some_and(|v| v.owner == o))
    }
    fn put(&mut self, o: Owner, at: Point, out: &mut impl Sink) -> bool {
        let (idx, phase, id) = if let Some(i) = self.find(o) {
            let old = self.list[i].unwrap();
            if old.at == at {
                return true;
            }
            (i, Phase::Move, old.id)
        } else {
            let available = if self.sight == Some(o) {
                self.list[0].is_none().then_some(0)
            } else {
                self.shared()
                    .find(|&i| self.list[i].is_none() && self.reserved[i] == Some(o.binding))
                    .or_else(|| {
                        self.shared()
                            .find(|&i| self.list[i].is_none() && self.reserved[i].is_none())
                    })
            };
            let Some(i) = available else {
                self.rejected += 1;
                return false;
            };
            loop {
                self.seq = self.seq.wrapping_add(1);
                if !self.list.iter().flatten().any(|s| s.id == self.seq) {
                    break;
                }
            }
            (i, Phase::Down, self.seq)
        };
        self.list[idx] = Some(Slot { owner: o, id, at });
        out.emit(Touch {
            slot: idx as u8,
            tracking: id,
            phase,
            at,
        });
        true
    }
    // Called under a single dispatch borrow. Keep lifecycle transitions distinct:
    // ending the old stroke and starting a new tracking ID cannot share one SYN.
    fn slide_sight(
        &mut self,
        o: Owner,
        center: Point,
        target: Point,
        recenter: bool,
        out: &mut impl Sink,
    ) -> bool {
        debug_assert!(self.sight == Some(o));
        if recenter && self.find(o).is_some() {
            self.up(o, out);
            self.recenters += 1;
        }
        if self.find(o).is_none() && !self.put(o, center, out) {
            return false;
        }
        self.put(o, target, out)
    }
    fn up(&mut self, o: Owner, out: &mut impl Sink) {
        if let Some(i) = self.find(o) {
            let s = self.list[i].take().unwrap();
            out.emit(Touch {
                slot: i as u8,
                tracking: s.id,
                phase: Phase::Up,
                at: s.at,
            });
        }
    }
    fn free(&mut self, binding: usize, out: &mut impl Sink) {
        for i in 0..CONTACTS {
            if self.reserved[i] == Some(binding) {
                self.reserved[i] = None;
            }
            if let Some(s) = self.list[i] {
                if s.owner.binding == binding {
                    self.up(s.owner, out)
                }
            }
        }
    }
}
#[derive(Default, Clone)]
struct State {
    pressed: bool,
    next: Option<u64>,
    task: Task,
    source: Option<u8>,
    dx: f32,
    dy: f32,
    fx: f32,
    fy: f32,
    index: usize,
    cancelled: bool,
    last_flick: Option<(u64, i8)>,
    flicking: bool,
    generated: bool,
    fire_edge: Option<u64>,
    recoil_due: Option<u64>,
}
impl State {
    fn reset_motion(&mut self) {
        self.dx = 0.;
        self.dy = 0.;
        self.fx = 0.;
        self.fy = 0.;
        self.next = None;
    }
}
pub struct Engine {
    profile: Profile,
    weapon: Option<Reader>,
    manual: Option<Box<Manual>>,
    states: Vec<State>,
    keys: [[bool; KEYS]; DEVICES],
    counts: [u8; KEYS],
    slots: Slots,
    locked: bool,
    enabled: bool,
    virtual_keys: [u128; KEYS],
    cursor: Point,
    stick_cursor: Option<(u8, u64, f32, f32)>,
    mouse_available: bool,
    zoom: Option<(u64, bool, Point, u64)>,
    axes: [(f32, f32); 2],
    seed: u32,
    pub hide_presses: u32,
    pub layout_presses: u32,
}
fn owner(binding: usize) -> Owner {
    Owner { binding, finger: 0 }
}
fn offset(at: Point, x: f32, y: f32, a: f32) -> Point {
    at.shifted(x * a, y)
}
impl Engine {
    pub fn new(profile: Profile) -> Result<Self, String> {
        profile.validate()?;
        let sight = profile
            .bindings
            .iter()
            .position(|b| matches!(b.action, Action::Sight { .. }))
            .map(owner);
        Ok(Self {
            states: vec![State::default(); profile.bindings.len()],
            profile,
            weapon: None,
            manual: None,
            keys: [[false; KEYS]; DEVICES],
            counts: [0; KEYS],
            slots: Slots {
                sight,
                ..Default::default()
            },
            locked: false,
            enabled: true,
            virtual_keys: [0; KEYS],
            stick_cursor: None,
            mouse_available: true,
            cursor: Point::new(0.5, 0.5),
            zoom: None,
            axes: [(0., 0.); 2],
            seed: 12345678,
            hide_presses: 0,
            layout_presses: 0,
        })
    }
    /// Bind once at session creation. Move the controller to the control worker;
    /// later edits and changes use that handle and never reconstruct the engine.
    pub fn with_weapons(profile: Profile, config: &str) -> Result<(Self, Controller), String> {
        let mut engine = Self::new(profile)?;
        let (writer, reader) = Controller::new(&engine.profile.package, config)?;
        engine.weapon = Some(reader);
        Ok((engine, writer))
    }
    /// Only invoked at layout setup; switching a weapon never reloads that layout.
    pub fn enable_manual(&mut self, config: &str, now: u64) -> Result<(), String> {
        let (manual, reader) = Manual::new(&self.profile, config, now)?;
        self.manual = Some(Box::new(manual));
        self.weapon = Some(reader);
        Ok(())
    }
    pub fn manual_status(&self) -> Option<(&str, &str, bool)> {
        self.manual.as_deref().map(Manual::status)
    }
    pub fn vision_state(&mut self, now: u64) -> Option<(bool, u64, u64)> {
        let m = self.manual.as_mut()?;
        m.expire(now);
        Some(m.vision_state(now))
    }
    pub fn observe_weapon(&mut self, revision: u64, id: &str, age_ms: u64, now: u64) -> bool {
        self.enabled
            && self
                .manual
                .as_mut()
                .is_some_and(|m| m.observe(revision, id, age_ms, now))
    }
    pub fn select_weapon(&mut self, id: &str, now: u64) -> bool {
        self.enabled && self.manual.as_mut().is_some_and(|m| m.select(id, now))
    }
    pub fn locked(&self) -> bool {
        self.locked
    }
    pub fn pointer(&self) -> Option<Point> {
        (self.enabled
            && !self.locked
            && (self.profile.tuning.stick_cursor
                || (self.profile.tuning.cursor && self.mouse_available)))
            .then_some(self.cursor)
    }
    pub fn mouse_available(&mut self, available: bool, out: &mut impl Sink) {
        if self.mouse_available && !available && !self.profile.tuning.stick_cursor {
            self.slots.free(POINTER, out);
        }
        self.mouse_available = available;
    }
    pub fn calibration(&self, vendor: u16, product: u16) -> Option<&config_schema::Calibration> {
        self.profile
            .tuning
            .calibrations
            .iter()
            .find(|c| c.vendor == vendor && c.product == product)
    }
    pub fn capture_mouse(&self) -> bool {
        if (self.enabled && self.profile.tuning.cursor && !self.locked)
            || self
                .profile
                .bindings
                .iter()
                .zip(&self.states)
                .any(|(b, s)| {
                    s.pressed && matches!(b.action, Action::Look { .. } | Action::Hero { .. })
                })
        {
            return true;
        }
        self.locked
            && !self
                .profile
                .bindings
                .iter()
                .zip(&self.states)
                .any(|(b, s)| matches!(b.action, Action::Cursor) && s.pressed)
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn recenters(&self) -> u64 {
        self.slots.recenters
    }
    pub fn rejected(&self) -> u64 {
        self.slots.rejected
    }
    pub fn deadline(&self) -> Option<u64> {
        self.states
            .iter()
            .filter_map(|s| s.next)
            .min()
            .into_iter()
            .chain(self.zoom.map(|z| z.3))
            .chain(self.stick_cursor.map(|v| v.1))
            .min()
    }
    pub fn clear(&mut self, out: &mut impl Sink) {
        if let Some(reader) = &mut self.weapon {
            reader.clear();
        }
        if let Some(m) = self.manual.as_mut() {
            m.reset()
        }
        for (i, s) in self.states.iter_mut().enumerate() {
            self.slots.free(i, out);
            *s = State::default()
        }
        self.slots.free(POINTER, out);
        self.slots.free(WHEEL, out);
        self.zoom = None;
        self.stick_cursor = None;
        self.virtual_keys.fill(0);
        self.axes = [(0., 0.); 2];
        self.keys.fill([false; KEYS]);
        self.counts.fill(0);
        self.locked = false;
    }
    /// After backend cancellation, never replay pending key presses or macros.
    /// Re-arm only the mode; the first fresh physical delta starts a new stroke.
    pub fn output_reset(&mut self) {
        struct Discard;
        impl Sink for Discard {
            fn emit(&mut self, _: Touch) {}
        }
        let armed = self.enabled && self.locked;
        self.clear(&mut Discard);
        self.locked = armed;
    }
    pub fn device_event(&mut self, mut e: Event, id: (u16, u16), now: u64, out: &mut impl Sink) {
        let calibration = self.calibration(id.0, id.1);
        if let Input::Trigger(axis, amount) = e.input {
            if axis > 1 || !amount.is_finite() {
                return;
            }
            let threshold =
                calibration.and_then(|c| c.thresholds).unwrap_or([0.5; 2])[axis as usize];
            e.input = Input::Key(312 + axis as u16, amount >= threshold);
        }
        if let Some(c) = calibration {
            match &mut e.input {
                Input::Key(k, _) => {
                    if let Some([_, to]) = c.buttons.iter().find(|[from, _]| from == k) {
                        *k = *to
                    }
                }
                Input::Stick(axis, x, y) if *axis < 2 => {
                    let i = 2 * (*axis as usize);
                    *x = ((*x - c.center[i]) / c.span[i]).clamp(-1., 1.);
                    *y = ((*y - c.center[i + 1]) / c.span[i + 1]).clamp(-1., 1.);
                }
                _ => (),
            }
        }
        self.event(e, now, out);
    }
    pub fn event(&mut self, e: Event, now: u64, out: &mut impl Sink) {
        let d = e.device as usize;
        if d >= DEVICES {
            return;
        }
        match e.input {
            Input::Gone | Input::Reset => {
                if self.stick_cursor.is_some_and(|v| v.0 == e.device) {
                    self.stick_cursor = None;
                }
                self.slots.free(POINTER, out);
                self.slots.free(WHEEL, out);
                self.zoom = None;
                self.axes = [(0., 0.); 2];
                for k in 0..KEYS {
                    if self.keys[d][k] {
                        self.keys[d][k] = false;
                        self.counts[k] -= 1
                    }
                }
                if let Some(m) = self.manual.as_mut() {
                    m.device_reset(&self.counts, now)
                }
                for (i, s) in self.states.iter_mut().enumerate() {
                    if s.source == Some(e.device) {
                        // A second keyboard can hold the same key after the original is unplugged.
                        let b = &self.profile.bindings[i];
                        if s.pressed
                            && !matches!(b.action, Action::Stick { .. } | Action::Sight { .. })
                            && self.counts[b.key as usize] != 0
                            && b.modifiers.iter().all(|k| self.counts[*k as usize] > 0)
                        {
                            s.source = self
                                .keys
                                .iter()
                                .position(|keys| keys[b.key as usize])
                                .map(|v| v as u8);
                            continue;
                        }
                        if s.generated {
                            for mask in &mut self.virtual_keys {
                                *mask &= !(1u128 << i)
                            }
                        }
                        self.slots.free(i, out);
                        *s = State::default();
                        if matches!(self.profile.bindings[i].action, Action::Sight { .. }) {
                            // SYN_DROPPED invalidates the contact, not the requested mode.
                            if e.input == Input::Gone {
                                self.locked = false;
                            } else {
                                s.source = Some(e.device);
                            }
                            // A held toggle on another device is not a fresh press.
                            let held = |k: u16| {
                                self.counts[k as usize] > 0 || self.virtual_keys[k as usize] != 0
                            };
                            s.pressed = held(b.key) && b.modifiers.iter().all(|k| held(*k));
                        }
                    }
                }
                self.reconcile(e.device, now, out);
            }
            Input::Trigger(..) => return self.device_event(e, (u16::MAX, u16::MAX), now, out),
            Input::Key(68, true) => {
                self.clear(out);
                self.enabled = !self.enabled;
            }
            Input::Key(k, v) if self.enabled && (k as usize) < KEYS => {
                if k == self.profile.tuning.zoom_key && !v {
                    self.slots.free(WHEEL, out);
                    self.zoom = None;
                }
                if self.profile.tuning.zoom_key != 0
                    && self.counts[self.profile.tuning.zoom_key as usize] != 0
                    && matches!(k, WHEEL_UP | WHEEL_DOWN)
                {
                    if v {
                        self.slots.free(WHEEL, out);
                        self.zoom = None;
                        if self.slots.reserve(WHEEL, 2) {
                            let center = if self.pointer().is_some() {
                                self.cursor
                            } else {
                                Point::new(0.5, 0.5)
                            };
                            self.zoom = Some((now, k == WHEEL_UP, center, now));
                        } else {
                            self.slots.rejected += 1
                        }
                    }
                    self.tick(now, out);
                    return;
                }
                if v && k != 0 && k == self.profile.tuning.hide_key {
                    self.hide_presses = self.hide_presses.wrapping_add(1);
                    return;
                }
                if v && k != 0 && k == self.profile.tuning.layout_key {
                    self.layout_presses = self.layout_presses.wrapping_add(1);
                    return;
                }
                if (k != 0 && k == self.profile.tuning.cursor_click)
                    || (k == 272
                        && self.mouse_available
                        && self.profile.tuning.cursor
                        && !self
                            .profile
                            .bindings
                            .iter()
                            .any(|b| b.key == 272 && !matches!(b.action, Action::Fire { .. })))
                {
                    if !v {
                        self.slots.free(POINTER, out)
                    } else if self.pointer().is_some() {
                        self.slots.put(owner(POINTER), self.cursor, out);
                    }
                }
                let k = k as usize;
                if self.keys[d][k] == v {
                    return;
                }
                self.keys[d][k] = v;
                if v {
                    self.counts[k] += 1
                } else {
                    self.counts[k] -= 1
                }
                if self.counts[k] == u8::from(v) {
                    if let Some(m) = self.manual.as_mut() {
                        m.edge(k as u16, v, now)
                    }
                }
                self.reconcile(e.device, now, out);
            }
            Input::Stick(axis, x, y)
                if self.enabled && axis < 2 && x.is_finite() && y.is_finite() =>
            {
                self.axes[axis as usize] = (x, y);
                let as_cursor = axis == 1 && self.profile.tuning.stick_cursor && !self.locked;
                if as_cursor {
                    let len = x.hypot(y);
                    if len < 0.15 {
                        self.stick_cursor = None;
                    } else {
                        let next = self.stick_cursor.map_or(now, |s| s.1);
                        let velocity = 7.0 * ((len.min(1.) - 0.15) / 0.85).powi(2) / len;
                        self.stick_cursor = Some((e.device, next, x * velocity, y * velocity));
                    }
                }
                let ratio = self.profile.height as f32 / self.profile.width as f32;
                for (i, b) in self.profile.bindings.iter().enumerate() {
                    if let Action::Cast { radius, .. } = b.action {
                        let state = &self.states[i];
                        if b.params.direction == axis + 1 && state.pressed && !state.cancelled {
                            let r = radius / x.hypot(y).max(1.);
                            self.slots
                                .put(owner(i), offset(b.at, x * r, y * r, ratio), out);
                        }
                    }
                    if let Action::Stick {
                        axis: a,
                        radius,
                        dead,
                        invert,
                    } = b.action
                    {
                        if a != axis || as_cursor {
                            continue;
                        }
                        let s = &mut self.states[i];
                        if s.source.is_some_and(|v| v != e.device) {
                            continue;
                        }
                        let len = x.hypot(y);
                        if self.profile.tuning.quick_turn && axis == 1 {
                            if x.abs() > 0.85 && !s.flicking {
                                let sign = x.signum() as i8;
                                if s.last_flick.is_some_and(|(t, dir)| {
                                    dir == sign && now.saturating_sub(t) <= 280000
                                }) {
                                    self.slots.up(owner(i), out);
                                    self.slots.put(owner(i), b.at, out);
                                    self.slots.put(
                                        owner(i),
                                        b.at.shifted(x.signum() * 0.42, 0.),
                                        out,
                                    );
                                    self.slots.up(owner(i), out);
                                    s.last_flick = None;
                                } else {
                                    s.last_flick = Some((now, sign))
                                }
                                s.flicking = true
                            }
                            if len <= dead {
                                s.flicking = false;
                            }
                        }
                        if len <= dead {
                            self.slots.up(owner(i), out);
                            s.source = None
                        } else {
                            let precision = self.profile.tuning.precision;
                            let gain = if axis == 1
                                && precision != 0
                                && self.counts[precision as usize] > 0
                            {
                                self.profile.tuning.precision_percent.max(1) as f32 / 100.
                            } else {
                                1.
                            };
                            let r = gain * radius * (len.min(1.) - dead) / (1. - dead) / len;
                            s.source = Some(e.device);
                            self.slots.put(
                                owner(i),
                                offset(b.at, x * r, if invert { -y * r } else { y * r }, ratio),
                                out,
                            );
                        }
                    }
                }
            }
            Input::Move(x, y) if self.enabled => {
                let aspect = self.profile.height as f32 / self.profile.width as f32;
                let gain = if self.profile.tuning.cursor_speed == 0 {
                    1.
                } else {
                    self.profile.tuning.cursor_speed as f32 / 100.
                };
                let width = self.profile.width as f32;
                let height = self.profile.height as f32;
                if !self.locked && (self.mouse_available || !self.profile.tuning.stick_cursor) {
                    self.cursor = self
                        .cursor
                        .shifted(x as f32 * gain / width, y as f32 * gain / height);
                    if self.slots.find(owner(POINTER)).is_some() {
                        self.slots.put(owner(POINTER), self.cursor, out);
                    }
                }
                let cursor = self
                    .profile
                    .bindings
                    .iter()
                    .enumerate()
                    .any(|(i, b)| matches!(b.action, Action::Cursor) && self.states[i].pressed);
                let casting = self.profile.bindings.iter().enumerate().any(|(i, b)| {
                    matches!(
                        b.action,
                        Action::Cast { .. } | Action::Look { .. } | Action::Hero { .. }
                    ) && self.states[i].pressed
                });
                for (i, b) in self.profile.bindings.iter().enumerate() {
                    let s = &mut self.states[i];
                    let o = owner(i);
                    match b.action {
                        Action::Sight {
                            sx,
                            sy,
                            radius,
                            dead,
                            smooth,
                            accel,
                            idle,
                        } if self.locked && !cursor && !casting => {
                            let (x, y) = (x as f32, y as f32);
                            let len = x.hypot(y);
                            if len <= dead {
                                continue;
                            }
                            let precision = self.profile.tuning.precision;
                            let gain = if precision != 0 && self.counts[precision as usize] > 0 {
                                self.profile.tuning.precision_percent.max(1) as f32 / 100.
                            } else {
                                1.
                            };
                            let scale = gain * (1. + accel * len.min(100.) / 100.) / height;
                            // Scale only the new delta. Preserve accumulated position,
                            // filter history, slot ownership and the existing idle timer.
                            let gains = self
                                .weapon
                                .as_mut()
                                .map(|w| w.sample(now))
                                .unwrap_or_default();
                            s.fx = s.fx * smooth + x * sx * gains.x * scale * (1. - smooth);
                            s.fy = s.fy * smooth + y * sy * gains.y * scale * (1. - smooth);
                            let [l, t, r, bt] = b.params.bounds.unwrap_or([0., 0., 1., 1.]);
                            let left = ((l - b.at.x) / aspect).max(-radius);
                            let right = ((r - b.at.x) / aspect).min(radius);
                            let top = (t - b.at.y).max(-radius);
                            let bottom = (bt - b.at.y).min(radius);
                            let recenter = !self.profile.tuning.stop_at_edge
                                && (!(left..=right).contains(&(s.dx + s.fx))
                                    || !(top..=bottom).contains(&(s.dy + s.fy)));
                            let (dx, dy) = if recenter { (0., 0.) } else { (s.dx, s.dy) };
                            let dx = (dx + s.fx).clamp(left, right);
                            let dy = (dy + s.fy).clamp(top, bottom);
                            if !self.slots.slide_sight(
                                o,
                                b.at,
                                offset(b.at, dx, dy, aspect),
                                recenter,
                                out,
                            ) {
                                s.reset_motion();
                                continue;
                            }
                            s.dx = dx;
                            s.dy = dy;
                            s.next = (idle > 0).then_some(now + u64::from(idle) * 1000);
                            s.source = Some(e.device);
                        }
                        Action::Hero { radius } if s.pressed => {
                            let dx = (self.cursor.x - 0.5) / aspect;
                            let dy = self.cursor.y - 0.5;
                            let r = radius / dx.hypot(dy).max(0.001);
                            self.slots.put(o, offset(b.at, dx * r, dy * r, aspect), out);
                        }
                        Action::Cast { radius, .. } | Action::Look { radius, .. }
                            if s.pressed && !s.cancelled && b.params.direction == 0 =>
                        {
                            s.dx += x as f32 / self.profile.height as f32;
                            s.dy += y as f32 / self.profile.height as f32;
                            let scale = if matches!(b.action, Action::Look { ring: true, .. }) {
                                (s.dx.hypot(s.dy) / radius).max(0.001)
                            } else {
                                (s.dx.hypot(s.dy) / radius).max(1.)
                            };
                            s.dx /= scale;
                            s.dy /= scale;
                            self.slots.put(o, offset(b.at, s.dx, s.dy, aspect), out);
                        }
                        _ => (),
                    }
                }
            }
            _ => (),
        }
        self.tick(now, out)
    }
    fn reconcile(&mut self, device: u8, now: u64, out: &mut impl Sink) {
        let held =
            |k: u16| k != 0 && (self.counts[k as usize] > 0 || self.virtual_keys[k as usize] != 0);
        let aspect = self.profile.height as f32 / self.profile.width as f32;
        let mut reset_view = false;
        // Resolve the view switch before dependent bindings, regardless of editor order.
        for (i, b) in self.profile.bindings.iter().enumerate() {
            if matches!(
                b.action,
                Action::Sight { .. } | Action::Menu | Action::ExitVehicle
            ) && held(b.key)
                && b.modifiers.iter().all(|k| held(*k))
                && !self.states[i].pressed
            {
                let next = matches!(b.action, Action::ExitVehicle) || !self.locked;
                reset_view |= self.locked != next;
                self.locked = next;
            }
        }
        for (i, b) in self.profile.bindings.iter().enumerate() {
            let o = owner(i);
            let s = &mut self.states[i];
            let mods = b.modifiers.iter().all(|k| held(*k));
            if let Action::Pad {
                keys: [w, a, down, d],
                radius,
            } = b.action
            {
                let x = (held(d) as i8 - held(a) as i8) as f32;
                let y = (held(down) as i8 - held(w) as i8) as f32;
                let len = x.hypot(y);
                let radius = if held(self.profile.tuning.walk) {
                    radius * 0.45
                } else if held(self.profile.tuning.sprint) {
                    (radius * 1.45).min(1.)
                } else {
                    radius
                };
                if !mods || len == 0. {
                    self.slots.up(o, out)
                } else {
                    self.slots.put(
                        o,
                        offset(b.at, x * radius / len, y * radius / len, aspect),
                        out,
                    );
                }
                continue;
            }
            if matches!(b.action, Action::Stick { .. }) {
                continue;
            }
            let on =
                mods && held(b.key) && (!matches!(b.action, Action::Fire { .. }) || self.locked);
            if let Action::Cast { cancel, target, .. } = b.action {
                if on && held(cancel) && !s.cancelled {
                    if s.pressed {
                        self.slots.put(o, target, out);
                        self.slots.up(o, out)
                    }
                    s.cancelled = true;
                }
            }
            if s.pressed == on {
                continue;
            }
            s.pressed = on;
            if on {
                s.source = Some(device);
                match &b.action {
                    Action::Sight { .. } => (),
                    Action::Cursor => reset_view = true,
                    Action::Hold | Action::Menu | Action::ExitVehicle => {
                        self.slots.put(
                            o,
                            random_point(b.at, b.params.random, &mut self.seed, aspect),
                            out,
                        );
                    }
                    Action::Order {
                        points, ms, all, ..
                    } => {
                        self.slots.up(o, out);
                        if *all {
                            s.index = 0
                        }
                        if !self.slots.put(o, points[s.index % points.len()], out) {
                            s.next = None;
                            continue;
                        }
                        s.index = (s.index + 1) % points.len();
                        s.next = Some(now + u64::from(*ms) * 1000);
                    }
                    Action::Hero { radius } => {
                        reset_view = true;
                        let dx = (self.cursor.x - 0.5) / aspect;
                        let dy = self.cursor.y - 0.5;
                        let r = radius / dx.hypot(dy).max(0.001);
                        self.slots.put(o, b.at, out);
                        self.slots.put(o, offset(b.at, dx * r, dy * r, aspect), out);
                    }
                    Action::Look { .. } => {
                        reset_view = true;
                        s.dx = 0.;
                        s.dy = 0.;
                        self.slots.put(o, b.at, out);
                    }

                    Action::Cast { radius, .. } => {
                        reset_view = true;
                        s.dx = 0.;
                        s.dy = 0.;
                        if !s.cancelled {
                            self.slots.put(o, b.at, out);
                            match b.params.direction {
                                axis @ (1 | 2) => {
                                    let (x, y) = self.axes[axis as usize - 1];
                                    let r = radius / x.hypot(y).max(1.);
                                    self.slots.put(o, offset(b.at, x * r, y * r, aspect), out);
                                }
                                3 => {
                                    self.slots.up(o, out);
                                    s.cancelled = true;
                                }
                                _ => (),
                            }
                        }
                    }
                    Action::Tap { ms } | Action::Repeat { ms, .. } => {
                        self.slots.up(o, out);
                        let started = self.slots.put(
                            o,
                            random_point(b.at, b.params.random, &mut self.seed, aspect),
                            out,
                        );
                        s.index = 1;
                        s.next = started.then_some(now + u64::from(*ms) * 1000);
                    }
                    Action::Fire { .. } => {
                        self.slots.put(o, b.at, out);
                        s.index = 0;
                        s.dy = 0.;
                        s.recoil_due = Some(now + 50000);
                        s.fire_edge = (b.params.fire_ms > 0)
                            .then_some(now + u64::from(b.params.fire_ms) * 1000);
                        s.next = s.fire_edge.into_iter().chain(s.recoil_due).min();
                    }
                    Action::Macro { steps, .. } => {
                        if s.next.is_some() {
                            continue;
                        }
                        self.slots.free(i, out);
                        let mut required = 0;
                        let mut active = 0;
                        for step in steps {
                            match step {
                                config_schema::Step::Down { .. } => active += 1,
                                config_schema::Step::Up { .. } => active -= 1,
                                _ => (),
                            }
                            required = required.max(active)
                        }
                        if self.slots.reserve(i, required) {
                            s.task = Task::start(now);
                            s.next = Some(now);
                        } else {
                            self.slots.rejected += 1;
                            s.next = None;
                        }
                    }
                    _ => (),
                }
            } else {
                match &b.action {
                    Action::Tap { .. } | Action::Sight { .. } | Action::Order { .. } => (),
                    Action::Repeat { .. } if b.params.burst > 0 => (),
                    Action::Macro { .. } => {
                        if s.next.is_some() {
                            s.next = Some(now)
                        }
                    }
                    _ => {
                        self.slots.free(i, out);
                        *s = State::default();
                    }
                }
            }
        }
        if reset_view {
            self.reset_view(out)
        }
    }
    fn reset_view(&mut self, out: &mut impl Sink) {
        self.slots.free(POINTER, out);
        self.stick_cursor = None;
        if let Some(o) = self.slots.sight {
            self.slots.up(o, out);
            self.states[o.binding].reset_motion();
        }
        if self.profile.tuning.stick_cursor {
            for (i, b) in self.profile.bindings.iter().enumerate() {
                if matches!(b.action, Action::Stick { axis: 1, .. }) {
                    self.slots.free(i, out);
                    self.states[i] = State::default();
                }
            }
        }
    }
    pub fn tick(&mut self, now: u64, out: &mut impl Sink) {
        if let Some((device, _, x, y)) = self.stick_cursor.filter(|v| now >= v.1) {
            let gain = match self.profile.tuning.cursor_speed {
                0 => 1.0,
                n => n as f32 / 100.,
            };
            self.cursor = self.cursor.shifted(
                x * gain / self.profile.width as f32,
                y * gain / self.profile.height as f32,
            );
            if self.slots.find(owner(POINTER)).is_some() {
                self.slots.put(owner(POINTER), self.cursor, out);
            }
            self.stick_cursor = Some((device, now + 8000, x, y));
        }
        if let Some((due, expand, center, _)) = self.zoom.filter(|z| now >= z.3) {
            self.zoom = Some((due, expand, center, (now + 4000).min(due + 110000)));
            let dt = now.saturating_sub(due);
            let t = (dt as f32 / 110000.).min(1.);
            let span = if expand {
                0.035 + t * 0.12
            } else {
                0.155 - t * 0.12
            };
            for finger in 0..2 {
                self.slots.put(
                    Owner {
                        binding: WHEEL,
                        finger,
                    },
                    center.shifted(if finger == 0 { -span } else { span }, 0.),
                    out,
                );
            }
            if dt >= 110000 {
                self.slots.free(WHEEL, out);
                self.zoom = None;
            }
        }
        let mut changed = false;
        let mut mode = None;
        for (i, s) in self.states.iter_mut().enumerate() {
            let Some(due) = s.next else { continue };
            if due > now {
                continue;
            }
            let b = &self.profile.bindings[i];
            let o = owner(i);
            s.next = None;
            match &b.action {
                Action::Order {
                    points,
                    ms,
                    interval,
                    all,
                } => {
                    if self.slots.find(o).is_some() {
                        self.slots.up(o, out);
                        if *all && s.index != 0 {
                            s.next = Some(now + u64::from(*interval) * 1000)
                        }
                    } else if *all && self.slots.put(o, points[s.index], out) {
                        s.index = (s.index + 1) % points.len();
                        s.next = Some(now + u64::from(*ms) * 1000)
                    }
                }
                Action::Repeat { ms, interval } if s.pressed || b.params.burst > 0 => {
                    if self.slots.find(o).is_some() {
                        self.slots.up(o, out);
                        if b.params.burst == 0 || s.index < b.params.burst as usize {
                            s.next = Some(now + u64::from(*interval) * 1000)
                        }
                    } else {
                        if self.slots.put(
                            o,
                            random_point(
                                b.at,
                                b.params.random,
                                &mut self.seed,
                                self.profile.height as f32 / self.profile.width as f32,
                            ),
                            out,
                        ) {
                            s.index += 1;
                            s.next = Some(now + u64::from(*ms) * 1000)
                        }
                    }
                }
                Action::Macro { steps, repeat } => {
                    let slots = &mut self.slots;
                    s.next = s
                        .task
                        .poll(steps, *repeat, s.pressed, now, |finger, phase, at| {
                            let id = Owner { binding: i, finger };
                            if phase == Phase::Up {
                                slots.up(id, out);
                                true
                            } else {
                                slots.put(id, at, out)
                            }
                        });
                    let mask = 1u128 << i;
                    match s.task.signal.take() {
                        Some(Step::KeyDown { key }) => {
                            self.virtual_keys[key as usize] |= mask;
                            s.generated = true;
                            changed = true
                        }
                        Some(Step::KeyUp { key }) => {
                            self.virtual_keys[key as usize] &= !mask;
                            changed = true
                        }
                        Some(Step::Restore) => {
                            for v in &mut self.virtual_keys {
                                *v &= !mask
                            }
                            s.generated = false;
                            changed = true
                        }
                        Some(Step::Mode { locked }) => mode = Some(locked),
                        _ => (),
                    }
                    if s.next.is_none() {
                        if s.generated {
                            for v in &mut self.virtual_keys {
                                *v &= !mask
                            }
                            s.generated = false;
                            changed = true
                        }
                        slots.free(i, out)
                    }
                }
                Action::Fire { recoil } => {
                    if s.fire_edge.is_some_and(|t| t <= now) {
                        if self.slots.find(o).is_some() {
                            self.slots.up(o, out);
                            s.fire_edge = Some(now + 1000 * u64::from(b.params.fire_gap.max(1)))
                        } else {
                            self.slots.put(o, b.at.shifted(0., s.dy), out);
                            s.fire_edge = Some(now + 1000 * u64::from(b.params.fire_ms))
                        }
                    }
                    if s.recoil_due.is_some_and(|t| t <= now) {
                        s.recoil_due = None;
                        if let Some(speed) = recoil.get(s.index) {
                            if b.params.recoil_key == 0
                                || self.counts[b.params.recoil_key as usize] > 0
                            {
                                let factor =
                                    self.weapon.as_mut().map_or(1., |w| w.sample(now).recoil);
                                s.dy += *speed as f32 * factor / 10000.;
                                if self.slots.find(o).is_some() {
                                    self.slots.put(o, b.at.shifted(0., s.dy), out);
                                }
                            }
                            s.index += 1;
                            s.recoil_due = Some(now + 50000);
                        }
                    }
                    s.next = s.fire_edge.into_iter().chain(s.recoil_due).min();
                }
                _ => {
                    self.slots.up(o, out);
                    s.reset_motion();
                }
            }
        }

        if let Some(lock) = mode.filter(|v| *v != self.locked) {
            self.locked = lock;
            self.reset_view(out);
            changed = true;
        }
        if changed {
            self.reconcile(0, now, out)
        }
    }
}
