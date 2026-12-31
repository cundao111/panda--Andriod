#![forbid(unsafe_code)]
use config_schema::{Action, Profile};
use input_types::*;
use macro_runtime::Task;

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
    list: [Option<Slot>; CONTACTS],
    reserved: [Option<usize>; CONTACTS],
    seq: u16,
    rejected: u64,
}
impl Slots {
    fn reserve(&mut self, binding: usize, need: usize) -> bool {
        let mut available = [0; CONTACTS];
        let mut found = 0;
        for i in 0..CONTACTS {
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
            let available = (0..CONTACTS)
                .find(|&i| self.list[i].is_none() && self.reserved[i] == Some(o.binding))
                .or_else(|| {
                    (0..CONTACTS).find(|&i| self.list[i].is_none() && self.reserved[i].is_none())
                });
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
}
pub struct Engine {
    profile: Profile,
    states: Vec<State>,
    keys: [[bool; KEYS]; DEVICES],
    counts: [u8; KEYS],
    slots: Slots,
    locked: bool,
    enabled: bool,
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
        Ok(Self {
            states: vec![State::default(); profile.bindings.len()],
            profile,
            keys: [[false; KEYS]; DEVICES],
            counts: [0; KEYS],
            slots: Slots::default(),
            locked: false,
            enabled: true,
        })
    }
    pub fn locked(&self) -> bool {
        self.locked
    }
    pub fn capture_mouse(&self) -> bool {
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
    pub fn rejected(&self) -> u64 {
        self.slots.rejected
    }
    pub fn deadline(&self) -> Option<u64> {
        self.states.iter().filter_map(|s| s.next).min()
    }
    pub fn clear(&mut self, out: &mut impl Sink) {
        for (i, s) in self.states.iter_mut().enumerate() {
            self.slots.free(i, out);
            *s = State::default()
        }
        self.keys.fill([false; KEYS]);
        self.counts.fill(0);
        self.locked = false;
    }
    pub fn event(&mut self, e: Event, now: u64, out: &mut impl Sink) {
        let d = e.device as usize;
        if d >= DEVICES {
            return;
        }
        match e.input {
            Input::Gone | Input::Reset => {
                for k in 0..KEYS {
                    if self.keys[d][k] {
                        self.keys[d][k] = false;
                        self.counts[k] -= 1
                    }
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
                        self.slots.free(i, out);
                        *s = State::default();
                        if matches!(self.profile.bindings[i].action, Action::Sight { .. }) {
                            self.locked = false
                        }
                    }
                }
                self.reconcile(e.device, now, out);
            }
            Input::Key(68, true) => {
                self.clear(out);
                self.enabled = !self.enabled;
            }
            Input::Key(k, v) if self.enabled && (k as usize) < KEYS => {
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
                self.reconcile(e.device, now, out);
            }
            Input::Stick(axis, x, y) if self.enabled => {
                let ratio = self.profile.height as f32 / self.profile.width as f32;
                for (i, b) in self.profile.bindings.iter().enumerate() {
                    if let Action::Stick {
                        axis: a,
                        radius,
                        dead,
                        invert,
                    } = b.action
                    {
                        if a != axis {
                            continue;
                        }
                        let s = &mut self.states[i];
                        if s.source.is_some_and(|v| v != e.device) {
                            continue;
                        }
                        let len = x.hypot(y);
                        if len <= dead {
                            self.slots.up(owner(i), out);
                            s.source = None
                        } else {
                            let r = radius * (len.min(1.) - dead) / (1. - dead) / len;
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
                let cursor = self
                    .profile
                    .bindings
                    .iter()
                    .enumerate()
                    .any(|(i, b)| matches!(b.action, Action::Cursor) && self.states[i].pressed);
                let casting = self.profile.bindings.iter().enumerate().any(|(i, b)| {
                    matches!(b.action, Action::Cast { .. }) && self.states[i].pressed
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
                            let scale =
                                (1. + accel * len.min(100.) / 100.) / self.profile.height as f32;
                            s.fx = s.fx * smooth + x * sx * scale * (1. - smooth);
                            s.fy = s.fy * smooth + y * sy * scale * (1. - smooth);
                            if (s.dx + s.fx).abs() > radius || (s.dy + s.fy).abs() > radius {
                                self.slots.up(o, out);
                                s.dx = 0.;
                                s.dy = 0.;
                            }
                            if self.slots.find(o).is_none() {
                                self.slots.put(o, b.at, out);
                            }
                            s.dx += s.fx.clamp(-radius, radius);
                            s.dy += s.fy.clamp(-radius, radius);
                            self.slots.put(o, offset(b.at, s.dx, s.dy, aspect), out);
                            s.next = Some(now + u64::from(idle) * 1000);
                            s.source = Some(e.device);
                        }
                        Action::Cast { radius, .. } if s.pressed && !s.cancelled => {
                            s.dx += x as f32 / self.profile.height as f32;
                            s.dy += y as f32 / self.profile.height as f32;
                            let scale = (s.dx.hypot(s.dy) / radius).max(1.);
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
        let held = |k: u16| self.counts[k as usize] > 0;
        let aspect = self.profile.height as f32 / self.profile.width as f32;
        let mut reset_view = false;
        // Resolve the view switch before dependent bindings, regardless of editor order.
        for (i, b) in self.profile.bindings.iter().enumerate() {
            if matches!(b.action, Action::Sight { .. })
                && held(b.key)
                && b.modifiers.iter().all(|k| held(*k))
                && !self.states[i].pressed
            {
                self.locked = !self.locked;
                reset_view = true;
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
                    Action::Hold => {
                        self.slots.put(o, b.at, out);
                    }
                    Action::Cast { .. } => {
                        reset_view = true;
                        s.dx = 0.;
                        s.dy = 0.;
                        if !s.cancelled {
                            self.slots.put(o, b.at, out);
                        }
                    }
                    Action::Tap { ms } | Action::Repeat { ms, .. } => {
                        self.slots.up(o, out);
                        self.slots.put(o, b.at, out);
                        s.next = Some(now + u64::from(*ms) * 1000);
                    }
                    Action::Fire { .. } => {
                        self.slots.put(o, b.at, out);
                        s.index = 0;
                        s.dy = 0.;
                        s.next = Some(now + 50000);
                    }
                    Action::Macro { steps, .. } => {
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
                    Action::Tap { .. } | Action::Sight { .. } => (),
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
            for (i, b) in self.profile.bindings.iter().enumerate() {
                if matches!(b.action, Action::Sight { .. }) {
                    self.slots.free(i, out);
                    let s = &mut self.states[i];
                    s.dx = 0.;
                    s.dy = 0.;
                    s.fx = 0.;
                    s.fy = 0.;
                    s.next = None;
                }
            }
        }
    }
    pub fn tick(&mut self, now: u64, out: &mut impl Sink) {
        for (i, s) in self.states.iter_mut().enumerate() {
            let Some(due) = s.next else { continue };
            if due > now {
                continue;
            }
            let b = &self.profile.bindings[i];
            let o = owner(i);
            s.next = None;
            match &b.action {
                Action::Repeat { ms, interval } if s.pressed => {
                    if self.slots.find(o).is_some() {
                        self.slots.up(o, out);
                        s.next = Some(now + u64::from(*interval) * 1000)
                    } else {
                        self.slots.put(o, b.at, out);
                        s.next = Some(now + u64::from(*ms) * 1000)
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
                    if s.next.is_none() {
                        slots.free(i, out)
                    }
                }
                Action::Fire { recoil } => {
                    if let Some(speed) = recoil.get(s.index) {
                        s.dy += *speed as f32 / 10000.;
                        self.slots.put(o, b.at.shifted(0., s.dy), out);
                        s.index += 1;
                        s.next = Some(due + 50000)
                    }
                }
                _ => {
                    self.slots.up(o, out);
                    s.dx = 0.;
                    s.dy = 0.;
                    s.fx = 0.;
                    s.fy = 0.;
                }
            }
        }
    }
}
