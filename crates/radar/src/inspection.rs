//! What the views ask about one radar: its coverage, its raw video, the wave along a bearing, the echo of one aircraft. Rule 1 holds here
//! too: `Stand` and `Video` hold only what the radar itself knows, `EchoStudy` is the truth and is for recordings alone.

use picture::Flat;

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
    /// Decibels over the noise of a byte of 0 and of 255.
    pub scale_db: [f32; 2],
}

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

/// Distance against speed around one aircraft.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeDoppler {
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
}

/// One turn of the radar over an aircraft.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub time_s: f64,
    /// Over the noise after the filters, and what was needed there.
    pub strength_db: f32,
    pub needed_db: f32,
    pub is_seen: bool,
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
    pub distance_m: f64,
    /// Towards the radar.
    pub closing_mps: f64,
    pub budget: Vec<(Term, f64)>,
    pub received_dbm: f64,
    pub noise_dbm: f64,
    /// Of one pulse, over the noise.
    pub pulse_db: f64,
    /// In one turn, 0 to 1.
    pub chance: f64,
    /// The last ones, the oldest first.
    pub passes: Vec<Pass>,
    pub measured: Option<Measured>,
    pub speeds: Option<RangeDoppler>,
    pub signal: SignalLine,
}

/// What the plot of the last turn said, with its errors: one standard deviation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub distance_m: f64,
    pub error_distance_m: f64,
    pub bearing_deg: f64,
    pub error_bearing_deg: f64,
    /// Towards the radar, and the speed that it cannot tell from none.
    pub closing_mps: Option<(f64, f64)>,
    pub altitude_ft: Option<(f64, f64)>,
    pub code: Option<u16>,
}
