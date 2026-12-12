//! Executes a [`Job`] against a [`Sink`] until a limit, a stop request or the
//! failsafe ends it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::model::*;

/// The operating-system surface the runner needs.
pub trait Sink {
    fn cursor(&mut self) -> Point;
    fn move_to(&mut self, p: Point);
    fn button(&mut self, button: Button, down: bool);
    fn wheel(&mut self, delta: i32);
    fn key(&mut self, vk: u16, down: bool);
    fn text_char(&mut self, c: char);
    /// Whether `p` is in a screen corner (the failsafe zone).
    fn is_corner(&mut self, p: Point) -> bool;
}

pub trait Clock {
    /// Monotonic time since an arbitrary origin.
    fn now(&self) -> Duration;
    fn sleep(&mut self, d: Duration);
}

pub struct SystemClock(Instant);

impl Default for SystemClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
    fn sleep(&mut self, d: Duration) {
        // Rust uses a high-resolution waitable timer on Windows.
        std::thread::sleep(d)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    Stopped,
    CountReached,
    TimeReached,
    Failsafe,
    NothingToDo,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub actions: u64,
    /// Running time, excluding the start countdown.
    pub elapsed_ms: u64,
    /// Remaining countdown; 0 once running.
    pub countdown_ms: u64,
}

/// Longest single sleep, so a stop request is noticed quickly.
const SLICE: Duration = Duration::from_millis(8);
/// Gap between the clicks of a double or triple click.
const MULTI_CLICK_GAP: Duration = Duration::from_millis(30);

type Flow = Result<(), StopReason>;

struct Run<'a, S: Sink, C: Clock, F: FnMut(Progress)> {
    sink: &'a mut S,
    clock: &'a mut C,
    stop: &'a AtomicBool,
    on_progress: F,
    failsafe: bool,
    deadline: Option<Duration>,
    started: Duration,
    progress: Progress,
    /// Where we last put the cursor; a click target in a corner is not a failsafe.
    placed: Option<Point>,
    held_keys: Vec<u16>,
    held_buttons: Vec<Button>,
}

impl<S: Sink, C: Clock, F: FnMut(Progress)> Run<'_, S, C, F> {
    fn check(&mut self) -> Flow {
        if self.stop.load(Ordering::SeqCst) {
            return Err(StopReason::Stopped);
        }
        if self.failsafe {
            let p = self.sink.cursor();
            if self.placed != Some(p) && self.sink.is_corner(p) {
                return Err(StopReason::Failsafe);
            }
        }
        if self.deadline.is_some_and(|d| self.clock.now() >= d) {
            return Err(StopReason::TimeReached);
        }
        Ok(())
    }

    fn report(&mut self) {
        self.progress.elapsed_ms = self.clock.now().saturating_sub(self.started).as_millis() as u64;
        (self.on_progress)(self.progress);
    }

    fn wait_until(&mut self, until: Duration) -> Flow {
        loop {
            self.check()?;
            let now = self.clock.now();
            if now >= until {
                return Ok(());
            }
            let mut step = (until - now).min(SLICE);
            if let Some(d) = self.deadline {
                step = step.min(d.saturating_sub(now));
            }
            self.clock.sleep(step);
            self.report();
        }
    }

    fn wait(&mut self, d: Duration) -> Flow {
        let until = self.clock.now() + d;
        self.wait_until(until)
    }

    fn move_to(&mut self, p: Point) {
        self.sink.move_to(p);
        // Read back: the OS clamps positions to the desktop.
        self.placed = Some(self.sink.cursor());
    }

    fn button(&mut self, b: Button, down: bool) {
        self.sink.button(b, down);
        if down {
            self.held_buttons.push(b);
        } else {
            self.held_buttons.retain(|&h| h != b);
        }
    }

    fn key(&mut self, vk: u16, down: bool) {
        self.sink.key(vk, down);
        if down {
            self.held_keys.push(vk);
        } else {
            self.held_keys.retain(|&h| h != vk);
        }
    }

    /// Never leave a key or button stuck down.
    fn release_all(&mut self) {
        while let Some(b) = self.held_buttons.pop() {
            self.sink.button(b, false);
        }
        while let Some(vk) = self.held_keys.pop() {
            self.sink.key(vk, false);
        }
    }

    fn click(&mut self, button: Button, hold_ms: u64) -> Flow {
        self.button(button, true);
        if hold_ms > 0 {
            self.wait(Duration::from_millis(hold_ms))?;
        }
        self.button(button, false);
        Ok(())
    }

    fn combo_down(&mut self, c: Combo) {
        for m in c.modifiers() {
            self.key(m, true);
        }
        self.key(c.vk, true);
    }

    fn combo_up(&mut self, c: Combo) {
        self.key(c.vk, false);
        let mods: Vec<u16> = c.modifiers().collect();
        for m in mods.into_iter().rev() {
            self.key(m, false);
        }
    }

    fn tap(&mut self, c: Combo, hold_ms: u64) -> Flow {
        self.combo_down(c);
        if hold_ms > 0 {
            self.wait(Duration::from_millis(hold_ms))?;
        }
        self.combo_up(c);
        Ok(())
    }

    fn type_text(&mut self, text: &str, delay_ms: u64) -> Flow {
        for c in text.chars().filter(|&c| c != '\r') {
            self.check()?;
            self.sink.text_char(c);
            if delay_ms > 0 {
                self.wait(Duration::from_millis(delay_ms))?;
            }
        }
        Ok(())
    }

    fn mouse_action(&mut self, m: &MouseCfg, index: u64) -> Flow {
        let base = match m.target {
            TargetKind::Cursor => None,
            TargetKind::Point => m.points.first().copied(),
            TargetKind::Path => m
                .points
                .get((index % m.points.len().max(1) as u64) as usize)
                .copied(),
        };
        if let Some(mut p) = base {
            if m.scatter_px > 0 {
                // Uniform over a disc, not a square.
                let r = m.scatter_px as f64 * fastrand::f64().sqrt();
                let a = fastrand::f64() * std::f64::consts::TAU;
                p.x += (r * a.cos()).round() as i32;
                p.y += (r * a.sin()).round() as i32;
            }
            self.move_to(p);
        }
        for i in 0..m.clicks.clamp(1, 3) {
            if i > 0 {
                self.wait(MULTI_CLICK_GAP)?;
            }
            self.click(m.button, m.hold_ms)?;
        }
        Ok(())
    }

    /// Move in small increments while a button is held so drags register.
    fn glide(&mut self, to: Point) -> Flow {
        let from = self.sink.cursor();
        if from == to {
            return Ok(());
        }
        const STEPS: i32 = 12;
        for i in 1..=STEPS {
            let p = Point {
                x: from.x + (to.x - from.x) * i / STEPS,
                y: from.y + (to.y - from.y) * i / STEPS,
            };
            self.move_to(p);
            self.wait(Duration::from_millis(5))?;
        }
        Ok(())
    }

    fn play(&mut self, mac: &Macro) -> Flow {
        let speed = if mac.speed.is_finite() {
            mac.speed.clamp(0.1, 20.0)
        } else {
            1.0
        };
        let scaled = |ms: u64| (ms as f64 / speed).round() as u64;
        for step in &mac.steps {
            self.check()?;
            match step {
                Step::Click {
                    x,
                    y,
                    button,
                    hold_ms,
                } => {
                    self.move_to(Point { x: *x, y: *y });
                    self.click(*button, scaled(*hold_ms))?;
                }
                Step::Move { x, y } => self.move_to(Point { x: *x, y: *y }),
                Step::MouseDown { x, y, button } => {
                    self.move_to(Point { x: *x, y: *y });
                    self.button(*button, true);
                }
                Step::MouseUp { x, y, button } => {
                    let to = Point { x: *x, y: *y };
                    if self.held_buttons.contains(button) {
                        self.glide(to)?;
                    } else {
                        self.move_to(to);
                    }
                    self.button(*button, false);
                }
                Step::Scroll { x, y, delta } => {
                    self.move_to(Point { x: *x, y: *y });
                    self.sink.wheel(*delta);
                }
                Step::KeyDown { vk } => self.key(*vk, true),
                Step::KeyUp { vk } => self.key(*vk, false),
                Step::Tap { combo } => self.tap(*combo, 0)?,
                Step::Text { text } => self.type_text(text, scaled(8))?,
                Step::Wait { ms } => self.wait(Duration::from_millis(scaled(*ms)))?,
            }
        }
        Ok(())
    }

    fn body(&mut self, job: &Job) -> Flow {
        let empty = match job.mode {
            Mode::Mouse => job.mouse.target != TargetKind::Cursor && job.mouse.points.is_empty(),
            Mode::Keyboard => match job.keys.action {
                KeyAction::Text => job.keys.text.is_empty(),
                _ => job.keys.combo.vk == 0,
            },
            Mode::Macro => job.macro_.steps.is_empty(),
        };
        if empty {
            return Err(StopReason::NothingToDo);
        }

        let delay = Duration::from_millis(job.limits.start_delay_ms);
        let go = self.clock.now() + delay;
        // The failsafe and stop button work during the countdown too.
        while self.clock.now() < go {
            self.check()?;
            let left = go - self.clock.now();
            self.progress.countdown_ms = left.as_millis() as u64;
            (self.on_progress)(self.progress);
            self.clock.sleep(left.min(SLICE));
        }
        self.progress.countdown_ms = 0;
        self.started = self.clock.now();
        if job.limits.duration_s > 0 {
            self.deadline = Some(self.started + Duration::from_secs(job.limits.duration_s));
        }

        if job.mode == Mode::Keyboard && job.keys.action == KeyAction::Hold {
            self.check()?;
            self.combo_down(job.keys.combo);
            self.progress.actions = 1;
            self.report();
            loop {
                self.wait(Duration::from_secs(1))?;
            }
        }

        let mut next = self.started;
        loop {
            self.wait_until(next)?;
            match job.mode {
                Mode::Mouse => self.mouse_action(&job.mouse, self.progress.actions)?,
                Mode::Keyboard if job.keys.action == KeyAction::Text => {
                    self.type_text(&job.keys.text, job.keys.char_delay_ms)?
                }
                Mode::Keyboard => self.tap(job.keys.combo, job.keys.hold_ms)?,
                Mode::Macro => self.play(&job.macro_)?,
            }
            self.progress.actions += 1;
            self.report();
            if job.limits.count > 0 && self.progress.actions >= job.limits.count {
                return Err(StopReason::CountReached);
            }

            // Macros have their own pause between loops.
            let (base_ms, jitter) = if job.mode == Mode::Macro {
                (job.macro_.pause_ms, 0)
            } else {
                (
                    job.timing.interval_ms,
                    job.timing.jitter_ms.min(3_600_000) as i64,
                )
            };
            let offset = if jitter > 0 {
                fastrand::i64(-jitter..=jitter)
            } else {
                0
            };
            let interval = (base_ms.min(86_400_000) as i64 + offset).max(MIN_INTERVAL_MS as i64);
            // Schedule from the previous deadline so timing does not drift, but
            // don't burst to catch up after a slow action. Macros pause *between*
            // loops, so they schedule from the end of the last one.
            let now = self.clock.now();
            let base = if job.mode == Mode::Macro { now } else { next };
            next = (base + Duration::from_millis(interval as u64)).max(now);
        }
    }
}

/// Run `job` on the current thread. Blocks until it ends.
pub fn run<S: Sink, C: Clock>(
    job: &Job,
    sink: &mut S,
    clock: &mut C,
    stop: &AtomicBool,
    on_progress: impl FnMut(Progress),
) -> (StopReason, Progress) {
    let started = clock.now();
    let mut r = Run {
        sink,
        clock,
        stop,
        on_progress,
        failsafe: job.failsafe,
        deadline: None,
        started,
        progress: Progress::default(),
        placed: None,
        held_keys: Vec::new(),
        held_buttons: Vec::new(),
    };
    let reason = match r.body(job) {
        Err(reason) => reason,
        Ok(()) => StopReason::Stopped,
    };
    r.release_all();
    r.report();
    r.progress.countdown_ms = 0;
    (reason, r.progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Debug, PartialEq, Clone)]
    enum Ev {
        Move(i32, i32),
        Button(Button, bool),
        Wheel(i32),
        Key(u16, bool),
        Char(char),
    }

    struct Mock {
        log: Vec<(u64, Ev)>,
        cursor: Point,
        time: Rc<Cell<u64>>,
        /// At this time the "user" shoves the cursor into the corner.
        corner_at_ms: Option<u64>,
    }

    struct MockClock(Rc<Cell<u64>>);

    impl Clock for MockClock {
        fn now(&self) -> Duration {
            Duration::from_micros(self.0.get())
        }
        fn sleep(&mut self, d: Duration) {
            self.0.set(self.0.get() + d.as_micros() as u64);
        }
    }

    impl Mock {
        fn push(&mut self, e: Ev) {
            self.log.push((self.time.get() / 1000, e));
        }
    }

    impl Sink for Mock {
        fn cursor(&mut self) -> Point {
            if self
                .corner_at_ms
                .is_some_and(|t| self.time.get() / 1000 >= t)
            {
                return Point { x: 0, y: 0 };
            }
            self.cursor
        }
        fn move_to(&mut self, p: Point) {
            self.cursor = p;
            self.push(Ev::Move(p.x, p.y));
        }
        fn button(&mut self, b: Button, down: bool) {
            self.push(Ev::Button(b, down));
        }
        fn wheel(&mut self, d: i32) {
            self.push(Ev::Wheel(d));
        }
        fn key(&mut self, vk: u16, down: bool) {
            self.push(Ev::Key(vk, down));
        }
        fn text_char(&mut self, c: char) {
            self.push(Ev::Char(c));
        }
        fn is_corner(&mut self, p: Point) -> bool {
            p == Point { x: 0, y: 0 }
        }
    }

    fn exec(job: &Job, corner_at_ms: Option<u64>) -> (StopReason, Progress, Vec<(u64, Ev)>) {
        let time = Rc::new(Cell::new(0));
        let mut sink = Mock {
            log: Vec::new(),
            cursor: Point { x: 500, y: 500 },
            time: time.clone(),
            corner_at_ms,
        };
        let stop = AtomicBool::new(false);
        let (reason, progress) = run(job, &mut sink, &mut MockClock(time), &stop, |_| {});
        (reason, progress, sink.log)
    }

    fn presses(log: &[(u64, Ev)]) -> Vec<u64> {
        log.iter()
            .filter(|(_, e)| matches!(e, Ev::Button(_, true)))
            .map(|(t, _)| *t)
            .collect()
    }

    #[test]
    fn count_limit_and_interval_are_exact() {
        let mut job = Job::default();
        job.limits.count = 5;
        job.timing.interval_ms = 100;
        let (reason, p, log) = exec(&job, None);
        assert_eq!(reason, StopReason::CountReached);
        assert_eq!(p.actions, 5);
        assert_eq!(presses(&log), vec![0, 100, 200, 300, 400]);
    }

    #[test]
    fn duration_limit_and_start_delay() {
        let mut job = Job::default();
        job.limits.duration_s = 1;
        job.limits.start_delay_ms = 500;
        job.timing.interval_ms = 300;
        let (reason, p, log) = exec(&job, None);
        assert_eq!(reason, StopReason::TimeReached);
        assert_eq!(presses(&log), vec![500, 800, 1100, 1400]);
        assert_eq!(p.elapsed_ms, 1000);
    }

    #[test]
    fn jitter_stays_in_range() {
        let mut job = Job::default();
        job.limits.count = 200;
        job.timing = Timing {
            interval_ms: 50,
            jitter_ms: 20,
        };
        let (_, _, log) = exec(&job, None);
        let gaps: Vec<u64> = presses(&log).windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|g| (29..=71).contains(g)), "{gaps:?}");
        assert!(gaps.iter().any(|&g| g != gaps[0]));
    }

    #[test]
    fn path_cycles_through_points() {
        let mut job = Job::default();
        job.limits.count = 3;
        job.mouse.target = TargetKind::Path;
        job.mouse.points = vec![Point { x: 10, y: 10 }, Point { x: 20, y: 20 }];
        let (_, _, log) = exec(&job, None);
        let moves: Vec<_> = log
            .iter()
            .filter_map(|(_, e)| match e {
                Ev::Move(x, _) => Some(*x),
                _ => None,
            })
            .collect();
        assert_eq!(moves, vec![10, 20, 10]);
    }

    #[test]
    fn double_click_is_one_action() {
        let mut job = Job::default();
        job.limits.count = 2;
        job.mouse.clicks = 2;
        let (_, p, log) = exec(&job, None);
        assert_eq!(p.actions, 2);
        assert_eq!(presses(&log).len(), 4);
    }

    #[test]
    fn corner_triggers_failsafe() {
        let job = Job::default();
        let (reason, _, _) = exec(&job, Some(450));
        assert_eq!(reason, StopReason::Failsafe);
    }

    #[test]
    fn target_in_a_corner_is_not_a_failsafe() {
        let mut job = Job::default();
        job.limits.count = 3;
        job.mouse.target = TargetKind::Point;
        job.mouse.points = vec![Point { x: 0, y: 0 }];
        assert_eq!(exec(&job, None).0, StopReason::CountReached);
    }

    #[test]
    fn combo_presses_modifiers_around_the_key() {
        let mut job = Job {
            mode: Mode::Keyboard,
            ..Job::default()
        };
        job.limits.count = 1;
        job.keys.combo = Combo {
            vk: 0x41,
            ctrl: true,
            shift: true,
            ..Combo::default()
        };
        let keys: Vec<_> = exec(&job, None).2.into_iter().map(|(_, e)| e).collect();
        assert_eq!(
            keys,
            vec![
                Ev::Key(0x11, true),
                Ev::Key(0x10, true),
                Ev::Key(0x41, true),
                Ev::Key(0x41, false),
                Ev::Key(0x10, false),
                Ev::Key(0x11, false),
            ]
        );
    }

    #[test]
    fn held_key_is_released_when_stopped() {
        let mut job = Job {
            mode: Mode::Keyboard,
            ..Job::default()
        };
        job.keys.action = KeyAction::Hold;
        job.limits.duration_s = 2;
        let (reason, _, log) = exec(&job, None);
        assert_eq!(reason, StopReason::TimeReached);
        assert_eq!(
            log,
            vec![(0, Ev::Key(0x20, true)), (2000, Ev::Key(0x20, false))]
        );
    }

    #[test]
    fn macro_speed_scales_waits_and_releases_stragglers() {
        let mut job = Job {
            mode: Mode::Macro,
            ..Job::default()
        };
        job.limits.count = 1;
        job.macro_ = Macro {
            pause_ms: 0,
            speed: 2.0,
            steps: vec![
                Step::KeyDown { vk: 0x57 },
                Step::Wait { ms: 1000 },
                Step::Scroll {
                    x: 5,
                    y: 5,
                    delta: -120,
                },
                Step::Text { text: "hi".into() },
            ],
        };
        let (_, _, log) = exec(&job, None);
        assert_eq!(log[1], (500, Ev::Move(5, 5)));
        assert_eq!(log[2], (500, Ev::Wheel(-120)));
        assert_eq!(log.last().unwrap().1, Ev::Key(0x57, false));
        assert!(log.iter().any(|(_, e)| *e == Ev::Char('i')));
    }

    #[test]
    fn macro_loops_use_their_own_pause() {
        let mut job = Job {
            mode: Mode::Macro,
            ..Job::default()
        };
        job.limits.count = 3;
        job.timing.interval_ms = 10;
        job.macro_.pause_ms = 700;
        job.macro_.steps = vec![Step::Scroll {
            x: 1,
            y: 1,
            delta: 120,
        }];
        let wheels: Vec<u64> = exec(&job, None)
            .2
            .iter()
            .filter(|(_, e)| matches!(e, Ev::Wheel(_)))
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(wheels, vec![0, 700, 1400]);
    }

    #[test]
    fn empty_jobs_do_nothing() {
        let job = Job {
            mode: Mode::Macro,
            ..Job::default()
        };
        assert_eq!(exec(&job, None).0, StopReason::NothingToDo);
    }

    #[test]
    fn job_round_trips_through_json() {
        let json = r#"{"mode":"macro","macro":{"steps":[{"type":"click","x":1,"y":2,"button":"right","holdMs":5},{"type":"mouseDown","x":1,"y":2,"button":"left"}]}}"#;
        let job: Job = serde_json::from_str(json).unwrap();
        assert_eq!(job.macro_.steps.len(), 2);
        assert!(job.failsafe);
        let back = serde_json::to_string(&job).unwrap();
        assert!(back.contains(r#""holdMs":5"#) && back.contains(r#""intervalMs":100"#));
    }
}
