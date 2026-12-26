//! From the echoes of a dwell to what the radar reports: pulses, filters, threshold, decision, middle of the plot.
//!
//! A look plays every pulse that the radar sends while its beam passes over a few aircraft, for the cells around them only. The noise and the
//! ground depend on their place alone: a look is a window on the raw video, bit for bit, and looks can be played in any order.

mod dwell;
mod filters;
mod kernel;
mod map;
mod oracle;
mod plots;
mod threshold;
mod video;

pub use oracle::GroundLevel;
pub use video::{LinePoint, RangeSpeed, Video};

use crate::chance::exp;
use crate::radar::Radar;
use dwell::Dwell;
use filters::Processing;
use kernel::{Instructions, Job, Memory, PLACES_PER_BEAM, Tile, UNTESTED};
use map::Map;
use oracle::Oracle;

/// What the beam loses in amplitude, both ways, at x half-power widths from its middle: e^(-fall x²).
const BEAM_FALL: f64 = 4.0 * std::f64::consts::LN_2;
/// Half of the base of the response of a compressed pulse, in cells: strengths are sampled a little closer than the pulse is long.
const PULSE_CELLS: f64 = 1.296;
/// Share of the ground that the wind moves from turn to turn; assumed.
const WIND_SHARE: f64 = 0.05;
/// Speeds of the waves along the beam, one standard deviation; assumed.
const SEA_SPREAD_MPS: f64 = 1.0;
/// The patch goes this far on both sides of the aircraft.
const PATCH_BEAMS: f64 = 1.0;
const PATCH_CELLS: i64 = 2;
const NARROW: usize = 32;
/// Two aircraft side by side.
const MIDDLE: usize = 48;
const WIDE: usize = 128;
const NARROW_TESTED: usize = NARROW - UNTESTED;
const MIDDLE_TESTED: usize = MIDDLE - UNTESTED;

/// The echo of one aircraft, or of anything else that is a point.
#[derive(Clone, Copy)]
pub struct Return<'a> {
    /// Along the slant.
    pub range_m: f64,
    pub bearing_deg: f64,
    /// Of one pulse over the noise, with the beam right on it: the square root of `Receiver::strength`.
    pub amplitude: f64,
    /// When the beam is right on it.
    pub phase_turns: f64,
    /// Away from the radar.
    pub radial_speed_mps: f64,
    /// What moves on the aircraft: complex factor of the amplitude, by the seconds since the beam was right on it.
    pub modulation: Option<&'a (dyn Fn(f64) -> [f32; 2] + Sync)>,
}

/// Fills what the ground gives at a bearing, in the cells from the one given on: strength of one pulse over the noise if all that the beam
/// sees was like that place, for land and for sea. Cell `c` is at `c × cell_m`; those under zero stay at zero, as the slices come.
pub type Ground<'a> = &'a (dyn Fn(f64, i64, &mut [f32], &mut [f32]) + Sync);

/// Which pulses and which cells a look plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    first_row: i64,
    rows: usize,
    first_cell: i64,
    cells: usize,
    middle_beams: f64,
}

impl Patch {
    /// Whether one tile holds all its cells.
    fn is_one_tile(&self) -> bool {
        self.cells <= WIDE - UNTESTED
    }
}

/// One passage of the beam over a few aircraft that stand close together (`Receiver::are_together`).
pub struct Look<'a> {
    /// Sets the noise and the ground of this radar apart from those of the others.
    pub radar: u64,
    pub patch: Patch,
    /// In an order that does not come from the identifiers of the simulator.
    pub returns: &'a [Return<'a>],
    pub ground: Option<Ground<'a>>,
}

/// One echo as the radar reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detection {
    /// Along the slant.
    pub range_m: f64,
    pub bearing_deg: f64,
    /// One standard deviation.
    pub range_error_m: f64,
    pub bearing_error_deg: f64,
    /// Of one pulse over the noise, beam right on it, as the radar can tell.
    pub strength_db: f64,
    /// Away from the radar.
    pub radial_speed_mps: Option<f64>,
    pub over_threshold_db: f64,
}

/// The strongest crossing near a place, even when it was not enough.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evidence {
    /// Over zero, it was seen.
    pub over_threshold_db: f64,
    /// Both over the noise, after the filters.
    pub signal_db: f64,
    pub threshold_db: f64,
    /// Repetition rate of the pulses where it was found.
    pub rate_hz: f64,
    /// Which filter, among how many; the first is that of what does not move.
    pub filter: Option<(usize, usize)>,
}

/// Memory for the looks of one thread, and what the last look gave.
#[derive(Default)]
pub struct Workspace {
    narrow: Tile<NARROW>,
    middle: Tile<MIDDLE>,
    wide: Tile<WIDE>,
    map: Map,
    met_beams: Vec<f64>,
    values: Vec<f32>,
    plots: plots::Scratch,
    detections: Vec<Detection>,
}

impl Workspace {
    /// Of the last look, by growing range.
    pub fn detections(&self) -> &[Detection] {
        &self.detections
    }
}

/// What is kept of the processing besides the decision.
#[derive(Clone, Copy)]
struct Wanted {
    /// How many filters to keep one by one.
    filters: usize,
    wants_raw: bool,
    leaves_still_out: bool,
    memory: Memory,
}

impl Default for Wanted {
    fn default() -> Wanted {
        Wanted { filters: 0, wants_raw: false, leaves_still_out: false, memory: Memory::Forget }
    }
}

/// A radar ready to look: its pulses, filters and thresholds, worked out once.
#[derive(Clone, Debug)]
pub struct Receiver {
    dwell: Dwell,
    processing: Processing,
    oracle: Oracle,
    instructions: Instructions,
    is_airborne: bool,
    measures_speed: bool,
    cell_m: f64,
    wavelength_m: f64,
    frequency_hz: f64,
    beam_width_deg: f64,
    error_range_m: f64,
    error_bearing_deg: f64,
    /// Phase of the transmitter from pulse to pulse, in radians: what still echoes keep after the filters.
    instability: f32,
    /// Places of the ground in a turn, their distance in beams, and the amplitude of one so that all add up to the level given.
    places_per_turn: i64,
    place_beams: f64,
    place_scale: f32,
    /// Strength of a filtered echo for one of 1, at a usual speed.
    gain_of_processing: f64,
    /// Each repetition rate comes back often enough in the beam to have its own gain in the fit of the beam.
    fits_each_rate: bool,
    /// `BEAM_FALL` for the mean of a whole row, during which the beam moves.
    fall_of_row: f64,
    /// Strength of one pulse at a range of one metre for one square metre.
    strength_at_one: f64,
    loss_db: f64,
    pulse_dbm: f64,
    noise_dbm: f64,
}

impl Receiver {
    pub fn new(radar: &Radar) -> Receiver {
        Receiver::with_false_alarms(radar, 1.0)
    }

    /// A receiver whose thresholds let pass so many times more noise: for measures of what is otherwise too rare.
    pub fn with_false_alarms(radar: &Radar, times: f64) -> Receiver {
        let dwell = Dwell::new(radar);
        let wavelength_m = radar.wavelength_m();
        let mean_pulses = dwell.pattern.iter().map(|row| row.pulses as f64).sum::<f64>() / dwell.pattern.len() as f64;
        // the filters add the echo of an aircraft pulse after pulse, and not what the instability leaves of the ground
        let added = if dwell.delays > 0 { 1.0 } else { mean_pulses };
        let jitter = added * crate::from_db(-radar.best_improvement_db);
        let processing = Processing::new(&dwell, wavelength_m, jitter, times);
        let oracle = Oracle::new(&dwell, &processing);

        let places_per_turn = (PLACES_PER_BEAM * dwell.beams_per_turn).round().max(1.0);
        let place_beams = dwell.beams_per_turn / places_per_turn;
        let sum: f64 = (-20..=20).map(|place| exp(-2.0 * BEAM_FALL * (place as f64 * place_beams).powi(2))).sum();
        let row_beams = dwell.pattern.iter().map(|row| row.pulses as f64 / row.rate_hz / dwell.beam_s).fold(0.0, f64::max);

        let reference_range_m = radar.reference.range_nm * 1852.0;
        let needed = oracle.strength_for(radar.reference.chance.clamp(0.01, 0.99));
        let square = |value: f64| value * value;
        let fourth = |value: f64| square(square(value));
        let strength_at_one = needed / radar.reference.echo_m2 * fourth(reference_range_m);
        // what all the pulses in the beam would add up to without any loss
        let gain = crate::from_db(radar.gain_db);
        let spread = square(4.0 * std::f64::consts::PI) * 4.0 * std::f64::consts::PI * fourth(reference_range_m);
        let noise_w_per_hz = 1.380_649e-23 * 290.0 * crate::from_db(radar.noise_db);
        let energy_j = radar.average_power_w * radar.dwell_s();
        let ideal = energy_j * square(gain * wavelength_m) * radar.reference.echo_m2 / (spread * noise_w_per_hz);
        // a pulse as long as its cell, once compressed, and the noise that comes in with it
        let pulse_s = 2.0 * radar.cell_m / crate::LIGHT_MPS;
        let to_dbm = |watts: f64| crate::to_db(watts) + 30.0;
        Receiver {
            instructions: Instructions::best(),
            is_airborne: radar.is_airborne,
            measures_speed: radar.measures_speed,
            cell_m: radar.cell_m,
            wavelength_m,
            frequency_hz: radar.frequency_mhz * 1e6,
            beam_width_deg: radar.beam_width_deg,
            error_range_m: radar.error_range_m,
            error_bearing_deg: radar.error_bearing_deg,
            instability: jitter.sqrt() as f32,
            places_per_turn: places_per_turn as i64,
            place_beams,
            place_scale: (1.0 / sum.sqrt()) as f32,
            gain_of_processing: oracle.usual_gain(),
            fits_each_rate: dwell.rows_per_beam() > dwell.pattern.len() as f64,
            fall_of_row: 1.0 / (1.0 / BEAM_FALL + square(row_beams) / 6.0),
            strength_at_one,
            loss_db: crate::to_db(ideal / (needed * dwell.pulses_per_beam())),
            pulse_dbm: to_dbm(energy_j / dwell.pulses_per_beam() / pulse_s),
            noise_dbm: to_dbm(noise_w_per_hz / pulse_s),
            dwell,
            processing,
            oracle,
        }
    }

    /// Strength over the noise of one pulse that an echo of that size sends back in empty space, beam right on it. It is set so that the
    /// radar sees its reference as it is known to; the paths come on top.
    pub fn strength(&self, echo_m2: f64, range_m: f64) -> f64 {
        let square = range_m.max(self.cell_m) * range_m.max(self.cell_m);
        self.strength_at_one * echo_m2 / (square * square)
    }

    /// What must be lost, beyond the noise, for the reference to hold with the power and the antenna given.
    pub fn loss_db(&self) -> f64 {
        self.loss_db
    }

    /// Power of a pulse, compressed to the length of its cell. When only part of the pulses is played, each holds the energy of several.
    pub fn pulse_dbm(&self) -> f64 {
        self.pulse_dbm
    }

    /// Noise of the receiver in the band of such a pulse.
    pub fn noise_dbm(&self) -> f64 {
        self.noise_dbm
    }

    pub fn cell_m(&self) -> f64 {
        self.cell_m
    }

    /// How far from an aircraft another one still changes what the radar makes of it: along the ray in metres, and across it in degrees.
    pub fn reach(&self) -> (f64, f64) {
        ((kernel::MARGIN + 3) as f64 * self.cell_m, 2.5 * self.beam_width_deg)
    }

    /// Whether two aircraft must be in the same look: closer than `reach`.
    pub fn are_together(&self, one: (f64, f64), other: (f64, f64)) -> bool {
        let ((one_m, one_deg), (other_m, other_deg)) = (one, other);
        let apart_deg = (one_deg - other_deg + 180.0).rem_euclid(360.0) - 180.0;
        (one_m - other_m).abs() < self.reach().0 && apart_deg.abs() < self.reach().1
    }

    /// The pulses and the cells to play for aircraft at these places (range in metres, bearing in degrees), the first being met during that
    /// turn, counted from the north.
    pub fn patch(&self, turn: i64, places: &[(f64, f64)]) -> Patch {
        let (first_m, first_deg) = places.first().copied().unwrap_or_default();
        let (mut near_m, mut far_m, mut left_deg, mut right_deg) = (first_m, first_m, 0f64, 0f64);
        for &(range_m, bearing_deg) in places {
            let apart_deg = (bearing_deg - first_deg + 180.0).rem_euclid(360.0) - 180.0;
            (near_m, far_m) = (near_m.min(range_m), far_m.max(range_m));
            (left_deg, right_deg) = (left_deg.min(apart_deg), right_deg.max(apart_deg));
        }
        let beams = |deg: f64| turn as f64 * self.dwell.beams_per_turn + (first_deg.rem_euclid(360.0) + deg) / self.beam_width_deg;
        let reach = PATCH_BEAMS.max(1.5 / self.dwell.rows_per_beam());
        let first_row = self.dwell.first_row_from(beams(left_deg) - reach);
        let rows = (self.dwell.first_row_from(beams(right_deg) + reach) - first_row).max(1) as usize;
        let (near, far) = ((near_m / self.cell_m).round() as i64, (far_m / self.cell_m).round() as i64);
        let wanted = far - near + 1 + 2 * PATCH_CELLS;
        let narrow = NARROW_TESTED as i64;
        let (first_cell, cells) =
            if wanted <= narrow { ((near + far).div_euclid(2) - narrow / 2, narrow) } else { (near - PATCH_CELLS, wanted) };
        Patch { first_row, rows, first_cell, cells: cells as usize, middle_beams: beams(0.5 * (left_deg + right_deg)) }
    }

    /// Plays one passage of the beam. The detections, and the reasons for having none, are then in `workspace`.
    pub fn look(&self, look: &Look, workspace: &mut Workspace) {
        self.look_with(look, Memory::Keep, workspace);
    }

    /// Plays the pulses of the last look, which was `look`, as if its returns were not there. It costs less than another look.
    pub fn look_again_without_returns(&self, look: &Look, workspace: &mut Workspace) {
        // the memory of a tile holds one place at a time
        let memory = if look.patch.is_one_tile() { Memory::Recall } else { Memory::Forget };
        self.look_with(&Look { returns: &[], ..*look }, memory, workspace);
    }

    fn look_with(&self, look: &Look, memory: Memory, workspace: &mut Workspace) {
        let patch = &look.patch;
        let filters = if self.measures_speed { self.most_filters() } else { 0 };
        self.play(look.radar, patch, look.returns, look.ground, Wanted { filters, memory, ..Wanted::default() }, workspace);
        if let Processing::Filters(_) = self.processing {
            workspace.map.decide_by_pairs(&mut workspace.values);
        }
        self.extract(look.radar, &workspace.map, &mut workspace.plots, &mut workspace.detections);
    }

    /// Why something was seen at that place in the last look, or by how much it was not. `None` outside of the patch.
    pub fn evidence(&self, look: &Look, workspace: &Workspace, range_m: f64, bearing_deg: f64) -> Option<Evidence> {
        self.evidence_in(&workspace.map, self.beams_near(look.patch.middle_beams, bearing_deg), range_m)
    }

    fn most_filters(&self) -> usize {
        self.dwell.pattern.iter().map(|row| row.pulses).max().unwrap_or(1)
    }

    /// The passage over a bearing that is the nearest to a direction given in beams.
    fn beams_near(&self, beams: f64, bearing_deg: f64) -> f64 {
        let apart = bearing_deg / self.beam_width_deg - beams;
        beams + apart - (apart / self.dwell.beams_per_turn).round() * self.dwell.beams_per_turn
    }

    #[allow(clippy::too_many_arguments)]
    fn play(
        &self,
        radar: u64,
        patch: &Patch,
        returns: &[Return],
        ground: Option<Ground>,
        Wanted { filters, wants_raw, leaves_still_out, memory }: Wanted,
        workspace: &mut Workspace,
    ) {
        let Workspace { narrow, middle, wide, map, met_beams, .. } = workspace;
        met_beams.clear();
        met_beams.extend(returns.iter().map(|one| self.beams_near(patch.middle_beams, one.bearing_deg)));
        map.reset(patch.first_row, patch.rows, patch.first_cell, patch.cells, filters, wants_raw);
        let job = Job { radar, first_row: patch.first_row, rows: patch.rows, returns, met_beams, ground, wants_raw, leaves_still_out, reach: 0, memory };
        let margin = kernel::MARGIN as i64;
        if patch.cells <= NARROW_TESTED {
            kernel::play(self, &job, patch.first_cell - margin, narrow, map);
            return;
        }
        let job = Job { reach: WIDE, ..job };
        for first in (0..patch.cells).step_by(WIDE - UNTESTED) {
            let first_cell = patch.first_cell + first as i64 - margin;
            match patch.cells - first {
                ..=NARROW_TESTED => kernel::play(self, &job, first_cell, narrow, map),
                ..=MIDDLE_TESTED => kernel::play(self, &job, first_cell, middle, map),
                _ => kernel::play(self, &job, first_cell, wide, map),
            }
        }
    }

    /// The first of the places of the ground that are seen from a direction in beams.
    #[inline(always)]
    fn first_place(&self, beams: f64) -> i64 {
        (beams / self.place_beams - (kernel::PLACES_SEEN / 2) as f64).ceil() as i64
    }

    fn bearing_of_place(&self, place: i64) -> f64 {
        place.rem_euclid(self.places_per_turn) as f64 * 360.0 / self.places_per_turn as f64
    }
}

/// Amplitude in a cell of an echo that lies so many cells away.
fn cell_response(away_cells: f64) -> f64 {
    (1.0 - away_cells.abs() / PULSE_CELLS).max(0.0)
}

#[cfg(test)]
mod tests;
