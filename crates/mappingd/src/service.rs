use daemon_ipc::{self as ipc, Command};
use input_capture::Devices;
use input_types::{Sink, Touch};
use mapping_engine::Engine;
#[cfg(target_os = "android")]
use std::os::android::net::SocketAddrExt;
#[cfg(target_os = "linux")]
use std::os::linux::net::SocketAddrExt;
use std::{
    io,
    os::{
        fd::AsRawFd,
        unix::net::{SocketAddr, UnixListener, UnixStream},
    },
    time::{Duration, Instant},
};
use touch_injector::{Display, Uinput};
pub trait Output: Sink {
    fn setup(&mut self, d: Display) -> io::Result<()>;
    fn failed(&self) -> bool;
    fn stop(&mut self);
    fn name(&self) -> &'static str;
}
#[derive(Default)]
struct Native(Option<Uinput>);
impl Sink for Native {
    fn emit(&mut self, t: Touch) {
        if let Some(dev) = self.0.as_mut() {
            dev.emit(t)
        }
    }
}
impl Output for Native {
    fn setup(&mut self, d: Display) -> io::Result<()> {
        self.0 = Some(Uinput::create(d)?);
        std::thread::sleep(Duration::from_millis(400));
        Ok(())
    }
    fn failed(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.failed)
    }
    fn stop(&mut self) {
        self.0 = None
    }
    fn name(&self) -> &'static str {
        "uinput"
    }
}
pub fn run_native(uid: u32) -> io::Result<()> {
    serve(uid, &mut Native::default())
}
pub fn serve(uid: u32, out: &mut impl Output) -> io::Result<()> {
    if uid < 10000 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let addr = SocketAddr::from_abstract_name(format!("flowmap.v1.{uid}"))?;
    let listener = UnixListener::bind_addr(&addr)?;
    for stream in listener.incoming() {
        let stream = stream?;
        if ipc::uid(&stream).ok() != Some(uid) {
            continue;
        }
        let mut engine = None;
        let result = session(stream, out, &mut engine);
        if let Some(e) = engine.as_mut() {
            e.clear(out)
        }
        out.stop();
        match result {
            Ok(true) => break,
            Err(e) => eprintln!("session ended: {e}"),
            _ => (),
        }
    }
    Ok(())
}
fn session(
    mut stream: UnixStream,
    out: &mut impl Output,
    engine: &mut Option<Engine>,
) -> io::Result<bool> {
    stream.set_read_timeout(Some(Duration::from_millis(600)))?;
    stream.set_write_timeout(Some(Duration::from_millis(600)))?;
    let start = Instant::now();
    let clock = || start.elapsed().as_micros() as u64;
    let mut last = 0;
    let mut last_scan = 0;
    let mut seq = 0;
    let mut devices = Devices::default();
    let mut count = 0u64;
    let mut monitor: Option<crate::fps::worker::Monitor> = None;
    let mut peak = 0u64;
    loop {
        let now = clock();
        if now - last > 2_500_000 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if out.failed() {
            return Err(io::Error::other("touch output failed"));
        }
        let mut handle = |event| {
            if let Some(e) = engine.as_mut() {
                count += 1;
                e.event(event, clock(), out)
            }
        };
        if now - last_scan > 2_000_000 {
            devices.rescan(&mut handle);
            last_scan = now
        }
        devices.mouse_capture(engine.as_ref().is_some_and(Engine::capture_mouse))?;
        if let Some(e) = engine.as_mut() {
            e.mouse_available(devices.mouse_grabbed(), out);
        }
        let wait = engine
            .as_ref()
            .and_then(Engine::deadline)
            .map(|d| d.saturating_sub(now).div_ceil(1000).min(100) as i32)
            .unwrap_or(100);
        let ready = devices.poll(stream.as_raw_fd(), engine.is_some(), wait, |event, id| {
            if let Some(e) = engine.as_mut() {
                count += 1;
                let begin = clock();
                e.device_event(event, id, begin, out);
                peak = peak.max(clock() - begin);
            }
        })?;
        if let Some(e) = engine.as_mut() {
            e.tick(clock(), out)
        }
        if !ready {
            continue;
        }
        let req = ipc::read(&mut stream)?;
        if req.seq <= seq {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        seq = req.seq;
        last = clock();
        let mut shutdown = false;
        let mut error = String::new();
        match req.cmd {
            Command::Ping => (),
            Command::Pause | Command::Shutdown => {
                monitor = None;
                shutdown = matches!(req.cmd, Command::Shutdown);
                if let Some(mut prev) = engine.take() {
                    prev.clear(out)
                }
                devices.detach();
                out.stop()
            }
            Command::Load { profile, fps } => {
                monitor = None;
                let package = profile.package.clone();
                let d = Display {
                    width: profile.width,
                    height: profile.height,
                    rotation: profile.rotation,
                };
                match Engine::new(profile) {
                    Ok(next) => {
                        if let Some(mut prev) = engine.take() {
                            prev.clear(out)
                        }
                        devices.detach();
                        out.stop();
                        match out.setup(d) {
                            Ok(()) => {
                                *engine = Some(next);
                                if fps {
                                    monitor = crate::fps::worker::Monitor::start(package);
                                }
                            }
                            Err(e) => error = e.to_string(),
                        }
                    }
                    Err(e) => error = e,
                }
            }
        }
        let reply = serde_json::json!({
            "pointer":engine.as_ref().and_then(Engine::pointer),
            "hide":engine.as_ref().map_or(0,|e|e.hide_presses),
            "cycle":engine.as_ref().map_or(0,|e|e.layout_presses),
            "peak_us":peak, "fps":monitor.as_mut().and_then(|m|m.read()),
            "grabbed": devices.mouse_grabbed(), "seq":seq, "error":error,
            "devices":devices.len(), "denied":devices.denied, "backend":out.name(), "events":count,
            "active":engine.is_some(), "enabled":engine.as_ref().is_some_and(Engine::enabled),
            "locked":engine.as_ref().is_some_and(Engine::locked),
            "refused":engine.as_ref().map_or(0,Engine::rejected)
        });
        ipc::write(&mut stream, reply.to_string().as_bytes())?;
        if shutdown {
            return Ok(true);
        }
    }
}
