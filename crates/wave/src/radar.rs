//! What a radar is made of: one entry of `data/radars.ron`, which says where each value comes from.

use crate::LIGHT_MPS;
use crate::elementary::{db, sin_deg};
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

    /// Strength of the antenna in elevation, one way, relative to its peak: 0 dB there, continuous, and never under its side lobes.
    pub fn pattern_db(&self, elevation_deg: f64) -> f64 {
        let half_db = 12.0;
        // that of a round beam, so many degrees away from its middle
        let fallen_db = |away_deg: f64| half_db * (away_deg / self.beam_height_deg).powi(2);
        let shape_db = match self.elevation {
            // full strength from the middle of the lowest beam to the highest one
            Elevation::Stacked => {
                let highest_deg = self.highest_elevation_deg.max(self.tilt_deg);
                -fallen_db((self.tilt_deg - elevation_deg).max(elevation_deg - highest_deg).max(0.0))
            }
            Elevation::Fan => {
                // the round beam goes on to its half power; from there an aircraft at a constant height keeps its echo
                let edge_deg = (self.tilt_deg + self.beam_height_deg / 2.0).max(FLATTEST_FAN_DEG);
                if elevation_deg <= edge_deg {
                    -fallen_db(elevation_deg - self.tilt_deg)
                } else {
                    let highest_deg = self.highest_elevation_deg.max(edge_deg);
                    let inside_deg = elevation_deg.min(highest_deg);
                    let edge_db = -fallen_db(edge_deg - self.tilt_deg);
                    edge_db + 2.0 * db(sin_deg(edge_deg) / sin_deg(inside_deg)) - half_db * ((elevation_deg - inside_deg) / FAN_END_DEG).powi(2)
                }
            }
        };
        shape_db.max(SIDE_LOBES_DB)
    }
}

/// Side lobes in elevation, one way: assumed.
const SIDE_LOBES_DB: f64 = -35.0;
/// The cosecant has no sense at the horizon and under it.
const FLATTEST_FAN_DEG: f64 = 0.5;
/// Past the highest elevation of a fan, 12 dB are lost in so many degrees: assumed.
const FAN_END_DEG: f64 = 5.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn approach(elevation: Elevation) -> Radar {
        Radar {
            kinds: vec!["Approach".into()],
            shown_as: "approach radar".into(),
            is_airborne: false,
            mast_m: 25.0,
            scan: Scan::Turning,
            turn_s: 4.8,
            frequency_mhz: 2800.0,
            polarisation: Polarisation::Vertical,
            average_power_w: 1180.0,
            cell_m: 137.0,
            intervals: vec![Interval { pulses: 10, rate_hz: 1250.0 }, Interval { pulses: 8, rate_hz: 972.0 }],
            chain: Chain::Filters,
            best_improvement_db: 48.0,
            noise_db: 4.1,
            gain_db: 34.0,
            beam_width_deg: 1.4,
            beam_height_deg: 4.8,
            tilt_deg: 2.0,
            elevation,
            lowest_elevation_deg: -2.0,
            highest_elevation_deg: 30.0,
            reference: Reference { echo_m2: 1.0, range_nm: 60.0, chance: 0.9 },
            instrumented_range_nm: 60.0,
            ceiling_ft: 25_000.0,
            measures_altitude: false,
            measures_speed: false,
            error_range_m: 61.0,
            error_bearing_deg: 0.16,
            error_altitude_ft: 0.0,
            transponder: None,
        }
    }

    #[test]
    fn the_pattern_is_full_at_its_peak_half_at_its_edges_and_without_a_step() {
        for elevation in [Elevation::Fan, Elevation::Stacked] {
            let radar = approach(elevation);
            let steps = (-9000..9000).map(|step| f64::from(step) * 0.01);
            assert!((radar.pattern_db(2.0)).abs() < 1e-12 && steps.clone().all(|elevation_deg| radar.pattern_db(elevation_deg) <= 0.0));
            assert!((radar.pattern_db(2.0 - 2.4) + 3.0).abs() < 1e-9);
            for elevation_deg in steps {
                let step_db = radar.pattern_db(elevation_deg + 0.01) - radar.pattern_db(elevation_deg);
                assert!(step_db.abs() < 0.2, "{elevation:?} jumps by {step_db} dB at {elevation_deg} degrees");
            }
            assert_eq!(radar.pattern_db(-89.0), SIDE_LOBES_DB);
        }
        assert_eq!(approach(Elevation::Stacked).pattern_db(29.9), 0.0);
        assert!((approach(Elevation::Fan).pattern_db(4.4) + 3.0).abs() < 1e-9);
    }

    #[test]
    fn under_a_fan_an_aircraft_at_a_constant_height_keeps_its_echo() {
        let radar = approach(Elevation::Fan);
        // twice the pattern, and the fourth power of the distance
        let echo_db = |elevation_deg: f64| 2.0 * radar.pattern_db(elevation_deg) + 40.0 * elevation_deg.to_radians().sin().log10();
        let at_edge_db = echo_db(4.4);
        assert!([5.0, 10.0, 20.0, 30.0].iter().all(|&elevation_deg| (echo_db(elevation_deg) - at_edge_db).abs() < 1e-9));
        assert!(echo_db(35.0) < at_edge_db - 20.0);
    }
}

#[cfg(test)]
mod tests;
