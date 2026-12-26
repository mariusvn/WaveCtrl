//! The direct method against what is known without it: two rays over a plane, one sharp edge, a smooth sea.

use wave::path::{Grid, Walk, Wave};
use wave::radar::Polarisation::{self, Horizontal, Vertical};

fn strength_db(grid: &Grid, antenna_m: f64, place: [f64; 2], altitude_m: f64, length_m: f64, polarisation: Polarisation) -> f64 {
    Walk::new(grid, [0.0, 0.0], antenna_m, place).strength(altitude_m, Wave { length_m, polarisation }, |_| 0.0).strength_db
}

/// Residue series of a perfectly conducting sphere of 8,494,667 m, horizontal polarisation, computed apart with Airy functions: antenna at
/// 25 m; wavelength, distance in km, altitude, decibels.
const SEA: [(f64, f64, f64, f64); 12] = [
    (0.107, 80.0, 100.0, -36.3),
    (0.107, 100.0, 300.0, -23.1),
    (0.107, 60.0, 100.0, -11.9),
    (0.107, 150.0, 1000.0, -11.7),
    (0.23, 80.0, 100.0, -32.3),
    (0.23, 100.0, 300.0, -22.0),
    (0.23, 370.0, 6000.0, -43.1),
    (0.23, 80.0, 300.0, -4.9),
    (1.6, 80.0, 100.0, -30.0),
    (1.6, 200.0, 1000.0, -42.5),
    (1.6, 60.0, 100.0, -20.8),
    (1.6, 370.0, 6000.0, -32.5),
];

#[test]
fn a_smooth_sea_beyond_the_horizon() {
    for (length_m, distance_km, altitude_m, expected_db) in SEA {
        let found_db = strength_db(&Grid::SEA, 25.0, [0.0, distance_km * 1000.0], altitude_m, length_m, Horizontal);
        let horizon_km = (2.0 * 8494.667 * 0.025f64).sqrt() + (2.0 * 8494.667 * altitude_m / 1000.0).sqrt();
        // the first decibels of the shadow are the least sure, in metric waves above all
        let most_db = if distance_km > horizon_km { 1.0 } else if length_m > 1.0 { 4.5 } else { 2.5 };
        assert!((found_db - expected_db).abs() < most_db, "{length_m} m, {distance_km} km, {altitude_m} m: {found_db:.1} dB for {expected_db}");
    }
}

/// The two rays over a sphere, the mirror found by halving.
fn two_rays_db(antenna_m: f64, distance_m: f64, altitude_m: f64, length_m: f64) -> f64 {
    let twice_radius_m = 2.0 * 8_494_667.0;
    let height_m = altitude_m - distance_m * distance_m / twice_radius_m;
    let sides = |x_m: f64| {
        let ground_m = -x_m * x_m / twice_radius_m;
        [(antenna_m - ground_m) / x_m, (height_m - ground_m) / (distance_m - x_m)]
    };
    let (mut low, mut high) = (1.0, distance_m - 1.0);
    for _ in 0..80 {
        let x_m = 0.5 * (low + high);
        let [comes, leaves] = sides(x_m);
        // both make the same angle with the ground, which leans by 2x / twice the radius
        if comes - 2.0 * x_m / twice_radius_m > leaves + 2.0 * x_m / twice_radius_m { low = x_m } else { high = x_m }
    }
    let [comes, leaves] = sides(low);
    let grazing = 0.5 * (comes + leaves);
    let spread = (1.0 + 2.0 * low * (distance_m - low) / (distance_m * grazing * twice_radius_m / 2.0)).sqrt().recip();
    let slant = 1.0 / (1.0 + ((height_m - antenna_m) / distance_m).powi(2)).sqrt();
    let phase = 2.0 * std::f64::consts::TAU / length_m * grazing * grazing * low * (distance_m - low) / distance_m * slant;
    10.0 * (1.0 + spread * spread - 2.0 * spread * phase.cos()).log10()
}

#[test]
fn lobes_over_the_sea() {
    let (mut highest, mut lowest) = (f64::MIN, f64::MAX);
    for altitude_m in (900..6000).step_by(20).map(f64::from) {
        let found_db = strength_db(&Grid::SEA, 45.0, [40_000.0, 0.0], altitude_m, 1.6, Horizontal);
        let expected_db = two_rays_db(45.0, 40_000.0, altitude_m, 1.6);
        (highest, lowest) = (highest.max(found_db), lowest.min(found_db));
        // rough as it is, the sea fills the nulls a little
        let amplitude = |db: f64| 10f64.powf(db / 20.0);
        assert!((amplitude(found_db) - amplitude(expected_db)).abs() < 0.08, "{altitude_m} m: {found_db:.2} dB for {expected_db:.2}");
    }
    assert!(highest > 5.5 && lowest < -15.0, "from {lowest} to {highest}");
}

#[test]
fn a_null_says_so() {
    let mut walk = Walk::new(&Grid::SEA, [0.0, 0.0], 45.0, [40_000.0, 0.0]);
    let wave = Wave { length_m: 1.6, polarisation: Horizontal };
    let nulls = (900..6000).filter(|&altitude_m| walk.strength(f64::from(altitude_m), wave, |_| 0.0).is_in_null()).count();
    // the mirrored ray takes away half of the strength during a sixth of each turn
    assert!((600..1100).contains(&nulls), "{nulls} m of 5100");
}

/// Sea, and one ridge of a single cell across the way, 20 km from the antenna.
fn ridge(height_m: i16) -> Vec<i16> {
    (0..200 * 3).map(|index| if index % 200 == 41 { height_m } else { 0 }).collect()
}

#[test]
fn one_sharp_ridge() {
    let heights = ridge(1000);
    let grid = Grid { heights: &heights, columns: 200, rows: 3, west_m: -500.0, south_m: -500.0, cell_m: 500.0 };
    let edge_m = 1000.0 - 20_000.0f64.powi(2) / (2.0 * 8_494_667.0);
    for (length_m, below_m) in [(0.107, 30.0), (0.107, 80.0), (1.6, 60.0), (1.6, 200.0)] {
        // the target, 40 km away, so that the ray passes that much under the edge
        let height_m = 2.0 * (edge_m - below_m) - 25.0;
        let altitude_m = height_m + 40_000.0f64.powi(2) / (2.0 * 8_494_667.0);
        let mut walk = Walk::new(&grid, [0.0, 0.0], 25.0, [40_000.0, 0.0]);
        let path = walk.strength(altitude_m, Wave { length_m, polarisation: Horizontal }, |_| 0.0);
        let nu = below_m * (2.0 * 40_000.0 / (length_m * 20_000.0f64.powi(2))).sqrt();
        // P.526, equation 31
        let expected_db = -(6.9 + 20.0 * (((nu - 0.1f64).powi(2) + 1.0).sqrt() + nu - 0.1).log10());
        assert!(path.is_hidden() && (path.strength_db - expected_db).abs() < 3.0, "nu {nu:.2}: {path:?} for {expected_db:.1}");
        // Fresnel's parameter is √2 times the clearance in radii of the zone
        assert!((path.clearance * 2f64.sqrt() + nu).abs() < 0.05, "{path:?}, nu {nu}");
    }
}

#[test]
fn the_beam_weighs_each_ray() {
    let place = [40_000.0, 0.0];
    let wave = Wave { length_m: 1.6, polarisation: Horizontal };
    let mut walk = Walk::new(&Grid::SEA, [0.0, 0.0], 45.0, place);
    // a beam that sees nothing under the horizontal has no lobes
    let up_only = |elevation_deg: f64| if elevation_deg < 0.0 { -60.0 } else { -3.0 };
    for altitude_m in [1500.0, 2200.0, 3100.0, 4000.0] {
        let path = walk.strength(altitude_m, wave, up_only);
        assert!((path.strength_db + 3.0).abs() < 0.05 && path.pattern_db == -3.0, "{path:?}");
    }
}

#[test]
fn vertical_waves_are_mirrored_less_over_land() {
    let heights = vec![100i16; 200 * 3];
    let grid = Grid { heights: &heights, columns: 200, rows: 3, west_m: -500.0, south_m: -500.0, cell_m: 500.0 };
    // at 10 degrees of elevation, close to the angle where soil no longer mirrors them
    let swing_db = |polarisation| {
        let all: Vec<f64> = (0..200).map(|index| strength_db(&grid, 145.0, [10_000.0, 0.0], 1800.0 + f64::from(index), 1.6, polarisation)).collect();
        all.iter().fold(f64::MIN, |a, &b| a.max(b)) - all.iter().fold(f64::MAX, |a, &b| a.min(b))
    };
    let (horizontal_db, vertical_db) = (swing_db(Horizontal), swing_db(Vertical));
    assert!(horizontal_db > 6.0 && vertical_db < 0.5 * horizontal_db, "{horizontal_db} and {vertical_db}");
}

#[test]
fn seen_from_high_above() {
    // 9000 m over the sea, looking down at 45 degrees: the mirrored ray is weak, rough as the sea is at that angle, and nothing hides
    let mut walk = Walk::new(&Grid::SEA, [0.0, 0.0], 9000.0, [8900.0, 0.0]);
    let path = walk.strength(100.0, Wave { length_m: 0.094, polarisation: Horizontal }, |elevation_deg| elevation_deg);
    assert!((path.pattern_db + 45.02).abs() < 0.05 && path.mirror_db.abs() < 1.5 && !path.is_hidden(), "{path:?}");
}
