//! A cloud of chaff: it opens, shines when its strips are as long as half a wave, and sinks.

use super::angles::power_of_ten;
use std::f64::consts::{LOG10_E, PI};

/// What the strips of one puff send back together once none hides another, for the waves they are cut for. Assumed.
const PUFF_M2: f64 = 30.0;
/// The longest wave that has strips cut for it; longer ones pass between them. Assumed.
const LONGEST_WAVELENGTH_M: f64 = 0.12;
/// Once open. Assumed.
const RADIUS_M: f64 = 10.0;
/// It takes a few seconds to open.
const OPENING_S: f64 = 2.0;
/// The strips part with the turbulence of the air, along the beam. Assumed.
const SPREAD_MPS: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Puff {
    /// Mean: each pulse a few milliseconds later draws another echo, as strong as chance makes it.
    pub m2: f32,
    pub radius_m: f32,
    /// One standard deviation of the speeds inside, around that of the wind.
    pub spread_mps: f32,
}

/// `age_s` after it left the aircraft.
pub fn puff(age_s: f64, wavelength_m: f64) -> Puff {
    let power = |exponent: f64| f64::from(power_of_ten((exponent * LOG10_E) as f32));
    let radius_m = RADIUS_M * (1.0 - power(-age_s.max(0.0) / OPENING_S));
    let longer = (LONGEST_WAVELENGTH_M / wavelength_m).min(1.0);
    let strips_m2 = PUFF_M2 * longer * longer * longer * longer;
    // the strips of a dense cloud hide each other: it never sends back more than its own outline
    let outline_m2 = PI * radius_m * radius_m;
    let m2 = if outline_m2 > 0.0 { outline_m2 * (1.0 - power(-strips_m2 / outline_m2)) } else { 0.0 };
    Puff { m2: m2 as f32, radius_m: radius_m as f32, spread_mps: SPREAD_MPS }
}
