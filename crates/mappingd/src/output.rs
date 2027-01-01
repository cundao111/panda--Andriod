//! One writer per privileged session. All inputs and timers use this owner.
use mapping_engine::Engine;
use std::{
    io,
    time::{Duration, Instant},
};
use touch_injector::{Batch, Dispatcher, Display, FrameSink};

pub trait Output: FrameSink {
    fn setup(&mut self, d: Display) -> io::Result<()>;
    fn stop(&mut self);
    fn name(&self) -> &'static str;
}

pub struct Writer<'a, B: Output> {
    backend: &'a mut B,
    display: Option<Display>,
    dispatcher: Dispatcher,
    last_recovery: Option<Instant>,
    pub recoveries: u64,
}
impl<'a, B: Output> Writer<'a, B> {
    pub fn new(backend: &'a mut B) -> Self {
        Self {
            backend,
            display: None,
            dispatcher: Dispatcher::default(),
            last_recovery: None,
            recoveries: 0,
        }
    }
    pub fn name(&self) -> &'static str {
        self.backend.name()
    }
    pub fn setup(&mut self, d: Display) -> io::Result<()> {
        self.backend.setup(d)?;
        self.display = Some(d);
        self.last_recovery = None;
        Ok(())
    }
    pub fn run(&mut self, f: impl FnOnce(&mut Batch<'_, B>)) {
        self.dispatcher.dispatch(self.backend, f)
    }
    pub fn stop(&mut self, engine: &mut Option<Engine>) {
        if let Some(mut old) = engine.take() {
            self.run(|batch| old.clear(batch))
        }
        self.backend.stop();
        self.display = None;
        self.dispatcher = Dispatcher::default();
    }
    pub fn recover(&mut self, engine: &mut Engine) -> io::Result<()> {
        if !self.dispatcher.failed() {
            return Ok(());
        }
        // A rejected frame may already be partially visible. Cancel the whole
        // stream before forgetting IDs; never resume midway through an edge.
        self.backend.stop();
        engine.output_reset();
        if self
            .last_recovery
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return Err(io::Error::other("repeated touch output failure"));
        }
        let d = self.display.ok_or_else(|| io::Error::other("no display"))?;
        self.backend.setup(d)?;
        self.last_recovery = Some(Instant::now());
        self.dispatcher = Dispatcher::default();
        self.recoveries += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use config_schema::Profile;
    use input_types::{Event, Input, Phase, Touch};
    use touch_injector::Frame;

    #[derive(Default)]
    struct Mock {
        calls: usize,
        refuse: Option<usize>,
        resets: usize,
        committed: Vec<Touch>,
    }
    impl FrameSink for Mock {
        fn submit(&mut self, frame: Frame<'_>) -> bool {
            self.calls += 1;
            if self.refuse == Some(self.calls) {
                return false;
            }
            self.committed.extend_from_slice(frame.changes());
            true
        }
    }
    impl Output for Mock {
        fn name(&self) -> &'static str {
            "mock"
        }
        fn setup(&mut self, _: Display) -> io::Result<()> {
            Ok(())
        }
        fn stop(&mut self) {
            self.resets += 1;
            self.committed.clear()
        }
    }
    fn engine() -> Engine {
        Engine::new(Profile::parse(r#"{"package":"game.test","version":1,"width":1000,"height":1000,"bindings":[
        {"key":41,"at":{"x":0.7,"y":0.4},"action":{"type":"sight","sx":1,"sy":1,"radius":0.1,"smooth":0,"dead":0,"accel":0,"idle":150}},
        {"key":33,"at":{"x":0.1,"y":0.1},"action":{"type":"repeat","ms":1,"interval":1}}]}"#).unwrap()).unwrap()
    }
    fn send(w: &mut Writer<'_, Mock>, e: &mut Engine, input: Input, t: u64) {
        w.run(|out| e.event(Event { device: 1, input }, t, out));
    }
    #[test]
    fn recover_from_each_recenter_boundary_without_replaying_repeat() {
        for failure in 4..=6 {
            let mut backend = Mock {
                refuse: Some(failure),
                ..Default::default()
            };
            let mut writer = Writer::new(&mut backend);
            writer
                .setup(Display {
                    width: 1000,
                    height: 1000,
                    rotation: 0,
                })
                .unwrap();
            assert_eq!(writer.name(), "mock");
            let mut e = engine();
            send(&mut writer, &mut e, Input::Key(41, true), 0);
            send(&mut writer, &mut e, Input::Key(33, true), 1);
            send(&mut writer, &mut e, Input::Move(80, 0), 2);
            assert_eq!(writer.backend.calls, 3);
            // The repeating finger is due to lift in the same dispatch pass.
            send(&mut writer, &mut e, Input::Move(80, 0), 1001);
            assert!(writer.dispatcher.failed());
            assert_eq!(writer.backend.calls, failure);
            writer.recover(&mut e).unwrap();
            assert!(e.locked());
            assert_eq!(writer.recoveries, 1);
            assert_eq!(writer.backend.resets, 1);
            writer.run(|out| e.tick(500000, out));
            assert!(writer.backend.committed.is_empty());
            send(&mut writer, &mut e, Input::Move(3, 0), 500001);
            let v = &writer.backend.committed;
            assert_eq!(v.len(), 2);
            assert_eq!(
                (v[0].slot, v[0].phase, v[1].phase),
                (0, Phase::Down, Phase::Move)
            );
            assert_eq!(v[0].tracking, v[1].tracking);
            writer.backend.refuse = Some(writer.backend.calls + 1);
            send(&mut writer, &mut e, Input::Move(3, 0), 500002);
            assert!(writer.recover(&mut e).is_err());
            let mut live = Some(e);
            writer.stop(&mut live);
            assert!(live.is_none());
            assert!(writer.backend.committed.is_empty());
        }
    }
}
