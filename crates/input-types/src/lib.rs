#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};
pub const DEVICES: usize = 16;
pub const KEYS: usize = 800;
pub const CONTACTS: usize = 10;
pub const WHEEL_UP: u16 = 768;
pub const WHEEL_DOWN: u16 = 769;
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn valid(self) -> bool {
        (0.0..=1.0).contains(&self.x) && (0.0..=1.0).contains(&self.y)
    }
    pub fn shifted(self, x: f32, y: f32) -> Self {
        Self::new((self.x + x).clamp(0., 1.), (self.y + y).clamp(0., 1.))
    }
    pub fn lerp(self, to: Self, t: f32) -> Self {
        self.shifted((to.x - self.x) * t, (to.y - self.y) * t)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Key(u16, bool),
    Move(i32, i32),
    Stick(u8, f32, f32),
    Trigger(u8, f32),
    Gone,
    Reset,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub device: u8,
    pub input: Input,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Phase {
    Down,
    Move,
    Up,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub slot: u8,
    pub tracking: u16,
    pub phase: Phase,
    pub at: Point,
}
pub trait Sink {
    fn emit(&mut self, touch: Touch);
}
impl Sink for Vec<Touch> {
    fn emit(&mut self, t: Touch) {
        self.push(t)
    }
}
