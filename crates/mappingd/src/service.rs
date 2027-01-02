use super::output::{Output, Writer};
use daemon_ipc::{self as ipc, Command};
use input_capture::Devices;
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
use touch_injector::{Display, Frame, FrameSink, Uinput};
#[derive(Default)]
struct Native(Option<Uinput>);
impl FrameSink for Native {
    fn submit(&mut self, frame: Frame<'_>) -> bool {
        self.0.as_mut().is_some_and(|dev| dev.submit(frame))
    }
}
impl Output for Native {
    fn setup(&mut self, d: Display) -> io::Result<()> {
        self.0 = Some(Uinput::create(d)?);
        std::thread::sleep(Duration::from_millis(400));
        Ok(())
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
        let mut writer = Writer::new(out);
        let result = session(stream, &mut writer, &mut engine);
        writer.stop(&mut engine);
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
    out: &mut Writer<'_, impl Output>,
    engine: &mut Option<Engine>,
) -> io::Result<bool> {
    // Only one reply can be outstanding. A dead peer cannot stall touch dispatch.
    stream.set_nonblocking(true)?;
    let mut reader = ipc::FrameReader::default();
    let start = Instant::now();
    let clock = || start.elapsed().as_micros() as u64;
    let mut last = 0;
    let mut last_scan = 0;
    let mut seq = 0;
    let mut layout_seq = 0;
    let mut weapon_issue = String::new();
    let mut devices = Devices::default();
    let mut count = 0u64;
    let mut resets = 0u64;
    let mut monitor: Option<crate::fps::worker::Monitor> = None;
    let mut peak = 0u64;
    loop {
        let now = clock();
        if now - last > 2_500_000 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let mut handle = |event| {
            if let Some(e) = engine.as_mut() {
                count += 1;
                out.run(|batch| e.event(event, clock(), batch))
            }
        };
        if now - last_scan > 2_000_000 {
            devices.rescan(&mut handle);
            last_scan = now
        }
        devices.mouse_capture(engine.as_ref().is_some_and(Engine::capture_mouse))?;
        if let Some(e) = engine.as_mut() {
            out.run(|batch| e.mouse_available(devices.mouse_grabbed(), batch));
            out.recover(e)?;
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
                if event.input == input_types::Input::Reset {
                    resets += 1;
                }
                out.run(|batch| e.device_event(event, id, begin, batch));
                peak = peak.max(clock() - begin);
            }
        })?;
        if let Some(e) = engine.as_mut() {
            out.run(|batch| e.tick(clock(), batch));
            out.recover(e)?;
        }
        if !ready {
            continue;
        }
        let Some(req) = reader.receive(&mut stream)? else {
            continue;
        };
        if req.seq <= seq {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        seq = req.seq;
        last = clock();
        let mut shutdown = false;
        let mut error = String::new();
        match req.cmd {
            Command::Ping {
                select,
                session,
                observation,
            } => {
                if let Some(id) = select {
                    if layout_seq != session
                        || !engine
                            .as_mut()
                            .is_some_and(|e| e.select_weapon(&id, clock()))
                    {
                        error = "当前会话无法切换枪械".into()
                    }
                } else if let Some(o) = observation {
                    if layout_seq == session && o.id.len() <= 48 {
                        if let Some(e) = engine.as_mut() {
                            e.observe_weapon(o.revision, &o.id, o.age_ms, clock());
                        }
                    }
                }
            }
            Command::Pause | Command::Shutdown => {
                monitor = None;
                weapon_issue.clear();
                layout_seq = 0;
                shutdown = matches!(req.cmd, Command::Shutdown);
                devices.detach();
                out.stop(engine)
            }
            Command::Load {
                profile,
                fps,
                weapons,
            } => {
                monitor = None;
                let package = profile.package.clone();
                let d = Display {
                    width: profile.width,
                    height: profile.height,
                    rotation: profile.rotation,
                };
                match Engine::new(profile) {
                    Ok(mut next) => {
                        weapon_issue.clear();
                        if let Some(json) = weapons {
                            // A stale shortcut after a layout import must not disable the layout.
                            if let Err(issue) = next.enable_manual(&json, clock()) {
                                weapon_issue = issue;
                            }
                        }
                        layout_seq = seq;
                        devices.detach();
                        out.stop(engine);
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
        let vision = engine.as_mut().and_then(|e| e.vision_state(clock()));
        let reply = serde_json::json!({
            "vision":vision.map(|(auto,revision,wait)|serde_json::json!({"auto":auto,"revision":revision,"wait":wait})),
            "session":layout_seq,"weapon_issue":weapon_issue,
            "weapon":engine.as_ref().and_then(Engine::manual_status).map(|(id,name,ads)|serde_json::json!({"id":id,"name":name,"ads":ads})),
            "pointer":engine.as_ref().and_then(Engine::pointer),
            "hide":engine.as_ref().map_or(0,|e|e.hide_presses),
            "cycle":engine.as_ref().map_or(0,|e|e.layout_presses),
            "input_resets":resets,"recenters":engine.as_ref().map_or(0,Engine::recenters),
            "peak_us":peak, "recoveries":out.recoveries, "fps":monitor.as_mut().and_then(|m|m.read()),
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
