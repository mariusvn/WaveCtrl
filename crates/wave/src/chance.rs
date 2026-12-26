//! Chance that does not depend on the order of the calculation, and elementary functions that give the same bits on every machine: only
//! additions, products, divisions and square roots, which the processors all round alike. The functions of the system do not promise that.

/// The finaliser of splitmix64.
pub fn mix(word: u64) -> u64 {
    let word = word.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let word = (word ^ (word >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    word ^ (word >> 31)
}

/// One key for several words, such as (radar, turn, cell); their order counts.
pub fn key(words: &[u64]) -> u64 {
    words.iter().fold(0, |state, &word| mix(state ^ word))
}

/// In 0..1, neither end included.
pub fn uniform(key: u64) -> f64 {
    ((mix(key) >> 12) as f64 + 0.5) / (1u64 << 52) as f64
}

/// Mean 1: the power of an echo made of many parts.
pub fn exponential(key: u64) -> f64 {
    -ln(uniform(key))
}

/// Two independent draws of a bell curve, of mean 0 and standard deviation 1.
pub fn bell(key: u64) -> [f64; 2] {
    let radius = (2.0 * exponential(key)).sqrt();
    let (sine, cosine) = sin_cos(std::f64::consts::TAU * uniform(key ^ 0x5555_5555_5555_5555));
    [radius * cosine, radius * sine]
}

/// Complex noise of mean power 1, one sample for each cell from `first_cell` on. Each depends on the key and on its cell only, so that a short
/// row is a window on a long one. The key must come from `key` or `mix`.
#[inline(always)]
pub fn noise_row(key: u64, first_cell: u32, re: &mut [f32], im: &mut [f32]) {
    let halves = (key as u32, (key >> 32) as u32);
    for (index, (re, im)) in re.iter_mut().zip(im).enumerate() {
        let (first, second) = scramble(halves, first_cell.wrapping_add(index as u32));
        let radius = minus_ln_of_fraction(first).sqrt();
        let (cosine, sine) = direction(second);
        *re = radius * cosine;
        *im = radius * sine;
    }
}

/// 32 bits only: the vector instructions multiply no wider.
#[inline(always)]
fn scramble(key: (u32, u32), cell: u32) -> (u32, u32) {
    let mut first = cell.wrapping_mul(0x9E37_79B1) ^ key.0;
    first ^= first >> 15;
    first = first.wrapping_mul(0x2C1B_3C6D);
    first ^= first >> 12;
    first = first.wrapping_mul(0x297A_2D39);
    first ^= first >> 15;
    let mut second = (first ^ key.1).wrapping_mul(0x85EB_CA77);
    second ^= second >> 13;
    second = second.wrapping_mul(0xC2B2_AE3D);
    second ^= second >> 16;
    (first, second)
}

/// -ln(word / 2³²), within 3e-7 of the value or of 1.
#[inline(always)]
fn minus_ln_of_fraction(word: u32) -> f32 {
    // through a signed whole number, which all processors convert
    let fraction = ((word >> 1) as i32 as f32 + 0.5) * (1.0 / 2_147_483_648.0);
    let value = -ln_f32(fraction);
    if value > 0.0 { value } else { 0.0 }
}

/// Natural logarithm of a positive normal number, within 3e-7 of the value or of 1.
#[inline(always)]
pub fn ln_f32(value: f32) -> f32 {
    let bits = value.to_bits() as i32;
    // mantissa brought between the square roots of 1/2 and of 2
    let exponent = (bits - 0x3F35_04F3) >> 23;
    let x = f32::from_bits((bits - (exponent << 23)) as u32) - 1.0;
    // least squares over that interval
    let series = 0.114_490_83 * x - 0.187_792_08;
    let series = series * x + 0.206_738_35;
    let series = series * x - 0.248_981_2;
    let series = series * x + 0.332_989_55;
    let series = series * x - 0.500_014_5;
    let series = series * x + 1.000_004;
    series * x + exponent as f32 * std::f32::consts::LN_2
}

/// Cosine and sine of an angle drawn evenly over the circle: 29 bits for the place in a quarter, 3 for the quarter.
#[inline(always)]
fn direction(word: u32) -> (f32, f32) {
    let angle = (word as i32 >> 3) as f32 * (std::f32::consts::FRAC_PI_4 / 268_435_456.0);
    let square = angle * angle;
    let sine = angle * (1.0 + square * (-1.0 / 6.0 + square * (1.0 / 120.0 - square * (1.0 / 5040.0))));
    let cosine = 1.0 + square * (-0.5 + square * (1.0 / 24.0 + square * (-1.0 / 720.0 + square * (1.0 / 40320.0))));
    let is_swapped = word & 1 != 0;
    let (x, y) = if is_swapped { (sine, cosine) } else { (cosine, sine) };
    (f32::from_bits(x.to_bits() ^ ((word & 2) << 30)), f32::from_bits(y.to_bits() ^ ((word & 4) << 29)))
}

/// eˣ for x up to 80, within 3e-7 of the value; zero under -80.
#[inline(always)]
pub fn exp_f32(x: f32) -> f32 {
    let clamped = if x > 80.0 { 80.0 } else { x };
    let clamped = if clamped > -80.0 { clamped } else { -80.0 };
    // so large that nothing is left under the unit: the whole number stands in the last bits
    const TO_WHOLE: f32 = 12_582_912.0;
    let shifted = clamped * std::f32::consts::LOG2_E + TO_WHOLE;
    let whole = shifted - TO_WHOLE;
    let rest = (clamped - whole * 0.693_359_4) + whole * 2.121_944_4e-4;
    let series = 1.0 + rest * (1.0 + rest * (0.5 + rest * (1.0 / 6.0 + rest * (1.0 / 24.0 + rest * (1.0 / 120.0 + rest * (1.0 / 720.0))))));
    let power = series * f32::from_bits((shifted.to_bits().wrapping_sub(TO_WHOLE.to_bits()).wrapping_add(127)) << 23);
    if x > -80.0 { power } else { 0.0 }
}

/// Cosine and sine of an angle in turns, which may be large: what is lost is the whole turns.
#[inline(always)]
pub fn turn_f32(turns: f64) -> (f32, f32) {
    let rest = (turns - (if turns < 0.0 { turns - 0.5 } else { turns + 0.5 }) as i64 as f64) as f32;
    // sine and cosine of half the angle, at most a quarter turn, then doubled
    let half = rest * std::f32::consts::PI;
    let square = half * half;
    let sine = half
        * (1.0
            + square
                * (-1.0 / 6.0 + square * (1.0 / 120.0 + square * (-1.0 / 5040.0 + square * (1.0 / 362_880.0 - square / 39_916_800.0)))));
    let cosine = 1.0
        + square
            * (-0.5
                + square
                    * (1.0 / 24.0
                        + square * (-1.0 / 720.0 + square * (1.0 / 40_320.0 + square * (-1.0 / 3_628_800.0 + square / 479_001_600.0)))));
    (cosine * cosine - sine * sine, 2.0 * sine * cosine)
}

/// 1/ln 2 and ln 2 in two parts, the first with zeros enough at its end for an exact product by an exponent.
const LN_2_HIGH: f64 = 6.931_471_803_691_238e-1;
const LN_2_LOW: f64 = 1.908_214_929_270_587_7e-10;

/// 1 / (first + step × index): the shares of the terms of a series, worked out beforehand as a division is slow.
const fn shares<const COUNT: usize>(first: usize, step: usize) -> [f64; COUNT] {
    let mut shares = [0.0; COUNT];
    let mut index = 0;
    while index < COUNT {
        shares[index] = 1.0 / (first + step * index) as f64;
        index += 1;
    }
    shares
}

/// Each term of the sine and of the cosine against the one before: 1 / (n (n + 1)).
const fn shares_of_pairs<const COUNT: usize>(first: usize) -> [f64; COUNT] {
    let mut shares = [0.0; COUNT];
    let mut index = 0;
    while index < COUNT {
        let order = first + 2 * index;
        shares[index] = 1.0 / (order * (order + 1)) as f64;
        index += 1;
    }
    shares
}

const SHARES_OF_EXP: [f64; 13] = shares(1, 1);
const SHARES_OF_LN: [f64; 11] = shares(3, 2);
const SHARES_OF_SINE: [f64; 8] = shares_of_pairs(2);
const SHARES_OF_COSINE: [f64; 9] = shares_of_pairs(1);

/// eˣ, within 2 units of the last place.
pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 709.0 {
        return f64::INFINITY;
    }
    if x < -708.0 {
        return 0.0;
    }
    let steps = x * std::f64::consts::LOG2_E;
    let whole = (if steps < 0.0 { steps - 0.5 } else { steps + 0.5 }) as i64;
    let rest = (x - whole as f64 * LN_2_HIGH) - whole as f64 * LN_2_LOW;
    let series = SHARES_OF_EXP.iter().rev().fold(1.0, |sum, share| 1.0 + sum * rest * share);
    series * f64::from_bits(((whole + 1023) as u64) << 52)
}

/// The bits of `exp`, for several numbers between -700 and 700 at once.
#[inline(always)]
pub fn exp_of_each<const COUNT: usize>(x: [f64; COUNT]) -> [f64; COUNT] {
    // so large that nothing is left under the unit: the whole number stands in the last bits
    const TO_WHOLE: f64 = 6_755_399_441_055_744.0;
    let whole = x.map(|x| {
        let steps = x * std::f64::consts::LOG2_E;
        (if steps < 0.0 { steps - 0.5 } else { steps + 0.5 }).trunc()
    });
    let rest: [f64; COUNT] = std::array::from_fn(|lane| (x[lane] - whole[lane] * LN_2_HIGH) - whole[lane] * LN_2_LOW);
    let mut series = [1.0; COUNT];
    for share in SHARES_OF_EXP.iter().rev() {
        for lane in 0..COUNT {
            series[lane] = 1.0 + series[lane] * rest[lane] * share;
        }
    }
    let power = whole.map(|whole| f64::from_bits(((whole + TO_WHOLE).to_bits().wrapping_sub(TO_WHOLE.to_bits()).wrapping_add(1023)) << 52));
    std::array::from_fn(|lane| series[lane] * power[lane])
}

/// Natural logarithm, within 2 units of the last place; minus infinity at zero.
pub fn ln(value: f64) -> f64 {
    if value.is_nan() || value < 0.0 {
        return f64::NAN;
    }
    if value < f64::MIN_POSITIVE {
        return if value == 0.0 { f64::NEG_INFINITY } else { ln(value * (1u64 << 54) as f64) - 54.0 * std::f64::consts::LN_2 };
    }
    if value == f64::INFINITY {
        return value;
    }
    let bits = value.to_bits() as i64;
    let root_of_half = std::f64::consts::FRAC_1_SQRT_2.to_bits() as i64;
    let exponent = (bits - root_of_half) >> 52;
    let mantissa = f64::from_bits((bits - (exponent << 52)) as u64);
    let ratio = (mantissa - 1.0) / (mantissa + 1.0);
    let square = ratio * ratio;
    let series = SHARES_OF_LN.iter().rev().fold(0.0, |sum, share| (sum + share) * square);
    let exponent = exponent as f64;
    exponent * LN_2_HIGH + (2.0 * ratio + (2.0 * ratio * series + exponent * LN_2_LOW))
}

/// Sine and cosine of an angle in radians, within 1e-15 while it stays under a million.
pub fn sin_cos(angle: f64) -> (f64, f64) {
    let steps = angle * std::f64::consts::FRAC_2_PI;
    let quarters = (if steps < 0.0 { steps - 0.5 } else { steps + 0.5 }) as i64;
    let rest = (angle - quarters as f64 * 1.570_796_326_734_125_6) - quarters as f64 * 6.077_100_506_506_192e-11;
    let square = rest * rest;
    let sine = rest * SHARES_OF_SINE.iter().rev().fold(1.0, |sum, share| 1.0 - sum * square * share);
    let cosine = SHARES_OF_COSINE.iter().rev().fold(1.0, |sum, share| 1.0 - sum * square * share);
    match quarters & 3 {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_exponentials_at_once_have_the_bits_of_each() {
        for index in 0..100_000 {
            let x = std::array::from_fn(|lane| {
                let part = uniform(key(&[index, lane as u64])) * 2.0 - 1.0;
                [part, 20.0 * part, 700.0 * part, -0.0][(index % 4) as usize]
            });
            assert_eq!(exp_of_each::<8>(x).map(f64::to_bits), x.map(|x| exp(x).to_bits()), "{x:?}");
        }
    }

    #[test]
    fn the_functions_agree_with_those_of_the_system() {
        for step in 1..20_000 {
            let x = (step as f64 - 10_000.3) * 0.0371;
            assert!((exp(x) / x.exp() - 1.0).abs() < 1e-15 * 4.0, "exp {x}");
            let positive = x.abs() * 1e-3 * ((step % 1000) as f64 * 0.5).exp2();
            assert!((ln(positive) - positive.ln()).abs() <= 5e-16 * positive.ln().abs().max(1.0), "ln {positive}");
            let (sine, cosine) = sin_cos(x * 11.0);
            assert!((sine - (x * 11.0).sin()).abs() < 1e-14 && (cosine - (x * 11.0).cos()).abs() < 1e-14, "sin {x}");
            let short = x as f32 * 0.2;
            assert!(
                (exp_f32(short) as f64 / (short as f64).exp() - 1.0).abs() < 4e-7 || short < -80.0 || short > 80.0,
                "short exp {short}"
            );
            assert!(
                (ln_f32(positive as f32) as f64 - (positive as f32 as f64).ln()).abs() < 4e-7 * positive.ln().abs().max(1.0)
                    || positive > 1e38
                    || positive < 1e-37
            );
            let (cosine, sine) = turn_f32(x);
            let angle = std::f64::consts::TAU * x;
            assert!((cosine as f64 - angle.cos()).abs() < 5e-7 && (sine as f64 - angle.sin()).abs() < 5e-7, "turn {x}");
        }
        assert_eq!((exp(0.0), ln(1.0), exp(-1e9), exp(1e9), ln(0.0)), (1.0, 0.0, 0.0, f64::INFINITY, f64::NEG_INFINITY));
        assert_eq!((exp_f32(0.0), exp_f32(-100.0), sin_cos(0.0)), (1.0, 0.0, (0.0, 1.0)));
    }

    /// Values written down once: another machine must find the same.
    #[test]
    fn the_bits_never_change() {
        let (mut re, mut im) = ([0f32; 64], [0f32; 64]);
        noise_row(key(&[1, 2, 3]), 40, &mut re, &mut im);
        let of_rows = re.iter().chain(&im).fold(0, |state, value| mix(state ^ value.to_bits() as u64));
        let of_functions = (0..5000).fold(0, |state, step| {
            let x = (step as f64 - 2500.0) * 0.0137;
            let (sine, cosine) = sin_cos(x);
            let (turned, other) = turn_f32(x);
            let short = [exp_f32(x as f32), ln_f32(x.abs() as f32 + 0.1), turned, other].map(|value| value.to_bits() as u64);
            [exp(x).to_bits(), ln(x.abs() + 0.1).to_bits(), sine.to_bits(), cosine.to_bits(), key(&short)]
                .iter()
                .fold(state, |state, word| mix(state ^ word))
        });
        assert_eq!((of_rows, of_functions), (0x1d24_527c_a36b_50c4, 0xf942_421c_b866_ea73), "{of_rows:#x}, {of_functions:#x}");
    }

    #[test]
    fn noise_has_the_mean_the_spread_and_the_tails_of_a_bell() {
        const CELLS: usize = 1000;
        let (mut sums, mut above) = ([0f64; 5], 0);
        let rows = 10_000;
        let mut before = ([0f32; CELLS], [0f32; CELLS]);
        for row in 0..rows {
            let (mut re, mut im) = ([0f32; CELLS], [0f32; CELLS]);
            noise_row(key(&[7, row]), 100, &mut re, &mut im);
            for cell in 0..CELLS {
                let power = (re[cell] * re[cell] + im[cell] * im[cell]) as f64;
                let next = if cell > 0 { re[cell] * re[cell - 1] + im[cell] * im[cell - 1] } else { 0.0 };
                let in_turn = re[cell] * before.0[cell] + im[cell] * before.1[cell];
                for (sum, value) in sums.iter_mut().zip([re[cell] as f64, power, power * power, next as f64, in_turn as f64]) {
                    *sum += value;
                }
                above += usize::from(power > 10.0);
            }
            before = (re, im);
        }
        let [mean, power, square, next, in_turn] = sums.map(|sum| sum / (rows as usize * CELLS) as f64);
        assert!(mean.abs() < 1e-3 && (power - 1.0).abs() < 2e-3 && (square - 2.0).abs() < 1e-2, "{mean} {power} {square}");
        assert!(next.abs() < 1.5e-3 && in_turn.abs() < 1.5e-3, "{next} {in_turn}");
        let expected = 1e7 * (-10f64).exp();
        assert!((above as f64 / expected - 1.0).abs() < 0.15, "{above} for {expected}");
    }

    #[test]
    fn a_short_row_is_a_window_on_a_long_one() {
        let (mut long, mut short) = (([0f32; 200], [0f32; 200]), ([0f32; 17], [0f32; 17]));
        noise_row(key(&[5]), 1000, &mut long.0, &mut long.1);
        noise_row(key(&[5]), 1093, &mut short.0, &mut short.1);
        assert_eq!((&long.0[93..110], &long.1[93..110]), (&short.0[..], &short.1[..]));
    }

    #[test]
    fn single_draws_have_their_laws() {
        let count = 200_000u64;
        let mean = |draw: &dyn Fn(u64) -> f64| (0..count).map(|index| draw(key(&[9, index]))).sum::<f64>() / count as f64;
        assert!((mean(&uniform) - 0.5).abs() < 3e-3 && (mean(&exponential) - 1.0).abs() < 1e-2);
        assert!(mean(&|key| bell(key)[0]).abs() < 1e-2 && (mean(&|key| bell(key)[1].powi(2)) - 1.0).abs() < 2e-2);
        assert!((mean(&|key| bell(key)[0].powi(4)) - 3.0).abs() < 0.1 && mean(&|key| bell(key)[0] * bell(key)[1]).abs() < 1e-2);
    }
}
