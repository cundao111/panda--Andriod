//! One request and one response per big-endian length-prefixed JSON frame.
use config_schema::{Profile, MAX_BYTES};
use serde::Deserialize;
use std::io::{self, Read, Write};
#[derive(Debug, Deserialize)]
pub struct Request {
    pub v: u8,
    pub seq: u64,
    #[serde(flatten)]
    pub cmd: Command,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    Ping {
        #[serde(default)]
        select: Option<String>,
        #[serde(default)]
        session: u64,
        #[serde(default)]
        observation: Option<Observation>,
    },
    Load {
        profile: Profile,
        #[serde(default)]
        fps: bool,
        #[serde(default)]
        weapons: Option<String>,
    },
    Pause,
    Shutdown,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub revision: u64,
    pub id: String,
    pub age_ms: u64,
}
/// Keep partial headers and bodies between poll cycles. A delayed control
/// message must never hold up evdev events, release deadlines or recentering.
#[derive(Default)]
pub struct FrameReader {
    header: [u8; 4],
    filled: usize,
    body: Vec<u8>,
}
impl FrameReader {
    pub fn receive(&mut self, input: &mut impl Read) -> io::Result<Option<Request>> {
        loop {
            let dst = if self.filled < 4 {
                &mut self.header[self.filled..]
            } else {
                &mut self.body[self.filled - 4..]
            };
            match input.read(dst) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.filled += n,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(None)
                }
                Err(e) => return Err(e),
            }
            if self.filled == 4 {
                let n = u32::from_be_bytes(self.header) as usize;
                if n == 0 || n > MAX_BYTES * 2 + 1024 {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.body.resize(n, 0);
            }
            if self.filled == 4 + self.body.len() {
                self.filled = 0;
                let req: Request = serde_json::from_slice(&self.body).map_err(io::Error::other)?;
                if req.v != 1 {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                return Ok(Some(req));
            }
        }
    }
}
pub fn read(input: &mut impl Read) -> io::Result<Request> {
    FrameReader::default()
        .receive(input)?
        .ok_or(io::ErrorKind::WouldBlock.into())
}
pub fn write(out: &mut impl Write, data: &[u8]) -> io::Result<()> {
    if data.len() > MAX_BYTES * 2 + 1024 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(data)
}
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn uid(stream: &std::os::unix::net::UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
    // SAFETY: SO_PEERCRED returns a ucred and the passed length matches the writable object.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    if result != 0 || len as usize != std::mem::size_of_val(&cred) {
        return Err(io::Error::last_os_error());
    }
    Ok(cred.uid)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire() {
        let mut buf = Vec::new();
        write(&mut buf, br#"{"v":1,"seq":2,"op":"ping"}"#).unwrap();
        assert_eq!(read(&mut buf.as_slice()).unwrap().seq, 2);
        assert!(read(&mut [255u8; 4].as_slice()).is_err());
        assert!(read(&mut buf[..7].as_ref()).is_err());
    }
}
#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn android_load_and_protocol_version() {
        let data = include_str!("../../../examples/training.json");
        let mut packet = vec![];
        write(
            &mut packet,
            format!(r#"{{"v":1,"seq":3,"op":"load","profile":{data}}}"#).as_bytes(),
        )
        .unwrap();
        let Command::Load { profile, .. } = read(&mut packet.as_slice()).unwrap().cmd else {
            panic!("unexpected operation")
        };
        profile.validate().unwrap();
        let mut unsupported = vec![];
        write(&mut unsupported, br#"{"v":2,"seq":1,"op":"ping"}"#).unwrap();
        assert!(read(&mut unsupported.as_slice()).is_err());
    }
}

#[cfg(test)]
mod weapon_tests {
    use super::*;
    #[test]
    fn fragmented_selection_never_waits_for_a_partial_frame() {
        use std::os::unix::net::UnixStream;
        let (mut sender, mut socket) = UnixStream::pair().unwrap();
        socket.set_nonblocking(true).unwrap();
        let mut reader = FrameReader::default();
        let mut bytes = Vec::new();
        write(
            &mut bytes,
            br#"{"v":1,"seq":1,"op":"ping","session":7,"select":"m416"}"#,
        )
        .unwrap();
        for part in [&bytes[..1], &bytes[1..3], &bytes[3..4], &bytes[4..10]] {
            sender.write_all(part).unwrap();
            assert!(reader.receive(&mut socket).unwrap().is_none());
        }
        sender.write_all(&bytes[10..]).unwrap();
        write(&mut sender, br#"{"v":1,"seq":2,"op":"ping"}"#).unwrap();
        let first = reader.receive(&mut socket).unwrap().unwrap();
        assert!(matches!(first.cmd,Command::Ping{select:Some(id),session:7,..} if id=="m416"));
        assert_eq!(reader.receive(&mut socket).unwrap().unwrap().seq, 2);
        assert!(reader.receive(&mut socket).unwrap().is_none());
    }
    #[test]
    fn selection_and_global_reset_use_session_ping() {
        for id in ["", "m416"] {
            let mut buf = vec![];
            let msg = serde_json::json!({"v":1,"seq":5,"op":"ping","select":id,"session":3});
            write(&mut buf, msg.to_string().as_bytes()).unwrap();
            let req = read(&mut buf.as_slice()).unwrap();
            assert!(matches!(req.cmd,Command::Ping{select:Some(s),session:3,..} if s==id));
        }
    }
}

#[test]
fn capture_ping_carries_only_bounded_result_data() {
    let mut buf = vec![];
    write(&mut buf,br#"{"v":1,"seq":4,"op":"ping","session":2,"observation":{"id":"akm","revision":9,"age_ms":22}}"#).unwrap();
    let Command::Ping {
        session,
        observation: Some(o),
        select: None,
    } = read(&mut buf.as_slice()).unwrap().cmd
    else {
        panic!()
    };
    assert_eq!(
        (session, o.revision, o.age_ms, o.id.as_str()),
        (2, 9, 22, "akm")
    );
}
