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
pub fn read(input: &mut impl Read) -> io::Result<Request> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let n = u32::from_be_bytes(len) as usize;
    if n == 0 || n > MAX_BYTES * 2 + 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buf = vec![0; n];
    input.read_exact(&mut buf)?;
    let req: Request = serde_json::from_slice(&buf).map_err(io::Error::other)?;
    if req.v != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(req)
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
