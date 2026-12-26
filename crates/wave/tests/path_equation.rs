//! The wave equation against exact solutions, then the direct method against the equation.

mod path_common;

use path_common::{terrain, two_rays_db};
use wave::path::equation::{Equation, Scene, Surface};
use wave::path::{FLOOR_DB, Grid, Walk, Wave};
use wave::radar::Polarisation::Horizontal;

fn scene(length_m: f64, mast_m: f64, range_m: f64, ceiling_m: f64, highest_deg: f64, step_m: f64, surface: Surface) -> Scene {
    Scene { wave: Wave { length_m, polarisation: Horizontal }, mast_m, range_m, ceiling_m, highest_deg, step_m, surface }
}

/// Residue series, as in `path_exact.rs`: antenna at 25 m; wavelength, distance in km, altitude, decibels.
const SEA: [(f64, usize, f64, f64); 8] = [
    (0.107, 60, 100.0, -11.93),
    (0.107, 80, 100.0, -36.34),
    (0.107, 100, 100.0, -61.52),
    (0.107, 100, 300.0, -23.11),
    (0.23, 80, 100.0, -32.32),
    (0.23, 100, 300.0, -21.97),
    (0.23, 150, 1000.0, -13.27),
    (0.23, 200, 1000.0, -61.89),
];

#[test]
fn a_smooth_sea_beyond_the_horizon() {
    for (length_m, distance_km, altitude_m, expected_db) in SEA {
        for step_m in [100.0, 500.0, 1000.0] {
            let mut equation = Equation::new(scene(length_m, 25.0, 200e3, 2500.0, 1.0, step_m, Surface::Mirror), 0, 0, |_| 0.0);
            equation.start(&Grid::SEA, [0.0, 0.0], 0.0);
            equation.advance(distance_km * 1000 / step_m as usize);
            let found_db = equation.strength_db(altitude_m);
            // the nearest height of the equation is not quite that altitude, and single precision ends near -90 dB
            let most_db = if expected_db > -40.0 { 0.3 } else { 1.0 };
            assert!((found_db - expected_db).abs() < most_db, "{length_m} m, {distance_km} km, {altitude_m} m, steps of {step_m}: {found_db:.2} for {expected_db}");
        }
    }
}

#[test]
fn lobes_over_a_mirror() {
    for (length_m, highest_deg) in [(0.107, 3.0), (0.23, 3.0), (1.6, 8.0)] {
        let mut equation = Equation::new(scene(length_m, 25.0, 20e3, 1500.0, highest_deg, 200.0, Surface::Mirror), 0, 0, |_| 0.0);
        equation.start(&Grid::SEA, [0.0, 0.0], 0.0);
        for distance_m in [5000.0, 10_000.0, 20_000.0] {
            equation.advance(((distance_m - equation.distance_m()) / 200.0) as usize);
            let highest_m = (distance_m * highest_deg.to_radians().tan() * 0.9).min(1400.0);
            for index in 1..200 {
                // two rays are not enough close to the horizon
                let altitude_m = 50.0 + (highest_m - 50.0) * f64::from(index) / 200.0;
                let expected_db = two_rays_db(25.0, distance_m, altitude_m, length_m);
                let ratio = |db: f64| 10f64.powf(db / 20.0);
                let nearest = [-0.5, 0.0, 0.5].map(|shift| two_rays_db(25.0, distance_m, altitude_m + shift * equation.height_step_m(), length_m));
                let spread = nearest.iter().map(|&db| (ratio(db) - ratio(expected_db)).abs()).fold(0.0, f64::max);
                let gap = (ratio(equation.strength_db(altitude_m)) - ratio(expected_db)).abs();
                assert!(gap < 0.06 + spread, "{length_m} m, {distance_m} m, {altitude_m:.1} m: {gap:.3}, {spread:.3}, {expected_db:.1} dB");
            }
        }
    }
}

/// The integral of Fresnel behind an edge, in decibels.
fn edge_db(nu: f64) -> f64 {
    let count = 20_000;
    let step = nu.abs() / f64::from(count);
    let (cosine, sine) = (0..count).fold((0.0, 0.0), |sum, index| {
        let angle = std::f64::consts::FRAC_PI_2 * ((f64::from(index) + 0.5) * step).powi(2);
        (sum.0 + angle.cos() * step, sum.1 + angle.sin() * step)
    });
    let (re, im) = (0.5 - nu.signum() * cosine, 0.5 - nu.signum() * sine);
    10.0 * ((re * re + im * im) / 2.0).log10()
}

#[test]
fn one_sharp_ridge() {
    let heights: Vec<i16> = (0..200 * 3).map(|index| if index % 200 == 41 { 1000 } else { 0 }).collect();
    let grid = Grid { heights: &heights, columns: 200, rows: 3, west_m: -500.0, south_m: -500.0, cell_m: 500.0 };
    let edge_m = 1000.0 - 20_000.0f64.powi(2) / (2.0 * 8_494_667.0);
    for length_m in [0.107, 0.23] {
        // a beam that leaves the sea alone
        let beam = |elevation_deg: f64| -(12.0 * ((elevation_deg - 2.75) / 1.5).powi(2)).min(200.0);
        let mut equation = Equation::new(scene(length_m, 25.0, 40e3, 4000.0, 5.0, 100.0, Surface::Real), 0, 0, beam);
        equation.start(&grid, [0.0, 0.0], 90.0);
        equation.advance(400);
        for below_m in [-60.0, -20.0, 0.0, 20.0, 60.0, 100.0] {
            let altitude_m = 2.0 * (edge_m - below_m) - 25.0 + 40_000.0f64.powi(2) / (2.0 * 8_494_667.0);
            let nu = below_m * (2.0 * 40_000.0 / (length_m * 20_000.0f64.powi(2))).sqrt();
            let leaves_deg = ((edge_m - below_m.min(0.0) - 25.0) / 20_000.0).atan().to_degrees();
            let (found_db, expected_db) = (equation.strength_db(altitude_m), edge_db(nu) + beam(leaves_deg));
            assert!((found_db - expected_db).abs() < 1.0, "{length_m} m, nu {nu:.2}: {found_db:.2} for {expected_db:.2}");
        }
    }
}

/// Size of the difference, direct method less equation, at half of the places and at nine tenths of them.
fn quantiles(mut gaps_db: Vec<f64>) -> (f64, f64) {
    gaps_db.iter_mut().for_each(|gap_db| *gap_db = gap_db.abs());
    gaps_db.sort_by(f64::total_cmp);
    (gaps_db[gaps_db.len() / 2], gaps_db[gaps_db.len() * 9 / 10])
}

/// Differences in the clear, close to the ground, and behind it down to -45 dB.
fn gaps_db(grid: &Grid, scene: Scene, antenna: [f64; 2], bearings: &[f64], altitudes_m: impl Fn(f64, usize) -> f64) -> [Vec<f64>; 3] {
    let mut gaps_db = [const { Vec::new() }; 3];
    let mut equation = Equation::new(scene, 0, 0, |_| 0.0);
    let mut walk = Walk::default();
    let steepest = 0.9 * scene.highest_deg.to_radians().tan();
    for &bearing_deg in bearings {
        equation.start(grid, antenna, bearing_deg);
        let antenna_m = equation.ground_m() + scene.mast_m;
        let (sine, cosine) = bearing_deg.to_radians().sin_cos();
        while !equation.advance(16) {
            let distance_m = equation.distance_m();
            if distance_m < 5000.0 {
                continue;
            }
            walk.go(grid, antenna, antenna_m, [antenna[0] + sine * distance_m, antenna[1] + cosine * distance_m]);
            for index in 0..12 {
                let above_m = altitudes_m(distance_m, index);
                let altitude_m = equation.ground_m() + above_m;
                let slope = (altitude_m - wave::drop_m(distance_m) - antenna_m) / distance_m;
                if altitude_m > 0.95 * scene.ceiling_m || slope.abs() > steepest {
                    continue;
                }
                let path = walk.strength(altitude_m, scene.wave, |_| 0.0);
                let expected_db = equation.strength_db(above_m);
                let zone = if path.clearance > 1.06 { 0 } else if path.clearance > -0.35 { 1 } else { 2 };
                if zone < 2 || expected_db > -45.0 {
                    gaps_db[zone].push(path.strength_db - expected_db.max(FLOOR_DB));
                }
            }
        }
    }
    gaps_db
}

#[test]
fn the_direct_method_over_the_ground_of_the_sample() {
    let grid = terrain();
    let low_and_high = |_: f64, index: usize| 60.0 + 3500.0 * (index as f64 / 12.0).powi(2);
    let bearings: Vec<f64> = (0..10).map(|index| 17.0 + 36.0 * f64::from(index)).collect();
    // half of the places, nine tenths: clear, close to the ground, behind it
    for (length_m, range_m, highest_deg, most_db) in
        [(0.107, 100e3, 3.0, [(0.5, 2.0), (1.8, 5.0), (2.0, 11.0)]), (1.6, 200e3, 6.0, [(1.5, 7.5), (2.0, 6.0), (4.5, 10.0)])]
    {
        let found = gaps_db(&grid, scene(length_m, 25.0, range_m, 5000.0, highest_deg, 115.75, Surface::Real), [0.0, 0.0], &bearings, low_and_high);
        for (gaps_db, (half_db, most_db)) in found.into_iter().zip(most_db) {
            let count = gaps_db.len();
            let found = quantiles(gaps_db);
            println!("{length_m} m: {count} places, {found:?}");
            assert!(count > 100 && found.0 < half_db && found.1 < most_db, "{length_m} m: {found:?} for {half_db}, {most_db}");
        }
    }
}

#[test]
fn the_direct_method_from_an_aircraft_and_from_a_ship() {
    let grid = terrain();
    let low_and_high = |_: f64, index: usize| 60.0 + 7000.0 * (index as f64 / 12.0).powi(2);
    // over the sea, west of the coast; an aircraft looks down at up to 5 degrees
    let antenna = [-90_000.0, 0.0];
    for (name, mast_m, range_m, ceiling_m, highest_deg) in [("aircraft", 9000.0, 230e3, 10_000.0, 5.0), ("ship", 30.0, 110e3, 5000.0, 3.0)] {
        let scene = scene(0.094, mast_m, range_m, ceiling_m, highest_deg, 231.5, Surface::Real);
        let [clear_db, ..] = gaps_db(&grid, scene, antenna, &[50.0, 80.0, 110.0], low_and_high);
        let (count, found) = (clear_db.len(), quantiles(clear_db));
        println!("{name}: {count} places, {found:?}");
        assert!(count > 300 && found.0 < 1.0 && found.1 < 4.0, "{name}: {found:?}");
    }
}

#[test]
fn a_picture_can_be_made_in_slices() {
    let grid = terrain();
    let scene = Scene::for_picture(Wave { length_m: 1.6, polarisation: Horizontal }, 25.0, 100e3, 6000.0);
    let (columns, rows) = (300, 120);
    let mut whole = Equation::new(scene, columns, rows, |_| 0.0);
    whole.start(&grid, [0.0, 0.0], 40.0);
    assert!(whole.advance(usize::MAX) && whole.steps() > 100);
    // the same solver, used before for another bearing
    let mut sliced = whole.clone();
    sliced.start(&grid, [0.0, 0.0], 300.0);
    sliced.advance(30);
    sliced.start(&grid, [0.0, 0.0], 40.0);
    while !sliced.advance(7) {}
    let picture = whole.picture();
    assert_eq!(picture, sliced.picture());
    assert_eq!((picture.strength_db.len(), picture.ground_m.len()), (columns * rows, columns));

    for column in 0..columns {
        let distance_m = (column as f64 + 0.5) / columns as f64 * 100e3;
        let ground_m = grid.height_m([40f64.to_radians().sin() * distance_m, 40f64.to_radians().cos() * distance_m]);
        assert!((f64::from(picture.ground_m[column]) - ground_m).abs() < 60.0, "{column}");
        // the lowest row over the plain, then deep in the rock
        let lowest_db = picture.strength_db[column];
        assert!(ground_m < 100.0 || lowest_db == FLOOR_DB as f32, "{column}: {lowest_db}");
        // high over the plain nothing is in the way
        let highest_db = picture.strength_db[(rows - 1) * columns + column];
        assert!(column > 150 || highest_db.abs() < 10.0, "{column}: {highest_db}");
    }
}

#[test]
fn a_rough_ground_never_feeds_the_wave() {
    let grid = terrain();
    for (length_m, highest_deg) in [(0.107, 2.0), (1.6, 6.0)] {
        let mut equation = Equation::new(scene(length_m, 25.0, 200e3, 6000.0, highest_deg, 500.0, Surface::Real), 0, 0, |_| 0.0);
        for bearing in 0..24 {
            equation.start(&grid, [0.0, 0.0], 15.0 * f64::from(bearing));
            while !equation.advance(40) {
                let most_db = (0..600).map(|index| equation.strength_db(10.0 * f64::from(index))).fold(f64::MIN, f64::max);
                // two mirrored rays and a hollow at best
                assert!(most_db < 15.0, "{length_m} m, bearing {bearing}, {} m: {most_db}", equation.distance_m());
            }
        }
    }
}
