//! Turns a stream of captured input events into editable macro steps.

use crate::model::{Button, Combo, Step};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raw {
    Button {
        x: i32,
        y: i32,
        button: Button,
        down: bool,
    },
    Wheel {
        x: i32,
        y: i32,
        delta: i32,
    },
    Key {
        vk: u16,
        down: bool,
    },
}

/// A press released within this time and distance is a plain click.
const CLICK_MS: u64 = 350;
const CLICK_SLOP: i32 = 6;
/// Waits shorter than this are noise.
const MIN_WAIT_MS: u64 = 8;

/// `events` are `(milliseconds since recording began, event)` in order.
pub fn compile(events: &[(u64, Raw)]) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut used = vec![false; events.len()];
    let mut down_keys: Vec<u16> = Vec::new();
    let mut clock = None;

    for (i, &(t, ev)) in events.iter().enumerate() {
        if used[i] {
            continue;
        }
        // Keyboard auto-repeat sends extra downs; drop them.
        if let Raw::Key { vk, down } = ev {
            if down && down_keys.contains(&vk) {
                continue;
            }
            // A release for a key pressed before recording started.
            if !down && !down_keys.contains(&vk) {
                continue;
            }
        }
        if let Some(prev) = clock {
            let gap = t.saturating_sub(prev);
            if gap >= MIN_WAIT_MS {
                steps.push(Step::Wait { ms: gap });
            }
        }
        clock = Some(t);

        match ev {
            Raw::Button {
                x,
                y,
                button,
                down: true,
            } => {
                // A click is a release with nothing else in between.
                match events.get(i + 1) {
                    Some(&(
                        t2,
                        Raw::Button {
                            x: x2,
                            y: y2,
                            button: b2,
                            down: false,
                        },
                    )) if b2 == button
                        && t2 - t <= CLICK_MS
                        && (x2 - x).abs() <= CLICK_SLOP
                        && (y2 - y).abs() <= CLICK_SLOP =>
                    {
                        used[i + 1] = true;
                        clock = Some(t2);
                        let held = t2 - t;
                        let hold_ms = if held > 120 { held } else { 0 };
                        steps.push(Step::Click {
                            x,
                            y,
                            button,
                            hold_ms,
                        });
                    }
                    _ => steps.push(Step::MouseDown { x, y, button }),
                }
            }
            Raw::Button {
                x,
                y,
                button,
                down: false,
            } => steps.push(Step::MouseUp { x, y, button }),
            Raw::Wheel { x, y, delta } => steps.push(Step::Scroll { x, y, delta }),
            Raw::Key { vk, down: true } => {
                down_keys.push(vk);
                match events.get(i + 1) {
                    Some(&(
                        t2,
                        Raw::Key {
                            vk: v2,
                            down: false,
                        },
                    )) if v2 == vk && t2 - t <= CLICK_MS => {
                        used[i + 1] = true;
                        down_keys.pop();
                        clock = Some(t2);
                        steps.push(Step::Tap {
                            combo: Combo::key(vk),
                        });
                    }
                    _ => steps.push(Step::KeyDown { vk }),
                }
            }
            Raw::Key { vk, down: false } => {
                down_keys.retain(|&k| k != vk);
                steps.push(Step::KeyUp { vk });
            }
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u16, down: bool) -> Raw {
        Raw::Key { vk, down }
    }
    fn btn(x: i32, down: bool) -> Raw {
        Raw::Button {
            x,
            y: 0,
            button: Button::Left,
            down,
        }
    }

    #[test]
    fn quick_press_release_becomes_click_and_tap() {
        let steps = compile(&[
            (100, btn(10, true)),
            (160, btn(11, false)),
            (660, key(0x41, true)),
            (700, key(0x41, false)),
        ]);
        assert_eq!(
            steps,
            vec![
                Step::Click {
                    x: 10,
                    y: 0,
                    button: Button::Left,
                    hold_ms: 0
                },
                Step::Wait { ms: 500 },
                Step::Tap {
                    combo: Combo::key(0x41)
                },
            ]
        );
    }

    #[test]
    fn drag_stays_as_down_and_up() {
        let steps = compile(&[(0, btn(0, true)), (200, btn(300, false))]);
        assert_eq!(
            steps,
            vec![
                Step::MouseDown {
                    x: 0,
                    y: 0,
                    button: Button::Left
                },
                Step::Wait { ms: 200 },
                Step::MouseUp {
                    x: 300,
                    y: 0,
                    button: Button::Left
                },
            ]
        );
    }

    #[test]
    fn chord_keeps_order_and_ignores_autorepeat_and_orphans() {
        let steps = compile(&[
            (0, key(0x0D, false)), // released key from before recording
            (10, key(0x11, true)),
            (40, key(0x11, true)), // auto-repeat
            (50, key(0x43, true)),
            (90, key(0x43, false)),
            (120, key(0x11, false)),
        ]);
        assert_eq!(
            steps,
            vec![
                Step::KeyDown { vk: 0x11 },
                Step::Wait { ms: 40 },
                Step::Tap {
                    combo: Combo::key(0x43)
                },
                Step::Wait { ms: 30 },
                Step::KeyUp { vk: 0x11 },
            ]
        );
    }
}
