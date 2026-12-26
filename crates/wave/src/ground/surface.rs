//! How much a square metre of land or sea sends back, and how unevenly.

use crate::chance::{exp, ln};
use crate::elementary::{raised, sin_deg};
use crate::radar::Polarisation;
use crate::to_db;
use std::sync::OnceLock;

/// Mean strengths of rural land in decibels, propagation over it included, under which stand these shares of the sites. Measured from the
/// ground by Lincoln Laboratory on 36 sites, read point by point on their figure "Mean ground clutter strength vs. frequency"
/// (Introduction to Radar Systems, lecture 7). Forest and relief are among the strong ones, open plains among the weak ones: at metric
/// waves the two are 45 dB apart.
const SHARES: [f64; 5] = [0.10, 0.25, 0.50, 0.75, 0.90];
const BANDS: [(f64, [f64; 5]); 5] = [
    (165.0, [-56.3, -44.1, -28.3, -18.8, -10.9]),
    (435.0, [-44.7, -35.6, -28.2, -18.4, -13.7]),
    (1230.0, [-37.5, -31.4, -27.9, -22.2, -19.3]),
    (3240.0, [-36.8, -34.7, -30.9, -26.6, -21.4]),
    (9200.0, [-35.2, -32.5, -28.8, -26.0, -21.9]),
];
/// Share of the sites that are weaker than land without relief seen at this grazing angle: from the curve of the mean against the angle, in
/// X band, of "Radars for the Detection and Tracking of Cruise Missiles" (Lincoln Laboratory Journal 12-2, figure 5).
const SHARE_BY_GRAZING_DEG: [(f64, f64); 9] = [(0.1, 0.13), (0.4, 0.27), (0.65, 0.33), (1.0, 0.45), (1.8, 0.63), (2.5, 0.77), (3.5, 0.83), (5.5, 0.88), (7.5, 0.90)];
/// Beyond, the strength follows the sine of the angle.
const STEEPEST_MEASURED_DEG: f64 = 7.5;
/// How far a slope brings land from the plain to the mountain: assumed, for heights every 500 to 800 m.
const RELIEF_BY_SLOPE_DEG: [(f64, f64); 4] = [(1.0, 0.0), (2.0, 0.6), (5.0, 0.85), (10.0, 1.0)];
const SHARE_OF_MOUNTAINS: f64 = 0.90;

/// Exponent of the texture: 1 is that of many equal echoes, more is a few strong points in a dark ground. From the means and the medians of the
/// same figure 5; under 1.5 degrees its medians are upper bounds, so the true ones may be larger.
const SPREAD_BY_GRAZING_DEG: [(f64, f64); 6] = [(1.4, 3.15), (1.9, 2.85), (4.5, 2.5), (5.5, 2.1), (6.5, 1.6), (7.5, 1.25)];
/// Relief shows its slopes full face: assumed.
const SPREAD_OF_MOUNTAINS: f64 = 1.8;
/// The larger the patch, the more it holds of everything. Loss for ten times the area, around that of the measurement: assumed.
const SPREAD_LOST_BY_DECADE: f64 = 0.6;
const MEASURED_AREA_DB: f64 = 50.0;
pub(super) const WIDEST_SPREAD: f64 = 4.0;
const SPREAD_OF_SEA: f64 = 1.2;

fn between(knots: &[(f64, f64)], x: f64) -> f64 {
    let after = knots.partition_point(|knot| knot.0 <= x);
    if after == 0 {
        return knots[0].1;
    }
    let Some(&(to_x, to_y)) = knots.get(after) else {
        return knots[knots.len() - 1].1;
    };
    let (from_x, from_y) = knots[after - 1];
    from_y + (to_y - from_y) * (x - from_x) / (to_x - from_x)
}

/// Land at one frequency.
#[derive(Clone, Debug)]
pub(super) struct Land {
    by_share: [(f64, f64); 5],
}

impl Land {
    pub(super) fn new(frequency_mhz: f64) -> Land {
        // straight lines against the logarithm of the frequency
        let place = ln(frequency_mhz);
        let by_share = std::array::from_fn(|index| {
            let knots = BANDS.map(|(band_mhz, strengths_db)| (ln(band_mhz), strengths_db[index]));
            (SHARES[index], between(&knots, place))
        });
        Land { by_share }
    }

    pub(super) fn relief(slope_deg: f64) -> f64 {
        between(&RELIEF_BY_SLOPE_DEG, slope_deg)
    }

    /// Mean strength of a square metre.
    pub(super) fn strength_db(&self, relief: f64, grazing_deg: f64) -> f64 {
        let plain = between(&SHARE_BY_GRAZING_DEG, grazing_deg);
        let share = plain + (SHARE_OF_MOUNTAINS - plain) * relief;
        let steeper_db = if grazing_deg > STEEPEST_MEASURED_DEG { to_db(sin_deg(grazing_deg.min(90.0)) / sin_deg(STEEPEST_MEASURED_DEG)) } else { 0.0 };
        between(&self.by_share, share) + steeper_db
    }

    pub(super) fn spread(relief: f64, grazing_deg: f64, area_db: f64) -> f64 {
        let plain = between(&SPREAD_BY_GRAZING_DEG, grazing_deg);
        let measured = plain + (SPREAD_OF_MOUNTAINS.min(plain) - plain) * relief;
        (measured - SPREAD_LOST_BY_DECADE * (area_db - MEASURED_AREA_DB) / 10.0).clamp(1.0, WIDEST_SPREAD)
    }
}

/// The sea at one frequency and one state.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sea {
    frequency_ghz: f64,
    state: f64,
    coefficients: [f64; 5],
}

impl Sea {
    pub(super) const SPREAD: f64 = SPREAD_OF_SEA;

    pub(super) fn new(frequency_mhz: f64, polarisation: Polarisation, wind_mps: f64) -> Sea {
        // V. Gregers-Hansen and R. Mital, An Improved Empirical Model for Radar Sea Clutter Reflectivity, NRL, 2012
        let coefficients = match polarisation {
            Polarisation::Horizontal => [-73.0, 20.781, 7.351, 25.65, 0.0054],
            Polarisation::Vertical => [-50.796, 25.93, 0.7093, 21.588, 0.00211],
        };
        // made for 0.5 to 35 GHz: metric waves get the strength of its lower end
        Sea { frequency_ghz: (frequency_mhz / 1000.0).clamp(0.5, 35.0), state: sea_state(wind_mps), coefficients }
    }

    pub(super) fn strength_db(&self, grazing_deg: f64) -> f64 {
        let [c1, c2, c3, c4, c5] = self.coefficients;
        let (angle, state) = (grazing_deg.clamp(0.1, 60.0), self.state);
        let of_ten = std::f64::consts::LOG10_E;
        c1 + c2 * ln(sin_deg(angle)) * of_ten
            + (27.5 + c3 * angle) * ln(self.frequency_ghz) * of_ten / (1.0 + 0.95 * angle)
            + c4 * raised(1.0 + state, 1.0 / (2.0 + 0.085 * angle + 0.033 * state))
            + c5 * angle * angle
    }
}

/// State of the sea by the speed of the wind in knots, of the World Meteorological Organization: the middle of its classes.
const STATE_BY_WIND_KT: [(f64, f64); 6] = [(0.0, 0.0), (8.5, 2.0), (13.5, 3.0), (19.0, 4.0), (24.5, 5.0), (37.5, 6.0)];
const KNOTS_PER_MPS: f64 = 3600.0 / 1852.0;

fn sea_state(wind_mps: f64) -> f64 {
    between(&STATE_BY_WIND_KT, wind_mps * KNOTS_PER_MPS)
}

const SPREAD_STEP: f64 = 1.0 / 32.0;
/// No single echo is stronger than this many times the mean: one patch in 100,000 at most would be.
const STRONGEST_TEXTURE_DB: f64 = 25.0;

/// One over the mean of (a waiting time of mean 1) to the power of the spread, in decibels.
fn norm_db(spread: f64) -> f64 {
    static NORMS: OnceLock<Vec<f64>> = OnceLock::new();
    let norms = NORMS.get_or_init(|| (0..=(WIDEST_SPREAD / SPREAD_STEP) as usize).map(|step| -to_db(gamma(1.0 + step as f64 * SPREAD_STEP))).collect());
    norms[((spread / SPREAD_STEP).round() as usize).min(norms.len() - 1)]
}

/// Weibull's law, mean 1: what makes one patch stronger than its neighbour, in decibels.
pub(super) fn texture_db(wait: f64, spread: f64) -> f64 {
    let spread = (spread / SPREAD_STEP).round() * SPREAD_STEP;
    (spread * to_db(wait) + norm_db(spread)).min(STRONGEST_TEXTURE_DB)
}

/// Lanczos.
fn gamma(x: f64) -> f64 {
    const FIRST: f64 = 0.999_999_999_999_809_9;
    const NEXT: [f64; 8] = [
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    let x = x - 1.0;
    let sum = NEXT.iter().zip(1..).fold(FIRST, |sum, (part, index)| sum + part / (x + f64::from(index)));
    let base = x + 7.5;
    std::f64::consts::TAU.sqrt() * exp((x + 0.5) * ln(base) - base) * sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elementary::Draws;
    use crate::from_db;

    #[test]
    fn the_sea_is_that_of_the_naval_research_laboratory() {
        let strength_db = |polarisation, grazing_deg: f64, state: f64| {
            Sea { state, ..Sea::new(2800.0, polarisation, 0.0) }.strength_db(grazing_deg)
        };
        for (polarisation, grazing_deg, state, expected_db) in [
            (Polarisation::Vertical, 1.0, 3.0, -49.2),
            (Polarisation::Vertical, 0.3, 5.0, -51.4),
            (Polarisation::Vertical, 0.1, 1.0, -80.7),
            (Polarisation::Horizontal, 1.0, 3.0, -53.1),
        ] {
            assert!((strength_db(polarisation, grazing_deg, state) - expected_db).abs() < 0.1, "{polarisation:?} {grazing_deg} {state}");
        }
        assert!((sea_state(5.0) - 2.2).abs() < 0.1 && (sea_state(10.0) - 4.1).abs() < 0.1 && sea_state(40.0) == 6.0);
    }

    #[test]
    fn land_is_as_strong_as_lincoln_laboratory_measured_it() {
        // means of figure 5, X band, by depression angle
        let x_band = Land::new(9200.0);
        for (grazing_deg, measured_db) in [(0.12, -34.4), (0.4, -32.3), (0.65, -31.5), (1.15, -29.6), (1.9, -27.6), (3.5, -23.6), (5.5, -21.4), (7.5, -19.8)] {
            let found_db = x_band.strength_db(0.0, grazing_deg);
            assert!((found_db - measured_db).abs() < 2.2, "{found_db} dB for {measured_db} at {grazing_deg} degrees");
        }
        // plains are weak at metric waves, and mountains stronger there than at centimetric ones
        let at = |frequency_mhz: f64, relief: f64| Land::new(frequency_mhz).strength_db(relief, 0.3);
        assert!(at(180.0, 0.0) < at(2800.0, 0.0) - 5.0 && at(180.0, 1.0) > at(2800.0, 1.0) + 8.0);
        assert!((at(3240.0, 1.0) + 21.4).abs() < 1e-9);
        // it goes on without a step to what airborne radars see
        assert!((x_band.strength_db(0.0, 7.6) - x_band.strength_db(0.0, 7.5)).abs() < 0.1 && (x_band.strength_db(0.0, 60.0) + 13.7).abs() < 0.1);
    }

    #[test]
    fn the_texture_has_a_mean_of_one_and_the_medians_that_were_measured() {
        for (grazing_deg, median_db) in [(1.0, -13.0), (1.9, -11.4), (5.5, -6.9), (7.5, -2.5)] {
            let spread = Land::spread(0.0, grazing_deg, MEASURED_AREA_DB);
            let found_db = texture_db(std::f64::consts::LN_2, spread);
            assert!((found_db - median_db).abs() < 1.0, "{found_db} dB for {median_db} at {grazing_deg} degrees");
        }
        for spread in [1.0, 1.8, 2.5] {
            let mut draws = Draws::new(3);
            let mean = (0..400_000).map(|_| from_db(texture_db(draws.wait(), spread))).sum::<f64>() / 400_000.0;
            assert!((mean - 1.0).abs() < 0.03, "{mean} for {spread}");
        }
        assert!((gamma(4.2) - 7.756_689_535_793_1).abs() < 1e-9 && (gamma(5.0) - 24.0).abs() < 1e-11);
        assert_eq!(Land::spread(1.0, 0.0, 80.0), 1.0);
    }
}
