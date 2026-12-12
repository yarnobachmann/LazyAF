//! Windows implementation: input injection and low-level hooks.
//!
//! The hooks only observe, except while the app is picking a point or capturing
//! a key, so hotkeys never stop working in other programs.

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::model::{Button, Combo, Point};
use crate::record::Raw;
use crate::runner::Sink;

/// Marks events we injected, so hotkeys and the recorder ignore them.
const SIGNATURE: usize = 0x4C5A_4146; // "LZAF"

fn send(input: INPUT) {
    // SAFETY: one fully initialised INPUT with the matching size.
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

fn mouse_input(flags: u32, data: i32) {
    let mut input: INPUT = unsafe { zeroed() };
    input.r#type = INPUT_MOUSE;
    input.Anonymous.mi = MOUSEINPUT {
        dx: 0,
        dy: 0,
        mouseData: data as u32,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: SIGNATURE,
    };
    send(input);
}

fn key_input(vk: u16, scan: u16, flags: u32) {
    let mut input: INPUT = unsafe { zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous.ki = KEYBDINPUT {
        wVk: vk,
        wScan: scan,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: SIGNATURE,
    };
    send(input);
}

/// Keys that need the extended flag (arrows, navigation cluster, right-hand
/// modifiers, numpad divide, Windows keys).
fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5)
}

unsafe extern "system" fn monitor_proc(_: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> i32 {
    let list = &mut *(data as *mut Vec<RECT>);
    list.push(*rect);
    1
}

fn monitors() -> Vec<RECT> {
    let mut list: Vec<RECT> = Vec::new();
    // SAFETY: the callback only runs during this call, while `list` is alive.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            std::ptr::null(),
            Some(monitor_proc),
            &mut list as *mut _ as LPARAM,
        );
    }
    list
}

/// A monitor corner counts only if no other monitor continues past it, so
/// moving between side-by-side screens never trips the failsafe.
fn desktop_corner(p: Point, rects: &[RECT]) -> bool {
    const ZONE: i32 = 3;
    let inside = |x: i32, y: i32| {
        rects
            .iter()
            .any(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    };
    rects.iter().any(|r| {
        let dx = if (p.x - r.left).abs() < ZONE {
            -ZONE - 1
        } else if (r.right - 1 - p.x).abs() < ZONE {
            ZONE + 1
        } else {
            return false;
        };
        let dy = if (p.y - r.top).abs() < ZONE {
            -ZONE - 1
        } else if (r.bottom - 1 - p.y).abs() < ZONE {
            ZONE + 1
        } else {
            return false;
        };
        !inside(p.x + dx, p.y) && !inside(p.x, p.y + dy)
    })
}

/// Real input through `SendInput`.
pub struct WinSink {
    monitors: Vec<RECT>,
}

impl Default for WinSink {
    fn default() -> Self {
        Self {
            monitors: monitors(),
        }
    }
}

impl Sink for WinSink {
    fn cursor(&mut self) -> Point {
        cursor_position()
    }

    fn move_to(&mut self, p: Point) {
        unsafe { SetCursorPos(p.x, p.y) };
        // SetCursorPos alone does not raise a move event some apps rely on.
        mouse_input(MOUSEEVENTF_MOVE, 0);
    }

    fn button(&mut self, button: Button, down: bool) {
        let flags = match (button, down) {
            (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (Button::Left, false) => MOUSEEVENTF_LEFTUP,
            (Button::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (Button::Right, false) => MOUSEEVENTF_RIGHTUP,
            (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        };
        mouse_input(flags, 0);
    }

    fn wheel(&mut self, delta: i32) {
        mouse_input(MOUSEEVENTF_WHEEL, delta);
    }

    fn key(&mut self, vk: u16, down: bool) {
        // Games often read scan codes, so send both.
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
        let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
        if is_extended(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        key_input(vk, scan, flags);
    }

    fn text_char(&mut self, c: char) {
        if c == '\n' || c == '\t' {
            let vk = if c == '\n' { VK_RETURN } else { VK_TAB };
            self.key(vk, true);
            self.key(vk, false);
            return;
        }
        let mut buf = [0u16; 2];
        for &unit in c.encode_utf16(&mut buf).iter() {
            key_input(0, unit, KEYEVENTF_UNICODE);
            key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        }
    }

    fn is_corner(&mut self, p: Point) -> bool {
        desktop_corner(p, &self.monitors)
    }
}

pub fn cursor_position() -> Point {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    Point { x: p.x, y: p.y }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    /// A registered hotkey went down or up.
    Hotkey {
        id: u8,
        down: bool,
    },
    /// Result of [`Capture::Key`]; `None` if cancelled.
    Captured(Option<Combo>),
    /// A point chosen while picking.
    Picked(Point),
    PickEnded,
    Recorded(u64, Raw),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Capture {
    #[default]
    None,
    Key,
    Point,
    /// Keep picking until right-click or Esc.
    Points,
}

#[derive(Default)]
struct HookState {
    tx: Option<Sender<HookEvent>>,
    hotkeys: Vec<(u8, Combo)>,
    capture: Capture,
    recording: Option<Instant>,
    /// Physically held modifiers, tracked from real events only.
    mods: Vec<u16>,
    /// Hotkeys currently down, to ignore auto-repeat.
    active: Vec<(u8, u16)>,
    /// Releases to swallow because we swallowed the press.
    swallow_keys: Vec<u16>,
    swallow_buttons: Vec<Button>,
}

fn state() -> std::sync::MutexGuard<'static, HookState> {
    static STATE: OnceLock<Mutex<HookState>> = OnceLock::new();
    STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

impl HookState {
    fn emit(&self, e: HookEvent) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(e);
        }
    }

    fn combo(&self, vk: u16) -> Combo {
        let has = |m: [u16; 2]| self.mods.iter().any(|k| m.contains(k));
        Combo {
            vk,
            ctrl: has([0xA2, 0xA3]),
            shift: has([0xA0, 0xA1]),
            alt: has([0xA4, 0xA5]),
            win: has([0x5B, 0x5C]),
        }
    }

    /// Returns true if the event should be hidden from other programs.
    fn on_key(&mut self, vk: u16, down: bool, own_window: bool) -> bool {
        let is_mod = matches!(vk, 0xA0..=0xA5 | 0x5B | 0x5C);
        let held = self.mods.contains(&vk);
        if is_mod && down && !held {
            self.mods.push(vk);
        }

        let mut swallow = false;
        if !down && self.swallow_keys.contains(&vk) {
            self.swallow_keys.retain(|&k| k != vk);
            swallow = true;
        }

        if self.capture == Capture::Key {
            let captured = if down && vk == VK_ESCAPE {
                Some(None)
            } else if down && !is_mod {
                Some(Some(self.combo(vk)))
            } else if !down && is_mod && held {
                // A modifier tapped on its own is a valid key to automate.
                Some(Some(Combo::key(vk)))
            } else {
                None
            };
            if let Some(result) = captured {
                self.capture = Capture::None;
                self.emit(HookEvent::Captured(result));
                if down {
                    self.swallow_keys.push(vk);
                    swallow = true;
                }
            }
        } else if matches!(self.capture, Capture::Point | Capture::Points)
            && down
            && vk == VK_ESCAPE
        {
            self.capture = Capture::None;
            self.emit(HookEvent::PickEnded);
            self.swallow_keys.push(vk);
            swallow = true;
        } else {
            let mut is_hotkey = false;
            if down {
                let now = self.combo(vk);
                // Exact modifiers, so Ctrl+F6 and F6 can differ.
                if let Some(&(id, _)) = self.hotkeys.iter().find(|(_, c)| *c == now) {
                    is_hotkey = true;
                    if !self.active.iter().any(|a| a.1 == vk) {
                        self.active.push((id, vk));
                        self.emit(HookEvent::Hotkey { id, down: true });
                    }
                }
            } else if let Some(i) = self.active.iter().position(|a| a.1 == vk) {
                let (id, _) = self.active.remove(i);
                is_hotkey = true;
                self.emit(HookEvent::Hotkey { id, down: false });
            }
            if let (Some(start), false, false) = (self.recording, is_hotkey, own_window) {
                let t = start.elapsed().as_millis() as u64;
                self.emit(HookEvent::Recorded(t, Raw::Key { vk, down }));
            }
        }

        if !down {
            self.mods.retain(|&k| k != vk);
        }
        swallow
    }

    fn on_button(&mut self, p: Point, button: Button, down: bool, own_window: bool) -> bool {
        if !down && self.swallow_buttons.contains(&button) {
            self.swallow_buttons.retain(|&b| b != button);
            return true;
        }
        if matches!(self.capture, Capture::Point | Capture::Points) && down {
            if button == Button::Left {
                self.emit(HookEvent::Picked(p));
                if self.capture == Capture::Point {
                    self.capture = Capture::None;
                    self.emit(HookEvent::PickEnded);
                }
            } else {
                self.capture = Capture::None;
                self.emit(HookEvent::PickEnded);
            }
            self.swallow_buttons.push(button);
            return true;
        }
        if let (Some(start), false) = (self.recording, own_window) {
            let t = start.elapsed().as_millis() as u64;
            let raw = Raw::Button {
                x: p.x,
                y: p.y,
                button,
                down,
            };
            self.emit(HookEvent::Recorded(t, raw));
        }
        false
    }
}

fn is_ours(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    let mut pid = 0;
    unsafe {
        if hwnd.is_null() {
            return false;
        }
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid == GetCurrentProcessId()
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(lparam as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo != SIGNATURE {
            let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let own = is_ours(GetForegroundWindow());
            if state().on_key(k.vkCode as u16, down, own) {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let msg = wparam as u32;
    // Skip moves early: this hook runs for every one of them.
    if code >= 0 && msg != WM_MOUSEMOVE {
        let m = &*(lparam as *const MSLLHOOKSTRUCT);
        if m.dwExtraInfo != SIGNATURE {
            let p = Point {
                x: m.pt.x,
                y: m.pt.y,
            };
            let button = match msg {
                WM_LBUTTONDOWN => Some((Button::Left, true)),
                WM_LBUTTONUP => Some((Button::Left, false)),
                WM_RBUTTONDOWN => Some((Button::Right, true)),
                WM_RBUTTONUP => Some((Button::Right, false)),
                WM_MBUTTONDOWN => Some((Button::Middle, true)),
                WM_MBUTTONUP => Some((Button::Middle, false)),
                _ => None,
            };
            let own = is_ours(GetAncestor(WindowFromPoint(m.pt), GA_ROOT));
            if let Some((b, down)) = button {
                if state().on_button(p, b, down, own) {
                    return 1;
                }
            } else if msg == WM_MOUSEWHEEL && !own {
                let s = state();
                if let Some(start) = s.recording {
                    let delta = (m.mouseData >> 16) as i16 as i32;
                    let t = start.elapsed().as_millis() as u64;
                    s.emit(HookEvent::Recorded(
                        t,
                        Raw::Wheel {
                            x: p.x,
                            y: p.y,
                            delta,
                        },
                    ));
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

/// Install the global hooks on their own message-loop thread. Call once.
pub fn install_hooks(tx: Sender<HookEvent>) {
    state().tx = Some(tx);
    std::thread::Builder::new()
        .name("lazyaf-hooks".into())
        .spawn(|| unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0);
            let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
            if kb.is_null() || ms.is_null() {
                eprintln!("lazyaf: could not install input hooks");
            }
            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .expect("spawn hook thread");
}

pub fn set_hotkeys(hotkeys: Vec<(u8, Combo)>) {
    let mut s = state();
    s.hotkeys = hotkeys.into_iter().filter(|(_, c)| c.vk != 0).collect();
}

pub fn set_capture(capture: Capture) {
    state().capture = capture;
}

pub fn set_recording(on: bool) {
    state().recording = on.then(Instant::now);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    fn hooked() -> (HookState, Receiver<HookEvent>) {
        let (tx, rx) = channel();
        let s = HookState {
            tx: Some(tx),
            hotkeys: vec![(0, Combo::key(0x75))],
            ..HookState::default()
        };
        (s, rx)
    }

    #[test]
    fn hotkey_fires_once_per_press_and_is_not_swallowed() {
        let (mut s, rx) = hooked();
        assert!(!s.on_key(0x75, true, false));
        assert!(!s.on_key(0x75, true, false));
        assert!(!s.on_key(0x75, false, false));
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                HookEvent::Hotkey { id: 0, down: true },
                HookEvent::Hotkey { id: 0, down: false },
            ]
        );
    }

    #[test]
    fn capture_reads_modifiers_and_hides_the_key() {
        let (mut s, rx) = hooked();
        s.capture = Capture::Key;
        assert!(!s.on_key(0xA2, true, true));
        assert!(s.on_key(0x41, true, true));
        assert!(s.on_key(0x41, false, true));
        let combo = Combo {
            vk: 0x41,
            ctrl: true,
            ..Combo::default()
        };
        assert_eq!(rx.try_recv(), Ok(HookEvent::Captured(Some(combo))));
    }

    #[test]
    fn picking_swallows_the_whole_click() {
        let (mut s, rx) = hooked();
        s.capture = Capture::Point;
        let p = Point { x: 4, y: 5 };
        assert!(s.on_button(p, Button::Left, true, false));
        assert!(s.on_button(p, Button::Left, false, false));
        assert!(!s.on_button(p, Button::Left, true, false));
        assert_eq!(rx.try_iter().next(), Some(HookEvent::Picked(p)));
    }

    #[test]
    fn only_outer_corners_trip_the_failsafe() {
        let screen = |left, right| RECT {
            left,
            top: 0,
            right,
            bottom: 1080,
        };
        let two = [screen(0, 1920), screen(1920, 3840)];
        assert!(desktop_corner(Point { x: 0, y: 0 }, &two));
        assert!(desktop_corner(Point { x: 3839, y: 1079 }, &two));
        assert!(!desktop_corner(Point { x: 1919, y: 0 }, &two));
        assert!(!desktop_corner(Point { x: 1920, y: 1079 }, &two));
        assert!(!desktop_corner(Point { x: 900, y: 0 }, &two));
    }
}
