// The Rust side, or a stand-in when the page is opened in a plain browser.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { LogicalSize } from "@tauri-apps/api/dpi";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { combo, type Combo, type Config, type Point, type Status, type Step } from "./types";

export interface Events {
  status: Status;
  captured: Combo | null;
  picked: Point;
  "pick-ended": null;
  recording: boolean;
  recorded: Step[];
}

export type CaptureKind = "key" | "point" | "points" | "cancel";

export interface Backend {
  load(): Promise<Config | null>;
  save(config: Config): Promise<void>;
  start(): Promise<void>;
  stop(): Promise<void>;
  capture(kind: CaptureKind): Promise<void>;
  record(on: boolean): Promise<void>;
  on<K extends keyof Events>(name: K, fn: (payload: Events[K]) => void): Promise<void>;
  window: {
    minimize(): void;
    toggleMaximize(): void;
    close(): void;
    compact(on: boolean): Promise<void>;
  };
}

function tauriBackend(): Backend {
  const win = getCurrentWindow();
  return {
    load: () => invoke("load"),
    save: (config) => invoke("save", { config }),
    start: () => invoke("start"),
    stop: () => invoke("stop"),
    capture: (kind) => invoke("capture", { kind }),
    record: (on) => invoke("record", { on }),
    on: async (name, fn) => {
      await listen(name, (e) => fn(e.payload as never));
    },
    window: {
      minimize: () => void win.minimize(),
      toggleMaximize: () => void win.toggleMaximize(),
      close: () => void win.close(),
      async compact(on) {
        if (on) {
          await win.unmaximize();
          await win.setMinSize(new LogicalSize(300, 440));
          await win.setSize(new LogicalSize(300, 440));
        } else {
          await win.setSize(new LogicalSize(1080, 720));
          await win.setMinSize(new LogicalSize(940, 620));
        }
      },
    },
  };
}

/** Simulates just enough of the engine to design and demo the interface. */
function mockBackend(): Backend {
  const handlers: { [name: string]: (payload: never) => void } = {};
  const emit = <K extends keyof Events>(name: K, payload: Events[K]) =>
    handlers[name]?.(payload as never);
  let timer = 0;
  let config: Config | null = null;
  let actions = 0;
  let began = 0;

  const stop = () => {
    if (!timer) return;
    clearInterval(timer);
    timer = 0;
    emit("status", { running: false, actions, elapsedMs: Date.now() - began, countdownMs: 0, reason: "stopped" });
  };

  return {
    async load() {
      const saved = localStorage.getItem("lazyaf-preview");
      return saved ? JSON.parse(saved) : null;
    },
    async save(c) {
      config = c;
      localStorage.setItem("lazyaf-preview", JSON.stringify(c));
    },
    async start() {
      if (timer) return;
      const job = config?.profiles.find((p) => p.id === config?.active)?.job;
      actions = 0;
      began = Date.now();
      timer = window.setInterval(() => {
        const elapsedMs = Date.now() - began;
        const rate = 1000 / Math.max(job?.timing.intervalMs ?? 100, 1);
        actions = Math.floor((elapsedMs / 1000) * rate);
        emit("status", { running: true, actions, elapsedMs, countdownMs: 0, reason: null });
      }, 100);
    },
    async stop() {
      stop();
    },
    async capture(kind) {
      if (kind === "key") setTimeout(() => emit("captured", { ...combo(0x45), ctrl: true }), 500);
      if (kind === "point" || kind === "points") {
        setTimeout(() => {
          emit("picked", { x: Math.round(200 + Math.random() * 1400), y: Math.round(100 + Math.random() * 800) });
          emit("pick-ended", null);
        }, 300);
      }
    },
    async record(on) {
      if (!on) {
        emit("recorded", [
          { type: "click", x: 640, y: 360, button: "left", holdMs: 0 },
          { type: "wait", ms: 420 },
          { type: "tap", combo: combo(0x0d) },
        ]);
      }
      emit("recording", on);
    },
    async on(name, fn) {
      handlers[name] = fn as (payload: never) => void;
    },
    window: { minimize() {}, toggleMaximize() {}, close() {}, async compact() {} },
  };
}

export const backend: Backend = "__TAURI_INTERNALS__" in window ? tauriBackend() : mockBackend();
