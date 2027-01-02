//! Capture/control-side API. No calls here belong on the evdev thread.
//! Bounded latest-frame mailboxes; no backlogged frames or idle polling.
use super::{Image, Label, Recognizer, Reject, WeaponRecognizer};
use config_schema::weapon::HudLayout;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Job {
    sequence: u64,
    image: Arc<Image>,
    layout: Option<HudLayout>,
    matcher: Arc<Recognizer>,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub sequence: u64,
    pub label: Option<Label>,
    pub slot: Option<Label>,
    pub aim: Option<Label>,
    pub rejection: Option<Reject>,
    pub score: f32,
    pub runner_up: f32,
    pub elapsed: Duration,
}
impl Job {
    fn run(self) -> Report {
        let start = Instant::now();
        let f = self.image.frame();
        let (d, slot, aim) = if let Some(layout) = self.layout {
            let h = self.matcher.hud(f, &layout);
            (
                h.held,
                h.slot.label.cloned(),
                h.aim.and_then(|a| a.label.cloned()),
            )
        } else {
            (self.matcher.recognize(f), None, None)
        };
        Report {
            sequence: self.sequence,
            label: d.label.cloned(),
            slot,
            aim,
            rejection: d.rejection,
            score: d.score,
            runner_up: d.runner_up,
            elapsed: start.elapsed(),
        }
    }
}

pub struct Worker {
    jobs: triple_buffer::Input<Option<Job>>,
    results: triple_buffer::Output<Option<Report>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    sequence: u64,
    matcher: Arc<Recognizer>,
}
impl Worker {
    pub fn spawn(matcher: Recognizer) -> std::io::Result<Self> {
        let (jobs, mut input) = triple_buffer::triple_buffer(&None::<Job>);
        let (mut output, results) = triple_buffer::triple_buffer(&None);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let handle = thread::Builder::new()
            .name("flow-vision".into())
            .spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    if !input.update() {
                        thread::park();
                        continue;
                    }
                    if let Some(job) = input.output_buffer_mut().take() {
                        output.write(Some(job.run()));
                    }
                }
            })?;
        Ok(Self {
            jobs,
            results,
            stop,
            handle: Some(handle),
            sequence: 0,
            matcher: Arc::new(matcher),
        })
    }
    /// None means the entire input is an already-selected icon. With a layout
    /// the selected slot must be determined independently from its marker.
    pub fn submit(&mut self, image: Arc<Image>, layout: Option<HudLayout>) -> u64 {
        self.sequence = self.sequence.wrapping_add(1);
        self.jobs.write(Some(Job {
            sequence: self.sequence,
            image,
            layout,
            matcher: self.matcher.clone(),
        }));
        if let Some(handle) = &self.handle {
            handle.thread().unpark()
        }
        self.sequence
    }
    pub fn replace(&mut self, matcher: Recognizer) {
        self.sequence = self.sequence.wrapping_add(1);
        self.matcher = Arc::new(matcher);
    }
    pub fn poll(&mut self) -> Option<Report> {
        if !self.results.update() {
            return None;
        }
        self.results
            .output_buffer_mut()
            .take()
            .filter(|r| r.sequence == self.sequence)
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}
