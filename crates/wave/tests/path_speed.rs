//! `cargo test --release -p wave --test path_speed -- --ignored --nocapture`

mod path_common;

use path_common::terrain;
use std::hint::black_box;
use std::time::Instant;
use wave::path::equation::{Equation, Scene};
use wave::path::{Bearing, Level, Walk, Wave};
use wave::radar::Polarisation::Horizontal;

/// The early warning radar of the sample.
const ZUGDIDI: [f64; 2] = [-14_807.9, 30_002.4];

/// Best of several runs, in microseconds.
fn best_us(mut run: impl FnMut()) -> f64 {
    (0..30).map(|_| { let start = Instant::now(); run(); start.elapsed().as_secs_f64() }).fold(f64::MAX, f64::min) * 1e6
}

/// For one of many small things: the best of each handful, for a machine that does something else at the same time.
fn best_each_us<T>(all: &[T], mut run: impl FnMut(&T)) -> f64 {
    all.chunks(40).map(|some| best_us(|| some.iter().for_each(&mut run))).sum::<f64>() / all.len() as f64
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn one_look() {
    let grid = terrain();
    for (name, antenna, length_m, range_m, mast_m) in
        [("S, 60 NM", [0.0, 0.0], 0.107, 111_120.0, 25.0), ("L, 200 NM", ZUGDIDI, 0.23, 370_400.0, 45.0), ("VHF, 200 NM", ZUGDIDI, 1.6, 370_400.0, 45.0)]
    {
        let wave = Wave { length_m, polarisation: Horizontal };
        let antenna_m = grid.height_m(antenna) + mast_m;
        for (what, least_m, most_m) in [("any height", 200.0, 9000.0), ("low", 50.0, 600.0)] {
            let part = |index: usize, step: f64| (index as f64 * step).fract();
            let looks: Vec<([f64; 2], f64)> = (0..2000)
                .map(|index| {
                    let (bearing, distance_m) = (index as f64 * 2.399_963, range_m * (0.1 + 0.9 * part(index, 0.754_877)));
                    let place = [antenna[0] + bearing.sin() * distance_m, antenna[1] + bearing.cos() * distance_m];
                    (place, grid.height_m(place) + least_m + (most_m - least_m) * part(index, 0.569_840))
                })
                .collect();
            let mut walk = Walk::default();
            let whole = best_each_us(&looks, |&(place, altitude_m)| {
                walk.go(&grid, antenna, antenna_m, place);
                black_box(walk.strength(altitude_m, wave, |_| 0.0));
            });
            let reading = best_each_us(&looks, |&(place, _)| {
                walk.go(&grid, antenna, antenna_m, place);
                black_box(&walk);
            });
            let sight = best_each_us(&looks, |&(place, _)| {
                walk.go(&grid, antenna, antenna_m, place);
                black_box(walk.sight(&grid));
            }) - reading;
            println!("{name}, {what}: {whole:.2} us, of which {reading:.2} to read the ground; the ridge that hides, {sight:.2} more");
        }
    }
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn a_whole_turn() {
    let grid = terrain();
    for (name, length_m, range_m, antenna) in [("S, 60 NM", 0.107, 111_120.0, [0.0, 0.0]), ("VHF, 200 NM", 1.6, 370_400.0, ZUGDIDI)] {
        let wave = Wave { length_m, polarisation: Horizontal };
        let antenna_m = grid.height_m(antenna) + 25.0;
        for (what, level) in [("along the ground", Level::AboveGround(5.0)), ("at 3000 m", Level::Altitude(3000.0))] {
            let mut bearing = Bearing::default();
            let bearings: Vec<f64> = (0..24).map(|index| f64::from(index) * 15.0).collect();
            let one_us = bearings.iter().map(|&bearing_deg| best_us(|| {
                bearing.go(&grid, antenna, antenna_m, bearing_deg, range_m);
                (0..bearing.len()).for_each(|index| { black_box(bearing.path(index, level, wave, |_| 0.0)); });
            })).sum::<f64>() / bearings.len() as f64;
            let (places, turn_ms) = (bearing.len(), one_us * 0.72);
            println!("{name}, {what}: {:.3} ms a bearing of {places} places, 720 bearings in {turn_ms:.0} ms of one core", one_us / 1000.0);
        }
    }
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn a_picture() {
    let grid = terrain();
    for (name, length_m, range_m, ceiling_m, antenna) in [
        ("S, 60 NM", 0.107, 111_120.0, 7600.0, [0.0, 0.0]),
        ("S, 60 NM, low", 0.107, 111_120.0, 3000.0, [0.0, 0.0]),
        ("L, 200 NM", 0.23, 370_400.0, 15_000.0, ZUGDIDI),
        ("VHF, 200 NM", 1.6, 370_400.0, 15_000.0, ZUGDIDI),
    ] {
        let scene = Scene::for_picture(Wave { length_m, polarisation: Horizontal }, 25.0, range_m, ceiling_m);
        let make_us = best_us(|| { black_box(Equation::new(scene, 800, 400, |_| 0.0)); });
        let mut equation = Equation::new(scene, 800, 400, |_| 0.0);
        // the best of each slice, as for the looks
        let mut slices_us = [f64::MAX; 40];
        for _ in 0..12 {
            equation.start(&grid, antenna, 35.0);
            let slice = equation.steps().div_ceil(slices_us.len());
            for slice_us in &mut slices_us {
                let start = Instant::now();
                equation.advance(slice);
                *slice_us = slice_us.min(start.elapsed().as_secs_f64() * 1e6);
            }
        }
        let solve_us: f64 = slices_us.iter().sum();
        let paint_us = best_us(|| { black_box(equation.picture()); });
        let [make_ms, solve_ms, paint_ms] = [make_us, solve_us, paint_us].map(|us| us / 1000.0);
        println!("{name}: {make_ms:.0} ms once, {solve_ms:.0} ms a bearing of {} steps, {paint_ms:.0} ms for the picture", equation.steps());
    }
}
