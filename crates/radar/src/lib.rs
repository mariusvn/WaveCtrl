//! The only bridge from the truth (`world`) to what a controller may know (`picture`): PLAN.md, sections 3 and 4.
//!
//! The truth stops at `plot::measure`: from there on, plots and tracks hold only what a radar measured or a transponder said.
//! `Hidden` is the exception, made for Debrief.

mod assignment;
mod detection;
mod filter;
mod model;
mod plot;
mod replay;
mod sight;
mod sites;
mod tracker;

pub use detection::{Answer, Antenna, DetectionMode, Detector, Look, OurModel};
pub use model::{Echo, RadarModel, Reason, echo_of, radar_model};
pub use replay::{Hidden, Replay};
pub use sight::{Cover, ProfilePoint, Ridge, Sight, coverage, echo_heights_m, lowest_visible, sight_profile};
pub use sites::{antenna_at, stations};
