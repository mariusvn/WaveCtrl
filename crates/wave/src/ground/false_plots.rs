//! What passes the threshold without any aircraft: chances of the cells of the ground, and the plots of a turn drawn from them.

use crate::chance::{exp, ln};
use crate::elementary::Draws;
use crate::from_db;

/// One in a million, for a cell with nothing but noise: the threshold over the mean noise.
const THRESHOLD: f64 = 13.815_510_557_964_274;
/// Strength classes of the residue: half decibels from -30 dB.
pub(super) const CLASSES: usize = 256;
const WEAKEST_DB: f64 = -30.0;
/// A cell where the residue is weaker is taken for noise alone.
const NOTICED_CHANCE: f64 = 1e-5;
/// Places of a Gauss law and their weights: enough for errors of the map up to 4 dB, within 5 %.
const ERRORS: [(f64, f64); 7] = [(-3.0, 0.0044), (-2.0, 0.0540), (-1.0, 0.2420), (0.0, 0.3989), (1.0, 0.2420), (2.0, 0.0540), (3.0, 0.0044)];

pub(super) fn class_of(decibels: f64) -> u8 {
    (2.0 * (decibels - WEAKEST_DB)).round().clamp(0.0, 255.0) as u8
}

fn residue_of(class: usize) -> f64 {
    if class == 0 { 0.0 } else { from_db(WEAKEST_DB + class as f64 / 2.0) }
}

/// Chance that a cell passes, whose residue is so many times the noise. The radar compares it with its map of the ground, which is wrong by
/// `map_error_db`; where the ground is strong the threshold is `rise` times higher.
fn chance(residue: f64, map_error_db: f64, rise: f64) -> f64 {
    let raised = THRESHOLD * (1.0 + (rise - 1.0) * residue / (1.0 + residue)) * (1.0 + residue);
    let total: f64 = ERRORS.iter().map(|(_, weight)| weight).sum();
    ERRORS.iter().map(|(error, weight)| weight / total * exp(-raised / (1.0 + residue * from_db(error * map_error_db)))).sum()
}

/// Expected number for each class of residue.
#[derive(Clone, Debug)]
pub(super) struct Chances {
    expected: [f64; CLASSES],
    pub(super) rise: f64,
}

impl Chances {
    /// `cells` of each class; the threshold rises until the ground gives no more than `most` plots a turn, as the people who set such a
    /// radar would do.
    pub(super) fn new(cells: &[u64; CLASSES], map_error_db: f64, most: f64) -> Chances {
        let with_rise = |rise: f64| {
            // a chance near one is a plot at each turn
            let expected = std::array::from_fn(|class| -ln(1.0 - chance(residue_of(class), map_error_db, rise).min(0.95)));
            Chances { expected, rise }
        };
        let is_quiet = |chances: &Chances| cells.iter().zip(&chances.expected).map(|(&count, expected)| count as f64 * expected).sum::<f64>() <= most;
        let mut quiet = with_rise(1.0);
        if !is_quiet(&quiet) {
            let (mut low, mut high) = (1.0, 64.0);
            for _ in 0..16 {
                let middle = (low + high) / 2.0;
                if is_quiet(&with_rise(middle)) { high = middle } else { low = middle }
            }
            quiet = with_rise(high);
        }
        quiet
    }

    pub(super) fn of(&self, class: u8) -> f64 {
        self.expected[usize::from(class)]
    }

    pub(super) fn is_noticed(&self, class: u8) -> bool {
        self.of(class) > NOTICED_CHANCE
    }

    pub(super) fn of_noise(&self) -> f64 {
        self.expected[0]
    }
}

/// The cells of one sector that may pass: their number and the expected plots up to them.
#[derive(Clone, Debug, Default)]
pub(super) struct Sums {
    pub(super) cells: Vec<u32>,
    pub(super) sums: Vec<f32>,
}

impl Sums {
    pub(super) fn push(&mut self, cell: u32, expected: f64) {
        let before = self.sums.last().map_or(0.0, |&sum| f64::from(sum));
        self.cells.push(cell);
        self.sums.push((before + expected) as f32);
    }

    /// The cells of one turn, in their order, and how much stronger than the threshold each came.
    pub(super) fn draw(&self, draws: &mut Draws, mut found: impl FnMut(u32, f64)) {
        let whole = self.sums.last().map_or(0.0, |&sum| f64::from(sum));
        let (mut at, mut last) = (draws.wait(), None);
        while at < whole {
            let index = self.sums.partition_point(|&sum| f64::from(sum) <= at);
            let excess = draws.wait();
            if last != Some(index) {
                found(self.cells[index], strength_over_floor(excess));
                last = Some(index);
            }
            at += draws.wait();
        }
    }

    pub(super) fn bytes(&self) -> usize {
        self.cells.len() * 8
    }
}

/// Times the local mean: an echo that passed by chance is just over the threshold.
pub(super) fn strength_over_floor(excess: f64) -> f64 {
    THRESHOLD + excess
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_alone_passes_once_in_a_million() {
        assert!((chance(0.0, 3.0, 5.0) - 1e-6).abs() < 1e-12);
    }

    #[test]
    fn a_map_that_errs_lets_strong_ground_through() {
        // the exact integral, computed apart
        for (error_db, residue, exact) in [(1.0, 10.0, 1.39e-5), (2.0, 1000.0, 4.13e-4), (3.0, 10.0, 2.20e-3), (3.0, 1000.0, 2.74e-3)] {
            let found = chance(residue, error_db, 1.0);
            assert!((found / exact - 1.0).abs() < 0.06, "{found} for {exact}");
        }
        assert!((chance(1000.0, 0.0, 1.0) - 1e-6).abs() < 1e-8, "a perfect map");
    }

    #[test]
    fn the_threshold_rises_until_the_ground_is_quiet() {
        let mut cells = [0u64; CLASSES];
        cells[0] = 100_000;
        cells[class_of(20.0) as usize] = 50_000;
        let free = Chances::new(&cells, 3.0, 1000.0);
        let held = Chances::new(&cells, 3.0, 20.0);
        let total = |chances: &Chances| 50_000.0 * chances.of(class_of(20.0));
        assert!(free.rise == 1.0 && total(&free) > 100.0, "{}", total(&free));
        assert!(held.rise > 1.0 && (19.0..=20.0).contains(&total(&held)), "{} with {}", total(&held), held.rise);
        assert_eq!(free.of_noise(), held.of_noise());
    }
}
