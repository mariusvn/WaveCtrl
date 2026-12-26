//! What a radar can do and how large an aircraft looks to it: the tables of `data/`, and the reasons for not seeing.

use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM};
use serde::Deserialize;
use std::sync::OnceLock;
use world::Object;

const RADARS: &str = include_str!("../data/radars.ron");
const ECHOES: &str = include_str!("../data/echoes.ron");
/// What detection depends on besides the code.
pub const TABLES: [&str; 2] = [RADARS, ECHOES];

/// One radar of `data/radars.ron`, which says what each value means.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RadarModel {
    pub kinds: Vec<String>,
    pub shown_as: String,
    pub turn_s: f64,
    pub echo_range_nm: f64,
    pub reference_echo_m2: f64,
    pub ceiling_ft: f64,
    pub lowest_elevation_deg: f64,
    pub highest_elevation_deg: f64,
    pub transponder_range_nm: Option<f64>,
    pub has_mode_4: bool,
    pub measures_altitude: bool,
    pub mast_m: f64,
    pub is_airborne: bool,
    pub slowest_kt: f64,
    pub resolution_m: f64,
    pub resolution_deg: f64,
    pub error_range_m: f64,
    pub error_bearing_deg: f64,
    pub error_altitude_ft: f64,
}

impl RadarModel {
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
    TABLE.get_or_init(|| ron::from_str(RADARS).expect("a test reads data/radars.ron"))
}

/// The radar that stands for a DCS type, or for "Approach".
pub fn radar_model(kind: &str) -> Option<&'static RadarModel> {
    radar_table().iter().find(|model| model.kinds.iter().any(|known| known == kind))
}

/// Same, from what the controller is told: `RadarStatus::kind`.
pub(crate) fn radar_shown_as(kind: &str) -> Option<&'static RadarModel> {
    radar_table().iter().find(|model| model.shown_as == kind)
}

/// Radar cross-section seen from three sides.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Echo {
    pub nose_m2: f64,
    pub side_m2: f64,
    pub tail_m2: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypeEcho {
    kinds: Vec<String>,
    echo: Echo,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EchoTable {
    types: Vec<TypeEcho>,
    pub fighter: Echo,
    pub heavy: Echo,
    light: Echo,
    pub helicopter: Echo,
    pub drone: Echo,
}

pub(crate) fn echo_table() -> &'static EchoTable {
    static TABLE: OnceLock<EchoTable> = OnceLock::new();
    TABLE.get_or_init(|| ron::from_str(ECHOES).expect("a test reads data/echoes.ron"))
}

/// From its type, or from what the recording says of it when the table does not know the type.
pub fn echo_of(aircraft: &Object) -> Echo {
    let table = echo_table();
    if let Some(known) = table.types.iter().find(|known| known.kinds.contains(&aircraft.kind)) {
        return known.echo;
    }
    let by_tag = [("Rotorcraft", table.helicopter), ("Drone", table.drone), ("Heavy", table.heavy), ("Light", table.light)];
    by_tag.into_iter().find(|(tag, _)| aircraft.has_tag(tag)).map_or(table.fighter, |(_, echo)| echo)
}

impl Echo {
    /// `cosine_to_nose` is that of the angle between the aircraft's heading and the direction of the radar: 1 seen from the nose,
    /// 0 from the side, -1 from the tail.
    pub fn seen_from_m2(&self, cosine_to_nose: f64) -> f64 {
        let along_part = cosine_to_nose * cosine_to_nose;
        let end_m2 = if cosine_to_nose > 0.0 { self.nose_m2 } else { self.tail_m2 };
        self.side_m2 * (1.0 - along_part) + end_m2 * along_part
    }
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
    },
    /// Its echo would only be seen closer than this.
    WeakEcho { range_m: f64 },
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
    /// How far the aircraft went in the checks: the reason of the radar that came nearest to seeing it tells the most.
    pub(crate) fn rank(&self) -> u8 {
        match self {
            Reason::Off { .. } | Reason::Destroyed { .. } => 0,
            Reason::OutOfRange { .. } => 1,
            Reason::AboveBeam | Reason::BelowBeam | Reason::AboveCeiling { .. } => 2,
            Reason::Hidden { .. } => 3,
            Reason::WeakEcho { .. } => 4,
            Reason::TooSlow { .. } => 5,
        }
    }

    /// Between two reasons of the same rank, the smaller is the nearer to being seen.
    pub(crate) fn shortfall(&self) -> f64 {
        match *self {
            Reason::Off { .. } | Reason::Destroyed { .. } | Reason::AboveBeam | Reason::BelowBeam | Reason::AboveCeiling { .. } => 0.0,
            Reason::OutOfRange { distance_m, range_m } => distance_m - range_m,
            Reason::Hidden { too_low_m, .. } => too_low_m,
            Reason::WeakEcho { range_m } => -range_m,
            Reason::TooSlow { radial_kt, needed_kt, .. } => needed_kt - radial_kt,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::TICK_S;

    #[test]
    fn the_tables_are_sound() {
        let radars: Vec<RadarModel> = ron::from_str(RADARS).unwrap();
        for radar in &radars {
            // the beam crosses a resolution cell within a tick, and turns less than a quarter of a turn in one
            assert!(radar.turn_s > 4.0 * TICK_S && radar.resolution_deg / 360.0 * radar.turn_s < TICK_S, "{}", radar.shown_as);
            assert!(radar.lowest_elevation_deg < radar.highest_elevation_deg && radar.reference_echo_m2 > 0.0);
            assert!(!radar.has_mode_4 || radar.transponder_range_nm.is_some(), "{}", radar.shown_as);
            assert!(!radar.measures_altitude || radar.error_altitude_ft > 0.0, "{}", radar.shown_as);
        }
        for kind in ["Approach", "55G6 EWR", "E-3A"] {
            assert!(radar_model(kind).is_some(), "{kind}");
        }
        assert!(radar_model("F-16C_50").is_none());
    }

    #[test]
    fn an_echo_depends_on_the_side_it_is_seen_from() {
        let echo = Echo { nose_m2: 2.0, side_m2: 20.0, tail_m2: 6.0 };
        assert_eq!([1.0, 0.0, -1.0].map(|cosine| echo.seen_from_m2(cosine)), [2.0, 20.0, 6.0]);
        let unknown = |tag: &str| echo_of(&Object { kind: "?".into(), tags: vec!["Air".into(), tag.into()], ..Object::default() });
        assert_eq!(unknown("Rotorcraft"), echo_table().helicopter);
        assert_eq!(unknown("FixedWing"), echo_table().fighter);
    }
}
