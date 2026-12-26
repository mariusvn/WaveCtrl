//! The physics of the radars: how the wave travels, what an aircraft and the ground send back, what the receiver makes of it
//! (docs/RADAR_ENGINE.md). Numbers in, numbers out: this crate knows nothing of recordings, tracks nor windows.
//!
//! Everything here is a pure function. Chance comes from `chance`, keyed by (radar, turn, pulse, cell): the same whatever the order of the
//! calculation, the number of threads and the instructions of the processor.

pub mod answer;
pub mod body;
pub mod chance;
mod elementary;
pub mod ground;
pub mod path;
pub mod radar;
pub mod receiver;

pub use radar::Radar;

/// Metres a second.
pub const LIGHT_MPS: f64 = 299_792_458.0;
/// Twice 4/3 of the Earth's radius: the ground drops by d² / this at distance d, for a wave bent by the air.
pub const TWICE_BENT_RADIUS_M: f64 = 2.0 * 8_494_667.0;

/// Decibels of a ratio of powers.
pub fn to_db(ratio: f64) -> f64 {
    chance::ln(ratio.max(1e-30)) * (10.0 / std::f64::consts::LN_10)
}

/// Ratio of powers of decibels.
pub fn from_db(db: f64) -> f64 {
    chance::exp(db * (std::f64::consts::LN_10 / 10.0))
}

/// How far the Earth's surface has dropped under the horizontal at that distance.
pub fn drop_m(distance_m: f64) -> f64 {
    distance_m * distance_m / TWICE_BENT_RADIUS_M
}
