//! What the ground and the answers need besides `chance`, made of its functions alone: the same bits on every machine.

use crate::chance::{exp, exponential, ln, mix, sin_cos, uniform};
use std::f64::consts::FRAC_PI_2;

pub(crate) fn atan(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return FRAC_PI_2.copysign(x) - atan(1.0 / x);
    }
    // half the angle, twice: the series is then short
    let halved = |x: f64| x / (1.0 + (1.0 + x * x).sqrt());
    let small = halved(halved(x));
    let square = small * small;
    let mut sum = 0.0;
    for term in (0..=11).rev() {
        sum = 1.0 / f64::from(2 * term + 1) - square * sum;
    }
    4.0 * small * sum
}

pub(crate) fn asin(x: f64) -> f64 {
    let x = x.clamp(-1.0, 1.0);
    if x.abs() == 1.0 { FRAC_PI_2.copysign(x) } else { atan(x / (1.0 - x * x).sqrt()) }
}

pub(crate) fn sin_deg(degrees: f64) -> f64 {
    sin_cos(degrees.to_radians()).0
}

/// A power of a positive number.
pub(crate) fn raised(base: f64, exponent: f64) -> f64 {
    exp(exponent * ln(base))
}

/// Numbers that follow from a key.
pub(crate) struct Draws(u64);

impl Draws {
    pub(crate) fn new(key: u64) -> Draws {
        Draws(key)
    }

    /// Between 0 and 1, neither of them.
    pub(crate) fn part(&mut self) -> f64 {
        self.0 = mix(self.0);
        uniform(self.0)
    }

    /// Of mean 1, as the time to wait for what comes at random.
    pub(crate) fn wait(&mut self) -> f64 {
        self.0 = mix(self.0);
        exponential(self.0)
    }

    /// Mean 0 and standard deviation 1, never absurdly far.
    pub(crate) fn error(&mut self) -> f64 {
        (self.part() + self.part() - 1.0) * 6f64.sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_agree_with_those_of_the_system() {
        for step in -4000..4000 {
            let x = f64::from(step) * 0.017;
            assert!((atan(x) - x.atan()).abs() < 1e-15, "atan {x}");
            assert!((asin(x / 69.0) - (x / 69.0).asin()).abs() < 3e-14, "asin {x}");
        }
        assert!((raised(2.0, 10.0) - 1024.0).abs() < 1e-11 && (sin_deg(30.0) - 0.5).abs() < 1e-15);
        // found once: another machine must find the same
        assert_eq!([atan(0.7), asin(0.3)].map(f64::to_bits), [0x3fe3_8b11_2d7b_d4ad, 0x3fd3_8015_9e14_f6fe]);
    }

    #[test]
    fn draws_have_the_mean_and_the_spread_they_say() {
        let mut draws = Draws::new(7);
        let count = 100_000;
        let (mut part, mut wait, mut square) = (0.0, 0.0, 0.0);
        for _ in 0..count {
            part += draws.part();
            wait += draws.wait();
            square += draws.error().powi(2);
        }
        for (sum, expected) in [(part, 0.5), (wait, 1.0), (square, 1.0)] {
            assert!((sum / f64::from(count) - expected).abs() < 0.01);
        }
    }
}
