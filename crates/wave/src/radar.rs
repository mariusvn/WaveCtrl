//! What a radar is made of: one entry of `data/radars.ron`, which says where each value comes from.

use crate::LIGHT_MPS;
use serde::Deserialize;
use std::sync::OnceLock;

/// What detection depends on besides the code.
pub const TABLE: &str = include_str!("../data/radars.ron");

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Radar {
    /// Names of the types of the simulator it stands for.
    pub kinds: Vec<String>,
    /// Said to the controller.
    pub shown_as: String,
    pub is_airborne: bool,
    /// Antenna above the feet of what carries it.
    pub mast_m: f64,

    pub scan: Scan,
    /// One turn, or for fixed arrays the time between two looks at the same place.
    pub turn_s: f64,

    pub frequency_mhz: f64,
    pub polarisation: Polarisation,
    /// Mean over time: with it the length of a compressed pulse does not matter.
    pub average_power_w: f64,
    /// One range cell once the pulse is compressed; two echoes closer than about two of them are one.
    pub cell_m: f64,
    /// Coherent intervals that follow each other during `dwell_s`, over and over.
    pub intervals: Vec<Interval>,
    pub chain: Chain,
    /// How many decibels of still echoes the receiver can take away at best: stability of the transmitter, movement of the antenna.
    pub best_improvement_db: f64,
    pub noise_db: f64,

    pub gain_db: f64,
    /// Between the points at half power.
    pub beam_width_deg: f64,
    pub beam_height_deg: f64,
    /// Beams sent one after the other, at different elevations, while the antenna passes over one bearing: 1 when there is a single beam, or
    /// when they are sent together.
    pub beams_in_turn: u32,
    /// Elevation of the middle of the lowest beam.
    pub tilt_deg: f64,
    pub elevation: Elevation,
    /// The beam goes no lower and no higher, from the horizontal of the antenna.
    pub lowest_elevation_deg: f64,
    pub highest_elevation_deg: f64,

    /// What it is known to see: the losses follow, so that this holds in empty space.
    pub reference: Reference,
    /// It reports nothing farther.
    pub instrumented_range_nm: f64,
    pub ceiling_ft: f64,

    pub measures_altitude: bool,
    pub measures_speed: bool,
    /// The best it can do, one standard deviation, however strong the echo.
    pub error_range_m: f64,
    pub error_bearing_deg: f64,
    pub error_altitude_ft: f64,

    pub transponder: Option<Interrogator>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub enum Scan {
    Turning,
    /// Fixed arrays that share the whole circle.
    AllAround,
    /// One fixed array, that looks at a sector of this width around the heading of what carries it.
    Sector { width_deg: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Polarisation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub pulses: u32,
    pub rate_hz: f64,
}

/// How still echoes are taken away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Chain {
    /// Each pulse minus the one before, once or twice; then the strengths are added.
    Canceller { delays: u32 },
    /// A bank of filters for each interval, and a map of the ground for the filter of what does not move.
    Filters,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub enum Elevation {
    /// One beam; above it, the strength falls so that an aircraft at a constant height keeps its echo, up to `highest_elevation_deg`.
    Fan,
    /// Beams one above the other, or one that is moved: full strength wherever the aircraft is between the lowest and the highest.
    Stacked,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub echo_m2: f64,
    pub range_nm: f64,
    /// To be seen in one turn, for an echo that fluctuates from turn to turn.
    pub chance: f64,
}

/// The secondary radar beside it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interrogator {
    pub range_nm: f64,
    pub has_mode_4: bool,
    /// It measures the bearing of each pulse, and can part two answers that overlap.
    pub is_monopulse: bool,
}

/// The radars that stand for a type of the simulator, or for "Approach": a ship has several.
pub fn radars_of(kind: &str) -> impl Iterator<Item = &'static Radar> {
    Radar::all().iter().filter(move |radar| radar.kinds.iter().any(|known| known == kind))
}

impl Radar {
    pub fn all() -> &'static [Radar] {
        static ALL: OnceLock<Vec<Radar>> = OnceLock::new();
        ALL.get_or_init(|| ron::from_str(TABLE).expect("a test reads data/radars.ron"))
    }

    pub fn wavelength_m(&self) -> f64 {
        LIGHT_MPS / (self.frequency_mhz * 1e6)
    }

    /// Degrees of bearing that the beam passes in a second.
    pub fn scan_rate_deg(&self) -> f64 {
        let width_deg = if let Scan::Sector { width_deg } = self.scan { width_deg } else { 360.0 };
        width_deg / self.turn_s
    }

    /// How long one beam looks at an aircraft within its half-power width, in one turn.
    pub fn dwell_s(&self) -> f64 {
        self.beam_width_deg / self.scan_rate_deg() / f64::from(self.beams_in_turn)
    }
}

#[cfg(test)]
mod tests;
