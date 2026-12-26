//! Elementary functions made of additions, products and divisions alone: the system's own differ by a bit from one machine to another, and a
//! bit may decide a detection. Good to about 1e-15.

const LN_2_HIGH: f64 = 6.931_471_803_691_238e-1;
const LN_2_LOW: f64 = 1.908_214_929_270_587_7e-10;
const HALF_PI_HIGH: f64 = 1.570_796_326_734_125_6;
const HALF_PI_LOW: f64 = 6.077_100_506_506_192e-11;
const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;
const DB_OF_LN: f64 = 10.0 / std::f64::consts::LN_10;

pub(crate) fn exp(x: f64) -> f64 {
    if x < -700.0 {
        return 0.0;
    }
    let x = x.min(700.0);
    let halvings = (x / std::f64::consts::LN_2).round();
    let rest = (x - halvings * LN_2_HIGH) - halvings * LN_2_LOW;
    let mut sum = 1.0;
    for term in (1..=14).rev() {
        sum = 1.0 + rest / f64::from(term) * sum;
    }
    sum * f64::from_bits(((halvings as i64 + 1023) as u64) << 52)
}

/// Of a positive number that is not absurdly small.
pub(crate) fn ln(x: f64) -> f64 {
    let bits = x.max(f64::MIN_POSITIVE).to_bits();
    let mut doublings = (bits >> 52) as i64 - 1023;
    let mut part = f64::from_bits((bits & ((1 << 52) - 1)) | (1023 << 52));
    if part > std::f64::consts::SQRT_2 {
        part *= 0.5;
        doublings += 1;
    }
    let s = (part - 1.0) / (part + 1.0);
    let square = s * s;
    let mut sum = 0.0;
    for term in (0..=11).rev() {
        sum = sum * square + 1.0 / f64::from(2 * term + 1);
    }
    let doublings = doublings as f64;
    doublings * LN_2_HIGH + (2.0 * s * sum + doublings * LN_2_LOW)
}

/// Sine and cosine of an angle of a few turns at most.
pub(crate) fn sin_cos(radians: f64) -> (f64, f64) {
    let quarters = (radians / HALF_PI).round();
    let rest = (radians - quarters * HALF_PI_HIGH) - quarters * HALF_PI_LOW;
    let square = rest * rest;
    let (mut sine, mut cosine) = (1.0, 1.0);
    for term in (1..=9).rev() {
        let double = f64::from(2 * term);
        sine = 1.0 - square / (double * (double + 1.0)) * sine;
        cosine = 1.0 - square / (double * (double - 1.0)) * cosine;
    }
    sine *= rest;
    match (quarters as i64).rem_euclid(4) {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    }
}

pub(crate) fn atan(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return HALF_PI.copysign(x) - atan(1.0 / x);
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
    if x.abs() == 1.0 { HALF_PI.copysign(x) } else { atan(x / (1.0 - x * x).sqrt()) }
}

pub(crate) fn sin_deg(degrees: f64) -> f64 {
    sin_cos(degrees.to_radians()).0
}

/// Decibels of a ratio of powers.
pub(crate) fn db(ratio: f64) -> f64 {
    DB_OF_LN * ln(ratio.max(1e-30))
}

/// Ratio of powers of decibels.
pub(crate) fn power(db: f64) -> f64 {
    exp(db / DB_OF_LN)
}

/// A power of a positive number.
pub(crate) fn raised(base: f64, exponent: f64) -> f64 {
    exp(exponent * ln(base))
}

/// The finaliser of splitmix64.
pub(crate) fn mix(word: u64) -> u64 {
    let word = word.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let word = (word ^ (word >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    word ^ (word >> 31)
}

/// One key of several numbers.
pub(crate) fn key_of(words: &[u64]) -> u64 {
    words.iter().fold(0, |state, word| mix(state ^ word))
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
        part_of(self.0)
    }

    /// Of mean 1, as the time to wait for what comes at random.
    pub(crate) fn wait(&mut self) -> f64 {
        -ln(self.part())
    }

    /// Mean 0 and standard deviation 1, never absurdly far.
    pub(crate) fn error(&mut self) -> f64 {
        (self.part() + self.part() - 1.0) * 6f64.sqrt()
    }
}

pub(crate) fn part_of(word: u64) -> f64 {
    ((word >> 12) as f64 + 0.5) / (1u64 << 52) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_agree_with_those_of_the_system() {
        for step in -4000..4000 {
            let x = f64::from(step) * 0.017;
            assert!((exp(x) / x.exp() - 1.0).abs() < 4e-15, "exp {x}");
            assert!((atan(x) - x.atan()).abs() < 1e-15, "atan {x}");
            let (sine, cosine) = sin_cos(x);
            assert!((sine - x.sin()).abs() < 1e-14 && (cosine - x.cos()).abs() < 1e-14, "sin_cos {x}");
            let positive = x.exp();
            assert!((ln(positive) - x).abs() < 2e-14, "ln {positive}");
            assert!((asin(x / 69.0) - (x / 69.0).asin()).abs() < 3e-14, "asin {x}");
        }
        assert_eq!((exp(0.0), ln(1.0), exp(-1e4)), (1.0, 0.0, 0.0));
        assert!((db(100.0) - 20.0).abs() < 1e-13 && (power(-30.0) - 1e-3).abs() < 1e-17 && (raised(2.0, 10.0) - 1024.0).abs() < 1e-11);
    }

    #[test]
    fn they_are_the_same_bits_everywhere() {
        // found once; another machine must find them again
        let bits = [exp(1.234_567), ln(9.876_543), sin_cos(2.5).0, sin_cos(2.5).1, atan(0.7)].map(f64::to_bits);
        assert_eq!(bits, [0x400b_7ec0_328d_9ebd, 0x4002_5240_be72_2a8f, 0x3fe3_26af_0dcf_cab0, 0xbfe9_a2f7_ef85_8b7d, 0x3fe3_8b11_2d7b_d4ad], "{bits:x?}");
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
