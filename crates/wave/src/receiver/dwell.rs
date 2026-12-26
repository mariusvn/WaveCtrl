//! When each pulse leaves while the beam passes: rows of pulses, in a pattern that repeats a whole number of times in a turn.

use crate::radar::{Chain, Radar};

/// Beyond, a coherent interval is played with fewer pulses over the same time.
pub(super) const MOST_PULSES_OF_FILTERS: usize = 16;
/// Beyond, only part of the pulses of a dwell is played: by filters, by a canceller.
const MOST_PULSES_OF_BEAM: [f64; 2] = [32.0, 40.0];
/// Rows of pulses of a canceller in the half-power beam.
const ROWS_OF_CANCELLER: f64 = 8.0;
/// When pulses are left out: bursts in the beam, and strengths that each burst gives.
const BURSTS: f64 = 6.0;
const OUTPUTS_OF_BURST: usize = 3;
/// A coherent interval is not longer than this part of the time in the beam, or its place in the beam would be lost.
const LONGEST_INTERVAL: f64 = 0.75;

/// A row: the pulses that one bank of filters takes together, or that one step of the canceller's sum takes.
#[derive(Clone, Debug)]
pub(super) struct Row {
    /// The rate of the transmitter: what makes the blind speeds. For a canceller, whose rate changes at each pulse, the mean one.
    pub true_rate_hz: f64,
    /// The rate at which the pulses are played.
    pub rate_hz: f64,
    pub pulses: usize,
    /// When each pulse leaves, from the start of the pattern, in beams.
    pub pulse_beams: Vec<f64>,
    /// The middle of the pulses that make its strengths, from the start of the pattern, in beams.
    pub centre_beams: f64,
}

#[derive(Clone, Debug)]
pub(super) struct Dwell {
    /// The rows of one pattern: for filters, one for each repetition rate.
    pub pattern: Vec<Row>,
    pub patterns_per_turn: i64,
    pub pattern_beams: f64,
    pub beams_per_turn: f64,
    /// The antenna passes one half-power beam; it may look at several elevations meanwhile.
    pub beam_s: f64,
    /// Pulses that the canceller subtracts from each; zero for filters.
    pub delays: usize,
    /// The canceller starts again at each row, as pulses were left out between two rows.
    pub is_in_bursts: bool,
}

impl Dwell {
    pub fn new(radar: &Radar) -> Dwell {
        // the time spent on one aircraft, and that in which the antenna passes it
        let dwell_s = radar.dwell_s();
        let beams_in_turn = f64::from(radar.beams_in_turn.max(1));
        let beam_s = dwell_s * beams_in_turn;
        // an entry without any interval still sends pulses
        let mut intervals: Vec<(f64, f64)> =
            radar.intervals.iter().map(|interval| (interval.pulses.max(1) as f64, interval.rate_hz)).collect();
        if intervals.is_empty() {
            intervals.push((1.0, 0.0));
        }
        for (_, rate_hz) in &mut intervals {
            *rate_hz = rate_hz.max(2.0 / dwell_s);
        }
        let delays = match radar.chain {
            Chain::Canceller { delays } => delays.clamp(1, 2) as usize,
            Chain::Filters => 0,
        };
        let mut is_in_bursts = false;
        // of each row, the times of its pulses from its start; of all, the time from a start to the next one
        let rows: Vec<(f64, Vec<f64>, f64)> = if delays == 0 {
            let whole: Vec<(f64, f64)> = intervals
                .iter()
                .map(|&(pulses, rate_hz)| (pulses.min((LONGEST_INTERVAL * dwell_s * rate_hz).floor()).max(1.0), rate_hz))
                .collect();
            let played = |pulses: f64| pulses.min(MOST_PULSES_OF_FILTERS as f64);
            let pattern_s: f64 = whole.iter().map(|(pulses, rate_hz)| pulses / rate_hz).sum();
            let pulses_of_beam = whole.iter().map(|(pulses, _)| played(*pulses)).sum::<f64>() * dwell_s / pattern_s;
            let stretch = (pulses_of_beam / MOST_PULSES_OF_BEAM[0]).max(1.0) * beams_in_turn;
            let row = |&(pulses, rate_hz): &(f64, f64)| {
                let row_s = pulses / rate_hz;
                let count = played(pulses);
                (rate_hz, (0..count as usize).map(|pulse| pulse as f64 * row_s / count).collect(), row_s * stretch)
            };
            whole.iter().map(row).collect()
        } else {
            let periods_s: Vec<f64> = intervals.iter().map(|(_, rate_hz)| 1.0 / rate_hz).collect();
            let mean_period_s = periods_s.iter().sum::<f64>() / periods_s.len() as f64;
            let pulses_of_beam = dwell_s / mean_period_s;
            let has_too_many = pulses_of_beam > MOST_PULSES_OF_BEAM[1];
            // an antenna that looks elsewhere between two intervals must begin again at each
            is_in_bursts = has_too_many || radar.beams_in_turn > 1;
            let in_step = ((pulses_of_beam / ROWS_OF_CANCELLER).round() as usize).max(1);
            let of_burst = |pulses: f64| {
                if has_too_many { OUTPUTS_OF_BURST + delays } else { (pulses as usize).clamp(delays + 1, MOST_PULSES_OF_FILTERS) }
            };
            // all rows give as many strengths, so that their sums compare
            let pulses = if is_in_bursts { intervals.iter().map(|(pulses, _)| of_burst(*pulses)).min().unwrap_or(1) } else { in_step };
            // the rate changes at each pulse: a speed that is blind for one pair of pulses is not for the next
            let row = |row: usize| {
                let first = if is_in_bursts { row } else { row * pulses };
                let mut times_s = vec![0.0];
                (0..pulses).for_each(|pulse| times_s.push(times_s[pulse] + periods_s[(first + pulse) % periods_s.len()]));
                let row_s = times_s.pop().unwrap_or_default();
                (1.0 / mean_period_s, times_s, if has_too_many { beam_s / BURSTS } else { row_s * beams_in_turn })
            };
            (0..periods_s.len()).map(row).collect()
        };
        let beams_per_turn = 360.0 / radar.beam_width_deg;
        let pattern_s: f64 = rows.iter().map(|row| row.2).sum();
        let patterns_per_turn = (beams_per_turn * beam_s / pattern_s).round().max(1.0);
        let pattern_beams = beams_per_turn / patterns_per_turn;
        // the pattern is bent by a hair so that a turn holds a whole number of them
        let beams_per_s = pattern_beams / pattern_s;
        let mut start_s = 0.0;
        let pattern = rows
            .iter()
            .map(|(true_rate_hz, times_s, step_s)| {
                let pulses = times_s.len();
                let pulse_beams: Vec<f64> = times_s.iter().map(|time_s| (start_s + time_s) * beams_per_s).collect();
                start_s += step_s;
                let step_beams =
                    if pulses > 1 { (pulse_beams[pulses - 1] - pulse_beams[0]) / (pulses - 1) as f64 } else { beams_per_s / true_rate_hz };
                // a canceller that never stops also takes the pulses just before the row
                let before = if is_in_bursts { 0.0 } else { 0.5 * delays as f64 };
                let centre_beams = 0.5 * (pulse_beams[0] + pulse_beams[pulses - 1]) - before * step_beams;
                Row { true_rate_hz: *true_rate_hz, rate_hz: 1.0 / (step_beams * beam_s), pulses, pulse_beams, centre_beams }
            })
            .collect();
        Dwell { pattern, patterns_per_turn: patterns_per_turn as i64, pattern_beams, beams_per_turn, beam_s, delays, is_in_bursts }
    }

    pub fn rows_per_turn(&self) -> i64 {
        self.patterns_per_turn * self.pattern.len() as i64
    }

    pub fn rows_per_beam(&self) -> f64 {
        self.pattern.len() as f64 / self.pattern_beams
    }

    pub fn row(&self, row: i64) -> &Row {
        &self.pattern[self.rate_of(row)]
    }

    /// Which row of the pattern: for filters, which repetition rate.
    pub fn rate_of(&self, row: i64) -> usize {
        row.rem_euclid(self.pattern.len() as i64) as usize
    }

    /// Where the beam looks when a pulse leaves, in beams since the start of the first turn.
    pub fn pulse_beams(&self, row: i64, pulse: usize) -> f64 {
        self.start_beams(row) + self.row(row).pulse_beams[pulse]
    }

    pub fn centre_beams(&self, row: i64) -> f64 {
        self.start_beams(row) + self.row(row).centre_beams
    }

    fn start_beams(&self, row: i64) -> f64 {
        row.div_euclid(self.pattern.len() as i64) as f64 * self.pattern_beams
    }

    /// The first row whose middle is not before that direction.
    pub fn first_row_from(&self, beams: f64) -> i64 {
        let rates = self.pattern.len() as i64;
        let mut row = (beams / self.pattern_beams).floor() as i64 * rates;
        // the middles of a pattern may lie past its end
        while self.centre_beams(row - 1) >= beams {
            row -= 1;
        }
        while self.centre_beams(row) < beams {
            row += 1;
        }
        row
    }

    /// Pulses that one step of the sum of the canceller, or one interval, gives as strengths.
    pub fn outputs(&self, row: &Row) -> usize {
        if self.is_in_bursts { row.pulses - self.delays } else { row.pulses }
    }

    /// Pulses played while the antenna passes one half-power beam.
    pub fn pulses_per_beam(&self) -> f64 {
        self.pattern.iter().map(|row| row.pulses).sum::<usize>() as f64 / self.pattern_beams
    }

    /// The Doppler frequency as the pulses played show it. When an interval is played with fewer pulses than the transmitter sends, the
    /// frequencies far from zero are drawn together: the speeds that are blind stay those of the transmitter, and so does the width of
    /// what the ground hides.
    pub fn played_hz(&self, row: &Row, doppler_hz: f64) -> f64 {
        if row.rate_hz >= 0.9 * row.true_rate_hz || self.delays > 0 {
            return doppler_hz;
        }
        let folded_hz = doppler_hz - (doppler_hz / row.true_rate_hz).round() * row.true_rate_hz;
        let (knee_hz, squeeze) = self.squeeze(row);
        let beyond_hz = folded_hz.abs() - knee_hz;
        if beyond_hz <= 0.0 { folded_hz } else { folded_hz.signum() * (knee_hz + beyond_hz * squeeze) }
    }

    /// The way back, from a frequency between plus and minus half the rate.
    pub fn true_hz(&self, row: &Row, played_hz: f64) -> f64 {
        if row.rate_hz >= 0.9 * row.true_rate_hz || self.delays > 0 {
            return played_hz;
        }
        let (knee_hz, squeeze) = self.squeeze(row);
        let beyond_hz = played_hz.abs() - knee_hz;
        if beyond_hz <= 0.0 { played_hz } else { played_hz.signum() * (knee_hz + beyond_hz / squeeze) }
    }

    /// Frequency from which they are drawn together, and how much.
    fn squeeze(&self, row: &Row) -> (f64, f64) {
        let knee_hz = 2.0 * row.rate_hz / row.pulses as f64;
        (knee_hz, (0.5 * row.rate_hz - knee_hz) / (0.5 * row.true_rate_hz - knee_hz))
    }
}
