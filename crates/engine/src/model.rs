//! Serializable description of a job. Field names match the TypeScript side.

use serde::{Deserialize, Serialize};

/// Fastest interval the runner will schedule.
pub const MIN_INTERVAL_MS: u64 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Mouse,
    Keyboard,
    Macro,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetKind {
    /// Click wherever the cursor is.
    #[default]
    Cursor,
    /// Always click the first point.
    Point,
    /// Visit the points in order, one per click.
    Path,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MouseCfg {
    pub button: Button,
    /// 1 = single, 2 = double, 3 = triple.
    pub clicks: u8,
    pub hold_ms: u64,
    pub target: TargetKind,
    pub points: Vec<Point>,
    /// Random distance in pixels applied to fixed points.
    pub scatter_px: u32,
}

impl Default for MouseCfg {
    fn default() -> Self {
        Self {
            button: Button::Left,
            clicks: 1,
            hold_ms: 0,
            target: TargetKind::Cursor,
            points: Vec::new(),
            scatter_px: 0,
        }
    }
}

/// A key plus modifiers. `vk` is a Windows virtual-key code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Combo {
    pub vk: u16,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
}

impl Combo {
    pub const fn key(vk: u16) -> Self {
        Self {
            vk,
            ctrl: false,
            shift: false,
            alt: false,
            win: false,
        }
    }

    /// Modifier virtual keys, in the order they should be pressed.
    pub fn modifiers(&self) -> impl Iterator<Item = u16> {
        [
            (self.ctrl, 0x11),
            (self.shift, 0x10),
            (self.alt, 0x12),
            (self.win, 0x5B),
        ]
        .into_iter()
        .filter_map(|(on, vk)| on.then_some(vk))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyAction {
    /// Tap the combo once per interval.
    #[default]
    Press,
    /// Hold the combo down until stopped.
    Hold,
    /// Type a piece of text once per interval.
    Text,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KeyCfg {
    pub action: KeyAction,
    pub combo: Combo,
    pub hold_ms: u64,
    pub text: String,
    pub char_delay_ms: u64,
}

impl Default for KeyCfg {
    fn default() -> Self {
        Self {
            action: KeyAction::Press,
            combo: Combo::key(0x20),
            hold_ms: 0,
            text: String::new(),
            char_delay_ms: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Step {
    Click {
        x: i32,
        y: i32,
        button: Button,
        #[serde(default, rename = "holdMs")]
        hold_ms: u64,
    },
    Move {
        x: i32,
        y: i32,
    },
    MouseDown {
        x: i32,
        y: i32,
        button: Button,
    },
    MouseUp {
        x: i32,
        y: i32,
        button: Button,
    },
    /// `delta` is in wheel units; 120 is one notch, positive is away from the user.
    Scroll {
        x: i32,
        y: i32,
        delta: i32,
    },
    KeyDown {
        vk: u16,
    },
    KeyUp {
        vk: u16,
    },
    Tap {
        combo: Combo,
    },
    Text {
        text: String,
    },
    Wait {
        ms: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro {
    pub steps: Vec<Step>,
    /// Pause between loops.
    #[serde(rename = "pauseMs")]
    pub pause_ms: u64,
    /// Playback speed multiplier; 2.0 halves every wait.
    pub speed: f64,
}

impl Default for Macro {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            pause_ms: 500,
            speed: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Timing {
    pub interval_ms: u64,
    /// Each interval is shifted by a random amount in `-jitter..=jitter`.
    pub jitter_ms: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            interval_ms: 100,
            jitter_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Limits {
    /// Stop after this many actions (macro mode: loops). 0 = unlimited.
    pub count: u64,
    /// Stop after this many seconds of running. 0 = unlimited.
    pub duration_s: u64,
    /// Countdown before the first action.
    pub start_delay_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Job {
    pub mode: Mode,
    pub timing: Timing,
    pub limits: Limits,
    pub mouse: MouseCfg,
    pub keys: KeyCfg,
    #[serde(rename = "macro")]
    pub macro_: Macro,
    /// Stop when the cursor is pushed into a screen corner.
    pub failsafe: bool,
}

impl Default for Job {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            timing: Timing::default(),
            limits: Limits::default(),
            mouse: MouseCfg::default(),
            keys: KeyCfg::default(),
            macro_: Macro::default(),
            failsafe: true,
        }
    }
}
