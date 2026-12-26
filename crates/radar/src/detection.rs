//! Does this radar see this aircraft now? One question, two answers to come: our model below, and DCS's own detection.

use crate::model::{Echo, RadarModel, Reason};
use crate::plot::{Plot, measure, merge_cells};
use crate::sight::{Ridge, drop_m, lowest_visible};
use picture::geometry::{MPS_PER_KNOT, distance_m};
use world::{Flat, Object, State, Station, Terrain};

/// Under this speed over the ground an aircraft is said to hover.
const HOVERING_KT: f64 = 20.0;
/// Slower and lower than both, an aircraft is taken to be parked or to taxi. Our ground is not exactly that of the simulator.
const TAXIING_KT: f64 = 50.0;
const TAXIING_M: f64 = 50.0;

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
    /// Heading of what carries it.
    pub facing_deg: f64,
}

/// One radar whose beam passes over one aircraft.
pub struct Look<'a> {
    pub time_s: f64,
    /// Turns of the radar since second 0.
    pub turn: u64,
    /// What chance is drawn from, with the radar and the turn: a number that goes with this aircraft, made of where and when it was first
    /// seen in the recording. It says nothing of the simulator's identifiers, and stays when old samples are dropped.
    pub entropy: u64,
    /// Index of the radar on its side.
    pub radar: usize,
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

    /// Whether it would answer this radar in mode 4, as every aircraft of its side does unless its transponder is off. A simulator that
    /// says nothing of transponders, as DCS, has not turned it off: it is then on.
    pub fn is_friend_in_mode_4(&self) -> bool {
        let is_transponder_on = self.aircraft.squawks.is_empty() || self.squawk().is_some();
        self.model.has_mode_4 && is_transponder_on && self.aircraft.side == Some(self.station.side)
    }

    /// Transponders keep silent on the ground, or every parked aircraft would be on the scope.
    fn is_on_ground(&self) -> bool {
        let speed_kt = self.state.velocity_mps[0].hypot(self.state.velocity_mps[1]) / MPS_PER_KNOT;
        speed_kt < TAXIING_KT && self.state.altitude_m - self.terrain.height_m(self.state.position) < TAXIING_M
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Answer {
    /// Why there is no echo, if there is none.
    pub echo: Result<(), Reason>,
    /// The transponder answered, with a code or in mode 4.
    pub has_answered: bool,
}

impl Answer {
    pub fn is_detected(&self) -> bool {
        self.has_answered || self.echo.is_ok()
    }
}

/// How near to one another two aircraft must be for a radar to mix something of them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Neighbourhood {
    pub across_deg: f64,
    pub along_m: f64,
}

impl Neighbourhood {
    /// Those whose echoes may fall in one resolution cell.
    pub fn of_a_cell(model: &RadarModel) -> Neighbourhood {
        // the largest errors of `plot::measure`, one each way
        Neighbourhood { across_deg: model.resolution_deg + 5.0 * model.error_bearing_deg, along_m: model.resolution_m + 5.0 * model.error_range_m }
    }
}

/// One beam of one radar goes clockwise from a bearing to another, over a tick or less.
pub struct Sweep<'a> {
    pub from_s: f64,
    pub to_s: f64,
    pub turn: u64,
    pub from_deg: f64,
    /// More than `from_deg`, and maybe more than 360.
    pub to_deg: f64,
    /// Index of the radar on its side.
    pub radar: usize,
    pub station: &'a Station,
    pub model: &'a RadarModel,
    pub antenna: Antenna,
    pub terrain: &'a Terrain,
}

/// What a passage of the beam brought back.
#[derive(Default)]
pub struct Findings {
    pub plots: Vec<Plot>,
    /// Indexes of the looks whose aircraft the radar detected. For Debrief: the tracker never knows it.
    pub detected: Vec<usize>,
}

/// The seam where DCS's own detection will come: an implementation will hold what the exporter said, by identifiers of the radar's
/// unit (`Look::station`) and of the aircraft (`Look::aircraft`), and answer from it; airfield radars, which DCS does not have, will
/// go on to `OurModel`. Only `examine` has to be written.
///
/// What it answers must depend on what it is given alone, not on what it was asked before: a jump asks in any order, and several threads
/// ask at once. Identifiers stop here: plots hold only what a radar measures.
pub trait Detector: Send + Sync {
    /// Does this radar see this aircraft now, all others and chance left aside? Debrief explains with it what is not seen.
    fn examine(&self, look: &Look) -> Answer;

    /// Which aircraft are given together to `observe`.
    fn neighbourhood(&self, model: &RadarModel) -> Neighbourhood {
        Neighbourhood::of_a_cell(model)
    }

    /// One beam of one radar passes over aircraft that are neighbours, each of another or of one between them: one look for each, in time
    /// order, over a tick at most. Unless it is said otherwise each is examined alone, and echoes of one resolution cell are one. The plots
    /// are made at the time of the looks.
    fn observe(&self, looks: &[Look], findings: &mut Findings) {
        let mut plots = Vec::with_capacity(looks.len());
        for (index, look) in looks.iter().enumerate() {
            let answer = self.examine(look);
            if answer.is_detected() {
                findings.detected.push(index);
                plots.push(measure(look, &answer));
            }
        }
        if let Some(look) = looks.first() {
            merge_cells(plots, look.model, &mut findings.plots);
        }
    }

    /// Plots made out of nothing while a beam goes over the ground, between the two moments of the sweep: none unless it is said otherwise.
    fn false_plots(&self, _sweep: &Sweep, _plots: &mut Vec<Plot>) {}

    /// How many of them to expect around that place, for each square metre and in one turn. It is what this radar is known to do there,
    /// not what it just did. The tracker asks it of every plot.
    fn false_plots_per_m2(&self, _radar: &Sweep, _slant_range_m: f64, _outwards: Flat) -> f64 {
        0.0
    }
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
        let has_transponder = (look.squawk().is_some() || look.is_friend_in_mode_4()) && !look.is_on_ground();
        let is_in_transponder_range = has_transponder && model.transponder_range_m().is_some_and(|range_m| distance_m <= range_m);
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
        examine_object(east_nm, altitude_m, heading_deg, speed_kt, &Object { squawks: vec![(0.0, squawk)], ..Object::default() })
    }

    fn examine_object(east_nm: f64, altitude_m: f64, heading_deg: f64, speed_kt: f64, aircraft: &Object) -> Answer {
        let station =
            Station { name: "Test".into(), kind: "Approach".into(), mount: Mount::Fixed { position: [0.0, 0.0], mast_m: 25.0 }, side: Side::Blue };
        let (sine, cosine) = heading_deg.to_radians().sin_cos();
        let velocity_mps = [sine, cosine].map(|part| part * speed_kt * MPS_PER_KNOT);
        let state = State { position: [east_nm * METRES_PER_NM, 0.0], altitude_m, heading_deg, velocity_mps, ..State::default() };
        OurModel.examine(&Look {
            time_s: 0.0,
            turn: 0,
            entropy: 0,
            radar: 0,
            station: &station,
            model: radar_model("Approach").unwrap(),
            antenna: Antenna { position: [0.0, 0.0], altitude_m: 25.0, facing_deg: 0.0 },
            aircraft,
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

    #[test]
    fn without_any_code_only_the_side_of_the_radar_answers_in_mode_4() {
        let silent = |side| Object { side, ..Object::default() };
        // slow, across the beam: no echo
        let is_answered = |aircraft: Object| examine_object(20.0, 3000.0, 0.0, 0.0, &aircraft).has_answered;
        assert!(is_answered(silent(Some(Side::Blue))));
        assert!(!is_answered(silent(Some(Side::Red))) && !is_answered(silent(Some(Side::Neutral))) && !is_answered(silent(None)));
        assert!(!is_answered(Object { squawks: vec![(0.0, None)], ..silent(Some(Side::Blue)) }), "its transponder is off");
        assert!(!examine_object(50.0, 100.0, 0.0, 300.0, &silent(Some(Side::Blue))).is_detected(), "hidden");
        let is_answered_low = |speed_kt| examine_object(5.0, 10.0, 0.0, speed_kt, &silent(Some(Side::Blue))).has_answered;
        let parked_with_a_code = Object { squawks: vec![(0.0, Some(4201))], ..silent(Some(Side::Blue)) };
        assert!(!examine_object(5.0, 10.0, 0.0, 0.0, &parked_with_a_code).has_answered);
        assert!(!is_answered_low(0.0) && !is_answered_low(15.0) && is_answered_low(130.0), "parked, taxiing, taking off");
    }
}
