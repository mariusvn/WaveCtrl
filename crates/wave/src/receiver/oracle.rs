//! The chance to be seen without playing the pulses: for the coverage, for the strength of the reference, and to explain a miss.

use super::dwell::Dwell;
use super::filters::{Canceller, Filters, GROUND_LEVEL, PHASES, Processing};
use super::{BEAM_FALL, Receiver, cell_response};
use crate::chance::ln;
use crate::{from_db, to_db};

/// Mean strength of the ground in one pulse over the noise, where the aircraft is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroundLevel {
    pub land: f64,
    pub sea: f64,
}

/// What the processing leaves of an echo, for one repetition rate: in decibels over what is left of the noise and of the ground, for the two
/// best filters. A canceller has only one.
type Gains = Vec<[f64; 2]>;

const NOTHING_DB: f64 = -300.0;
/// Places of the aircraft in the pattern of pulses, and between the cells, over which the chance is averaged.
const PLACES_IN_PATTERN: usize = 4;
const OFFSETS_CELLS: [f64; 2] = [0.125, 0.375];
/// Strengths of an echo that fluctuates, equally likely.
const FLUCTUATIONS: usize = 16;
/// Rows farther than this from the aircraft add nothing.
const REACH_BEAMS: f64 = 1.25;
/// The best of several overlapping sums sees a little more than the best placed one alone. Measured.
const LIFT_OF_SUMS_DB: f64 = 0.4;

/// Part of a turn of the wave from one pulse to the next, at a speed that suits the filters: far from the ground, whichever way it goes.
const USUAL_PHASE: f64 = 0.37;

const TABLE_FROM_DB: f64 = -40.0;
const TABLE_STEPS: usize = 201;
const TABLE_STEP_DB: f64 = 0.5;

#[derive(Clone, Debug)]
pub(super) struct Oracle {
    usual: Gains,
    /// Chance for an echo that fluctuates, at a usual speed over quiet ground, by strength in decibels.
    clear: Vec<f32>,
    fluctuations_db: [f64; FLUCTUATIONS],
}

impl Oracle {
    pub fn new(dwell: &Dwell, processing: &Processing) -> Oracle {
        let fluctuations_db = std::array::from_fn(|index| to_db(-ln((index as f64 + 0.5) / FLUCTUATIONS as f64)));
        let mut oracle = Oracle { usual: usual_gains(dwell, processing), clear: Vec::new(), fluctuations_db };
        let table_db = |step: usize| TABLE_FROM_DB + step as f64 * TABLE_STEP_DB;
        let without_fluctuation: Vec<f32> =
            (0..TABLE_STEPS).map(|step| steady(dwell, processing, &oracle.usual, table_db(step)) as f32).collect();
        let mean =
            |db: f64| oracle.fluctuations_db.iter().map(|by_db| read(&without_fluctuation, db + by_db)).sum::<f64>() / FLUCTUATIONS as f64;
        oracle.clear = (0..TABLE_STEPS).map(|step| mean(table_db(step)) as f32).collect();
        oracle
    }

    pub fn usual_gain(&self) -> f64 {
        let sum: f64 = self.usual.iter().map(|gains| from_db(gains[0])).sum();
        sum / self.usual.len() as f64
    }

    /// Strength of one pulse with which an echo that fluctuates is seen that often.
    pub fn strength_for(&self, chance: f64) -> f64 {
        let above = self.clear.iter().position(|value| *value as f64 >= chance).unwrap_or(TABLE_STEPS - 1).max(1);
        let (before, after) = (self.clear[above - 1] as f64, self.clear[above] as f64);
        let part = if after > before { (chance - before) / (after - before) } else { 0.0 };
        from_db(TABLE_FROM_DB + (above as f64 - 1.0 + part) * TABLE_STEP_DB)
    }

    fn fluctuating(&self, dwell: &Dwell, processing: &Processing, gains: &Gains, strength_db: f64) -> f64 {
        self.fluctuations_db.iter().map(|by_db| steady(dwell, processing, gains, strength_db + by_db)).sum::<f64>() / FLUCTUATIONS as f64
    }
}

/// A chance in a table by decibels.
fn read(table: &[f32], strength_db: f64) -> f64 {
    let place = ((strength_db - TABLE_FROM_DB) / TABLE_STEP_DB).clamp(0.0, (TABLE_STEPS - 1) as f64);
    let step = (place as usize).min(TABLE_STEPS - 2);
    let part = place - step as f64;
    table[step] as f64 * (1.0 - part) + table[step + 1] as f64 * part
}

/// At a speed that suits the filters: the mean of what they give away from the blind speeds.
fn usual_gains(dwell: &Dwell, processing: &Processing) -> Gains {
    (0..dwell.pattern.len())
        .map(|rate| {
            let rate_hz = dwell.pattern[rate].true_rate_hz;
            let mut by_phase: Vec<[f64; 2]> = (0..PHASES)
                .map(|phase| gains_at(dwell, processing, phase as f64 / PHASES as f64 * rate_hz, GroundLevel::default())[rate])
                .collect();
            by_phase.sort_by(|a, b| a[0].total_cmp(&b[0]));
            // without the lowest third: speeds near the blind ones are not usual
            let upper = &by_phase[PHASES / 3..];
            std::array::from_fn(|which| to_db(upper.iter().map(|gains| from_db(gains[which])).sum::<f64>() / upper.len() as f64))
        })
        .collect()
}

fn gains_at(dwell: &Dwell, processing: &Processing, doppler_hz: f64, ground: GroundLevel) -> Gains {
    let (land, sea) = (ground.land as f32, ground.sea as f32);
    match processing {
        Processing::Filters(all) => (dwell.pattern.iter().zip(all))
            .map(|(row, filters)| {
                let bank = if land + sea > GROUND_LEVEL { &filters.on_ground } else { &filters.in_clear };
                let phase = dwell.played_hz(row, doppler_hz) / row.rate_hz;
                let mut best = [NOTHING_DB; 2];
                for (filter, residue) in bank.residues.iter().enumerate() {
                    let left = to_db(bank.gain(filter, phase) / (1.0 + residue.of(land, sea)) as f64);
                    if left > best[0] {
                        best = [left, best[0]];
                    } else if left > best[1] {
                        best[1] = left;
                    }
                }
                best
            })
            .collect(),
        Processing::Canceller(canceller) => (0..dwell.pattern.len())
            .map(|rate| [to_db(canceller.gain(dwell, rate, doppler_hz) / (1.0 + canceller.residue.of(land, sea)) as f64), NOTHING_DB])
            .collect(),
    }
}

/// Chance for an echo whose strength does not fluctuate, averaged over its place between the pulses and between the cells.
fn steady(dwell: &Dwell, processing: &Processing, gains: &Gains, strength_db: f64) -> f64 {
    let best_db = gains.iter().fold(NOTHING_DB, |best, gains| best.max(gains[0])) + strength_db;
    if best_db < -8.0 {
        return 0.0;
    }
    if best_db > 60.0 && gains.iter().all(|gains| gains[0] + strength_db > 60.0) {
        return 1.0;
    }
    let mut sum = 0.0;
    for place in 0..PLACES_IN_PATTERN {
        let at_beams = (place as f64 + 0.5) / PLACES_IN_PATTERN as f64 * dwell.pattern_beams;
        for offset in OFFSETS_CELLS {
            // the two nearest cells have their own noise, and each its chance
            let missed = |away: f64| {
                let db = strength_db + 2.0 * to_db(cell_response(away));
                1.0 - match processing {
                    Processing::Filters(filters) => in_filters(dwell, filters, gains, at_beams, db),
                    Processing::Canceller(canceller) => in_sums(dwell, canceller, gains, at_beams, db),
                }
            };
            sum += 1.0 - missed(offset) * missed(1.0 - offset);
        }
    }
    sum / (PLACES_IN_PATTERN * OFFSETS_CELLS.len()) as f64
}

fn best_db(gains: &Gains) -> f64 {
    gains.iter().fold(NOTHING_DB, |best, gains| best.max(gains[0]))
}

/// Decibels lost in the beam, both ways, at that many beams from its middle.
fn beam_db(away_beams: f64) -> f64 {
    -2.0 * BEAM_FALL * away_beams * away_beams * (10.0 / std::f64::consts::LN_10)
}

fn rows_around(dwell: &Dwell, at_beams: f64) -> std::ops::Range<i64> {
    dwell.first_row_from(at_beams - REACH_BEAMS)..dwell.first_row_from(at_beams + REACH_BEAMS)
}

/// Two crossings among three rows, or one far over.
fn in_filters(dwell: &Dwell, all: &[Filters], gains: &Gains, at_beams: f64, strength_db: f64) -> f64 {
    // crossed one row ago, two rows ago, or not since
    let (mut none, mut last, mut before, mut seen) = (1.0, 0.0, 0.0, 0.0);
    for row in rows_around(dwell, at_beams) {
        let rate = dwell.rate_of(row);
        let in_beam_db = strength_db + beam_db(dwell.centre_beams(row) - at_beams);
        let either = |threshold: &super::threshold::Threshold| {
            let missed = |filter: usize| 1.0 - threshold.crossing(in_beam_db + gains[rate][filter]);
            1.0 - missed(0) * missed(1)
        };
        let crossing = either(&all[rate].threshold);
        let alone = either(&all[rate].alone_threshold).min(crossing);
        seen += alone * (none + last + before) + (crossing - alone) * (last + before);
        (none, last, before) = ((1.0 - crossing) * (none + before), (crossing - alone) * none, (1.0 - crossing) * last);
    }
    seen
}

fn in_sums(dwell: &Dwell, canceller: &Canceller, gains: &Gains, at_beams: f64, strength_db: f64) -> f64 {
    let rows = rows_around(dwell, at_beams);
    let part = |row: i64| from_db(gains[dwell.rate_of(row)][0] + beam_db(dwell.centre_beams(row) - at_beams));
    let added = canceller.rows as i64;
    let best = (rows.start..rows.end - added + 1).map(|first| (first..first + added).map(part).sum::<f64>()).fold(0.0, f64::max);
    let lift_db = if added > 1 { LIFT_OF_SUMS_DB } else { 0.0 };
    canceller.threshold.crossing(strength_db + to_db(best / added as f64) + lift_db)
}

impl Receiver {
    /// Chance to be seen in one turn for an echo that fluctuates from turn to turn: `strength` is the mean one, of one pulse over the noise
    /// with the beam right on it. Without a speed, one that suits the filters: this is fast.
    pub fn chance_to_see(&self, strength: f64, ground: GroundLevel, radial_speed_mps: Option<f64>) -> f64 {
        if radial_speed_mps.is_none() {
            return self.chance_in_clear(to_db(strength) - self.ground_loss_db(ground));
        }
        let gains = self.gains(ground, radial_speed_mps);
        self.oracle.fluctuating(&self.dwell, &self.processing, &gains, to_db(strength))
    }

    /// The same over quiet ground, by the strength in decibels: a table is read, which is what a map of the coverage needs.
    pub fn chance_in_clear(&self, strength_db: f64) -> f64 {
        read(&self.oracle.clear, strength_db)
    }

    /// One of the speeds that suit the filters.
    pub fn usual_speed_mps(&self) -> f64 {
        0.5 * USUAL_PHASE * self.dwell.pattern[0].true_rate_hz * self.wavelength_m
    }

    /// What a ground costs to an echo at a speed that suits the filters.
    pub fn ground_loss_db(&self, ground: GroundLevel) -> f64 {
        if ground.land + ground.sea <= 0.0 {
            return 0.0;
        }
        best_db(&self.gains(GroundLevel::default(), None)) - best_db(&self.gains(ground, None))
    }

    /// Strength of a pulse once filtered, times what is left of the noise and of the ground, in decibels.
    pub fn filtered_db(&self, strength: f64, ground: GroundLevel, radial_speed_mps: Option<f64>) -> f64 {
        to_db(strength) + best_db(&self.gains(ground, radial_speed_mps))
    }

    /// The same for the strength of this very turn.
    pub fn chance_this_turn(&self, strength: f64, ground: GroundLevel, radial_speed_mps: Option<f64>) -> f64 {
        steady(&self.dwell, &self.processing, &self.gains(ground, radial_speed_mps), to_db(strength))
    }

    /// What the filters lose at a speed and over a ground, against a usual speed over quiet ground: to say "in the blind speed".
    pub fn filter_loss_db(&self, ground: GroundLevel, radial_speed_mps: f64) -> f64 {
        best_db(&self.oracle.usual) - best_db(&self.gains(ground, Some(radial_speed_mps)))
    }

    fn gains(&self, ground: GroundLevel, radial_speed_mps: Option<f64>) -> Gains {
        // without a speed, one that all rates like: the middle of a rate is too far from the ground to be hidden by it
        match radial_speed_mps {
            Some(speed_mps) => gains_at(&self.dwell, &self.processing, -2.0 * speed_mps / self.wavelength_m, ground),
            None => {
                let in_ground =
                    |rate: usize| gains_at(&self.dwell, &self.processing, USUAL_PHASE * self.dwell.pattern[rate].true_rate_hz, ground)[rate];
                (0..self.dwell.pattern.len()).map(in_ground).collect()
            }
        }
    }
}
