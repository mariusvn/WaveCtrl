//! What the replay and the tracker need to know of each kind of radar, taken from the table of `wave`; and the reasons for not seeing.

use crate::scan::{Scan, TICK_S};
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, MPS_PER_KNOT};
use std::sync::OnceLock;
use wave::radar::Chain;

/// What detection depends on besides the code and the signatures of the aircraft, which `DETECTION_VERSION` stands for.
pub const TABLES: [&str; 1] = [wave::radar::TABLE];

/// Two echoes are one while they are closer than so many cells and so many beams: measured on the receiver (docs/radar/signal.md).
const PARTED_CELLS: f64 = 2.0;
const PARTED_BEAMS: f64 = 1.75;
/// What stays in one place while the radar turns a few times moves by its errors alone.
const LEAST_KT: f64 = 40.0;

#[derive(Clone, Debug, PartialEq)]
pub struct RadarModel {
    pub radar: &'static wave::Radar,
    pub scan: Scan,
    pub turn_s: f64,
    /// It reports no echo farther.
    pub echo_range_nm: f64,
    pub ceiling_ft: f64,
    pub lowest_elevation_deg: f64,
    pub highest_elevation_deg: f64,
    pub transponder_range_nm: Option<f64>,
    pub has_mode_4: bool,
    pub measures_altitude: bool,
    pub mast_m: f64,
    pub is_airborne: bool,
    /// Its filters take what is slower for the ground.
    pub slowest_kt: f64,
    pub resolution_m: f64,
    pub resolution_deg: f64,
    pub error_range_m: f64,
    pub error_bearing_deg: f64,
    pub error_altitude_ft: f64,
}

impl RadarModel {
    fn of(radar: &'static wave::Radar) -> RadarModel {
        // the first filter of a bank, or where a canceller gives half of what it can
        let notch_hz = |interval: &wave::radar::Interval| match radar.chain {
            Chain::Filters => interval.rate_hz / f64::from(interval.pulses),
            Chain::Canceller { .. } => interval.rate_hz / 6.0,
        };
        let notch_hz = radar.intervals.iter().map(notch_hz).fold(f64::INFINITY, f64::min);
        RadarModel {
            radar,
            scan: radar.scan,
            turn_s: radar.turn_s,
            echo_range_nm: radar.instrumented_range_nm,
            ceiling_ft: radar.ceiling_ft,
            lowest_elevation_deg: radar.lowest_elevation_deg,
            highest_elevation_deg: radar.highest_elevation_deg,
            transponder_range_nm: radar.transponder.map(|asker| asker.range_nm),
            has_mode_4: radar.transponder.is_some_and(|asker| asker.has_mode_4),
            measures_altitude: radar.measures_altitude,
            mast_m: radar.mast_m,
            is_airborne: radar.is_airborne,
            slowest_kt: (radar.wavelength_m() / 2.0 * notch_hz / MPS_PER_KNOT).max(radar.rejected_below_kt).max(LEAST_KT),
            resolution_m: PARTED_CELLS * radar.cell_m,
            // neighbours are looked for within a tick
            resolution_deg: (PARTED_BEAMS * radar.beam_width_deg).min(0.95 * TICK_S * 360.0 / radar.turn_s),
            error_range_m: radar.error_range_m,
            error_bearing_deg: radar.error_bearing_deg,
            error_altitude_ft: radar.error_altitude_ft,
        }
    }

    pub fn shown_as(&self) -> &'static str {
        &self.radar.shown_as
    }

    pub fn echo_range_m(&self) -> f64 {
        self.echo_range_nm * METRES_PER_NM
    }

    pub fn transponder_range_m(&self) -> Option<f64> {
        self.transponder_range_nm.map(|range_nm| range_nm * METRES_PER_NM)
    }

    pub fn ceiling_m(&self) -> f64 {
        self.ceiling_ft * METRES_PER_FOOT
    }
}

fn radar_table() -> &'static [RadarModel] {
    static TABLE: OnceLock<Vec<RadarModel>> = OnceLock::new();
    TABLE.get_or_init(|| wave::Radar::all().iter().map(RadarModel::of).collect())
}

/// The main radar that stands for a DCS type, or for "Approach".
pub fn radar_model(kind: &str) -> Option<&'static RadarModel> {
    radar_models(kind).next()
}

/// All of them: a ship carries several.
pub(crate) fn radar_models(kind: &str) -> impl Iterator<Item = &'static RadarModel> {
    radar_table().iter().filter(move |model| model.radar.kinds.iter().any(|known| known == kind))
}

/// Why a radar does not see an aircraft, in the order in which the model looks (PLAN.md, 4).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reason {
    /// The radar is gone without having been destroyed.
    Off { since_s: f64 },
    Destroyed { since_s: f64 },
    OutOfRange { distance_m: f64, range_m: f64 },
    /// In the blind cone.
    AboveBeam,
    AboveCeiling { ceiling_m: f64 },
    BelowBeam,
    Hidden {
        /// From the radar.
        ridge_distance_m: f64,
        /// The radar would see it above this altitude.
        lowest_visible_m: f64,
        too_low_m: f64,
        /// No ridge there: the curve of the Earth.
        is_horizon: bool,
        /// What its echo lacks to be seen every other turn, once the wave has bent over the ridge.
        missing_db: f64,
    },
    /// What its echo lacks to be seen every other turn; so for the next ones.
    WeakEcho { missing_db: f64 },
    /// Between two lobes: the wave that the ground sends back takes the direct one away.
    BetweenLobes { missing_db: f64 },
    /// Lost among the echoes of the ground.
    InGround { missing_db: f64 },
    /// Fast, and yet as still as the ground for the pulses of this radar.
    BlindSpeed { radial_kt: f64, missing_db: f64 },
    TooSlow {
        /// Speed towards or away from the radar.
        radial_kt: f64,
        needed_kt: f64,
        is_hovering: bool,
        /// Fast enough, but across the beam.
        is_crossing: bool,
    },
}

impl Reason {
    /// What the echo lacks to be seen every other turn, when it is a matter of strength.
    pub fn missing_db(&self) -> Option<f64> {
        match *self {
            Reason::Hidden { missing_db, .. }
            | Reason::WeakEcho { missing_db }
            | Reason::BetweenLobes { missing_db }
            | Reason::InGround { missing_db }
            | Reason::BlindSpeed { missing_db, .. } => Some(missing_db),
            _ => None,
        }
    }

    /// How far the aircraft went in the checks: the reason of the radar that came nearest to seeing it tells the most.
    pub(crate) fn rank(&self) -> u8 {
        match self {
            Reason::Off { .. } | Reason::Destroyed { .. } => 0,
            Reason::OutOfRange { .. } => 1,
            Reason::AboveBeam | Reason::BelowBeam | Reason::AboveCeiling { .. } => 2,
            Reason::Hidden { .. } => 3,
            Reason::WeakEcho { .. } | Reason::BetweenLobes { .. } => 4,
            Reason::TooSlow { .. } | Reason::InGround { .. } | Reason::BlindSpeed { .. } => 5,
        }
    }

    /// Between two reasons of the same rank, the smaller is the nearer to being seen.
    pub(crate) fn shortfall(&self) -> f64 {
        match *self {
            Reason::Off { .. } | Reason::Destroyed { .. } | Reason::AboveBeam | Reason::BelowBeam | Reason::AboveCeiling { .. } => 0.0,
            Reason::OutOfRange { distance_m, range_m } => distance_m - range_m,
            Reason::Hidden { too_low_m, .. } => too_low_m,
            Reason::WeakEcho { missing_db } | Reason::BetweenLobes { missing_db } | Reason::InGround { missing_db } | Reason::BlindSpeed { missing_db, .. } => missing_db,
            Reason::TooSlow { radial_kt, needed_kt, .. } => needed_kt - radial_kt,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_radar_can_be_played() {
        for radar in wave::Radar::all() {
            let model = RadarModel::of(radar);
            assert!(model.resolution_deg / 360.0 * model.turn_s < TICK_S, "{}", model.shown_as());
            assert!(model.slowest_kt < 150.0, "{}: {} kt", model.shown_as(), model.slowest_kt);
        }
        for kind in ["Approach", "55G6 EWR", "E-3A"] {
            assert!(radar_model(kind).is_some(), "{kind}");
        }
        assert!(radar_model("F-16C_50").is_none());
        assert_eq!(radar_models("Stennis").count(), 3);
    }
}
