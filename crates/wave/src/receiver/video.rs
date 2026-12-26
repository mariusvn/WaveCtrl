//! What can be shown of the signal: the raw video of a sector, distance against speed, signal and threshold along a bearing.

use super::filters::Solvable;
use super::kernel::{self, Job, Memory, SAMPLED, Samples};
use super::plots::speed_mps;
use super::{BEAM_FALL, Ground, Patch, Processing, Receiver, Return, SEA_SPREAD_MPS, Wanted, Workspace};
use crate::chance::{exp, sin_cos};
use crate::to_db;
use std::f64::consts::TAU;
use std::ops::Range;

/// Lines of strengths, one after the other in the order of their bearings; each has `cells` of them, from the antenna outwards.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Video {
    pub lines: usize,
    pub cells: usize,
    /// As the pulses come, times the noise.
    pub raw: Vec<f32>,
    /// After the filters, times what surrounds each cell.
    pub filtered: Vec<f32>,
}

/// Signal and threshold in one cell, over the noise; after the filters unless it is said otherwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinePoint {
    /// Before the filters.
    pub raw_db: f32,
    pub signal_db: f32,
    pub threshold_db: f32,
}

/// Distance against speed around a place: strength over the noise in decibels, one line for each speed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RangeSpeed {
    pub first_range_m: f64,
    pub cell_m: f64,
    pub cells: usize,
    /// How many of them it is made of.
    pub pulses: usize,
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
        self.play(radar, &patch, returns, ground, Wanted { wants_raw: true, ..Wanted::default() }, workspace);
        let map = &workspace.map;
        (video.lines, video.cells) = (lines.len(), cells);
        let kept = around * cells..(around + lines.len()) * cells;
        video.raw.clear();
        video.raw.extend_from_slice(&map.raw[kept.clone()]);
        let level = self.threshold_over_surroundings();
        video.filtered.clear();
        video.filtered.extend(map.score[kept].iter().map(|score| score * level));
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

    /// Signal and threshold in each cell along a bearing, as the beam passes it during that turn. Of what moves: the filter of what does not
    /// has its own threshold, as high as the ground.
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
        self.play(radar, &patch, returns, ground, Wanted { wants_raw: true, leaves_still_out: true, ..Wanted::default() }, workspace);
        let map = &workspace.map;
        (around * cells..(around + 1) * cells)
            .map(|place| {
                let (power, score) = ((map.power[place] * map.level[place]).max(1e-6) as f64, map.score[place].max(1e-9) as f64);
                let raw_db = to_db(map.raw[place] as f64) as f32;
                LinePoint { raw_db, signal_db: to_db(power) as f32, threshold_db: to_db(power / score) as f32 }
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
        let job = Job { radar, first_row, rows, returns, met_beams: &met_beams, ground, wants_raw: false, leaves_still_out: false, reach: 0, memory: Memory::Forget };
        // one whole fold of the speeds
        let true_hz: Vec<f64> = (0..speeds).map(|index| ((index as f64 + 0.5) / speeds as f64 - 0.5) * -shape.true_rate_hz).collect();
        let played: Vec<f64> = true_hz.iter().map(|hz| self.dwell.played_hz(shape, *hz)).collect();
        let samples = kernel::samples(self, &job, first_cell);
        // from cell to cell, then from speed to speed
        let by_cell: Vec<Vec<f64>> = (0..SAMPLED - 1).map(|cell| self.spectrum(&samples, cell, &played)).collect();
        RangeSpeed {
            first_range_m: first_cell as f64 * self.cell_m,
            cell_m: self.cell_m,
            cells: by_cell.len(),
            pulses: samples.pulses.len(),
            speeds_mps: true_hz.iter().map(|hz| speed_mps(*hz, self.frequency_hz)).collect(),
            strengths_db: (0..speeds).flat_map(|speed| by_cell.iter().map(move |cell| to_db(cell[speed]) as f32)).collect(),
        }
    }

    /// Strength at each frequency of the pulses of one cell, over the noise. A plain transform of so few pulses would spread the ground over
    /// all the speeds: each frequency is weighed so as to keep it whole and to leave out the ground that is known to be there (Capon).
    fn spectrum(&self, samples: &Samples, cell: usize, frequencies_hz: &[f64]) -> Vec<f64> {
        let count = samples.pulses.len();
        let (land, sea) = (samples.land[cell] as f64, samples.sea[cell] as f64);
        let spread_hz = 2.0 * SEA_SPREAD_MPS / self.wavelength_m;
        let jitter = (self.instability * self.instability) as f64;
        let link = |i: usize, j: usize| {
            let apart_s = samples.times_s[i] - samples.times_s[j];
            let still = exp(-0.5 * BEAM_FALL * (apart_s / self.dwell.beam_s).powi(2));
            let on_sea = still * exp(-0.5 * (TAU * spread_hz * apart_s).powi(2));
            land * still + sea * on_sea + if i == j { 1.0 + (land + sea) * jitter } else { 0.0 }
        };
        let around = Solvable::new(&(0..count).map(|i| (0..count).map(|j| link(i, j)).collect()).collect::<Vec<Vec<f64>>>());
        let of_frequency = |hz: &f64| {
            let turned = |pulse: usize| sin_cos(TAU * hz * (samples.times_s[pulse] - samples.times_s[0]));
            let (sines, cosines): (Vec<f64>, Vec<f64>) = (0..count).map(turned).unzip();
            let (by_re, by_im) = (around.solve(&cosines), around.solve(&sines));
            let whole: f64 = (0..count).map(|pulse| by_re[pulse] * cosines[pulse] + by_im[pulse] * sines[pulse]).sum();
            let (mut re, mut im) = (0.0, 0.0);
            for (pulse, [of_re, of_im]) in samples.pulses.iter().enumerate() {
                let (sample_re, sample_im) = (of_re[cell] as f64, of_im[cell] as f64);
                re += by_re[pulse] * sample_re + by_im[pulse] * sample_im;
                im += by_re[pulse] * sample_im - by_im[pulse] * sample_re;
            }
            (re * re + im * im) / (whole * whole) * count as f64
        };
        frequencies_hz.iter().map(of_frequency).collect()
    }
}
