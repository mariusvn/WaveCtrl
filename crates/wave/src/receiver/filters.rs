//! What takes the still echoes away: banks of filters, or a canceller.

use super::dwell::{Dwell, Row};
use super::threshold::Threshold;
use super::{BEAM_FALL, SEA_SPREAD_MPS};
use crate::chance::{exp, ln, sin_cos};
use crate::from_db;
use std::f64::consts::TAU;

/// A cell whose ground gives more than this over the noise, for one pulse, takes the filters made against the ground.
pub(super) const GROUND_LEVEL: f32 = 1.0;
/// Ground against which these filters are made.
const DESIGN_GROUND_DB: f64 = 40.0;
/// Chance that noise passes: in one interval of two or three, and in one alone. Each cell, all filters together.
const FALSE_ALARMS_IN_PAIR: f64 = 1e-3;
const FALSE_ALARMS_ALONE: f64 = 1e-6;
/// And in the sum of a canceller, at each of its steps.
const FALSE_ALARMS_OF_SUM: f64 = 1e-6;
/// The canceller adds the strengths over this part of the half-power beam, both ways being weaker at its edges.
const SUMMED_BEAM: f64 = 0.85;
pub(super) const PHASES: usize = 64;

/// What the ground leaves after a filter, for a ground that gives one pulse the strength of the noise.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Residue {
    /// Because the beam moves over it.
    pub land: f32,
    pub sea: f32,
    /// Because the transmitter is not quite stable.
    pub instability: f32,
}

impl Residue {
    pub fn of(&self, land: f32, sea: f32) -> f32 {
        self.land * land + self.sea * sea + self.instability * (land + sea)
    }
}

/// Filters of one interval. Only half of them: the others are their mirrors.
#[derive(Clone, Debug)]
pub(super) struct Bank {
    pub half: Vec<Weights>,
    pub residues: Vec<Residue>,
    /// Strength left of an echo of strength 1, by filter, and by Doppler in parts of the rate.
    gains: Vec<[f32; PHASES + 1]>,
}

#[derive(Clone, Debug)]
pub(super) struct Weights {
    pub re: [f32; super::dwell::MOST_PULSES_OF_FILTERS],
    pub im: [f32; super::dwell::MOST_PULSES_OF_FILTERS],
}

impl Bank {
    fn new(dwell: &Dwell, row: &Row, wavelength_m: f64, design_ground: f64, jitter: f64) -> Bank {
        let count = row.pulses;
        let step_s = 1.0 / row.rate_hz;
        let still = |pulses: f64| exp(-0.5 * BEAM_FALL * (pulses * step_s / dwell.beam_s).powi(2));
        let on_sea = |pulses: f64| still(pulses) * exp(-0.5 * (TAU * 2.0 * SEA_SPREAD_MPS / wavelength_m * pulses * step_s).powi(2));
        let matrix = |echo: &dyn Fn(f64) -> f64, strength: f64, noise: f64| -> Vec<Vec<f64>> {
            let line = |i: usize| (0..count).map(|j| strength * echo(i as f64 - j as f64) + if i == j { noise } else { 0.0 }).collect();
            (0..count).map(line).collect()
        };
        let ground = Solvable::new(&matrix(&still, design_ground, 1.0));
        let (land, sea) = (matrix(&still, 1.0, 0.0), matrix(&on_sea, 1.0, 0.0));
        let mut half = Vec::new();
        for filter in 0..=count / 2 {
            let turns = |pulse: usize| TAU * (filter * pulse % count) as f64 / count as f64;
            let (sines, cosines): (Vec<f64>, Vec<f64>) = (0..count).map(|pulse| sin_cos(turns(pulse))).unzip();
            // the filter of what does not move is told apart from the ground by a map, not by its shape
            let (re, im) = if filter == 0 { (cosines, sines) } else { (ground.solve(&cosines), ground.solve(&sines)) };
            let noise = re.iter().chain(&im).map(|weight| weight * weight).sum::<f64>().sqrt();
            half.push((
                re.iter().map(|weight| weight / noise).collect::<Vec<_>>(),
                im.iter().map(|weight| weight / noise).collect::<Vec<_>>(),
            ));
        }
        let of_filter = |filter: usize| {
            let (re, im) = &half[filter.min(count - filter)];
            (re, im, if filter <= count / 2 { 1.0 } else { -1.0 })
        };
        let left = |matrix: &[Vec<f64>], filter: usize| -> f32 {
            let (re, im, _) = of_filter(filter);
            let form = |weights: &[f64]| -> f64 {
                (0..count).map(|i| weights[i] * (0..count).map(|j| matrix[i][j] * weights[j]).sum::<f64>()).sum()
            };
            (form(re) + form(im)) as f32
        };
        let gain = |filter: usize, phase: f64| -> f32 {
            let (re, im, sign) = of_filter(filter);
            let (mut sum_re, mut sum_im) = (0.0, 0.0);
            for pulse in 0..count {
                let (sine, cosine) = sin_cos(TAU * phase * pulse as f64);
                sum_re += re[pulse] * cosine + sign * im[pulse] * sine;
                sum_im += re[pulse] * sine - sign * im[pulse] * cosine;
            }
            (sum_re * sum_re + sum_im * sum_im) as f32
        };
        Bank {
            residues: (0..count)
                .map(|filter| Residue { land: left(&land, filter), sea: left(&sea, filter), instability: jitter as f32 })
                .collect(),
            gains: (0..count).map(|filter| std::array::from_fn(|phase| gain(filter, phase as f64 / PHASES as f64))).collect(),
            half: half
                .iter()
                .map(|(re, im)| {
                    let narrow = |weights: &[f64]| std::array::from_fn(|pulse| weights.get(pulse).map_or(0.0, |weight| *weight as f32));
                    Weights { re: narrow(re), im: narrow(im) }
                })
                .collect(),
        }
    }

    /// Strength left of an echo of strength 1; `phase`: its Doppler in parts of the rate.
    pub fn gain(&self, filter: usize, phase: f64) -> f64 {
        let place = (phase - phase.floor()) * PHASES as f64;
        let step = (place as usize).min(PHASES - 1);
        let part = place - step as f64;
        self.gains[filter][step] as f64 * (1.0 - part) + self.gains[filter][step + 1] as f64 * part
    }
}

/// The filters of one repetition rate and their thresholds.
#[derive(Clone, Debug)]
pub(super) struct Filters {
    pub on_ground: Bank,
    pub in_clear: Bank,
    /// Of the filters of what moves.
    pub threshold: Threshold,
    /// Of the filter of what does not move: times what the map holds.
    pub still_threshold: f32,
    /// Of the filters of what moves, for a crossing that counts alone.
    pub alone_threshold: Threshold,
    /// How many times higher that is.
    pub alone: f32,
    pub still_alone: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Canceller {
    /// From the latest pulse to the oldest.
    pub weights: Vec<f32>,
    /// Rows added.
    pub rows: usize,
    pub threshold: Threshold,
    pub residue: Residue,
    noise: f64,
}

#[derive(Clone, Debug)]
pub(super) enum Processing {
    Filters(Vec<Filters>),
    Canceller(Canceller),
}

impl Processing {
    /// `false_alarms`: how many times more than usual, for tests that cannot wait for a rare event.
    pub fn new(dwell: &Dwell, wavelength_m: f64, jitter: f64, false_alarms: f64) -> Processing {
        if dwell.delays > 0 {
            return Processing::Canceller(Canceller::new(dwell, wavelength_m, jitter, FALSE_ALARMS_OF_SUM * false_alarms));
        }
        let filters = |row: &Row| {
            let count = row.pulses as f64;
            let (in_pair, alone) =
                ((FALSE_ALARMS_IN_PAIR * false_alarms / count).min(0.3), (FALSE_ALARMS_ALONE * false_alarms / count).min(0.1));
            let threshold = Threshold::new(1.0, in_pair);
            let alone_threshold = Threshold::new(1.0, alone);
            Filters {
                on_ground: Bank::new(dwell, row, wavelength_m, from_db(DESIGN_GROUND_DB), jitter),
                in_clear: Bank::new(dwell, row, wavelength_m, GROUND_LEVEL as f64, jitter),
                alone: (alone_threshold.multiplier / threshold.multiplier) as f32,
                threshold,
                alone_threshold,
                still_threshold: -ln(in_pair) as f32,
                still_alone: (ln(alone) / ln(in_pair)) as f32,
            }
        };
        Processing::Filters(dwell.pattern.iter().map(filters).collect())
    }
}

impl Canceller {
    fn new(dwell: &Dwell, wavelength_m: f64, jitter: f64, false_alarms: f64) -> Canceller {
        let whole: &[f64] = if dwell.delays == 1 { &[1.0, -1.0] } else { &[1.0, -2.0, 1.0] };
        let noise = whole.iter().map(|weight| weight * weight).sum::<f64>();
        let rows = ((SUMMED_BEAM * dwell.rows_per_beam()).round() as usize).max(1);
        // the outputs share pulses: their noise is not independent, and counts for fewer strengths
        let outputs = dwell.outputs(&dwell.pattern[0]);
        let run = if dwell.is_in_bursts { outputs } else { outputs * rows };
        let shared = |lag: usize| (0..whole.len().saturating_sub(lag)).map(|index| whole[index] * whole[index + lag]).sum::<f64>() / noise;
        let linked: f64 = run as f64 + 2.0 * (1..run.min(whole.len())).map(|lag| (run - lag) as f64 * shared(lag).powi(2)).sum::<f64>();
        let count = (outputs * rows) as f64 * run as f64 / linked;
        let mut canceller = Canceller {
            weights: whole.iter().map(|weight| (weight / noise.sqrt()) as f32).collect(),
            rows,
            threshold: Threshold::new(count, false_alarms.min(0.1)),
            residue: Residue::default(),
            noise,
        };
        let left = |spread_hz: f64| {
            let mut sum = 0.0;
            let patterns = dwell.pattern.len() as i64;
            for row in 0..patterns {
                canceller.each_output(dwell, row, |times| {
                    for (i, first) in times.iter().enumerate() {
                        for (j, second) in times.iter().enumerate() {
                            let apart_s = first - second;
                            let beams = apart_s / dwell.beam_s;
                            sum += whole[i] * whole[j] * exp(-0.5 * BEAM_FALL * beams * beams - 0.5 * (TAU * spread_hz * apart_s).powi(2));
                        }
                    }
                });
            }
            (sum / noise / (patterns as usize * outputs) as f64) as f32
        };
        canceller.residue = Residue { land: left(0.0), sea: left(2.0 * SEA_SPREAD_MPS / wavelength_m), instability: jitter as f32 };
        canceller
    }

    /// Pulses that make the strength in the middle of a row: where the beam looks, and the weight.
    pub fn middle_output(&self, dwell: &Dwell, row: i64) -> [(f64, f32); 3] {
        let pulses = dwell.row(row).pulses;
        let first = if dwell.is_in_bursts { dwell.delays } else { 0 };
        let (mut row, mut pulse) = (row, first + (pulses - first) / 2);
        let mut output = [(0.0, 0.0); 3];
        for (index, weight) in self.weights.iter().enumerate() {
            output[index] = (dwell.pulse_beams(row, pulse), *weight);
            (row, pulse) = before(dwell, row, pulse);
        }
        output
    }

    /// For each strength that a row gives, when the pulses it is made of left, from the latest to the oldest.
    fn each_output(&self, dwell: &Dwell, row: i64, mut with: impl FnMut(&[f64])) {
        let pulses = dwell.row(row).pulses;
        let first = if dwell.is_in_bursts { dwell.delays } else { 0 };
        for pulse in first..pulses {
            let mut times = [0.0; 3];
            let (mut row, mut pulse) = (row, pulse);
            for time in times.iter_mut().take(dwell.delays + 1) {
                *time = dwell.pulse_beams(row, pulse) * dwell.beam_s;
                (row, pulse) = before(dwell, row, pulse);
            }
            with(&times[..dwell.delays + 1]);
        }
    }

    /// Strength left of an echo of strength 1, on average over the outputs of one repetition rate.
    pub fn gain(&self, dwell: &Dwell, rate: usize, doppler_hz: f64) -> f64 {
        let whole: &[f64] = if dwell.delays == 1 { &[1.0, -1.0] } else { &[1.0, -2.0, 1.0] };
        let (mut sum, mut outputs) = (0.0, 0);
        self.each_output(dwell, rate as i64, |times| {
            let (mut re, mut im) = (0.0, 0.0);
            for (weight, time) in whole.iter().zip(times) {
                let (sine, cosine) = sin_cos(TAU * doppler_hz * (time - times[0]));
                re += weight * cosine;
                im += weight * sine;
            }
            sum += re * re + im * im;
            outputs += 1;
        });
        sum / self.noise / outputs.max(1) as f64
    }
}

/// The pulse sent before that one.
pub(super) fn before(dwell: &Dwell, row: i64, pulse: usize) -> (i64, usize) {
    if pulse > 0 { (row, pulse - 1) } else { (row - 1, dwell.row(row - 1).pulses - 1) }
}

/// A symmetric positive matrix, ready to be solved (Cholesky).
pub(super) struct Solvable(Vec<Vec<f64>>);

impl Solvable {
    pub fn new(matrix: &[Vec<f64>]) -> Solvable {
        let count = matrix.len();
        let mut lower = vec![vec![0.0; count]; count];
        for i in 0..count {
            for j in 0..=i {
                let rest = matrix[i][j] - (0..j).map(|k| lower[i][k] * lower[j][k]).sum::<f64>();
                lower[i][j] = if i == j { rest.sqrt() } else { rest / lower[j][j] };
            }
        }
        Solvable(lower)
    }

    pub fn solve(&self, right: &[f64]) -> Vec<f64> {
        let (lower, count) = (&self.0, right.len());
        let mut solution = right.to_vec();
        for i in 0..count {
            solution[i] = (solution[i] - (0..i).map(|k| lower[i][k] * solution[k]).sum::<f64>()) / lower[i][i];
        }
        for i in (0..count).rev() {
            solution[i] = (solution[i] - (i + 1..count).map(|k| lower[k][i] * solution[k]).sum::<f64>()) / lower[i][i];
        }
        solution
    }
}
