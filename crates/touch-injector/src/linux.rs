use super::*;
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::fd::AsRawFd,
};
fn control(file: &File, request: u32, n: i32) -> io::Result<()> {
    // SAFETY: UI_SET_*BIT and UI_DEV_CREATE/DESTROY take scalar arguments only.
    if unsafe { libc::ioctl(file.as_raw_fd(), request as _, n) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub struct Uinput {
    file: File,
    enc: Encoder,
    display: Display,
    pub failed: bool,
}
impl Uinput {
    pub fn create(display: Display) -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .or_else(|_| OpenOptions::new().write(true).open("/dev/input/uinput"))?;
        for (cmd, v) in [
            (100, 1),
            (100, 3),
            (101, 330),
            (103, 47),
            (103, 53),
            (103, 54),
            (103, 57),
            (110, 1),
        ] {
            control(&file, 0x40045500 | cmd, v)?
        }
        // Linux uinput_user_dev: 80 name bytes, four u16 ID fields, u32 effects, four ABS_CNT arrays.
        let mut desc = [0u8; 92 + 4 * 64 * 4];
        desc[..10].copy_from_slice(b"Arc Touch\0");
        desc[80..82].copy_from_slice(&6u16.to_ne_bytes());
        for (index, max) in [
            (47, 9i32),
            (53, display.width as i32 - 1),
            (54, display.height as i32 - 1),
            (57, 65535),
        ] {
            let off = 92 + index * 4;
            desc[off..off + 4].copy_from_slice(&max.to_ne_bytes());
        }
        let mut file = file;
        file.write_all(&desc)?;
        control(&file, 0x5501, 0)?;
        Ok(Self {
            file,
            display,
            enc: Encoder::default(),
            failed: false,
        })
    }
}
impl Sink for Uinput {
    fn emit(&mut self, t: Touch) {
        const N: usize = std::mem::size_of::<libc::input_event>();
        let mut bytes = [0u8; N * 6];
        let mut n = 0;
        self.enc.encode(t, self.display, |ty, k, v| {
            n += N;
            bytes[n - 8..n - 6].copy_from_slice(&ty.to_ne_bytes());
            bytes[n - 6..n - 4].copy_from_slice(&k.to_ne_bytes());
            bytes[n - 4..n].copy_from_slice(&v.to_ne_bytes());
        });
        if self.file.write_all(&bytes[..n]).is_err() {
            self.failed = true
        }
    }
}
impl Drop for Uinput {
    fn drop(&mut self) {
        let _ = control(&self.file, 0x5502, 0);
    }
}
