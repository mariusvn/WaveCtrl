//! What can be shown of the signal: the raw video of a sector, distance against speed, signal and threshold along a bearing.

use super::kernel::{self, Job};
use super::plots::speed_mps;
use super::{Ground, Patch, Processing, Receiver, Return, Workspace};
use crate::chance::ln_f32;
use crate::to_db;
use std::ops::Range;

/// A quarter of a decibel for each step of a byte, zero being 10 dB under the noise.
const STEP_DB: f32 = 0.25;
const FROM_DB: f32 = -10.0;

/// Decibels over the noise of a byte of the video.
pub fn video_db(byte: u8) -> f32 {
    FROM_DB + byte as f32 * STEP_DB
}

fn to_byte(power: f32) -> u8 {
    let db = ln_f32(if power > 1e-6 { power } else { 1e-6 }) * (10.0 / std::f32::consts::LN_10);
    // a cast stops at both ends
    ((db - FROM_DB) / STEP_DB + 0.5) as u8
}

/// Lines of bytes, from the first bearing on; each line has `cells` bytes, from the antenna outwards.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Video {
    pub lines: usize,
    pub cells: usize,
    /// As the pulses come, over the noise.
    pub raw: Vec<u8>,
    /// After the filters, over what surrounds each cell.
    pub filtered: Vec<u8>,
}

/// Signal and threshold in one cell, over the noise and after the filters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinePoint {
    pub signal_db: f32,
    pub threshold_db: f32,
}

/// Distance against speed around a place: strength over the noise in decibels, one line for each speed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RangeSpeed {
    pub first_range_m: f64,
    pub cell_m: f64,
    pub cells: usize,
    /// Away from the radar, even steps, from the fastest approach on.
    pub speeds_mps: Vec<f64>,
    pub strengths_db: Vec<f32>,
}

impl Receiver {
    /// Lines of video in one turn.
    pub fn lines_per_turn(&self) -> usize {
        self.dwell.rows_per_turn() as usize
    }

    /// Middle of a line, counted from the north.
    pub fn line_bearing_deg(&self, line: usize) -> f64 {
        self.dwell.centre_beams(line as i64) * self.beam_width_deg
    }

    /// Everything that comes back in some lines of a turn, up to a number of cells. A look at the same place gives the same strengths.
    #[allow(clippy::too_many_arguments)]
    pub fn video(
        &self,
        radar: u64,
        turn: i64,
        lines: Range<usize>,
        cells: usize,
        returns: &[Return],
        ground: Option<Ground>,
        workspace: &mut Workspace,
        video: &mut Video,
    ) {
        // the sums of a canceller need the rows around
        let around = match &self.processing {
            Processing::Filters(_) => 0,
            Processing::Canceller(canceller) => canceller.rows,
        };
        let first_row = turn * self.dwell.rows_per_turn() + lines.start as i64 - around as i64;
        let rows = lines.len() + 2 * around;
        let middle_beams = 0.5 * (self.dwell.centre_beams(first_row) + self.dwell.centre_beams(first_row + rows as i64));
        let patch = Patch { first_row, rows, first_cell: 0, cells, middle_beams };
        self.play(radar, &patch, returns, ground, 0, true, workspace);
        let map = &workspace.map;
        (video.lines, video.cells) = (lines.len(), cells);
        let kept = around * cells..(around + lines.len()) * cells;
        video.raw.clear();
        video.raw.extend(map.raw[kept.clone()].iter().map(|power| to_byte(*power)));
        let level = self.threshold_over_surroundings();
        video.filtered.clear();
        video.filtered.extend(map.score[kept].iter().map(|score| to_byte(score * level)));
    }

    /// How far the filtered video must rise for a first crossing.
    pub fn video_threshold_db(&self) -> f32 {
        to_db(self.threshold_over_surroundings() as f64) as f32
    }

    fn threshold_over_surroundings(&self) -> f32 {
        let threshold = match &self.processing {
            Processing::Filters(filters) => &filters[0].threshold,
            Processing::Canceller(canceller) => &canceller.threshold,
        };
        (threshold.multiplier * threshold.mean_reference) as f32
    }

    /// Signal and threshold in each cell along a bearing, as the beam passes it during that turn.
    #[allow(clippy::too_many_arguments)]
    pub fn line(
        &self,
        radar: u64,
        turn: i64,
        bearing_deg: f64,
        cells: usize,
        returns: &[Return],
        ground: Option<Ground>,
        workspace: &mut Workspace,
    ) -> Vec<LinePoint> {
        let beams = turn as f64 * self.dwell.beams_per_turn + bearing_deg.rem_euclid(360.0) / self.beam_width_deg;
        let around = match &self.processing {
            Processing::Filters(_) => 1,
            Processing::Canceller(canceller) => canceller.rows,
        };
        let nearest = self.dwell.first_row_from(beams - 0.5 / self.dwell.rows_per_beam());
        let patch = Patch { first_row: nearest - around as i64, rows: 2 * around + 1, first_cell: 0, cells, middle_beams: beams };
        self.play(radar, &patch, returns, ground, 0, false, workspace);
        let map = &workspace.map;
        (around * cells..(around + 1) * cells)
            .map(|place| {
                let (power, score) = (map.power[place].max(1e-6) as f64, map.score[place].max(1e-9) as f64);
                LinePoint { signal_db: to_db(power) as f32, threshold_db: to_db(power / score) as f32 }
            })
            .collect()
    }

    /// Distance against speed around a place, while the beam passes it: what an engineer would look at.
    #[allow(clippy::too_many_arguments)]
    pub fn range_speed(
        &self,
        radar: u64,
        turn: i64,
        range_m: f64,
        bearing_deg: f64,
        speeds: usize,
        returns: &[Return],
        ground: Option<Ground>,
    ) -> RangeSpeed {
        let beams = turn as f64 * self.dwell.beams_per_turn + bearing_deg.rem_euclid(360.0) / self.beam_width_deg;
        // one interval of a bank of filters; for a canceller, the rows of half a beam on each side
        let (first_row, rows) = match &self.processing {
            Processing::Filters(_) => (self.dwell.first_row_from(beams - 0.5 / self.dwell.rows_per_beam()), 1),
            Processing::Canceller(_) => {
                let first = self.dwell.first_row_from(beams - 0.5);
                (first, (self.dwell.first_row_from(beams + 0.5) - first).max(1) as usize)
            }
        };
        let shape = self.dwell.row(first_row);
        let first_cell = (range_m / self.cell_m).round() as i64 - 15;
        let met_beams: Vec<f64> = returns.iter().map(|one| self.beams_near(beams, one.bearing_deg)).collect();
        let job = Job { radar, first_row, rows, returns, met_beams: &met_beams, ground, wants_raw: false, must_see_ground: false };
        // one whole fold of the speeds
        let played: Vec<f64> = (0..speeds).map(|index| ((index as f64 + 0.5) / speeds as f64 - 0.5) * -shape.rate_hz).collect();
        let mut strengths = Vec::new();
        kernel::spectrum(self, &job, first_cell, &played, &mut strengths);
        RangeSpeed {
            first_range_m: first_cell as f64 * self.cell_m,
            cell_m: self.cell_m,
            cells: strengths.len() / speeds.max(1),
            speeds_mps: played.iter().map(|hz| speed_mps(self.dwell.true_hz(shape, *hz), self.frequency_hz)).collect(),
            strengths_db: strengths.iter().map(|power| to_db(*power as f64) as f32).collect(),
        }
    }
}
