# LazyAF

An auto clicker, key presser and macro recorder for Windows. Version 5 is a rewrite in Rust with a [Tauri](https://tauri.app) interface.

![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-blue)
![License](https://img.shields.io/badge/license-MIT-orange)
![Build](https://github.com/yarnobachmann/LazyAF/workflows/Build%20and%20Release/badge.svg)

## What it does

**Mouse**
- Left, middle or right button; single, double or triple clicks; optional hold time
- Click at the cursor, on one spot, or along a route of spots shown on a screen map
- Random scatter around fixed spots
- Intervals in milliseconds, seconds, minutes or clicks per second, with random variation

**Keys**
- Tap any key or combo (such as `Ctrl + Shift + E`), hold it down, or type a block of text

**Macros**
- Record clicks, drags, scrolling, keys and pauses
- Edit, reorder or add steps; replay at 0.5× to 10× speed

**Running**
- Global hotkeys you can change: `F6` start/stop, `F7` grab cursor position, `F8` record
- Toggle, or run only while the hotkey is held
- Stop after a number of actions or a length of time; optional start delay
- Live count, running time and rate
- Profiles, compact view, keep on top, system tray, dark and light themes

## Safety

- Push the pointer into an outer screen corner to stop (on by default).
- Starting from the window gives a 3 second countdown, unless the clicks go to fixed spots.
- Held keys and buttons are released whenever a run ends.
- To provide hotkeys and recording, LazyAF installs Windows keyboard and mouse hooks. Input is only stored while you are recording a macro, and nothing is sent over the network. Some antivirus tools are suspicious of unsigned programs that do this.
- Windows blocks simulated input into apps running as administrator unless LazyAF runs as administrator too.

Use it only where automation is allowed. Many games forbid it.

## Install

Download the installer or `lazyaf.exe` from [Releases](https://github.com/yarnobachmann/LazyAF/releases). It needs the WebView2 runtime, which Windows 11 and current Windows 10 already include.

Settings are stored in `%APPDATA%\com.yarnobachmann.lazyaf\config.json`. Settings from 4.20 are not imported.

## Build from source

You need [Rust](https://rustup.rs) (MSVC toolchain), the Visual Studio C++ build tools and Node.js 22.

```powershell
npm ci
```

```powershell
npm run app
```

`npm run app` starts a development build. `npm run dist` builds the exe and installer into `target/release`.

Run the tests (build the frontend first, the app crate embeds it):

```powershell
npm run build
```

```powershell
cargo test --workspace
```

`npm run dev` opens the interface in a normal browser with a simulated backend, which is handy for design work.

## Layout

| Path | Contents |
|------|----------|
| `crates/engine` | Job model, runner, recorder and Windows input, with unit tests |
| `src-tauri` | Window, tray, settings storage and hotkey handling |
| `src` | Interface (TypeScript and CSS, no framework) |

## License

MIT, see [LICENSE](LICENSE).
