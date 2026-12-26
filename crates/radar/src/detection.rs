//! Does this radar see this aircraft now? One question, two answers: our model (`engine`), and DCS's own detection, to come.

use crate::model::{RadarModel, Reason};
use crate::plot::{Plot, measure, merge_cells};
use crate::stand::Stand;
use picture::geometry::MPS_PER_KNOT;
use wave::body::Body;
use world::{Flat, Object, State, Station, Terrain};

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
#[derive(Clone, Copy)]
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
    /// The shape of the aircraft, for what it sends back.
    pub body: Body,
    /// The radar where it stands, with the ground around it.
    pub stand: &'a Stand,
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
    pub(crate) fn is_on_ground(&self) -> bool {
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
    pub stand: &'a Stand,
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
