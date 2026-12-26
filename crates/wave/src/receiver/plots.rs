//! From the crossings to what the radar reports: peaks, their middle, their strength, their speed, and how sure each is.

use super::kernel::Instructions;
use super::map::Map;
use super::{Detection, Evidence, PULSE_CELLS, Processing, Receiver, cell_response};
use crate::chance::{bell, exp, exp_of_each, key};
use crate::{LIGHT_MPS, to_db};

/// Two peaks are two echoes if the strength between them falls under this part of the weaker one.
const VALLEY: f32 = 0.5;
/// Farther apart than this, nothing links two peaks.
const LINKED_CELLS: f64 = 5.0;
const LINKED_BEAMS: f64 = 2.5;
/// Aircraft are looked for up to this speed towards or away from the radar.
const FASTEST_MPS: f64 = 900.0;
/// Seed of the errors of the antenna and of the clock, apart from those of the noise.
const DRAW_OF_ERROR: u64 = 101;

/// A summit of the smoothed strength.
#[derive(Clone, Copy, Debug)]
struct Peak {
    row: usize,
    cell: usize,
    amplitude: f32,
}

#[derive(Default)]
pub(super) struct Scratch {
    smooth: Vec<f32>,
    amplitudes: Vec<f32>,
    /// Middle of each row.
    beams: Vec<f64>,
    peaks: Vec<Peak>,
    rows: Rows,
}

/// The rows that tell of one peak: asked many times over, hence worked out once.
#[derive(Default)]
struct Rows {
    /// Those on its side of the middle between it and its neighbours.
    own: Vec<bool>,
    /// Of them, those whose beam passes over it.
    of_beam: Vec<bool>,
    /// Indexes of those that are nearest to it.
    near: Vec<usize>,
}

/// Cells on both sides of a peak whose strength tells its place and its width.
const BESIDE: usize = 3;

impl Receiver {
    fn row_beams(&self, map: &Map, row: usize) -> f64 {
        self.dwell.centre_beams(map.first_row + row as i64)
    }

    pub(super) fn extract(&self, radar: u64, map: &Map, scratch: &mut Scratch, detections: &mut Vec<Detection>) {
        detections.clear();
        if !map.score.iter().any(|score| *score > 1.0) {
            return;
        }
        scratch.beams.clear();
        scratch.beams.extend((0..map.rows).map(|row| self.row_beams(map, row)));
        self.smooth(map, scratch);
        self.find_peaks(map, scratch);
        let Scratch { amplitudes, beams, peaks, rows, .. } = scratch;
        for index in 0..peaks.len() {
            rows.choose(peaks, index, beams);
            detections.push(self.detection(radar, map, peaks[index], (beams, amplitudes), rows));
        }
        detections.sort_by(|a, b| a.range_m.total_cmp(&b.range_m).then(a.bearing_deg.total_cmp(&b.bearing_deg)));
    }

    /// Amplitudes over the noise, averaged over half a beam and over the repetition rates, whose filters do not lose the same.
    fn smooth(&self, map: &Map, scratch: &mut Scratch) {
        let Scratch { smooth, amplitudes, beams: middles, .. } = scratch;
        amplitudes.clear();
        amplitudes.extend(map.power.iter().map(|power| amplitude(*power)));
        smooth.clear();
        smooth.resize(map.power.len(), 0.0);
        let spacing = 1.0 / self.dwell.rows_per_beam();
        let reach = (spacing * self.dwell.pattern.len() as f64).max(0.5);
        for row in 0..map.rows {
            let sums = &mut smooth[row * map.cells..(row + 1) * map.cells];
            let mut whole = 0.0;
            for other in 0..map.rows {
                let weight = (1.0 - (middles[other] - middles[row]).abs() / reach) as f32;
                if weight <= 0.0 {
                    continue;
                }
                whole += weight;
                for (sum, amplitude) in sums.iter_mut().zip(&amplitudes[other * map.cells..(other + 1) * map.cells]) {
                    *sum += weight * amplitude;
                }
            }
            sums.iter_mut().for_each(|value| *value /= whole);
        }
    }

    fn find_peaks(&self, map: &Map, scratch: &mut Scratch) {
        let smooth = &scratch.smooth;
        let mut summits: Vec<Peak> = Vec::new();
        for row in 0..map.rows {
            for cell in 0..map.cells {
                let own = smooth[map.at(row, cell)];
                // most cells fall here
                let is_under = (cell > 0 && smooth[map.at(row, cell - 1)] >= own) || (cell + 1 < map.cells && smooth[map.at(row, cell + 1)] > own);
                if own <= 0.0 || is_under {
                    continue;
                }
                let is_summit = (row.saturating_sub(1)..(row + 2).min(map.rows)).all(|other_row| {
                    (cell.saturating_sub(1)..(cell + 2).min(map.cells)).all(|other_cell| {
                        let other = smooth[map.at(other_row, other_cell)];
                        // of two equal neighbours, the first
                        other < own || (other == own && (other_row, other_cell) >= (row, cell))
                    })
                });
                if is_summit && is_seen_near(map, &scratch.beams, row, cell) {
                    summits.push(Peak { row, cell, amplitude: own });
                }
            }
        }
        summits.sort_by(|a, b| b.amplitude.total_cmp(&a.amplitude).then((a.row, a.cell).cmp(&(b.row, b.cell))));
        scratch.peaks.clear();
        for summit in summits {
            if scratch.peaks.iter().all(|peak| are_two(map, smooth, &scratch.beams, *peak, summit)) {
                scratch.peaks.push(summit);
            }
        }
    }

    /// `beams` and `amplitudes`: middle of each row, and `Scratch::amplitudes`.
    fn detection(&self, radar: u64, map: &Map, peak: Peak, (beams, amplitudes): (&[f64], &[f32]), of_peak: &Rows) -> Detection {
        let peak_beams = beams[peak.row];
        let row_of_beam = |row: usize| self.row_of_beam(map, row, peak.cell, beams[row] - peak_beams, &of_peak.of_beam);
        let rows: Vec<RowOfBeam> = (0..map.rows).filter(|row| of_peak.of_beam[*row]).filter_map(row_of_beam).collect();
        // from cell to cell, how much of the peak there is
        let beside: [f64; 2 * BESIDE + 1] = std::array::from_fn(|index| {
            let Some(cell) = (peak.cell + index).checked_sub(BESIDE).filter(|cell| *cell < map.cells) else { return 0.0 };
            of_peak.near.iter().map(|&row| amplitudes[map.at(row, cell)] as f64 * amplitudes[map.at(row, peak.cell)] as f64).sum()
        });
        let (away_beams, by_rate) = self.fit_beam(&rows);
        let energy: f64 = rows.iter().map(|row| row.amplitude * row.amplitude).sum::<f64>().max(1.0);
        let offset_cells = offset_cells(&beside);

        let place = [radar, DRAW_OF_ERROR, (map.first_row + peak.row as i64) as u64, (map.first_cell + peak.cell as i64) as u64];
        let [along, across] = bell(key(&place));
        let bearing_deg = (peak_beams + away_beams) * self.beam_width_deg + across * self.error_bearing_deg;
        let range_m = (map.first_cell as f64 + peak.cell as f64 + offset_cells) * self.cell_m + along * self.error_range_m;

        let response = cell_response(offset_cells.abs().min(0.5));
        let strongest = by_rate.iter().copied().fold(0.0, f64::max);
        let strength = strongest * strongest / (response * response) / self.gain_of_processing;
        let radial_speed_mps = if self.measures_speed { self.speed(map, peak, &of_peak.own) } else { None };
        let best = (0..map.rows)
            .filter(|row| of_peak.own[*row])
            .max_by(|a, b| map.score[map.at(*a, peak.cell)].total_cmp(&map.score[map.at(*b, peak.cell)]))
            .unwrap_or(peak.row);
        let (range_error_cells, bearing_error_beams) = match self.processing {
            Processing::Filters(_) => (RANGE_ERROR_CELLS[0], BEARING_ERROR_BEAMS),
            // with few rows in the beam, one rate near a blind speed draws the middle towards the other
            Processing::Canceller(_) => (RANGE_ERROR_CELLS[1], BEARING_ERROR_BEAMS * (1.0 + 2.0 / self.dwell.rows_per_beam())),
        };
        let both = |fixed: f64, noise: f64| (fixed * fixed + noise * noise).sqrt();
        let told = self.told_by_beam(&rows, away_beams, &by_rate);
        let bearing_noise_beams = (bearing_error_beams / energy.sqrt()).max(ERROR_OF_TOLD / told.sqrt()).min(LOST_IN_BEAM);
        Detection {
            range_m,
            range_error_m: both(both(self.error_range_m, (LEAST_ERROR + range_error_cells / energy.sqrt()) * self.cell_m), half_width_cells(&beside, energy) * self.cell_m),
            bearing_deg: bearing_deg.rem_euclid(360.0),
            bearing_error_deg: both(self.error_bearing_deg, (LEAST_ERROR + bearing_noise_beams) * self.beam_width_deg),
            strength_db: to_db(strength),
            radial_speed_mps,
            over_threshold_db: to_db(map.score[map.at(best, peak.cell)] as f64),
        }
    }

    /// What a row, `at` so many beams from the peak, says of an echo in that cell; none when the ground covers the filter where the other rows of its rate have it.
    fn row_of_beam(&self, map: &Map, row: usize, cell: usize, at: f64, of_beam: &[bool]) -> Option<RowOfBeam> {
        let rate_of = |row: usize| self.dwell.rate_of(map.first_row + row as i64);
        let rate = if self.fits_each_rate { rate_of(row) } else { 0 };
        let count = self.dwell.row(map.first_row + row as i64).pulses;
        if matches!(self.processing, Processing::Filters(_)) && map.has_filters() && count >= 4 {
            let of_rate = (0..map.rows).filter(|other| of_beam[*other] && rate_of(*other) == rate_of(row));
            let strongest = of_rate.max_by(|a, b| map.power[map.at(*a, cell)].total_cmp(&map.power[map.at(*b, cell)])).unwrap_or(row);
            let (wanted, found) = (map.filter[map.at(strongest, cell)] as usize, map.filter[map.at(row, cell)] as usize);
            let apart = wanted.abs_diff(found);
            if apart.min(count - apart.min(count)) > 1 {
                let power = map.power_of_filter(row, cell, wanted);
                return (power < COVERED).then(|| RowOfBeam { at, rate, amplitude: amplitude(power) as f64, gain: 1.0 });
            }
        }
        let gain = 1.0 / (map.level[map.at(row, cell)].max(1.0) as f64).sqrt();
        Some(RowOfBeam { at, rate, amplitude: self.whole_amplitude(map, row, cell), gain })
    }

    /// Amplitude of a row, with what the next filter holds of the echo when it lies between two.
    fn whole_amplitude(&self, map: &Map, row: usize, cell: usize) -> f64 {
        let place = map.at(row, cell);
        let own = map.power[place];
        let Processing::Filters(_) = self.processing else { return amplitude(own) as f64 };
        let count = self.dwell.row(map.first_row + row as i64).pulses;
        let filter = map.filter[place] as usize;
        if filter == 0 || !map.has_filters() || count < 4 {
            return amplitude(own) as f64;
        }
        let next = |step: usize| {
            if (filter + step).is_multiple_of(count) {
                0.0
            } else {
                map.power_of_filter(row, cell, (filter + step) % count) / map.level[place]
            }
        };
        let (after, before) = (next(1), next(count - 1));
        let next = if after > before { after } else { before };
        amplitude(own + if next > 1.0 { next - 1.0 } else { 0.0 }) as f64
    }

    /// Place of the beam's middle among the rows, and the amplitude of each repetition rate there. Each rate has its own gain, since the
    /// filters do not lose the same: a single one would draw the bearing towards the better rate.
    fn fit_beam(&self, rows: &[RowOfBeam]) -> (f64, [f64; MOST_RATES]) {
        let fit = |beams: f64| {
            let (mut both, mut own) = ([0f64; MOST_RATES], [0f64; MOST_RATES]);
            for &RowOfBeam { at, rate, amplitude, gain } in rows {
                let away = at - beams;
                let expected = gain * exp(-self.fall_of_row * away * away);
                let rate = rate % MOST_RATES;
                both[rate] += amplitude * expected;
                own[rate] += expected * expected;
            }
            let by_rate: [f64; MOST_RATES] = std::array::from_fn(|rate| both[rate] / own[rate].max(1e-9));
            (both.iter().zip(&by_rate).map(|(both, amplitude)| both * amplitude).sum::<f64>(), by_rate)
        };
        let mut middle = 0.0;
        for step in [0.2, 0.04] {
            let beams = |index: usize| middle + (index as f64 - 4.0) * step;
            let value = |index: usize| fit(beams(index)).0;
            let inner = self.instructions.fits(rows, self.fall_of_row, std::array::from_fn(|index| beams(index + 1)));
            // the eighth only fills the lanes
            let best = 1 + (0..7).max_by(|a, b| inner[*a].total_cmp(&inner[*b])).unwrap_or(3);
            // the ends only serve a middle that lies beside them
            let at = |index: usize| if (1..8).contains(&index) { inner[index - 1] } else { value(index) };
            let (before, at, after) = (at(best - 1), at(best), at(best + 1));
            let bend = before - 2.0 * at + after;
            let part = if bend < 0.0 { (0.5 * (before - after) / bend).clamp(-1.0, 1.0) } else { 0.0 };
            middle += (best as f64 - 4.0 + part) * step;
        }
        (middle, fit(middle).1)
    }

    /// What the amplitudes of the rows say of the middle of the beam, when that of each rate is not known: the inverse of its variance, for a
    /// noise of 1. A rate that is nearly blind to that speed says little, and the other alone cannot tell a side from a weaker echo.
    fn told_by_beam(&self, rows: &[RowOfBeam], middle: f64, by_rate: &[f64; MOST_RATES]) -> f64 {
        let mut sums = [[0f64; 3]; MOST_RATES];
        for &RowOfBeam { at, rate, gain, .. } in rows {
            let away = at - middle;
            let expected = gain * exp(-self.fall_of_row * away * away);
            let slope = 2.0 * self.fall_of_row * away * expected;
            let [own, mixed, steep] = &mut sums[rate % MOST_RATES];
            *own += expected * expected;
            *mixed += expected * slope;
            *steep += slope * slope;
        }
        let of_rate = |([own, mixed, steep], amplitude): (&[f64; 3], &f64)| amplitude * amplitude * (steep - mixed * mixed / own.max(1e-9));
        sums.iter().zip(by_rate).map(of_rate).sum::<f64>().max(1e-3)
    }

    /// Speed away from the radar, when the filters tell it without doubt.
    fn speed(&self, map: &Map, peak: Peak, own: &[bool]) -> Option<f64> {
        let Processing::Filters(_) = &self.processing else { return None };
        // for each repetition rate, its best row and the frequency there
        let mut measured: Vec<(f64, f64, f64)> = Vec::with_capacity(MOST_RATES);
        for rate in 0..self.dwell.pattern.len() {
            let rows = (0..map.rows).filter(|row| own[*row] && self.dwell.rate_of(map.first_row + *row as i64) == rate);
            let Some(row) = rows.max_by(|a, b| map.power[map.at(*a, peak.cell)].total_cmp(&map.power[map.at(*b, peak.cell)])) else {
                continue;
            };
            let shape = &self.dwell.pattern[rate];
            let count = shape.pulses;
            let filter = map.filter[map.at(row, peak.cell)] as usize;
            if count < 4 || amplitude(map.power[map.at(row, peak.cell)]) < 3.0 {
                continue;
            }
            let side = |step: usize| amplitude(map.power_of_filter(row, peak.cell, (filter + step) % count)) as f64;
            let (at, after, before) = (side(0), side(1), side(count - 1));
            // the two strongest share the echo as their distances to it
            let lean = if filter == 0 {
                0.0
            } else if after > before {
                after / (at + after)
            } else {
                -before / (at + before)
            };
            let mut place = (filter as f64 + lean) / count as f64;
            place -= (place + 0.5).floor();
            let hz = self.dwell.true_hz(shape, place * shape.rate_hz);
            let true_rate = if shape.rate_hz >= 0.9 * shape.true_rate_hz { shape.rate_hz } else { shape.true_rate_hz };
            let width_hz = shape.rate_hz / count as f64 * true_rate / shape.rate_hz;
            measured.push((hz, true_rate, width_hz));
        }
        let first = measured.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let to_mps = -0.5 * self.wavelength_m;
        let folds = (FASTEST_MPS / (0.5 * self.wavelength_m) / first.1).ceil() as i64;
        let (mut best, mut second) = ((f64::MAX, 0.0), f64::MAX);
        for fold in -folds..=folds {
            let hz = first.0 + fold as f64 * first.1;
            if (hz * to_mps).abs() > FASTEST_MPS {
                continue;
            }
            // mismatch with the other rates, in filters
            let (mut mismatch, mut mean, mut weight) = (0f64, hz / first.2, 1.0 / first.2);
            for other in measured.iter().filter(|other| **other != first) {
                let apart = other.0 - hz;
                let apart = apart - (apart / other.1).round() * other.1;
                mismatch = mismatch.max(apart.abs() / other.2);
                mean += (hz + apart) / other.2;
                weight += 1.0 / other.2;
            }
            if mismatch < best.0 {
                (best, second) = ((mismatch, mean / weight), best.0);
            } else {
                second = second.min(mismatch);
            }
        }
        (best.0 < 0.8 && second > best.0 + 0.6).then_some(best.1 * to_mps)
    }

    /// The strongest crossing near a place, seen or not.
    pub(super) fn evidence_in(&self, map: &Map, beams: f64, range_m: f64) -> Option<Evidence> {
        let cell = range_m / self.cell_m - map.first_cell as f64;
        let mut best: Option<(f32, usize, usize)> = None;
        for row in 0..map.rows {
            if (self.row_beams(map, row) - beams).abs() > 0.75 {
                continue;
            }
            for near in 0..map.cells {
                if (near as f64 - cell).abs() <= 1.0 && best.is_none_or(|best| map.score[map.at(row, near)] > best.0) {
                    best = Some((map.score[map.at(row, near)], row, near));
                }
            }
        }
        let (score, row, cell) = best?;
        let place = map.at(row, cell);
        let rate = self.dwell.rate_of(map.first_row + row as i64);
        let filter = map.filter[place] as usize;
        let shape = &self.dwell.pattern[rate];
        Some(Evidence {
            over_threshold_db: to_db(score as f64),
            signal_db: to_db((map.power[place] * map.level[place]) as f64),
            threshold_db: to_db((map.power[place] * map.level[place] / score.max(1e-9)) as f64),
            rate_hz: shape.true_rate_hz,
            filter: matches!(self.processing, Processing::Filters(_)).then_some((filter, shape.pulses)),
        })
    }
}

/// Beams tried at once.
const TRIED: usize = 8;

/// How well the rows agree with each of those middles of the beam, as `Receiver::fit_beam` says of one.
#[inline(always)]
fn fits_body(rows: &[RowOfBeam], fall_of_row: f64, beams: [f64; TRIED]) -> [f64; TRIED] {
    let (mut both, mut own) = ([[0f64; TRIED]; MOST_RATES], [[0f64; TRIED]; MOST_RATES]);
    for &RowOfBeam { at, rate, amplitude, gain } in rows {
        let falls = exp_of_each(beams.map(|beams| {
            let away = at - beams;
            -fall_of_row * away * away
        }));
        let (both, own) = (&mut both[rate % MOST_RATES], &mut own[rate % MOST_RATES]);
        for lane in 0..TRIED {
            let expected = gain * falls[lane];
            both[lane] += amplitude * expected;
            own[lane] += expected * expected;
        }
    }
    let mut fits = [0.0; TRIED];
    for (both, own) in both.iter().zip(&own) {
        for lane in 0..TRIED {
            fits[lane] += both[lane] * (both[lane] / own[lane].max(1e-9));
        }
    }
    fits
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn fits_avx2(rows: &[RowOfBeam], fall_of_row: f64, beams: [f64; TRIED]) -> [f64; TRIED] {
    fits_body(rows, fall_of_row, beams)
}

impl Instructions {
    fn fits(self, rows: &[RowOfBeam], fall_of_row: f64, beams: [f64; TRIED]) -> [f64; TRIED] {
        match self {
            // SAFETY: `Instructions::best` found these instructions on this processor, those of AVX-512 going with them
            #[cfg(target_arch = "x86_64")]
            Instructions::Avx2 | Instructions::Avx512 => unsafe { fits_avx2(rows, fall_of_row, beams) },
            Instructions::Any => fits_body(rows, fall_of_row, beams),
        }
    }
}

/// A row of the beam that passed over an echo.
#[derive(Clone, Copy)]
struct RowOfBeam {
    /// From the peak, in beams.
    at: f64,
    rate: usize,
    /// Over what is there without the echo.
    amplitude: f64,
    /// What the ground there leaves of the amplitude of an echo, once it is told so.
    gain: f64,
}

/// Strength of a filter over the noise from which something is in it, though another one was found clearer.
const COVERED: f32 = 6.0;
/// Repetition rates that the fit of the beam tells apart.
const MOST_RATES: usize = 4;
/// Errors for an echo whose filtered strengths add up to 1, measured over many looks; in range, for filters and for a canceller.
const BEARING_ERROR_BEAMS: f64 = 0.55;
const RANGE_ERROR_CELLS: [f64; 2] = [1.3, 0.8];
/// Same in bearing, for what the rows tell of it once the strength of each rate is to be found too, and the most there is: half a beam.
const ERROR_OF_TOLD: f64 = 0.87;
const LOST_IN_BEAM: f64 = 0.6;
/// Mean square of the distance to its middle, in square cells, of the echo of one point: the most there is, right on a cell. By
/// `cell_response`.
const SPREAD_OF_ONE: f64 = 0.314;
/// Three times what noise adds to it, for an echo whose filtered strengths add up to 1.
const NOISE_IN_SPREAD: f64 = 8.0;
/// What the rounding of the beam and of the pulse leaves to the strongest echoes.
const LEAST_ERROR: f64 = 0.01;

impl Rows {
    /// For one of the peaks; `beams`: the middles of the rows.
    fn choose(&mut self, peaks: &[Peak], index: usize, beams: &[f64]) {
        let peak = peaks[index];
        self.own.clear();
        self.own.resize(beams.len(), true);
        let neighbours = peaks.iter().enumerate().filter(|(other, that)| *other != index && that.cell.abs_diff(peak.cell) <= 2);
        for (_, neighbour) in neighbours {
            for (row, is_own) in self.own.iter_mut().enumerate() {
                *is_own &= peak.row.abs_diff(row) <= neighbour.row.abs_diff(row);
            }
        }
        let within = |row: usize, most_beams: f64| self.own[row] && (beams[row] - beams[peak.row]).abs() <= most_beams;
        self.of_beam.clear();
        self.of_beam.extend((0..beams.len()).map(|row| within(row, 1.05)));
        self.near.clear();
        self.near.extend((0..beams.len()).filter(|&row| within(row, 0.6)));
    }
}

/// Where the echo lies between the cells, from the strengths on both sides of the peak: the way back from `cell_response`.
fn offset_cells(beside: &[f64; 2 * BESIDE + 1]) -> f64 {
    let (before, at, after) = (beside[BESIDE - 1], beside[BESIDE], beside[BESIDE + 1]);
    let whole = before + at + after;
    if whole <= 0.0 {
        return 0.0;
    }
    let lean = (after - before) / whole;
    let size = lean.abs();
    let near = size * (3.0 * PULSE_CELLS - 2.0) / (2.0 + size);
    let offset = if near <= PULSE_CELLS - 1.0 { near } else { size * (2.0 * PULSE_CELLS - 1.0) - (PULSE_CELLS - 1.0) };
    offset.min(0.6) * lean.signum()
}

/// How far from its middle an echo that is wider than that of one aircraft reaches, in cells: two of equal strength stand so far from it.
/// Zero as long as noise may be what widens it.
fn half_width_cells(beside: &[f64; 2 * BESIDE + 1], energy: f64) -> f64 {
    // what noise alone gives beside it, where no part of the echo is left; another aircraft may be on one side. No farther: the references of
    // those cells would hold aircraft beyond `reach`
    let floor = beside[0].min(beside[2 * BESIDE]);
    let (mut whole, mut first, mut second) = (0.0, 0.0, 0.0);
    for offset in -2..=2isize {
        let (weight, at) = ((beside[BESIDE.wrapping_add_signed(offset)] - floor).max(0.0), offset as f64);
        whole += weight;
        first += weight * at;
        second += weight * at * at;
    }
    if whole <= 0.0 {
        return 0.0;
    }
    let middle = first / whole;
    let excess = second / whole - middle * middle - SPREAD_OF_ONE;
    if excess > NOISE_IN_SPREAD / energy.sqrt() { excess.sqrt() } else { 0.0 }
}

/// `middles`: of the rows, in beams.
fn are_two(map: &Map, smooth: &[f32], middles: &[f64], strong: Peak, weak: Peak) -> bool {
    let cells = strong.cell.abs_diff(weak.cell) as f64;
    let beams = (middles[strong.row] - middles[weak.row]).abs();
    if cells > LINKED_CELLS || beams > LINKED_BEAMS {
        return true;
    }
    let steps = strong.cell.abs_diff(weak.cell).max(strong.row.abs_diff(weak.row));
    let between = |from: usize, to: usize, step: usize| {
        // rounded to the nearest, in whole numbers
        ((2 * (from * (steps - step) + to * step) + steps) / (2 * steps)).min(from.max(to))
    };
    (1..steps).any(|step| {
        let value = smooth[map.at(between(strong.row, weak.row, step), between(strong.cell, weak.cell, step))];
        value * value < VALLEY * weak.amplitude * weak.amplitude
    })
}

/// Whether the decision was taken at that cell, within half a beam; `beams`: the middles of the rows.
fn is_seen_near(map: &Map, beams: &[f64], row: usize, cell: usize) -> bool {
    (0..map.rows).any(|other| map.score[map.at(other, cell)] > 1.0 && (beams[other] - beams[row]).abs() <= 0.5)
}

/// Amplitude over the noise.
fn amplitude(power: f32) -> f32 {
    if power > 1.0 { (power - 1.0).sqrt() } else { 0.0 }
}

/// Speed of an echo whose Doppler frequency is that; kept here for the pictures.
pub(super) fn speed_mps(hz: f64, frequency_hz: f64) -> f64 {
    -0.5 * hz * LIGHT_MPS / frequency_hz
}
