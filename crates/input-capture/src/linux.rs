//! Linux and Android evdev ABI boundary. Never take exclusive ownership of a touchscreen.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};
fn query<const N: usize>(f: &File, n: u32) -> io::Result<[u8; N]> {
    let mut data = [0; N];
    let cmd = 0x80004500u32 | ((N as u32) << 16) | n;
    // SAFETY: EVIOC read request encodes exactly the writable array size. The fd is live.
    if unsafe { libc::ioctl(f.as_raw_fd(), cmd as _, data.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(data)
}
fn bit(b: &[u8], n: usize) -> bool {
    b[n / 8] & (1 << (n % 8)) != 0
}
struct Node {
    path: PathBuf,
    file: File,
    inode: u64,
    id: (u16, u16),
    decoder: Decoder,
    mouse: bool,
    grabbed: bool,
    grab_failed: bool,
    ranges: [(i32, i32); 18],
    right_z: bool,
}
impl Node {
    fn open(path: PathBuf) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(&path)?;
        let id = query::<8>(&file, 2)?;
        let bus = u16::from_ne_bytes([id[0], id[1]]);
        let keys = query::<96>(&file, 0x21)?;
        let abs = query::<8>(&file, 0x23)?;
        let rel = query::<8>(&file, 0x22)?;
        let external = matches!(bus, 3 | 5 | 6);
        let keyboard = bit(&keys, 30) && bit(&keys, 44) && bit(&keys, 28);
        let mouse = bit(&rel, 0) && bit(&rel, 1) && bit(&keys, 272);
        let gamepad = bit(&keys, 304) || bit(&keys, 288);
        if !external || bit(&abs, 53) || bit(&keys, 330) || !(keyboard || mouse || gamepad) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut ranges = [(0, 0); 18];
        for (i, r) in ranges.iter_mut().enumerate() {
            if bit(&abs, i) {
                if let Ok(a) = query::<24>(&file, 0x40 + i as u32) {
                    *r = (
                        i32::from_ne_bytes(a[4..8].try_into().unwrap()),
                        i32::from_ne_bytes(a[8..12].try_into().unwrap()),
                    );
                }
            }
        }
        let inode = file.metadata()?.ino();
        Ok(Self {
            file,
            path,
            inode,
            id: (
                u16::from_ne_bytes([id[2], id[3]]),
                u16::from_ne_bytes([id[4], id[5]]),
            ),
            decoder: Decoder::default(),
            mouse: mouse && !keyboard && !gamepad,
            grabbed: false,
            grab_failed: false,
            // Some HID pads expose their right stick on ABS_Z/RZ, not ABS_RX/RY.
            right_z: gamepad && bit(&abs, 2) && bit(&abs, 5) && !bit(&abs, 3) && !bit(&abs, 4),
            ranges,
        })
    }
    fn read(&mut self, mut send: impl FnMut(Input)) -> io::Result<()> {
        const SIZE: usize = std::mem::size_of::<libc::input_event>();
        let mut raw = [0u8; 64 * SIZE];
        let n = match self.file.read(&mut raw) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            r => r?,
        };
        if n == 0 || n % SIZE != 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        for record in raw[..n].as_chunks::<SIZE>().0 {
            let b = &record[SIZE - 8..];
            let ty = u16::from_ne_bytes([b[0], b[1]]);
            let code = u16::from_ne_bytes([b[2], b[3]]);
            self.decoder.feed(
                ty,
                if self.right_z && ty == 3 {
                    match code {
                        2 => 3,
                        5 => 4,
                        _ => code,
                    }
                } else {
                    code
                },
                i32::from_ne_bytes(b[4..].try_into().unwrap()),
                self.ranges.get(code as usize).copied().unwrap_or_default(),
                &mut send,
            )
        }
        Ok(())
    }
}
pub struct Devices {
    nodes: [Option<Node>; DEVICES],
    watch: Option<File>,
    dirty: bool,
    pub denied: usize,
}
impl Default for Devices {
    fn default() -> Self {
        // SAFETY: the returned descriptor is owned here and transferred once to File.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        let watch = if fd >= 0 {
            // SAFETY: fd is a newly created descriptor, and the watch string is a valid C string.
            let f = unsafe { File::from_raw_fd(fd) };
            // SAFETY: fd remains open and the path is static and NUL-terminated.
            let rc = unsafe {
                libc::inotify_add_watch(
                    fd,
                    c"/dev/input".as_ptr(),
                    libc::IN_CREATE | libc::IN_DELETE | libc::IN_ATTRIB,
                )
            };
            (rc >= 0).then_some(f)
        } else {
            None
        };
        Self {
            nodes: std::array::from_fn(|_| None),
            watch,
            dirty: true,
            denied: 0,
        }
    }
}
impl Devices {
    // Only a dedicated external mouse is eligible. Dropping its fd also releases EVIOCGRAB.
    pub fn mouse_capture(&mut self, enabled: bool) -> io::Result<()> {
        for n in self.nodes.iter_mut().flatten().filter(|n| n.mouse) {
            if !enabled {
                n.grab_failed = false;
            }
            if n.grabbed == enabled || n.grab_failed {
                continue;
            }
            // SAFETY: EVIOCGRAB takes an integer switch, not a user memory pointer.
            let rc =
                unsafe { libc::ioctl(n.file.as_raw_fd(), 0x40044590u32 as _, i32::from(enabled)) };
            if rc == 0 {
                n.grabbed = enabled;
            } else if enabled {
                n.grab_failed = true
            } else {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
    pub fn mouse_grabbed(&self) -> bool {
        self.nodes.iter().flatten().any(|n| n.grabbed)
    }
    pub fn detach(&mut self) {
        self.nodes = std::array::from_fn(|_| None);
        self.dirty = true;
    }
    pub fn len(&self) -> usize {
        self.nodes.iter().flatten().count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn rescan(&mut self, mut send: impl FnMut(Event)) {
        self.dirty = false;
        self.denied = 0;
        for (i, n) in self.nodes.iter_mut().enumerate() {
            if n.as_ref()
                .is_some_and(|x| fs::metadata(&x.path).map(|m| m.ino()).ok() != Some(x.inode))
            {
                *n = None;
                send(Event {
                    device: i as u8,
                    input: Input::Gone,
                })
            }
        }
        let Ok(dir) = fs::read_dir(Path::new("/dev/input")) else {
            self.denied = 1;
            return;
        };
        for item in dir.flatten() {
            if !item.file_name().as_encoded_bytes().starts_with(b"event") {
                continue;
            }
            let path = item.path();
            if self.nodes.iter().flatten().any(|n| n.path == path) {
                continue;
            }
            let Some(i) = self.nodes.iter().position(Option::is_none) else {
                break;
            };
            match Node::open(path) {
                Ok(n) => self.nodes[i] = Some(n),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => self.denied += 1,
                _ => (),
            }
        }
    }
    pub fn poll(
        &mut self,
        control: RawFd,
        active: bool,
        ms: i32,
        mut send: impl FnMut(Event, (u16, u16)),
    ) -> io::Result<bool> {
        if self.dirty {
            self.rescan(|event| send(event, (0, 0)))
        }
        let mut fds = [libc::pollfd {
            fd: -1,
            events: libc::POLLIN,
            revents: 0,
        }; DEVICES + 2];
        if active {
            for (i, n) in self.nodes.iter().enumerate() {
                if let Some(n) = n {
                    fds[i].fd = n.file.as_raw_fd()
                }
            }
        }
        if let Some(f) = &self.watch {
            fds[DEVICES].fd = f.as_raw_fd()
        }
        fds[DEVICES + 1].fd = control;
        // SAFETY: poll receives the exact number of initialized pollfd entries, only for the call.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, ms) } < 0 {
            return Err(io::Error::last_os_error());
        }
        if fds[DEVICES].revents != 0 {
            if let Some(w) = &mut self.watch {
                let _ = w.read(&mut [0; 4096]);
            }
            self.dirty = true
        }
        for (i, n) in self.nodes.iter_mut().enumerate() {
            if fds[i].revents == 0 {
                continue;
            }
            let Some(node) = n else { continue };
            let id = node.id;
            if node
                .read(|input| {
                    send(
                        Event {
                            device: i as u8,
                            input,
                        },
                        id,
                    )
                })
                .is_err()
            {
                *n = None;
                self.dirty = true;
                send(
                    Event {
                        device: i as u8,
                        input: Input::Gone,
                    },
                    id,
                );
            }
        }
        Ok(fds[DEVICES + 1].revents != 0)
    }
}
