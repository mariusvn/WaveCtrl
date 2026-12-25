//! Does this radar see this aircraft now? One question, two answers to come: our model below, and DCS's own detection.

use crate::model::{Echo, RadarModel, Reason};
use crate::sight::{Ridge, drop_m, lowest_visible};
use picture::geometry::{MPS_PER_KNOT, distance_m};
use world::{Flat, Object, State, Station, Terrain};

/// Under this speed over the ground an aircraft is said to hover.
const HOVERING_KT: f64 = 20.0;

/// Which detection the server chose, for display: airfield radars always use our model (PLAN.md, 1).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DetectionMode {
    /// DCS is asked, radar by radar.
    AsDcs,
    #[default]
    OurModel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Antenna {
    pub position: Flat,
    /// Above the sea.
    pub altitude_m: f64,
}

/// One radar whose beam passes over one aircraft.
pub struct Look<'a> {
    pub time_s: f64,
    pub station: &'a Station,
    pub model: &'a RadarModel,
    pub antenna: Antenna,
    pub aircraft: &'a Object,
    pub state: &'a State,
    pub echo: Echo,
    pub terrain: &'a Terrain,
}

impl Look<'_> {
    /// What its transponder says at that moment.
    pub fn squawk(&self) -> Option<u16> {
        self.aircraft.squawk_at(self.time_s)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Answer {
    /// Why there is no echo, if there is none.
    pub echo: Result<(), Reason>,
    /// The transponder answered.
    pub has_answered: bool,
}

impl Answer {
    pub fn is_detected(&self) -> bool {
        self.has_answered || self.echo.is_ok()
    }
}

/// The seam where DCS's own detection will come: an implementation will hold what the exporter said, by identifiers of the radar's
/// unit (`Look::station`) and of the aircraft (`Look::aircraft`), and answer from it; airfield radars, which DCS does not have, will
/// go on to `OurModel`. What it answers must depend on the look alone, not on the looks before: a jump asks in any order.
///
/// Identifiers stop here: the plots made from an answer hold only what a radar measures.
pub trait Detector: Send {
    fn examine(&self, look: &Look) -> Answer;
}

/// PLAN.md, section 4.
#[derive(Clone, Copy, Debug, Default)]
pub struct OurModel;

impl Detector for OurModel {
    fn examine(&self, look: &Look) -> Answer {
        let Look { model, antenna, state, .. } = *look;
        let distance_m = distance_m(antenna.position, state.position);
        let nothing = |reason| Answer { echo: Err(reason), has_answered: false };

        let echo_range_m = model.echo_range_m();
        let is_in_echo_range = distance_m <= echo_range_m;
        let is_in_transponder_range = look.squawk().is_some() && model.transponder_range_m().is_some_and(|range_m| distance_m <= range_m);
        if !is_in_echo_range && !is_in_transponder_range {
            return nothing(Reason::OutOfRange { distance_m, range_m: echo_range_m });
        }

        let above_antenna_m = state.altitude_m - antenna.altitude_m - drop_m(distance_m);
        let elevation_deg = above_antenna_m.atan2(distance_m).to_degrees();
        if elevation_deg > model.highest_elevation_deg {
            return nothing(Reason::AboveBeam);
        }
        if elevation_deg < model.lowest_elevation_deg {
            return nothing(Reason::BelowBeam);
        }

        // the walk along the ray is what costs: it comes only once the volume is right
        let sight = lowest_visible(look.terrain, antenna.position, antenna.altitude_m, state.position);
        let is_clear = state.altitude_m > sight.lowest_visible_m;
        let hidden = Reason::Hidden {
            ridge_distance_m: sight.ridge.map_or(distance_m, |ridge| ridge.distance_m),
            lowest_visible_m: sight.lowest_visible_m,
            too_low_m: sight.lowest_visible_m - state.altitude_m,
            is_horizon: sight.ridge.as_ref().is_some_and(Ridge::is_horizon),
        };
        let echo = if !is_in_echo_range {
            Err(Reason::OutOfRange { distance_m, range_m: echo_range_m })
        } else if state.altitude_m > model.ceiling_m() {
            Err(Reason::AboveCeiling { ceiling_m: model.ceiling_m() })
        } else if !is_clear {
            Err(hidden)
        } else {
            echo_of_visible(look, distance_m)
        };
        Answer { echo, has_answered: is_clear && is_in_transponder_range }
    }
}

/// Size and speed, once nothing stands between.
fn echo_of_visible(look: &Look, distance_m: f64) -> Result<(), Reason> {
    let Look { model, antenna, state, .. } = *look;
    // right above the antenna every direction is as good
    let outwards = if distance_m > 0.0 { [0, 1].map(|axis| (state.position[axis] - antenna.position[axis]) / distance_m) } else { [0.0, 1.0] };

    let (heading_east, heading_north) = state.heading_deg.to_radians().sin_cos();
    let cosine_to_nose = -(outwards[0] * heading_east + outwards[1] * heading_north);
    let echo_m2 = look.echo.seen_from_m2(cosine_to_nose);
    let range_m = model.echo_range_m() * (echo_m2 / model.reference_echo_m2).powf(0.25);
    if distance_m > range_m {
        return Err(Reason::WeakEcho { range_m });
    }

    // over the ground also for an airborne radar, which takes its own movement away
    let radial_kt = (state.velocity_mps[0] * outwards[0] + state.velocity_mps[1] * outwards[1]).abs() / MPS_PER_KNOT;
    if radial_kt < model.slowest_kt {
        let speed_kt = state.velocity_mps[0].hypot(state.velocity_mps[1]) / MPS_PER_KNOT;
        let (is_hovering, is_crossing) = (speed_kt < HOVERING_KT, speed_kt >= model.slowest_kt);
        return Err(Reason::TooSlow { radial_kt, needed_kt: model.slowest_kt, is_hovering, is_crossing });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::radar_model;
    use picture::geometry::METRES_PER_NM;
    use world::{Mount, Side};

    fn examine(east_nm: f64, altitude_m: f64, heading_deg: f64, speed_kt: f64, squawk: Option<u16>) -> Answer {
        let station =
            Station { name: "Test".into(), kind: "Approach".into(), mount: Mount::Fixed { position: [0.0, 0.0], mast_m: 25.0 }, side: Side::Blue };
        let aircraft = Object { squawks: vec![(0.0, squawk)], ..Object::default() };
        let (sine, cosine) = heading_deg.to_radians().sin_cos();
        let velocity_mps = [sine, cosine].map(|part| part * speed_kt * MPS_PER_KNOT);
        let state = State { position: [east_nm * METRES_PER_NM, 0.0], altitude_m, heading_deg, velocity_mps, climb_mps: 0.0 };
        OurModel.examine(&Look {
            time_s: 0.0,
            station: &station,
            model: radar_model("Approach").unwrap(),
            antenna: Antenna { position: [0.0, 0.0], altitude_m: 25.0 },
            aircraft: &aircraft,
            state: &state,
            echo: Echo { nose_m2: 0.125, side_m2: 2.0, tail_m2: 2.0 },
            terrain: &Terrain::flat(),
        })
    }

    #[test]
    fn each_rule_gives_its_reason_in_order() {
        let reason = |answer: Answer| answer.echo.unwrap_err();
        assert!(examine(20.0, 3000.0, 90.0, 300.0, None).is_detected());
        assert!(matches!(reason(examine(70.0, 20.0, 0.0, 0.0, None)), Reason::OutOfRange { .. }));
        assert_eq!(reason(examine(1.0, 3000.0, 90.0, 300.0, Some(4201))), Reason::AboveBeam);
        assert!(matches!(reason(examine(50.0, 100.0, 0.0, 0.0, None)), Reason::Hidden { is_horizon: true, too_low_m, .. } if too_low_m > 0.0));
        // seen from the nose the echo is 16 times smaller: half the range
        let from_the_nose = reason(examine(31.0, 5000.0, 270.0, 300.0, None));
        assert!(matches!(from_the_nose, Reason::WeakEcho { range_m } if (range_m / METRES_PER_NM - 30.0).abs() < 1e-6));
        assert!(matches!(reason(examine(20.0, 3000.0, 0.0, 300.0, None)), Reason::TooSlow { is_crossing: true, is_hovering: false, .. }));
        assert!(matches!(reason(examine(20.0, 3000.0, 90.0, 0.0, None)), Reason::TooSlow { is_crossing: false, is_hovering: true, .. }));
    }

    #[test]
    fn a_transponder_needs_neither_echo_nor_speed_but_a_clear_view() {
        assert!(examine(20.0, 3000.0, 0.0, 0.0, Some(4201)).has_answered);
        assert!(examine(100.0, 10_000.0, 0.0, 300.0, Some(4201)).has_answered);
        assert!(!examine(50.0, 100.0, 0.0, 300.0, Some(4201)).is_detected());
        assert!(!examine(130.0, 10_000.0, 90.0, 300.0, Some(4201)).is_detected());
    }
}
