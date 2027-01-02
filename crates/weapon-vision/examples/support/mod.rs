//! Original abstract test glyphs, not captured game artwork. Every class has
//! the same central bar; variants differ in stock, grip, top and barrel.
use weapon_vision::{Frame, Label, Recognizer, HEIGHT, WIDTH};

pub fn glyph(id: usize, x: i32, y: i32) -> bool {
    if id >= 8 {
        return match id {
            8 => (x - 63).pow(2) + (y - 22).pow(2) < 15 * 15,
            9 => (x - 64).abs() * 2 + (y - 24).abs() * 3 < 52,
            10 => (12..110).contains(&x) && (14..30).contains(&y),
            _ => (x % 26 < 8 && (8..42).contains(&y)) || (18..26).contains(&y),
        };
    }
    let bar = (28..85).contains(&x) && (17..27).contains(&y);
    let stock = match id % 4 {
        0 => (6..35).contains(&x) && (17..(30 - x / 4)).contains(&y),
        1 => (14..34).contains(&x) && (15..23).contains(&y),
        2 => {
            (12..33).contains(&x) && (22..27).contains(&y)
                || (10..16).contains(&x) && (15..36).contains(&y)
        }
        _ => false,
    };
    let grip = match id % 4 {
        0 => (51..60).contains(&(x - y / 4)) && (25..42).contains(&y),
        1 => (70..80).contains(&(x + y / 3)) && (24..38).contains(&y),
        2 => (63..78).contains(&x) && (23..34).contains(&y),
        _ => (65..74).contains(&x) && (26..43).contains(&y),
    };
    let (start, end) = if id < 4 { (32, 53) } else { (58, 75) };
    let top = (start..end).contains(&x) && (9..19).contains(&y);
    let muzzle = (84..(if id < 4 { 121 } else { 98 })).contains(&x) && (18..22).contains(&y);
    bar || top
        || muzzle
        || stock
        || grip
        || ((46..54).contains(&(x + y / 3)) && (25..37).contains(&y))
}
pub fn clean(id: usize) -> Vec<u8> {
    (0..WIDTH * HEIGHT)
        .map(|i| {
            if glyph(id, (i % WIDTH) as i32, (i / WIDTH) as i32) {
                225
            } else {
                25
            }
        })
        .collect()
}
pub fn frame(bytes: &[u8]) -> Frame<'_> {
    Frame::gray(bytes, WIDTH, HEIGHT, WIDTH).unwrap()
}
pub fn class(i: usize) -> Label {
    Label::Weapon(format!("fixture_{i}"))
}
pub fn bank(count: usize) -> Recognizer {
    let mut r = Recognizer::new(Default::default()).unwrap();
    for i in 0..count {
        r.add(class(i % 8), frame(&clean(i % 8))).unwrap()
    }
    r
}
