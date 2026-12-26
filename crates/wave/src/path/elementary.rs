//! Elementary functions in plain operations, hence the same bits on every machine. Right to about 1e-11, which is far more than a path
//! needs.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, LN_2, LN_10};

/// Of a positive, normal number.
#[inline]
pub fn ln(x: f64) -> f64 {
    let bits = x.to_bits();
    let mut exponent = ((bits >> 52) & 0x7FF) as i64 - 1023;
    let mut mantissa = f64::from_bits(bits & 0x000F_FFFF_FFFF_FFFF | 0x3FF0_0000_0000_0000);
    if mantissa > std::f64::consts::SQRT_2 {
        mantissa *= 0.5;
        exponent += 1;
    }
    let s = (mantissa - 1.0) / (mantissa + 1.0);
    let t = s * s;
    let series = 1.0 + t * (1.0 / 3.0 + t * (1.0 / 5.0 + t * (1.0 / 7.0 + t * (1.0 / 9.0 + t * (1.0 / 11.0 + t * (1.0 / 13.0 + t / 15.0))))));
    2.0 * s * series + exponent as f64 * LN_2
}

#[inline]
pub fn exp(x: f64) -> f64 {
    let x = x.clamp(-700.0, 700.0);
    let turns = nearest(x / LN_2);
    let r = x - turns as f64 * LN_2;
    let mut sum = 1.0;
    let mut order = 11.0;
    while order > 0.0 {
        sum = 1.0 + sum * r / order;
        order -= 1.0;
    }
    sum * f64::from_bits(((turns + 1023) as u64) << 52)
}

#[inline]
pub fn log10(x: f64) -> f64 {
    ln(x) / LN_10
}

/// Decibels of a ratio of amplitudes.
#[inline]
pub fn amplitude_db(ratio: f64) -> f64 {
    20.0 * log10(ratio.max(1e-15))
}

/// Ratio of amplitudes of decibels.
#[inline]
pub fn amplitude(db: f64) -> f64 {
    if db == 0.0 { 1.0 } else { exp(db * (LN_10 / 20.0)) }
}

#[inline]
pub fn power(x: f64, exponent: f64) -> f64 {
    exp(ln(x) * exponent)
}

#[inline]
fn nearest(x: f64) -> i64 {
    (x + if x < 0.0 { -0.5 } else { 0.5 }) as i64
}

#[inline]
pub fn sin_cos(x: f64) -> (f64, f64) {
    let quarter = nearest(x / FRAC_PI_2);
    // π/2 in two parts: the angles of a long path are thousands of turns
    let r = (x - quarter as f64 * 1.570_796_326_734_125_6) - quarter as f64 * 6.077_100_506_506_192e-11;
    let t = r * r;
    let sine = r * (1.0 - t / 6.0 * (1.0 - t / 20.0 * (1.0 - t / 42.0 * (1.0 - t / 72.0 * (1.0 - t / 110.0 * (1.0 - t / 156.0))))));
    let cosine = 1.0 - t / 2.0 * (1.0 - t / 12.0 * (1.0 - t / 30.0 * (1.0 - t / 56.0 * (1.0 - t / 90.0 * (1.0 - t / 132.0 * (1.0 - t / 182.0))))));
    match quarter & 3 {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    }
}

/// Of a slope, in degrees.
#[inline]
pub fn elevation_deg(slope: f64) -> f64 {
    let size = slope.abs();
    let (turned, base) = if size > 2.414_213_562_373_095 {
        (-1.0 / size, FRAC_PI_2)
    } else if size > 0.414_213_562_373_095_1 {
        ((size - 1.0) / (size + 1.0), FRAC_PI_4)
    } else {
        (size, 0.0)
    };
    let t = turned * turned;
    let mut sum = 0.0;
    let mut order = 27.0;
    while order > 0.0 {
        sum = 1.0 / order - t * sum;
        order -= 2.0;
    }
    let angle = (base + turned * sum).to_degrees();
    if slope < 0.0 { -angle } else { angle }
}

/// exp(-x) I0(x), the modified Bessel function (Abramowitz and Stegun, 9.8.1 and 9.8.2).
#[inline]
pub fn scaled_bessel_i0(x: f64) -> f64 {
    if x < 3.75 {
        let t = (x / 3.75) * (x / 3.75);
        let series = 1.0 + t * (3.5156229 + t * (3.0899424 + t * (1.2067492 + t * (0.2659732 + t * (0.0360768 + t * 0.0045813)))));
        return exp(-x) * series;
    }
    let t = 3.75 / x;
    let high = -0.00157565 + t * (0.00916281 + t * (-0.02057706 + t * (0.02635537 + t * (-0.01647633 + t * 0.00392377))));
    (0.39894228 + t * (0.01328592 + t * (0.00225319 + t * high))) / x.sqrt()
}

/// From 0 at `low` to 1 at `high`, without a corner.
#[inline]
pub fn smooth_step(x: f64, low: f64, high: f64) -> f64 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_agree_with_the_library_of_the_system() {
        for step in 1..4000 {
            let x = step as f64 * 0.37;
            assert!((ln(x) - x.ln()).abs() < 1e-11 && (ln(1.0 / x) + x.ln()).abs() < 1e-11, "{x}");
            let (sine, cosine) = sin_cos(x * 11.0);
            assert!((sine - (x * 11.0).sin()).abs() < 1e-9 && (cosine - (x * 11.0).cos()).abs() < 1e-9, "{x}");
            let (sine, cosine) = sin_cos(-x);
            assert!((sine + x.sin()).abs() < 1e-10 && (cosine - x.cos()).abs() < 1e-10, "{x}");
            let small = x / 50.0 - 12.0;
            assert!((exp(small) / small.exp() - 1.0).abs() < 1e-11, "{small}");
            assert!((elevation_deg(small) - small.atan().to_degrees()).abs() < 1e-9, "{small}");
        }
        assert!((power(3.7, 1.425) - 3.7f64.powf(1.425)).abs() < 1e-10);
        assert!((amplitude_db(0.5) + 6.0206).abs() < 1e-4 && (amplitude(-6.0206) - 0.5).abs() < 1e-6);
        // I0(1) = 1.2660659, I0(10) = 2815.7167
        assert!((scaled_bessel_i0(1.0) * 1f64.exp() - 1.2660659).abs() < 1e-6);
        assert!((scaled_bessel_i0(10.0) * 10f64.exp() / 2815.7167 - 1.0).abs() < 1e-6);
    }
}
