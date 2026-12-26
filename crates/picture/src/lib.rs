//! What a controller may know: tracks made of radar plots, flight plans, the work done on them, and the published chart.
//! Nothing here comes from the simulator's truth (PLAN.md, 3).

pub mod chart;
pub mod conflict;
pub mod exercise;
pub mod flight;
pub mod geometry;
pub mod handover;
pub mod identity;
pub mod map_file;
pub mod placement;
pub mod pattern;
pub mod positions;
pub mod procedures;
pub mod surface;

pub use chart::Chart;
pub use conflict::Conflict;
pub use exercise::Exercise;
pub use flight::{Approach, Board, BreakSide, Command, Contact, ControlState, FlightPlan, Order, Subject, Work};
pub use geometry::Flat;
pub use handover::{CheckIn, Handover, Viewer};
pub use identity::Identity;
pub use map_file::MapFile;
pub use placement::Placement;
pub use positions::{Area, AreaState, Position, PositionKind, Positions};
pub use procedures::Procedures;

use serde::{Deserialize, Serialize};

/// The picture of one moment, never changed once made: the interface receives it from the radar's thread.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    /// Seconds since the start of the recording or of the session.
    pub time_s: f64,
    pub tracks: Vec<Track>,
    pub radars: Vec<RadarStatus>,
    /// What the surface radars of the side's airports show.
    pub surface: Vec<surface::Target>,
}

/// Which kind of answer the last plots brought: it chooses the symbol.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Source {
    /// An echo only: a cross.
    #[default]
    Echo,
    /// The transponder's answer only.
    Transponder,
    /// Both.
    Both,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Given by the tracker in the order of first detection. It says nothing of the aircraft.
    pub number: u32,
    /// Numbers of the tracks found to be the same aircraft and taken into this one: what was said of them holds for it.
    pub former_numbers: Vec<u32>,
    /// Where the tracker believes it is at `Picture::time_s`.
    pub position: Flat,
    /// Where its last plot put it: a display that does not predict draws it there.
    pub plotted_position: Option<Flat>,
    pub velocity_mps: Flat,
    /// False until two plots gave it a speed: no vector then.
    pub has_velocity: bool,
    /// Altitude in feet, when a 3D radar or mode C gave it.
    pub altitude_ft: Option<f64>,
    pub climb_fpm: Option<f64>,
    /// Mode 3/A, digits as written: 4201.
    pub code: Option<u16>,
    /// Since that code was last heard: a radar without a transponder's antenna may follow the aircraft long after.
    pub code_age_s: f64,
    /// The code it answered until it answered 7500, 7600 or 7700; none once it answers an ordinary one again.
    pub code_before_emergency: Option<u16>,
    /// A valid mode 4 answer, less than half a minute ago: a friend, and nothing more.
    pub is_friend: bool,
    pub source: Source,
    /// Radars that refreshed it in their last turn: indexes in `Picture::radars`.
    pub seen_by: Vec<usize>,
    /// Nobody refreshes it any more: seconds since the last plot. It is drawn dashed.
    pub coasting_s: Option<f64>,
    /// Former positions, the newest first, one every `HISTORY_STEP_S`.
    pub history: Vec<Flat>,
}

pub const HISTORY_STEP_S: f64 = 12.0;
pub const HISTORY_LENGTH: usize = 6;

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum RadarState {
    #[default]
    Working,
    /// Nothing comes from it since that second: destroyed or gone, the controller cannot tell which.
    Lost { since_s: f64 },
}

/// A radar of the controller's side: they know where it is and what it can do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RadarStatus {
    pub name: String,
    /// "approach radar", "55G6", "E-3A".
    pub kind: String,
    pub position: Flat,
    pub antenna_altitude_m: f64,
    pub state: RadarState,
    /// Tracks it refreshed in its last turn.
    pub contacts: u32,
    pub turn_s: f64,
    pub echo_range_m: f64,
    pub ceiling_m: f64,
    pub transponder_range_m: Option<f64>,
    pub measures_altitude: bool,
    pub blind_cone_deg: f64,
    /// The beam goes no lower, from the horizontal of the antenna.
    pub lowest_elevation_deg: f64,
}

impl Track {
    pub fn speed_kt(&self) -> f64 {
        self.velocity_mps[0].hypot(self.velocity_mps[1]) / geometry::MPS_PER_KNOT
    }

    /// Of its movement over the flat map, from true north.
    pub fn course_deg(&self) -> f64 {
        geometry::bearing_deg([0.0, 0.0], self.velocity_mps)
    }

    /// Hundreds of feet, as a label writes it.
    pub fn flight_level(&self) -> Option<i32> {
        self.altitude_ft.map(|altitude_ft| (altitude_ft / 100.0).round() as i32)
    }
}
