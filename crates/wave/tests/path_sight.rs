//! The ridge that hides must be the one the rest of the program knows.

mod path_common;

use path_common::terrain;
use wave::path::{Grid, Walk};

const METRES_PER_NM: f64 = 1852.0;

/// The arithmetic of `lowest_visible` in `crates/radar/src/sight.rs` and in `tools/make_samples.py`: altitude, then distance of the ridge.
fn reference(grid: &Grid, antenna: [f64; 2], antenna_m: f64, place: [f64; 2]) -> (f64, Option<f64>) {
    let drop_m = |distance_m: f64| distance_m * distance_m / (2.0 * 8_494_667.0);
    let distance_m = (place[0] - antenna[0]).hypot(place[1] - antenna[1]);
    let (mut slope, mut highest_m, mut walked_m) = (f64::NEG_INFINITY, None, grid.cell_m);
    while walked_m < distance_m {
        let part = walked_m / distance_m;
        let ground_m = grid.height_m([0, 1].map(|axis| antenna[axis] + (place[axis] - antenna[axis]) * part));
        let here = (ground_m - drop_m(walked_m) - antenna_m) / walked_m;
        if here > slope {
            (slope, highest_m) = (here, Some(walked_m));
        }
        walked_m += grid.cell_m;
    }
    let ground_m = grid.height_m(place);
    let seen_m = antenna_m + slope * distance_m + drop_m(distance_m);
    if seen_m > ground_m { (seen_m, highest_m) } else { (ground_m, None) }
}

#[test]
fn the_same_ridge_as_the_reference() {
    let grid = terrain();
    let mut walk = Walk::default();
    // some of them beyond the edges of the heights
    for index in 0..4000 {
        let (bearing, distance_m) = (f64::from(index) * 2.399_963, 100.0 + 90.0 * f64::from(index % 1999));
        let antenna = [f64::from(index % 7) * 9_100.0 - 30_000.0, f64::from(index % 11) * 7_300.0 - 30_000.0];
        let antenna_m = grid.height_m(antenna) + if index % 5 == 0 { 3000.0 } else { 25.0 };
        let place = [antenna[0] + bearing.sin() * distance_m, antenna[1] + bearing.cos() * distance_m];
        let (lowest_m, ridge_m) = reference(&grid, antenna, antenna_m, place);
        walk.go(&grid, antenna, antenna_m, place);
        let sight = walk.sight(&grid);
        assert!((sight.lowest_visible_m - lowest_m).abs() < 1e-6, "{index}: {sight:?} for {lowest_m}");
        let is_same = match (sight.ridge, ridge_m) {
            (Some(ridge), Some(ridge_m)) => (ridge.distance_m - ridge_m).abs() < 1e-6,
            (ridge, ridge_m) => ridge.is_none() && ridge_m.is_none(),
        };
        assert!(is_same, "{index}: {sight:?} for {ridge_m:?}");
    }
}

#[test]
fn the_references_of_the_sample() {
    let grid = terrain();
    let table = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.sight.csv")).unwrap();
    let mut count = 0;
    for line in table.lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        let number = |index: usize| fields[index].parse::<f64>().unwrap();
        // the sites of `tools/make_samples.py`
        let flat = |latitude: f64, longitude: f64| {
            [(longitude - 42.05) * 60.0 * 42.24f64.to_radians().cos() * METRES_PER_NM, (latitude - 42.24) * 60.0 * METRES_PER_NM]
        };
        let (antenna, mast_m) = match fields[2] {
            "Senaki" => ([0.0, 0.0], 25.0),
            "Kobuleti" => (flat(41.93, 41.863), 25.0),
            _ => (flat(42.51, 41.87), 45.0),
        };
        let place = [number(3), number(4)];
        let mut walk = Walk::new(&grid, antenna, grid.height_m(antenna) + mast_m, place);
        let sight = walk.sight(&grid);
        // the table holds places to a tenth of a metre
        assert!((sight.lowest_visible_m - number(6)).abs() < 1.0, "{line}: {sight:?}");
        let path = walk.strength(number(5), wave::path::Wave { length_m: 0.107, polarisation: wave::radar::Polarisation::Horizontal }, |_| 0.0);
        assert_eq!(path.is_hidden(), fields[8] == "0", "{line}: {path:?}");
        count += 1;
    }
    assert!(count > 300, "{count}");
}
