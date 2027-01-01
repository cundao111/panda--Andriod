//! Use presentation timestamps for the target layer. Never substitute panel refresh rate.
fn layers<'a>(text: &'a str, package: &str) -> Vec<&'a str> {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    let mut list: Vec<_> = text
        .lines()
        .filter(|line| {
            line.len() < 1024
                && !line.contains("Splash Screen")
                && !line.contains("Snapshot")
                && !line.contains("Starting ")
                && !line.starts_with('-')
                && !line.contains('\0')
                && line.split(|c| !part(c)).any(|s| s == package)
        })
        .collect();
    list.sort_by_key(|s| {
        (
            !s.contains("SurfaceView"),
            !s.contains("BLAST"),
            s.contains("ActivityRecord"),
        )
    });
    list
}
#[derive(Debug, PartialEq)]
struct Sample {
    last: u64,
    fps: u32,
}
fn frames(text: &str) -> Option<Sample> {
    let mut times = Vec::new();
    for line in text.lines() {
        let mut cols = line.split_whitespace();
        let (Some(_), Some(actual), Some(_), None) =
            (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        let Ok(n) = actual.parse::<u64>() else {
            continue;
        };
        if n > 0 && n < i64::MAX as u64 {
            times.push(n);
        }
    }
    times.sort_unstable();
    times.dedup();
    let last = *times.last()?;
    let start = times.partition_point(|n| last - n > 1_000_000_000);
    let span = last - times[start];
    if span < 100_000_000 || times.len() - start < 3 {
        return None;
    }
    let fps = (((times.len() - start - 1) as u64 * 1_000_000_000 + span / 2) / span) as u32;
    (1..=500).contains(&fps).then_some(Sample { last, fps })
}
#[cfg(any(target_os = "android", target_os = "linux"))]
pub mod worker {
    use super::*;
    use std::{
        process::{Command, Stdio},
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };
    fn dump(args: &[&str]) -> Option<String> {
        let output = Command::new("/system/bin/dumpsys")
            .args(["-t", "1", "SurfaceFlinger"])
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() || output.stdout.len() > 1024 * 1024 {
            return None;
        }
        String::from_utf8(output.stdout).ok()
    }
    pub struct Monitor {
        _stop: mpsc::Sender<()>,
        rx: mpsc::Receiver<(Instant, Option<u32>)>,
        reading: Option<(Instant, Option<u32>)>,
    }
    impl Monitor {
        pub fn start(pkg: String) -> Option<Self> {
            let (stop, quit) = mpsc::channel();
            let (tx, rx) = mpsc::sync_channel(2);
            thread::Builder::new()
                .name("frame-sample".into())
                .spawn(move || {
                    let mut cache = String::new();
                    let mut last = 0;
                    loop {
                        let mut reading = None;
                        let mut names = if cache.is_empty() {
                            dump(&["--list"])
                                .map(|s| {
                                    layers(&s, &pkg)
                                        .into_iter()
                                        .take(4)
                                        .map(String::from)
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default()
                        } else {
                            vec![std::mem::take(&mut cache)]
                        };
                        for layer in names.drain(..) {
                            if quit
                                .try_recv()
                                .is_err_and(|e| e == mpsc::TryRecvError::Disconnected)
                            {
                                return;
                            }
                            if let Some(v) =
                                dump(&["--latency", &layer]).as_deref().and_then(frames)
                            {
                                if v.last <= last {
                                    continue;
                                }
                                if last != 0 && v.last - last <= 3_000_000_000 {
                                    reading = Some(v.fps);
                                }
                                last = v.last;
                                cache = layer;
                                break;
                            }
                        }
                        if tx
                            .try_send((Instant::now(), reading))
                            .is_err_and(|e| matches!(e, mpsc::TrySendError::Disconnected(_)))
                        {
                            break;
                        }
                        if !matches!(
                            quit.recv_timeout(Duration::from_millis(if cache.is_empty() {
                                2200
                            } else {
                                850
                            })),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            break;
                        }
                    }
                })
                .ok()?;
            Some(Self {
                _stop: stop,
                rx,
                reading: None,
            })
        }
        pub fn read(&mut self) -> Option<u32> {
            while let Ok(s) = self.rx.try_recv() {
                self.reading = Some(s)
            }
            self.reading
                .filter(|s| s.0.elapsed() < Duration::from_millis(2600))?
                .1
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_layer() {
        let s="com.foo.extra/Game#33\nSurfaceView[com.foo/Game](BLAST)#7\nSplash Screen com.foo\ncom.foo/Main#4\n";
        assert_eq!(
            layers(s, "com.foo"),
            ["SurfaceView[com.foo/Game](BLAST)#7", "com.foo/Main#4"]
        );
        assert!(layers(s, "foo").is_empty());
    }
    #[test]
    fn thirty_fps_on_120hz() {
        let mut text = String::from("8333333\n0 0 0\n1 9223372036854775807 1\n");
        for i in (0..64u64).rev() {
            text.push_str(&format!("0 {} 1\n", 1 + i * 33333333));
        }
        text.push_str("0 1 1\n");
        assert_eq!(frames(&text).unwrap().fps, 30);
        assert!(frames("16666666\n10 11 12\n").is_none());
        assert!(frames("Permission Denial").is_none());
    }
}
