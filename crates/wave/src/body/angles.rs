//! Angles, powers and hashes with nothing but additions, products, quotients and square roots: the same bits on every machine.

use std::f32::consts::{LN_2, LOG2_10, PI};

/// Mixes all the bits of a number.
pub fn hash(number: u64) -> u64 {
    let mixed = (number ^ (number >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

/// From 0 to 1, excluded.
pub fn unit_of(hash: u64) -> f32 {
    (hash >> 40) as f32 / (1u32 << 24) as f32
}

/// What is left of an angle in turns once whole turns are gone: from -0.5 to 0.5.
#[inline(always)]
pub fn turn_part(turns: f32) -> f32 {
    // `floor` and `round` are calls on processors of 2003, a conversion is not
    let nearest = (turns + if turns < 0.0 { -0.5 } else { 0.5 }) as i32 as f32;
    turns - nearest
}

/// Of an angle in turns, from -0.5 to 0.5. Within 4e-6.
#[inline(always)]
pub fn sin_cos(turns: f32) -> (f32, f32) {
    // half the angle lies within a quarter of a turn, where both series are short
    let half = turns * PI;
    let square = half * half;
    let sine = half * (1.0 + square * (-0.166_666_67 + square * (0.008_333_331 + square * (-0.000_198_408 + square * (2.752_4e-6 - square * 2.39e-8)))));
    let cosine = 1.0 + square * (-0.5 + square * (0.041_666_66 + square * (-0.001_388_887 + square * (2.480_1e-5 - square * 2.72e-7))));
    (2.0 * sine * cosine, 1.0 - 2.0 * sine * sine)
}

/// Sine and cosine, exact to the twelfth digit.
pub fn sin_cos_deg(degrees: f64) -> (f64, f64) {
    let quarters = (degrees / 90.0).round();
    let angle = (degrees - quarters * 90.0) * (std::f64::consts::PI / 180.0);
    let square = angle * angle;
    let series = |terms: [f64; 8]| terms.iter().rev().fold(0.0, |sum, term| 1.0 - sum * square * term);
    let sine = angle * series([1.0 / 6.0, 1.0 / 20.0, 1.0 / 42.0, 1.0 / 72.0, 1.0 / 110.0, 1.0 / 156.0, 1.0 / 210.0, 1.0 / 272.0]);
    let cosine = series([1.0 / 2.0, 1.0 / 12.0, 1.0 / 30.0, 1.0 / 56.0, 1.0 / 90.0, 1.0 / 132.0, 1.0 / 182.0, 1.0 / 240.0]);
    match (quarters as i64).rem_euclid(4) {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    }
}

/// The angle whose sine and cosine are proportional to these, over half a turn: 0 for `x` alone, 1 for `-x`. `y` is not negative.
pub fn half_turn_part(y: f32, x: f32) -> f32 {
    let (smaller, larger) = if y < x.abs() { (y, x.abs()) } else { (x.abs(), y) };
    if larger == 0.0 {
        return 0.0;
    }
    let ratio = smaller / larger;
    let square = ratio * ratio;
    // within a thousandth of a degree
    let series = -0.333_314_53 + square * (0.199_935_51 + square * (-0.142_089 + square * (0.106_562_64 + square * (-0.075_289_64 + square * (0.042_909_61 + square * (-0.016_165_74 + square * 0.002_866_226))))));
    let angle = (ratio + ratio * square * series) / PI;
    let from_x = if y < x.abs() { angle } else { 0.5 - angle };
    if x < 0.0 { 1.0 - from_x } else { from_x }
}

/// The angle under the horizontal of a line that goes `level` forward and `up` upward, over half a turn: from -0.5 to 0.5.
pub fn signed_half_turn_part(level: f32, up: f32) -> f32 {
    let angle = half_turn_part(up.abs(), level);
    if up > 0.0 { -angle } else { angle }
}

/// Within a ten-thousandth.
#[inline(always)]
pub fn power_of_ten(exponent: f32) -> f32 {
    power_of_two(exponent * LOG2_10)
}

#[inline(always)]
fn power_of_two(exponent: f32) -> f32 {
    let exponent = exponent.clamp(-120.0, 120.0);
    let whole = (exponent + if exponent < 0.0 { -0.5 } else { 0.5 }) as i32;
    let rest = exponent - whole as f32;
    let series = 1.0 + rest * (LN_2 + rest * (0.240_226_5 + rest * (0.055_504_1 + rest * (0.009_618_1 + rest * 0.001_333_4))));
    series * f32::from_bits(((whole + 127) as u32) << 23)
}

/// Of a positive number.
pub fn log2(number: f32) -> f32 {
    let bits = number.to_bits();
    let whole = (bits >> 23) as i32 - 127;
    let mantissa = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    // around 1.41, where the series is shortest
    let (whole, mantissa) = if mantissa > std::f32::consts::SQRT_2 { (whole + 1, mantissa / 2.0) } else { (whole, mantissa) };
    let ratio = (mantissa - 1.0) / (mantissa + 1.0);
    let square = ratio * ratio;
    whole as f32 + ratio * (2.885_39 + square * (0.961_796_7 + square * (0.577_078 + square * 0.412_198_6)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_agree_with_the_mathematical_library() {
        for step in -5000..=5000 {
            let part = f64::from(step) / 5000.0;
            let turns = turn_part((part * 40.0) as f32);
            assert!((-0.5..=0.5).contains(&turns));
            let ((sine, cosine), exact) = (sin_cos(turns), f64::from(turns) * std::f64::consts::TAU);
            assert!((f64::from(sine) - exact.sin()).abs() < 4e-6 && (f64::from(cosine) - exact.cos()).abs() < 4e-6, "{turns}");
            let (sine, cosine) = sin_cos_deg(part * 720.0);
            let exact = (part * 720.0).to_radians();
            assert!((sine - exact.sin()).abs() < 1e-12 && (cosine - exact.cos()).abs() < 1e-12, "{part}");
            let angle = (part + 1.0) * std::f64::consts::FRAC_PI_2;
            assert!((f64::from(half_turn_part(angle.sin().abs() as f32, angle.cos() as f32)) - angle / std::f64::consts::PI).abs() < 1e-5, "{angle}");
            assert!((f64::from(power_of_ten((part * 6.0) as f32)) / 10f64.powf(part * 6.0) - 1.0).abs() < 1e-4, "{part}");
        }
        for number in [0.02f32, 0.5, 1.0, 1.4, 1.5, 7.3, 1e5] {
            assert!((log2(number) - number.log2()).abs() < 1e-4, "{number}");
        }
        let mut key = 0;
        for step in 0..2000 {
            let part = step as f32 / 100.0 - 10.0;
            let (sine, cosine) = sin_cos(turn_part(part));
            let (sine_deg, cosine_deg) = sin_cos_deg(f64::from(part) * 100.0);
            for bits in [sine, cosine, half_turn_part(part.abs(), sine), power_of_ten(part / 3.0), log2(part + 10.5)].map(|value| u64::from(value.to_bits())).into_iter().chain([sine_deg.to_bits(), cosine_deg.to_bits()]) {
                key = hash(key ^ bits);
            }
        }
        // the same bits, whatever the machine and the way it was built
        assert_eq!(key, 0xcb976677dfa550a0, "{key:#x}");
        assert_eq!((signed_half_turn_part(0.0, 1.0), signed_half_turn_part(1.0, 0.0), signed_half_turn_part(0.0, -1.0)), (-0.5, 0.0, 0.5));
    }
}
