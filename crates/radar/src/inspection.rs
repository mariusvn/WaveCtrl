//! What the views ask about one radar: its coverage, its raw video, the wave along a bearing, the echo of one aircraft. Rule 1 holds here
//! too: `Sheet`, `Video` and `Beam` hold only what the radar itself knows; `EchoStudy` and `Attempts` are the truth, for recordings alone.

mod coverage;
mod sheet;
mod site;
mod study;
#[cfg(test)]
mod tests;
mod video;
mod wave_cut;

pub use coverage::{Surroundings, above, chance_cut, chance_map};
pub use sheet::{echo_m2, sheet};
pub use site::{Passage, Post, Site};
pub use study::{Truth, passes, study};
pub use video::{TurnOfVideo, beam, turn_of_video, video};
pub use wave_cut::wave_cut;

use crate::model::Reason;
use picture::Flat;

/// What one looks at with a radar.
#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    /// Degrees from true north.
    Bearing(f64),
    /// By its number in the picture.
    Track(u32),
    /// An aircraft that no radar has: its type, and where it was. The truth, for recordings alone.
    Unseen { kind: String, position: Flat },
}

/// Echoes that a controller knows the size of, more or less.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UsualEcho {
    #[default]
    FighterAhead,
    FighterAside,
    Transport,
    Helicopter,
    Drone,
}

impl UsualEcho {
    pub const ALL: [UsualEcho; 5] = [UsualEcho::FighterAhead, UsualEcho::FighterAside, UsualEcho::Transport, UsualEcho::Helicopter, UsualEcho::Drone];
}

/// The radar's own sheet, as its maker would write it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub frequency_mhz: f64,
    pub wavelength_m: f64,
    pub average_power_w: f64,
    /// Length of one range cell, once the pulse is compressed.
    pub cell_m: f64,
    /// Repetition rates, one after the other.
    pub rates_hz: Vec<f64>,
    pub beam_width_deg: f64,
    pub beam_height_deg: f64,
    pub turn_s: f64,
    /// Echo known to be seen at a range, with what chance in one turn.
    pub reference: (f64, f64, f64),
    /// Elevation in degrees, strength in dB under the middle of the beam.
    pub pattern: Vec<(f32, f32)>,
}

/// Chance to be seen in one turn, all around, at one altitude.
#[derive(Clone, Debug, PartialEq)]
pub struct ChanceMap {
    pub cells: usize,
    pub bearings: usize,
    pub range_m: f64,
    /// 255: at every turn. Bearing after bearing, clockwise from north, each from the antenna outwards.
    pub chance: Vec<u8>,
}

/// A vertical cut along one bearing: columns from the antenna outwards, rows from the sea upwards.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub columns: usize,
    pub rows: usize,
    pub range_m: f64,
    pub ceiling_m: f64,
    /// Row after row. Under the ground it means nothing.
    pub values: Vec<f32>,
    /// One for each column.
    pub ground_m: Vec<f32>,
}

/// Part of the window that a cut fills.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub range_m: f64,
    pub ceiling_m: f64,
    pub columns: usize,
    pub rows: usize,
}

/// What a radar receives, over its last two turns. Its noise is in it: nothing under the noise can be read from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    /// Index in `Picture::radars`.
    pub radar: usize,
    pub centre: Flat,
    pub range_m: f64,
    pub cells: usize,
    pub bearings: usize,
    /// When the beam passed north for the turn under way.
    pub north_s: f64,
    pub turn_s: f64,
    pub raw: TwoTurns,
    /// Once still echoes are taken away.
    pub filtered: TwoTurns,
}

/// In a picture of the video, bytes from there on are cells where the radar itself found something: over the threshold once filtered. Under
/// it, all the rest.
pub const FOUND_FROM: u8 = 208;

/// Bearing after bearing, clockwise from north.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TwoTurns {
    pub now: Vec<u8>,
    pub before: Vec<u8>,
}

/// The signal along one bearing, in decibels over the noise, one value for each cell of `Sheet::cell_m`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SignalLine {
    pub cell_m: f64,
    pub raw_db: Vec<f32>,
    pub filtered_db: Vec<f32>,
    pub threshold_db: Vec<f32>,
}

/// The last time that the beam of a radar passed a bearing.
#[derive(Clone, Debug, PartialEq)]
pub struct Beam {
    /// Index in `Picture::radars`.
    pub radar: usize,
    pub time_s: f64,
    /// From true north.
    pub bearing_deg: f64,
    pub signal: SignalLine,
}

/// Distance against speed around one aircraft.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeDoppler {
    /// How many of them it is made of.
    pub pulses: usize,
    pub cells: usize,
    pub speeds: usize,
    pub first_m: f64,
    pub cell_m: f64,
    /// Speeds read are between minus this and this: a faster aircraft is read as a slower one.
    pub fastest_mps: f64,
    /// Decibels over the noise, cell after cell from the nearest, each from the fastest going away to the fastest coming.
    pub strength_db: Vec<f32>,
}

/// One term of the budget of an echo, in decibels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Term {
    Sent,
    Antenna,
    Distance,
    /// Relief, reflections and curve of the Earth, there and back.
    Path,
    /// Out of the middle of the beam in height, there and back.
    Elevation,
    Aircraft,
    Losses,
    /// What the filters take of it with the echoes of the ground: not in `EchoStudy::budget`, which ends before them.
    Filters,
}

/// One turn of the radar over an aircraft.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub time_s: f64,
    /// Over the noise after the filters, and what was needed there.
    pub strength_db: f32,
    pub needed_db: f32,
    pub is_seen: bool,
    /// None when it was seen.
    pub miss: Option<Miss>,
}

/// Why a turn did not see an aircraft: its strength is not always what failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Miss {
    /// Under the threshold.
    Weak,
    /// Taken away with what does not move.
    Still,
    /// Out of the volume that the radar watches.
    Outside,
    /// On its wheels or among the houses: only surface radars look there.
    Rolling,
    /// Strong enough, and yet no plot came out of it.
    NoCrossing,
}

/// All that one radar has to do with one aircraft: the truth, for recordings alone.
#[derive(Clone, Debug, PartialEq)]
pub struct EchoStudy {
    /// Index in `Picture::radars`.
    pub radar: usize,
    pub time_s: f64,
    /// Type of the aircraft: "Su-24M".
    pub kind: String,
    /// The track that the radars of the side have of it.
    pub track: Option<u32>,
    pub position: Flat,
    pub altitude_ft: f64,
    pub bearing_deg: f64,
    /// Along the ray.
    pub distance_m: f64,
    /// Towards the radar.
    pub closing_mps: f64,
    pub budget: Vec<(Term, f64)>,
    pub received_dbm: f64,
    pub noise_dbm: f64,
    /// Of one pulse, over the noise.
    pub pulse_db: f64,
    /// What the filters then take away with the ground: an echo that does not move goes with it.
    pub taken_db: f64,
    /// Why it is seen less than every other turn; none when it is seen.
    pub reason: Option<Reason>,
    /// In one turn, 0 to 1.
    pub chance: f64,
    /// The last ones, the oldest first.
    pub passes: Vec<Pass>,
    pub measured: Option<Measured>,
    pub speeds: Option<RangeDoppler>,
}

/// The last turns of one radar over an aircraft that it did not see: the truth, for recordings alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Attempts {
    /// Name of the radar.
    pub radar: String,
    /// The oldest first; none when it does not work.
    pub passes: Vec<Pass>,
}

impl Attempts {
    /// What the echo lacks, in decibels, in the mean of the turns when its strength is what failed; none without such a turn.
    pub fn missing_db(&self) -> Option<f64> {
        let weak = || self.passes.iter().filter(|pass| pass.miss == Some(Miss::Weak));
        let count = weak().count() as f64;
        let missing_db = weak().map(|pass| f64::from(pass.needed_db - pass.strength_db)).sum::<f64>();
        (count > 0.0).then(|| missing_db / count)
    }
}

/// What a radar sees above one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Above {
    /// It sees the echo one turn in two from this altitude on; none: at no altitude.
    pub half_from_m: Option<f64>,
    /// In one turn, 0 to 1, at the altitude that was asked.
    pub chance: f64,
}

/// What the plot of the last turn said, with its errors: one standard deviation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub distance_m: f64,
    pub error_distance_m: f64,
    pub bearing_deg: f64,
    pub error_bearing_deg: f64,
    /// Towards the radar.
    pub closing_mps: Option<(f64, f64)>,
    pub altitude_ft: Option<(f64, f64)>,
    pub code: Option<u16>,
}
