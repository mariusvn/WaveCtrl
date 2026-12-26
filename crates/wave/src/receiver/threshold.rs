//! How strong a crossing must be so that noise seldom makes one, and how often an echo does.

use crate::chance::{self, exp, ln};
use crate::from_db;

/// Cells compared with the one under test, on each side, beyond those that its own echo may fill.
pub(super) const REFERENCES: usize = 8;
pub(super) const GUARDS: usize = 2;
/// The greatest references are left out: a second aircraft fills three cells at most.
pub(super) const LEFT_OUT: usize = 3;
const KEPT: usize = 2 * REFERENCES - LEFT_OUT;

/// Natural logarithm of the gamma function.
fn ln_gamma(mut value: f64) -> f64 {
    let mut shift = 0.0;
    while value < 12.0 {
        shift -= ln(value);
        value += 1.0;
    }
    let inverse = 1.0 / value;
    let series = inverse * (1.0 / 12.0 - inverse * inverse * (1.0 / 360.0 - inverse * inverse / 1260.0));
    shift + (value - 0.5) * ln(value) - value + 0.5 * ln(std::f64::consts::TAU) + series
}

/// Chance that the sum of `count` strengths of noise, each of mean 1, passes `level`; the count need not be whole.
fn noise_passes(count: f64, level: f64) -> f64 {
    if level <= 0.0 {
        return 1.0;
    }
    let front = exp(count * ln(level) - level - ln_gamma(count));
    if level < count + 1.0 {
        let (mut term, mut sum, mut order) = (1.0 / count, 1.0 / count, count);
        while term > sum * 1e-15 {
            order += 1.0;
            term *= level / order;
            sum += term;
        }
        (1.0 - front * sum).max(0.0)
    } else {
        // continued fraction of Lentz
        let mut b = level + 1.0 - count;
        let mut c = 1e300;
        let mut d = 1.0 / b;
        let mut fraction = d;
        for step in 1..500 {
            let a = -(step as f64) * (step as f64 - count);
            b += 2.0;
            d = 1.0 / (a * d + b);
            c = b + a / c;
            fraction *= d * c;
            if (d * c - 1.0).abs() < 1e-14 {
                break;
            }
        }
        front * fraction
    }
}

/// The same with an echo, whose strengths add up to `echo` over the same counts (Marcum).
pub(super) fn echo_passes(count: f64, echo: f64, level: f64) -> f64 {
    if echo <= 0.0 {
        return noise_passes(count, level);
    }
    // a mixture of noise sums, weighted by a law of Poisson; far enough beyond the level the answer is known
    if echo > level + 12.0 * (2.0 * echo + count).sqrt() + 50.0 {
        return 1.0;
    }
    let first = ((echo - 9.0 * echo.sqrt() - 5.0).max(0.0)).floor();
    let mut weight = exp(first * ln(echo) - echo - ln_gamma(first + 1.0));
    let mut passes = noise_passes(count + first, level);
    let mut step = exp((count + first) * ln(level) - level - ln_gamma(count + first + 1.0));
    let (mut sum, mut order) = (0.0, first);
    let last = echo + 10.0 * echo.sqrt() + 30.0;
    while order < last {
        sum += weight * passes;
        passes = (passes + step).min(1.0);
        order += 1.0;
        step *= level / (count + order);
        weight *= echo / order;
    }
    sum.min(1.0)
}

/// A threshold that follows its surroundings: so many times the sum of the references that are kept.
#[derive(Clone, Debug)]
pub(super) struct Threshold {
    pub multiplier: f64,
    /// Mean of that sum for noise of mean 1.
    pub mean_reference: f64,
    /// The sum that stands for a floor of 1 that is known, and not guessed from a few cells: it is lower, as a guess must be paid for.
    pub known_reference: f64,
    /// Independent strengths in each cell.
    count: f64,
    /// Values of the sum of the references, each as likely as the others.
    references: Vec<f64>,
    /// Chance of a crossing by strength in decibels, from `TABLE_FROM_DB` on.
    crossings: Vec<f32>,
}

const TABLE_FROM_DB: f64 = -20.0;
const TABLE_STEP_DB: f64 = 0.5;
const TABLE_STEPS: usize = 101;

impl Threshold {
    /// `count`: independent strengths added in each cell, whose mean is compared.
    pub fn new(count: f64, false_alarms: f64) -> Threshold {
        const DRAWS: usize = 1024;
        const SHARES: usize = 32;
        let mut sums: Vec<f64> = (0..DRAWS as u64)
            .map(|draw| {
                let mut cells: [f64; 2 * REFERENCES] = std::array::from_fn(|cell| mean_strength(count, chance::key(&[draw, cell as u64])));
                cells.sort_by(f64::total_cmp);
                cells[..KEPT].iter().sum()
            })
            .collect();
        sums.sort_by(f64::total_cmp);
        let references: Vec<f64> = sums.chunks(DRAWS / SHARES).map(|share| share.iter().sum::<f64>() / share.len() as f64).collect();
        let mean_reference = references.iter().sum::<f64>() / SHARES as f64;
        let mut threshold = Threshold { multiplier: 0.0, mean_reference, known_reference: 0.0, count, references, crossings: Vec::new() };
        threshold.multiplier = if count == 1.0 {
            Threshold::multiplier_for(false_alarms)
        } else {
            solve_decreasing(false_alarms, |multiplier| threshold.chance(multiplier, 0.0))
        };
        let known_level = solve_decreasing(false_alarms, |level| noise_passes(count, level * count));
        threshold.known_reference = known_level / threshold.multiplier;
        threshold.crossings = (0..TABLE_STEPS)
            .map(|step| threshold.chance(threshold.multiplier, from_db(TABLE_FROM_DB + step as f64 * TABLE_STEP_DB)) as f32)
            .collect();
        threshold
    }

    /// For single strengths, where the law is known (Ritcey).
    pub fn multiplier_for(false_alarms: f64) -> f64 {
        let kept = |multiplier: f64, k: usize| 1.0 / (1.0 + multiplier * (KEPT - k + 1) as f64 / (2 * REFERENCES - k + 1) as f64);
        solve_decreasing(false_alarms, |multiplier| (1..=KEPT).map(|k| kept(multiplier, k)).product())
    }

    fn chance(&self, multiplier: f64, strength: f64) -> f64 {
        let passes = |reference: &f64| echo_passes(self.count, strength * self.count, multiplier * reference * self.count);
        self.references.iter().map(passes).sum::<f64>() / self.references.len() as f64
    }

    /// Chance that an echo passes, by its strength over the noise once filtered.
    pub fn crossing(&self, strength_db: f64) -> f64 {
        let place = (strength_db - TABLE_FROM_DB) / TABLE_STEP_DB;
        if place <= 0.0 {
            return self.crossings[0] as f64;
        }
        let step = place as usize;
        if step + 1 >= TABLE_STEPS {
            return self.crossings[TABLE_STEPS - 1] as f64;
        }
        let part = place - step as f64;
        self.crossings[step] as f64 * (1.0 - part) + self.crossings[step + 1] as f64 * part
    }
}

/// Mean of `count` strengths of noise.
fn mean_strength(count: f64, key: u64) -> f64 {
    if count < 4.0 {
        let whole = count.round().max(1.0) as u64;
        return (0..whole).map(|index| chance::exponential(chance::key(&[key, index]))).sum::<f64>() / whole as f64;
    }
    // the cube root of such a sum is almost a bell curve (Wilson and Hilferty)
    let root = 1.0 - 1.0 / (9.0 * count) + chance::bell(key)[0] / (3.0 * count.sqrt());
    (root * root * root).max(0.0)
}

fn solve_decreasing(wanted: f64, value: impl Fn(f64) -> f64) -> f64 {
    let (mut low, mut high) = (0.0, 1.0);
    while value(high) > wanted && high < 1e6 {
        high *= 2.0;
    }
    for _ in 0..50 {
        let middle = 0.5 * (low + high);
        if value(middle) > wanted { low = middle } else { high = middle }
    }
    0.5 * (low + high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_of_noise_and_echo_follow_their_laws() {
        // one strength: an exponential
        assert!((noise_passes(1.0, 9.21) / (-9.21f64).exp() - 1.0).abs() < 1e-10);
        // three strengths: e^-t (1 + t + t²/2)
        assert!((noise_passes(3.0, 7.5) / ((-7.5f64).exp() * (1.0 + 7.5 + 28.125)) - 1.0).abs() < 1e-10);
        assert!((noise_passes(3.0, 0.7) - (-0.7f64).exp() * (1.0 + 0.7 + 0.245)).abs() < 1e-12);
        // Marcum: one pulse, false alarms of 1e-6, half a chance at 11.2 dB and nine in ten at 13.2 dB (textbooks)
        let level = -(1e-6f64).ln();
        assert!((echo_passes(1.0, from_db(11.24), level) - 0.5).abs() < 0.01);
        assert!((echo_passes(1.0, from_db(13.18), level) - 0.9).abs() < 0.01);
        assert_eq!(echo_passes(1.0, 1e9, level), 1.0);
        assert!((echo_passes(25.0, 0.0, 40.0) - noise_passes(25.0, 40.0)).abs() < 1e-15);
    }

    #[test]
    fn a_threshold_keeps_its_false_alarms() {
        for (count, wanted) in [(1.0, 1e-3), (3.0, 1e-3), (12.5, 1e-4)] {
            let threshold = Threshold::new(count, wanted);
            let found = threshold.chance(threshold.multiplier, 0.0);
            assert!((found / wanted - 1.0).abs() < 0.25, "{count}: {found}");
            assert!(threshold.crossing(20.0) > 0.999 && threshold.crossing(-90.0) < 2.0 * wanted + 1e-4);
        }
    }
}
