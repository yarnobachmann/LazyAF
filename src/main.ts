import { backend } from "./backend";
import { icons } from "./icons";
import { comboLabel, comboParts, keyName } from "./keys";
import {
  combo, defaultConfig, defaultJob,
  type Button, type Combo, type Config, type Job, type Status, type Step, type StopReason,
} from "./types";
import "./styles.css";

type View = "mouse" | "keyboard" | "macro" | "settings";
type Unit = "ms" | "s" | "min" | "cps";
type HotkeyName = keyof Config["prefs"]["hotkeys"];

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => document.querySelector(sel) as T;

let config: Config = defaultConfig();
let view: View = "mouse";
let unit: Unit = "ms";
let compact = false;
let pinnedBeforeCompact = false;
let recording = false;
let status: Status = { running: false, actions: 0, elapsedMs: 0, countdownMs: 0, reason: null };
/** What the next captured key is for. */
let capturing: "key" | HotkeyName | null = null;
let picking: "one" | "many" | null = null;
let undoSteps: Step[] | null = null;

const profile = () => config.profiles.find((p) => p.id === config.active) ?? config.profiles[0];
const job = (): Job => profile().job;

function save() {
  backend.save(config).catch((e) => toast(`Could not save: ${e}`));
}

const esc = (s: string) =>
  s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

let toastTimer = 0;
function toast(message: string, action?: { label: string; run: () => void }) {
  const el = $("#toast");
  el.innerHTML = `<span>${esc(message)}</span>`;
  if (action) {
    const b = document.createElement("button");
    b.textContent = action.label;
    b.onclick = () => {
      action.run();
      el.classList.remove("on");
    };
    el.append(b);
  }
  el.classList.add("on");
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => el.classList.remove("on"), action ? 7000 : 3200);
}

/* ---------- small builders ---------- */

const keycaps = (c: Combo) => comboParts(c).map((p) => `<kbd>${esc(p)}</kbd>`).join("");

const segmented = (name: string, value: string | number, options: [string | number, string][]) =>
  `<div class="seg" role="radiogroup">${options
    .map(([v, label]) =>
      `<button type="button" role="radio" aria-checked="${v === value}" data-seg="${name}" data-value="${v}">${label}</button>`)
    .join("")}</div>`;

const num = (field: string, value: number, attrs = "") =>
  `<input type="number" class="num" data-field="${field}" value="${value}" min="0" ${attrs}>`;

const row = (label: string, control: string, hint = "") =>
  `<div class="row"><div class="row-label"><span>${label}</span>${hint ? `<small>${hint}</small>` : ""}</div><div class="row-control">${control}</div></div>`;

const toggle = (field: string, on: boolean, label: string) =>
  `<label class="switch"><input type="checkbox" data-field="${field}" ${on ? "checked" : ""}><i></i><span>${label}</span></label>`;

/* ---------- chrome ---------- */

function renderBar() {
  $("#bar").innerHTML = `
    <div class="brand" data-tauri-drag-region>${icons.logo}<strong data-tauri-drag-region>LazyAF</strong></div>
    <div class="profiles">
      <select id="profile" aria-label="Profile">${config.profiles
        .map((p) => `<option value="${p.id}" ${p.id === config.active ? "selected" : ""}>${esc(p.name)}</option>`)
        .join("")}</select>
      <button class="icon" data-act="profile-new" title="Duplicate as new profile">${icons.plus}</button>
      <button class="icon" data-act="profile-rename" title="Rename profile">${icons.pencil}</button>
      <button class="icon" data-act="profile-delete" title="Delete profile" ${config.profiles.length < 2 ? "disabled" : ""}>${icons.trash}</button>
    </div>
    <div class="spacer" data-tauri-drag-region></div>
    <button class="icon" data-act="theme" title="Light or dark">${icons.theme}</button>
    <button class="icon ${config.prefs.alwaysOnTop ? "on" : ""}" data-act="pin" title="Keep on top" aria-pressed="${config.prefs.alwaysOnTop}">${icons.pin}</button>
    <button class="icon ${compact ? "on" : ""}" data-act="compact" title="Compact view">${icons.compact}</button>
    <span class="divider"></span>
    <button class="icon" data-act="min" title="Minimize">${icons.min}</button>
    <button class="icon max" data-act="max" title="Maximize">${icons.max}</button>
    <button class="icon close" data-act="close" title="Close">${icons.x}</button>`;
}

function renderRail() {
  const items: [View, string, string][] = [
    ["mouse", "Mouse", icons.mouse],
    ["keyboard", "Keys", icons.keyboard],
    ["macro", "Macro", icons.macro],
    ["settings", "Settings", icons.settings],
  ];
  $("#rail").innerHTML = items
    .map(([id, label, icon]) =>
      `<button data-view="${id}" aria-current="${view === id ? "page" : "false"}">${icon}<span>${label}</span></button>`)
    .join("");
}

/* ---------- shared sections ---------- */

const UNIT_MS: Record<Exclude<Unit, "cps">, number> = { ms: 1, s: 1000, min: 60000 };
const round = (n: number) => Math.round(n * 1000) / 1000;
const intervalInUnit = (ms: number) =>
  unit === "cps" ? round(1000 / Math.max(ms, 1)) : round(ms / UNIT_MS[unit]);

function rateText() {
  const { intervalMs, jitterMs } = job().timing;
  const perSecond = 1000 / Math.max(intervalMs, 1);
  const rate =
    perSecond >= 1
      ? `${round(Math.round(perSecond * 10) / 10)} per second`
      : `${round(Math.round(perSecond * 600) / 10)} per minute`;
  const spread = jitterMs ? `, each gap varies by ±${jitterMs} ms` : "";
  const warn = intervalMs < 10 ? ". Under 10 ms can freeze the target app" : "";
  return rate + spread + warn;
}

const meter = (jitterMs: number) => `${(jitterMs / Math.max(500, jitterMs)) * 100}%`;

function tempo(title: string) {
  const t = job().timing;
  return `
    <section class="tempo">
      <h2>${title}</h2>
      <div class="tempo-input">
        <input type="number" id="interval" data-field="interval" value="${intervalInUnit(t.intervalMs)}" min="0" step="any" aria-label="Interval">
        ${segmented("unit", unit, [["ms", "ms"], ["s", "sec"], ["min", "min"], ["cps", "per sec"]])}
      </div>
      <p class="rate" id="rate">${rateText()}</p>
      <div class="jitter">
        <label for="jitter">Randomness</label>
        <span class="meter" style="--p:${meter(t.jitterMs)}"><input type="range" id="jitter" data-field="jitter" min="0" max="${Math.max(500, t.jitterMs)}" step="5" value="${t.jitterMs}"></span>
        <output>±<input type="number" class="num" data-field="jitter" value="${t.jitterMs}" min="0"> ms</output>
      </div>
    </section>`;
}

function tile(label: string, field: string, value: number, unitText: string, hint: string, attrs = "") {
  return `
    <label class="tile">
      <span class="tile-head">${label}</span>
      <span class="tile-value">${num(field, value, attrs)}<em>${unitText}</em></span>
      <small>${hint}</small>
    </label>`;
}

const delayTile = () =>
  tile("Wait first", "delay", round(job().limits.startDelayMs / 1000), "seconds", "Before the first action", 'step="any"');

function rules(noun: string, extra = "") {
  const l = job().limits;
  return `
    <div class="tiles">
      ${extra}
      ${tile("Stop after", "count", l.count, noun, "0 means no limit")}
      ${tile("Run at most", "duration", l.durationS, "seconds", "0 means no limit")}
      ${delayTile()}
    </div>`;
}

/* ---------- views ---------- */

function screenMap() {
  const points = job().mouse.points;
  const shown = job().mouse.target === "point" ? points.slice(0, 1) : points;
  const sw = screen.width * devicePixelRatio;
  const sh = screen.height * devicePixelRatio;
  // Include points on other monitors.
  const xs = [0, sw, ...shown.map((p) => p.x)];
  const ys = [0, sh, ...shown.map((p) => p.y)];
  const [x0, y0] = [Math.min(...xs), Math.min(...ys)];
  const [w, h] = [Math.max(...xs) - x0, Math.max(...ys) - y0];
  const r = w / 60;
  return `<svg class="map" viewBox="${x0} ${y0} ${w} ${h}" role="img" aria-label="Where the clicks land">
    <rect x="0" y="0" width="${sw}" height="${sh}" rx="${r}" class="map-screen"/>
    ${shown.length > 1 ? `<polyline points="${shown.map((p) => `${p.x},${p.y}`).join(" ")}" class="map-path"/>` : ""}
    ${shown.map((p, i) => `<g class="map-dot"><circle cx="${p.x}" cy="${p.y}" r="${r * 1.5}"/><text x="${p.x}" y="${p.y}" font-size="${r * 1.7}">${i + 1}</text></g>`).join("")}
  </svg>`;
}

function pointsEditor() {
  const m = job().mouse;
  const single = m.target === "point";
  const points = single ? m.points.slice(0, 1) : m.points;
  const list = points
    .map((p, i) => `
      <li>
        <b>${i + 1}</b>
        <label>X <input type="number" class="num" data-point="${i}" data-axis="x" value="${p.x}"></label>
        <label>Y <input type="number" class="num" data-point="${i}" data-axis="y" value="${p.y}"></label>
        <button class="icon" data-act="point-delete" data-i="${i}" title="Remove point">${icons.x}</button>
      </li>`)
    .join("");
  return `
    <div class="points">
      ${screenMap()}
      <div class="points-side">
        ${points.length ? `<ol>${list}</ol>` : `<p class="empty">No ${single ? "spot" : "stops"} yet. Pick on screen, or hover the target and press <kbd>${comboLabel(config.prefs.hotkeys.pick)}</kbd>.</p>`}
        <button class="btn" data-act="pick">${icons.target} ${picking ? "Waiting for your click…" : single ? "Pick on screen" : "Add stops on screen"}</button>
        <small>LazyAF tucks away while you pick. ${single ? "Left click to choose." : "Left click to add, right click to finish."}</small>
      </div>
    </div>`;
}

function mouseView() {
  const m = job().mouse;
  return `
    ${tempo("Click every")}
    <section class="half">
      <h2>Button</h2>
      ${segmented("button", m.button, [["left", "Left"], ["middle", "Middle"], ["right", "Right"]])}
    </section>
    <section class="half">
      <h2>Click type</h2>
      ${segmented("clicks", m.clicks, [[1, "Single"], [2, "Double"], [3, "Triple"]])}
    </section>
    <section>
      <h2>Where</h2>
      ${segmented("target", m.target, [["cursor", "Follow my cursor"], ["point", "One spot"], ["path", "Route"]])}
      ${m.target === "cursor" ? `<p class="note">Clicks land wherever the pointer is at that moment</p>` : pointsEditor()}
      ${m.target === "cursor" ? "" : row("Scatter", `${num("scatter", m.scatterPx)}<em>px</em>`, "Random offset around each spot")}
    </section>
    ${rules("clicks", tile("Hold button", "mouseHold", m.holdMs, "ms", "0 is a normal click"))}`;
}

const QUICK: [number, string][] = [[0x20, "Space"], [0x0d, "Enter"], [0x09, "Tab"], [0x45, "E"], [0x46, "F"], [0x57, "W"], [0x74, "F5"]];

function keysView() {
  const k = job().keys;
  const what = k.action === "text"
    ? `<textarea data-field="text" rows="5" placeholder="Text to type, line breaks press Enter" aria-label="Text to type">${esc(k.text)}</textarea>
       ${row("Gap between letters", `${num("charDelay", k.charDelayMs)}<em>ms</em>`)}`
    : `<button class="keycap ${capturing === "key" ? "waiting" : ""}" data-act="capture-key">
         <span class="keys">${capturing === "key" ? "<em>Press a key or combo. Esc cancels.</em>" : keycaps(k.combo)}</span>
         <small>Click to change</small>
       </button>
       <div class="chips">${QUICK.map(([vk, l]) => `<button data-act="quick-key" data-vk="${vk}" aria-pressed="${k.combo.vk === vk}">${l}</button>`).join("")}</div>
       ${k.action === "press" ? row("Hold each press", `${num("keyHold", k.holdMs)}<em>ms</em>`, "0 is a quick tap") : ""}`;
  return `
    <section>
      <h2>Action</h2>
      ${segmented("action", k.action, [["press", "Tap a key"], ["hold", "Hold it down"], ["text", "Type text"]])}
    </section>
    ${k.action === "hold" ? "" : tempo(k.action === "text" ? "Type every" : "Press every")}
    <section>
      <h2>${k.action === "text" ? "Text" : "Key"}</h2>
      ${what}
      ${k.action === "hold" ? `<p class="note">The key stays down until you stop, then it is released</p>` : ""}
    </section>
    ${k.action === "hold" ? holdRules() : rules(k.action === "text" ? "times" : "presses")}`;
}

function holdRules() {
  const l = job().limits;
  return `
    <div class="tiles">
      ${tile("Release after", "duration", l.durationS, "seconds", "0 means when you stop")}
      ${delayTile()}
    </div>`;
}

const STEP_LABEL: Record<Step["type"], string> = {
  click: "Click", move: "Move to", mouseDown: "Press", mouseUp: "Release", scroll: "Scroll",
  keyDown: "Key down", keyUp: "Key up", tap: "Tap key", text: "Type", wait: "Wait",
};

function stepBody(s: Step, i: number) {
  const field = (name: string, value: number | string, type = "number") =>
    `<input type="${type}" class="${type === "number" ? "num" : "txt"}" data-step="${i}" data-name="${name}" value="${esc(String(value))}">`;
  const at = (x: number, y: number) => `<em>x</em>${field("x", x)}<em>y</em>${field("y", y)}`;
  const button = (b: Button) =>
    `<select data-step="${i}" data-name="button" aria-label="Button">${(["left", "middle", "right"] as const)
      .map((v) => `<option ${v === b ? "selected" : ""}>${v}</option>`).join("")}</select>`;
  switch (s.type) {
    case "click":
    case "mouseDown":
    case "mouseUp":
      return `${button(s.button)}${at(s.x, s.y)}`;
    case "move":
      return at(s.x, s.y);
    case "scroll":
      return `${field("notches", s.delta / 120)}<em>notches (up is positive)</em>${at(s.x, s.y)}`;
    case "keyDown":
    case "keyUp":
      return `<kbd>${keyName(s.vk)}</kbd>`;
    case "tap":
      return keycaps(s.combo);
    case "text":
      return field("text", s.text, "text");
    case "wait":
      return `${field("ms", s.ms)}<em>ms</em>`;
  }
}

function macroView() {
  const m = job().macro;
  const record = comboLabel(config.prefs.hotkeys.record);
  const total = m.steps.reduce((sum, s) => sum + (s.type === "wait" ? s.ms : 0), 0);
  return `
    <section class="macro-head">
      <button class="btn record ${recording ? "live" : ""}" data-act="record">
        ${recording ? icons.stopSquare : icons.record} ${recording ? "Stop recording" : "Record"} <kbd>${record}</kbd>
      </button>
      <select id="add-step" aria-label="Add a step">
        <option value="">Add step…</option>
        ${(["click", "move", "scroll", "tap", "text", "wait"] as const).map((t) => `<option value="${t}">${STEP_LABEL[t]}</option>`).join("")}
      </select>
      <div class="spacer"></div>
      <label class="inline">Speed
        <select data-field="speed">${[0.5, 1, 1.5, 2, 4, 10].map((v) => `<option value="${v}" ${v === m.speed ? "selected" : ""}>${v}×</option>`).join("")}</select>
      </label>
      <button class="btn ghost" data-act="steps-clear" ${m.steps.length ? "" : "disabled"}>Clear</button>
    </section>
    ${recording ? `<p class="recording-note">Recording. Clicks and keys outside LazyAF are captured; press <kbd>${record}</kbd> when done.</p>` : ""}
    ${m.steps.length
      ? `<p class="note">${m.steps.length} steps, about ${round(Math.round(total / m.speed / 100) / 10)} s of waiting per loop.</p>
         <ol class="steps">${m.steps.map((s, i) => `
          <li class="step-${s.type}">
            <b>${i + 1}</b><span class="step-name">${STEP_LABEL[s.type]}</span>
            <span class="step-body">${stepBody(s, i)}</span>
            <button class="icon" data-act="step-up" data-i="${i}" title="Move up" ${i ? "" : "disabled"}>${icons.up}</button>
            <button class="icon" data-act="step-down" data-i="${i}" title="Move down" ${i < m.steps.length - 1 ? "" : "disabled"}>${icons.down}</button>
            <button class="icon" data-act="step-delete" data-i="${i}" title="Delete step">${icons.x}</button>
          </li>`).join("")}</ol>`
      : `<div class="blank">
          <h3>Record a chore once, replay it on loop</h3>
          <p>Press <kbd>${record}</kbd>, go through the chore, press it again. Every click, key and pause becomes an editable step.</p>
        </div>`}
    <section>
      <h2>Looping</h2>
      ${row("Pause between loops", `${num("pause", m.pauseMs)}<em>ms</em>`)}
    </section>
    ${rules("loops")}`;
}

function settingsView() {
  const p = config.prefs;
  const hotkey = (name: HotkeyName, label: string, hint: string) =>
    row(label,
      `<button class="hotkey ${capturing === name ? "waiting" : ""}" data-act="hotkey" data-name="${name}">
        ${capturing === name ? "<em>Press keys…</em>" : keycaps(p.hotkeys[name])}
      </button>`, hint);
  return `
    <section>
      <h2>Hotkeys</h2>
      ${hotkey("toggle", "Start and stop", "Works in any app")}
      ${hotkey("pick", "Grab cursor position", "Adds the spot under your pointer")}
      ${hotkey("record", "Record a macro", "Press again to finish")}
      ${row("Start hotkey behaviour", segmented("holdToRun", String(p.holdToRun), [["false", "Press to toggle"], ["true", "Run while held"]]))}
    </section>
    <section>
      <h2>Safety</h2>
      ${row("Corner failsafe", toggle("failsafe", job().failsafe, "Stop when the pointer hits a screen corner"), "Saved per profile")}
      <p class="note">Windows blocks simulated input into apps running as administrator unless LazyAF runs as administrator too.</p>
    </section>
    <section>
      <h2>Window</h2>
      ${row("Theme", segmented("theme", p.theme, [["dark", "Dark"], ["light", "Light"]]))}
      ${row("Keep on top", toggle("alwaysOnTop", p.alwaysOnTop, "Float above other windows"))}
      ${row("Closing the window", toggle("closeToTray", p.closeToTray, "Keep running in the system tray"))}
    </section>`;
}

function renderEditor(keepScroll = true) {
  const el = $("#editor");
  const top = el.scrollTop;
  const views = { mouse: mouseView, keyboard: keysView, macro: macroView, settings: settingsView };
  el.innerHTML = `<div class="page">${views[view]()}</div>`;
  el.scrollTop = keepScroll ? top : 0;
}

/* ---------- run deck ---------- */

const REASONS: Record<StopReason, string> = {
  stopped: "Stopped",
  countReached: "Done, count reached",
  timeReached: "Done, time is up",
  failsafe: "Failsafe: pointer hit a corner",
  nothingToDo: "Nothing to do yet",
};

function summary() {
  const j = job();
  if (j.mode === "macro") return j.macro.steps.length ? `Play ${j.macro.steps.length}-step macro` : "Record a macro first";
  if (j.mode === "keyboard") {
    if (j.keys.action === "text") return "Type your text";
    return `${j.keys.action === "hold" ? "Hold" : "Tap"} ${comboLabel(j.keys.combo)}`;
  }
  const kind = ["", "", "Double ", "Triple "][j.mouse.clicks] ?? "";
  const where = { cursor: "at the cursor", point: "on one spot", path: `along ${j.mouse.points.length} spot${j.mouse.points.length === 1 ? "" : "s"}` }[j.mouse.target];
  return `${kind}${kind ? j.mouse.button : j.mouse.button[0].toUpperCase() + j.mouse.button.slice(1)} click ${where}`;
}

function renderDeck() {
  const stat = (id: string, label: string, value: string) =>
    `<div><dt id="${id}-label">${label}</dt><dd id="${id}">${value}</dd></div>`;
  $("#deck").innerHTML = `
    <p class="state" id="state"></p>
    <p class="summary" id="summary"></p>
    <button class="go" id="go" data-act="go">
      <span id="go-label"></span><small id="go-sub"></small>
    </button>
    <div class="progress" id="progress" aria-hidden="true"><i></i></div>
    <dl class="stats">
      ${stat("actions", "Actions", "0")}
      ${stat("elapsed", "Running", "0:00")}
      ${stat("speed", "Per sec", "0")}
    </dl>
    <p class="hint" id="hint"></p>`;
  updateDeck();
}

function clock(ms: number) {
  const s = Math.floor(ms / 1000);
  const mm = Math.floor(s / 60) % 60;
  const h = Math.floor(s / 3600);
  return `${h ? `${h}:${String(mm).padStart(2, "0")}` : mm}:${String(s % 60).padStart(2, "0")}`;
}

/** Rate over the last second or so, which reads steadier than an average. */
const samples: [number, number][] = [];
function currentRate() {
  if (!status.running || samples.length < 2) return 0;
  const [t0, a0] = samples[0];
  const [t1, a1] = samples[samples.length - 1];
  return t1 > t0 ? ((a1 - a0) * 1000) / (t1 - t0) : 0;
}

function updateDeck() {
  const counting = status.running && status.countdownMs > 0;
  const { count, durationS } = job().limits;
  const go = $("#go");
  go.classList.toggle("running", status.running);
  go.classList.toggle("counting", counting);
  $("#deck").classList.toggle("live", status.running);
  $("#go-label").textContent = counting ? String(Math.ceil(status.countdownMs / 1000)) : status.running ? "Stop" : "Start";
  $("#go-sub").textContent = counting ? "click to cancel" : comboLabel(config.prefs.hotkeys.toggle);

  // Only a count or time limit has progress to show.
  const progress = count ? status.actions / count : durationS ? status.elapsedMs / (durationS * 1000) : null;
  const bar = $("#progress");
  bar.classList.toggle("on", status.running && !counting && progress !== null);
  (bar.firstElementChild as HTMLElement).style.transform = `scaleX(${Math.min(progress ?? 0, 1)})`;

  const state = $("#state");
  state.textContent = counting ? "Switch to your target" : status.running ? "Running" : status.reason ? REASONS[status.reason] : "Ready";
  state.classList.toggle("bad", status.reason === "failsafe" || status.reason === "nothingToDo");
  $("#summary").textContent = summary();
  $("#actions-label").textContent = job().mode === "macro" ? "Loops" : "Actions";
  // Seven digits would not fit the tile.
  $("#actions").textContent = status.actions < 1e6
    ? status.actions.toLocaleString()
    : `${(status.actions / 1e6).toFixed(1)}M`;
  $("#elapsed").textContent = clock(status.elapsedMs);
  const rate = currentRate();
  $("#speed").textContent = rate ? rate.toFixed(rate < 10 ? 1 : 0) : "0";
  $("#hint").textContent = job().failsafe
    ? "Push the pointer into a screen corner to stop"
    : "Corner failsafe is off";
}

function onStatus(next: Status) {
  const started = next.running && !status.running;
  status = next;
  if (started) {
    samples.length = 0;
  }
  samples.push([next.elapsedMs, next.actions]);
  while (samples.length > 2 && next.elapsedMs - samples[0][0] > 1500) samples.shift();
  updateDeck();
}

/** Numbers from a finished run no longer describe what is selected. */
function clearStats() {
  if (status.running) return;
  status = { running: false, actions: 0, elapsedMs: 0, countdownMs: 0, reason: null };
}

/* ---------- editing ---------- */

function renderAll() {
  document.documentElement.dataset.theme = config.prefs.theme;
  document.body.classList.toggle("compact", compact);
  renderBar();
  renderRail();
  renderEditor();
  updateDeck();
}

/** Save and redraw after a change that alters what is on screen. */
function commit() {
  save();
  renderAll();
}

/** A whole number in range, so it always fits the Rust types. */
const int = (v: string, min = 0, max = 1e9) => {
  const n = Math.round(Number(v));
  return Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : min;
};

function setField(el: HTMLInputElement) {
  const j = job();
  const v = el.value;
  switch (el.dataset.field) {
    case "interval": {
      const n = Number(v);
      if (!(n > 0)) return;
      j.timing.intervalMs = int(String(unit === "cps" ? 1000 / n : n * UNIT_MS[unit]), 1, 86_400_000);
      $("#rate").textContent = rateText();
      break;
    }
    case "pause": j.macro.pauseMs = int(v, 0, 86_400_000); break;
    case "jitter":
      j.timing.jitterMs = int(v, 0, 3_600_000);
      document.querySelectorAll<HTMLInputElement>('[data-field="jitter"]').forEach((o) => o !== el && (o.value = String(j.timing.jitterMs)));
      $("#rate").textContent = rateText();
      $(".meter").style.setProperty("--p", meter(j.timing.jitterMs));
      break;
    case "count": j.limits.count = int(v); break;
    case "duration": j.limits.durationS = int(v); break;
    case "delay": j.limits.startDelayMs = int(String(Number(v) * 1000), 0, 3_600_000); break;
    case "mouseHold": j.mouse.holdMs = int(v, 0, 600_000); break;
    case "scatter": j.mouse.scatterPx = int(v, 0, 2000); break;
    case "keyHold": j.keys.holdMs = int(v, 0, 600_000); break;
    case "charDelay": j.keys.charDelayMs = int(v, 0, 10_000); break;
    case "text": j.keys.text = v; break;
    case "speed": j.macro.speed = Number(v); break;
    case "failsafe": j.failsafe = el.checked; break;
    case "alwaysOnTop": config.prefs.alwaysOnTop = el.checked; renderBar(); break;
    case "closeToTray": config.prefs.closeToTray = el.checked; break;
    default: return;
  }
  save();
  updateDeck();
}

function setStep(el: HTMLInputElement) {
  const s = job().macro.steps[Number(el.dataset.step)] as unknown as Record<string, unknown>;
  const name = el.dataset.name!;
  if (name === "text" || name === "button") s[name] = el.value;
  else if (name === "notches") s.delta = int(el.value, -100, 100) * 120;
  else s[name] = int(el.value, name === "ms" ? 0 : -100_000, 3_600_000);
  save();
}

function pickSegment(name: string, raw: string) {
  const j = job();
  switch (name) {
    case "unit": unit = raw as Unit; renderEditor(); return;
    case "button": j.mouse.button = raw as Button; break;
    case "clicks": j.mouse.clicks = Number(raw); break;
    case "target": j.mouse.target = raw as Job["mouse"]["target"]; break;
    case "action": j.keys.action = raw as Job["keys"]["action"]; break;
    case "holdToRun": config.prefs.holdToRun = raw === "true"; break;
    case "theme": config.prefs.theme = raw as "dark" | "light"; break;
  }
  commit();
}

function newStep(type: string): Step {
  const at = job().mouse.points[0] ?? { x: 0, y: 0 };
  switch (type) {
    case "click": return { type, ...at, button: "left", holdMs: 0 };
    case "move": return { type, ...at };
    case "scroll": return { type, ...at, delta: -360 };
    case "tap": return { type, combo: combo(0x0d) };
    case "text": return { type, text: "hello" };
    default: return { type: "wait", ms: 500 };
  }
}

function askName(title: string, initial: string, done: (name: string) => void) {
  const d = $<HTMLDialogElement>("#dialog");
  d.innerHTML = `<form method="dialog">
    <label>${title}<input class="txt" id="name" maxlength="40" value="${esc(initial)}"></label>
    <div><button class="btn ghost" value="">Cancel</button><button class="btn primary" value="ok">Save</button></div>
  </form>`;
  const input = d.querySelector("input")!;
  // Enter must submit "ok", not the first button.
  input.onkeydown = (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      d.close("ok");
    }
  };
  d.returnValue = "";
  d.onclose = () => {
    const name = input.value.trim();
    if (d.returnValue === "ok" && name) done(name);
  };
  d.showModal();
  input.select();
}

function capture(target: "key" | HotkeyName) {
  capturing = target;
  backend.capture("key");
  renderEditor();
}

const actions: Record<string, (el: HTMLElement) => void> = {
  go() {
    if (status.running) backend.stop();
    else backend.start();
  },
  theme() {
    config.prefs.theme = config.prefs.theme === "dark" ? "light" : "dark";
    commit();
  },
  pin() {
    config.prefs.alwaysOnTop = !config.prefs.alwaysOnTop;
    commit();
  },
  async compact() {
    compact = !compact;
    if (compact) {
      pinnedBeforeCompact = config.prefs.alwaysOnTop;
      config.prefs.alwaysOnTop = true;
    } else {
      config.prefs.alwaysOnTop = pinnedBeforeCompact;
    }
    await backend.window.compact(compact);
    commit();
  },
  min: () => backend.window.minimize(),
  max: () => backend.window.toggleMaximize(),
  close: () => backend.window.close(),
  "profile-new"() {
    askName("Name the new profile", `${profile().name} copy`, (name) => {
      const id = `p${Date.now().toString(36)}`;
      config.profiles.push({ id, name, job: structuredClone(job()) });
      config.active = id;
      commit();
    });
  },
  "profile-rename"() {
    askName("Rename profile", profile().name, (name) => {
      profile().name = name;
      commit();
    });
  },
  "profile-delete"() {
    if (config.profiles.length < 2) return;
    const index = config.profiles.indexOf(profile());
    const [gone] = config.profiles.splice(index, 1);
    config.active = config.profiles[0].id;
    commit();
    toast(`Deleted “${gone.name}”`, {
      label: "Undo",
      run() {
        config.profiles.splice(index, 0, gone);
        config.active = gone.id;
        commit();
      },
    });
  },
  pick() {
    picking = job().mouse.target === "path" ? "many" : "one";
    renderEditor();
    backend.capture(picking === "many" ? "points" : "point");
  },
  "point-delete"(el) {
    job().mouse.points.splice(Number(el.dataset.i), 1);
    commit();
  },
  "capture-key": () => capture("key"),
  hotkey: (el) => capture(el.dataset.name as HotkeyName),
  "quick-key"(el) {
    job().keys.combo = combo(Number(el.dataset.vk));
    commit();
  },
  record() {
    backend.record(!recording);
  },
  "step-delete"(el) {
    job().macro.steps.splice(Number(el.dataset.i), 1);
    commit();
  },
  "step-up": (el) => swapSteps(Number(el.dataset.i), -1),
  "step-down": (el) => swapSteps(Number(el.dataset.i), 1),
  "steps-clear"() {
    replaceSteps([], "Macro cleared");
  },
};

function swapSteps(i: number, by: number) {
  const s = job().macro.steps;
  [s[i], s[i + by]] = [s[i + by], s[i]];
  commit();
}

function replaceSteps(steps: Step[], message: string) {
  const owner = profile();
  undoSteps = owner.job.macro.steps;
  owner.job.macro.steps = steps;
  commit();
  if (undoSteps.length) {
    toast(message, {
      label: "Undo",
      run() {
        owner.job.macro.steps = undoSteps!;
        commit();
      },
    });
  }
}

/* ---------- wiring ---------- */

document.addEventListener("click", (e) => {
  const el = (e.target as HTMLElement).closest<HTMLElement>("button");
  if (!el || (el as HTMLButtonElement).disabled) return;
  if (el.dataset.view) {
    view = el.dataset.view as View;
    // The visible section is what Start will run.
    if (view !== "settings") {
      if (job().mode !== view) clearStats();
      job().mode = view;
    }
    cancelCapture();
    save();
    renderRail();
    renderEditor(false);
    updateDeck();
  } else if (el.dataset.seg) {
    pickSegment(el.dataset.seg, el.dataset.value!);
  } else if (el.dataset.act) {
    // Keep Space and Enter from re-triggering the start button.
    el.blur();
    actions[el.dataset.act]?.(el);
  }
});

document.addEventListener("input", (e) => {
  const el = e.target as HTMLInputElement;
  if (el.dataset.field) setField(el);
  else if (el.dataset.step) setStep(el);
  else if (el.dataset.point) {
    job().mouse.points[Number(el.dataset.point)][el.dataset.axis as "x" | "y"] = int(el.value, -100_000, 100_000);
    save();
  }
});

document.addEventListener("change", (e) => {
  const el = e.target as HTMLSelectElement;
  if (el.id === "profile") {
    config.active = el.value;
    clearStats();
    if (view !== "settings") view = job().mode;
    commit();
  } else if (el.id === "add-step" && el.value) {
    job().macro.steps.push(newStep(el.value));
    commit();
  } else if (el.dataset.point) {
    renderEditor(); // redraw the map once editing is finished
  }
});

/** A pending capture or pick would otherwise swallow input meant for another app. */
function cancelCapture() {
  if (!capturing && !picking) return;
  capturing = null;
  picking = null;
  backend.capture("cancel");
  renderEditor();
}

window.addEventListener("blur", () => capturing && cancelCapture());
// Coming back to the window means the user gave up on picking.
window.addEventListener("focus", () => picking && cancelCapture());

async function boot() {
  const saved = await backend.load();
  if (saved?.profiles?.length) config = saved;
  // Fill anything an older file is missing.
  for (const p of config.profiles) {
    const d = defaultJob();
    p.job = { ...d, ...p.job };
  }
  view = job().mode;

  await backend.on("status", onStatus);
  await backend.on("recording", (on) => {
    recording = on;
    if (on) {
      view = "macro";
      job().mode = "macro";
      save();
    }
    renderAll();
  });
  await backend.on("recorded", (steps) => {
    if (steps.length) replaceSteps(steps, "Replaced the old macro");
    else toast("Nothing recorded. Click or type outside LazyAF while recording.");
  });
  await backend.on("captured", (c) => {
    const target = capturing;
    capturing = null;
    if (c && target === "key") job().keys.combo = c;
    else if (c && target && target !== "key") {
      const clash = Object.entries(config.prefs.hotkeys)
        .some(([name, k]) => name !== target && comboLabel(k) === comboLabel(c));
      if (clash) toast(`${comboLabel(c)} is already used by another hotkey`);
      else config.prefs.hotkeys[target] = c;
    }
    commit();
  });
  await backend.on("picked", (p) => {
    const m = job().mouse;
    if (m.target === "path") m.points.push(p);
    else {
      if (m.target === "cursor") m.target = "point";
      m.points[0] = p;
    }
    commit();
    if (!picking) toast(`Saved spot ${p.x}, ${p.y}`);
  });
  await backend.on("pick-ended", () => {
    picking = null;
    renderEditor();
  });

  renderDeck();
  commit();
}

boot();
