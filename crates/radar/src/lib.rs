//! The only bridge from the truth (`world`) to what a controller may know (`picture`): PLAN.md, sections 3 and 4.
//!
//! The truth stops at `plot::measure`: from there on, plots and tracks hold only what a radar measured or a transponder said.
//! `Hidden` is the exception, made for Debrief.

mod assignment;
mod detection;
mod engine;
mod filter;
mod front;
pub mod inspection;
mod model;
mod plot;
mod replay;
mod scan;
mod sight;
mod sites;
mod stage;
mod stand;
mod surface;
mod tracker;

pub use detection::{Answer, Antenna, DetectionMode, Detector, Findings, Look, Neighbourhood, Sweep};
pub use engine::OurModel;
pub use model::{RadarModel, Reason, TABLES, radar_model};
pub use plot::{Height, Plot, RadialSpeed, Reply};
pub use replay::{Hidden, Replay};
pub use scan::Scan;
pub use sight::{Cover, ProfilePoint, Ridge, Sight, coverage, echo_heights_m, lowest_visible, sight_profile};
pub use sites::{antenna_at, stations};
pub use stand::{Posting, Stand, postings, prepare};

/// Add one when a change of the code may give a track another number, for the same recording, terrain, radars and `TABLES`: orders kept
/// about numbered tracks would then name other aircraft.
pub const DETECTION_VERSION: u32 = 4;
