//! Owns the running job and reacts to hotkeys, picking and recording.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lazyaf_engine::record::{self, Raw};
use lazyaf_engine::win::{self, Capture, HookEvent, WinSink};
use lazyaf_engine::{run, Mode, Progress, StopReason, SystemClock, TargetKind};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::config::Config;

const TOGGLE: u8 = 0;
const PICK: u8 = 1;
const RECORD: u8 = 2;

/// Time to move the mouse away from the start button.
const UI_COUNTDOWN_MS: u64 = 3000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Started from the window or tray.
    Ui,
    Hotkey,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    running: bool,
    #[serde(flatten)]
    progress: Progress,
    reason: Option<StopReason>,
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct Inner {
    config: Config,
    running: Option<Running>,
    recording: Option<Vec<(u64, Raw)>>,
    /// Window was minimised for picking and should come back.
    tucked: bool,
}

pub struct Controller {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl Controller {
    pub fn new(path: PathBuf) -> Self {
        let inner = Inner {
            config: Config::load(&path),
            ..Inner::default()
        };
        Self {
            path,
            inner: Mutex::new(inner),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn config(&self) -> Config {
        self.lock().config.clone()
    }

    pub fn set_config(&self, app: &AppHandle, config: Config) -> Result<(), String> {
        let mut inner = self.lock();
        let stored = config.store(&self.path);
        inner.config = config;
        drop(inner);
        self.apply(app);
        stored
    }

    /// Push preferences to the hooks and the window.
    pub fn apply(&self, app: &AppHandle) {
        let prefs = self.config().prefs;
        let k = prefs.hotkeys;
        win::set_hotkeys(vec![(TOGGLE, k.toggle), (PICK, k.pick), (RECORD, k.record)]);
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_always_on_top(prefs.always_on_top);
        }
    }

    fn is_running(&self) -> bool {
        self.lock()
            .running
            .as_ref()
            .is_some_and(|r| !r.thread.is_finished())
    }

    pub fn toggle(&self, app: &AppHandle, source: Source) {
        if self.is_running() {
            self.stop();
        } else {
            self.start(app, source);
        }
    }

    pub fn start(&self, app: &AppHandle, source: Source) {
        let mut inner = self.lock();
        if inner.recording.is_some() {
            return;
        }
        if inner
            .running
            .as_ref()
            .is_some_and(|r| !r.thread.is_finished())
        {
            return;
        }
        let mut job = inner.config.job();
        // Starting from the window would otherwise click or type into LazyAF.
        let aimed = job.mode == Mode::Mouse && job.mouse.target != TargetKind::Cursor;
        if source == Source::Ui && !aimed {
            job.limits.start_delay_ms = job.limits.start_delay_ms.max(UI_COUNTDOWN_MS);
        }

        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let app = app.clone();
        let thread = std::thread::spawn(move || {
            let mut sink = WinSink::default();
            let mut sent = Instant::now() - Duration::from_secs(1);
            let emit = |running, progress, reason| {
                let _ = app.emit(
                    "status",
                    Status {
                        running,
                        progress,
                        reason,
                    },
                );
            };
            emit(true, Progress::default(), None);
            let (reason, progress) =
                run(&job, &mut sink, &mut SystemClock::default(), &flag, |p| {
                    // The UI only needs ~20 updates a second.
                    if sent.elapsed() >= Duration::from_millis(50) {
                        sent = Instant::now();
                        emit(true, p, None);
                    }
                });
            emit(false, progress, Some(reason));
        });
        inner.running = Some(Running { stop, thread });
    }

    pub fn stop(&self) {
        if let Some(r) = &self.lock().running {
            r.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Stop and wait, so no key or button is left held when the process exits.
    pub fn shutdown(&self) {
        let running = self.lock().running.take();
        if let Some(r) = running {
            r.stop.store(true, Ordering::SeqCst);
            let _ = r.thread.join();
        }
    }

    pub fn capture(&self, app: &AppHandle, kind: Capture) {
        let picking = matches!(kind, Capture::Point | Capture::Points);
        self.lock().tucked = picking;
        if let (true, Some(w)) = (picking, app.get_webview_window("main")) {
            let _ = w.minimize();
        }
        win::set_capture(kind);
    }

    pub fn record(&self, app: &AppHandle, on: bool) {
        let mut inner = self.lock();
        if on {
            if inner.recording.is_some()
                || inner
                    .running
                    .as_ref()
                    .is_some_and(|r| !r.thread.is_finished())
            {
                return;
            }
            inner.recording = Some(Vec::new());
            win::set_recording(true);
        } else {
            let Some(events) = inner.recording.take() else {
                return;
            };
            win::set_recording(false);
            let _ = app.emit("recorded", record::compile(&events));
        }
        let _ = app.emit("recording", on);
    }

    pub fn handle(&self, app: &AppHandle, event: HookEvent) {
        match event {
            HookEvent::Hotkey { id, down } => {
                let hold = self.lock().config.prefs.hold_to_run;
                match (id, down) {
                    (TOGGLE, true) if hold => self.start(app, Source::Hotkey),
                    (TOGGLE, false) if hold => self.stop(),
                    (TOGGLE, true) => self.toggle(app, Source::Hotkey),
                    (PICK, true) => {
                        let _ = app.emit("picked", win::cursor_position());
                    }
                    (RECORD, true) => {
                        let on = self.lock().recording.is_none();
                        self.record(app, on);
                    }
                    _ => {}
                }
            }
            HookEvent::Captured(combo) => {
                let _ = app.emit("captured", combo);
            }
            HookEvent::Picked(p) => {
                let _ = app.emit("picked", p);
            }
            HookEvent::PickEnded => {
                let tucked = std::mem::take(&mut self.lock().tucked);
                if let (true, Some(w)) = (tucked, app.get_webview_window("main")) {
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
                let _ = app.emit("pick-ended", ());
            }
            HookEvent::Recorded(t, raw) => {
                if let Some(events) = &mut self.lock().recording {
                    // Bounded so a forgotten recording cannot eat all memory.
                    if events.len() < 20_000 {
                        events.push((t, raw));
                    }
                }
            }
        }
    }
}
