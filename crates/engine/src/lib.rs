//! LazyAF automation engine.
//!
//! Everything here is independent of the UI. The runner talks to the operating
//! system only through [`Sink`] and [`Clock`], so its timing and stop logic can
//! be tested without moving a real mouse.

pub mod model;
pub mod record;
pub mod runner;

#[cfg(windows)]
pub mod win;

pub use model::*;
pub use runner::{run, Clock, Progress, Sink, StopReason, SystemClock};
