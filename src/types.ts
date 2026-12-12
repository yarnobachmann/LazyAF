// Mirrors the serde types in crates/engine and src-tauri/src/config.rs.

export type Mode = "mouse" | "keyboard" | "macro";
export type Button = "left" | "right" | "middle";
export type TargetKind = "cursor" | "point" | "path";
export type KeyAction = "press" | "hold" | "text";

export interface Point {
  x: number;
  y: number;
}

export interface Combo {
  vk: number;
  ctrl: boolean;
  shift: boolean;
  alt: boolean;
  win: boolean;
}

export type Step =
  | { type: "click"; x: number; y: number; button: Button; holdMs: number }
  | { type: "move"; x: number; y: number }
  | { type: "mouseDown"; x: number; y: number; button: Button }
  | { type: "mouseUp"; x: number; y: number; button: Button }
  | { type: "scroll"; x: number; y: number; delta: number }
  | { type: "keyDown"; vk: number }
  | { type: "keyUp"; vk: number }
  | { type: "tap"; combo: Combo }
  | { type: "text"; text: string }
  | { type: "wait"; ms: number };

export interface Job {
  mode: Mode;
  timing: { intervalMs: number; jitterMs: number };
  limits: { count: number; durationS: number; startDelayMs: number };
  mouse: {
    button: Button;
    clicks: number;
    holdMs: number;
    target: TargetKind;
    points: Point[];
    scatterPx: number;
  };
  keys: { action: KeyAction; combo: Combo; holdMs: number; text: string; charDelayMs: number };
  macro: { steps: Step[]; pauseMs: number; speed: number };
  failsafe: boolean;
}

export interface Profile {
  id: string;
  name: string;
  job: Job;
}

export interface Config {
  profiles: Profile[];
  active: string;
  prefs: {
    hotkeys: { toggle: Combo; pick: Combo; record: Combo };
    holdToRun: boolean;
    alwaysOnTop: boolean;
    closeToTray: boolean;
    theme: "dark" | "light";
  };
}

export type StopReason = "stopped" | "countReached" | "timeReached" | "failsafe" | "nothingToDo";

export interface Status {
  running: boolean;
  actions: number;
  elapsedMs: number;
  countdownMs: number;
  reason: StopReason | null;
}

export const combo = (vk: number): Combo => ({ vk, ctrl: false, shift: false, alt: false, win: false });

export const defaultJob = (): Job => ({
  mode: "mouse",
  timing: { intervalMs: 100, jitterMs: 0 },
  limits: { count: 0, durationS: 0, startDelayMs: 0 },
  mouse: { button: "left", clicks: 1, holdMs: 0, target: "cursor", points: [], scatterPx: 0 },
  keys: { action: "press", combo: combo(0x20), holdMs: 0, text: "", charDelayMs: 10 },
  macro: { steps: [], pauseMs: 500, speed: 1 },
  failsafe: true,
});

export const defaultConfig = (): Config => ({
  profiles: [{ id: "default", name: "Default", job: defaultJob() }],
  active: "default",
  prefs: {
    hotkeys: { toggle: combo(0x75), pick: combo(0x76), record: combo(0x77) },
    holdToRun: false,
    alwaysOnTop: false,
    closeToTray: false,
    theme: "dark",
  },
});
