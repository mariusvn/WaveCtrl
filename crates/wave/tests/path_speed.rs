//! `cargo test --release -p wave --test path_speed -- --ignored --nocapture`

mod path_common;

use path_common::terrain;
use std::hint::black_box;
use std::time::Instant;
use wave::path::equation::{Equation, Scene};
use wave::path::{Bearing, Level, Walk, Wave};
use wave::radar::Polarisation::Horizontal;

/// Best of several runs, for one of `count` things done.
fn best_us(count: usize, mut run: impl FnMut()) -> f64 {
    (0..15).map(|_| { let start = Instant::now(); run(); start.elapsed().as_secs_f64() }).fold(f64::MAX, f64::min) * 1e6 / count as f64
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn one_look() {
    let grid = terrain();
    for (name, antenna, length_m, range_m, mast_m) in
        [("S, 60 NM", [0.0, 0.0], 0.107, 111_120.0, 25.0), ("L, 200 NM", [-14_807.9, 30_002.4], 0.23, 370_400.0, 45.0), ("VHF, 200 NM", [-14_807.9, 30_002.4], 1.6, 370_400.0, 45.0)]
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
            let whole = best_us(looks.len(), || {
                for &(place, altitude_m) in &looks {
                    walk.go(&grid, antenna, antenna_m, place);
                    black_box(walk.strength(altitude_m, wave, |_| 0.0));
                }
            });
            let reading = best_us(looks.len(), || looks.iter().for_each(|&(place, _)| { walk.go(&grid, antenna, antenna_m, place); black_box(&walk); }));
            let sight = best_us(looks.len(), || looks.iter().for_each(|&(place, _)| { walk.go(&grid, antenna, antenna_m, place); black_box(walk.sight(&grid)); })) - reading;
            println!("{name}, {what}: {whole:.2} us, of which {reading:.2} to read the ground; the ridge that hides, {sight:.2} more");
        }
    }
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn a_whole_turn() {
    let grid = terrain();
    for (name, length_m, range_m, antenna) in [("S, 60 NM", 0.107, 111_120.0, [0.0, 0.0]), ("VHF, 200 NM", 1.6, 370_400.0, [-14_807.9, 30_002.4])] {
        let wave = Wave { length_m, polarisation: Horizontal };
        let antenna_m = grid.height_m(antenna) + 25.0;
        for (what, level) in [("along the ground", Level::AboveGround(5.0)), ("at 3000 m", Level::Altitude(3000.0))] {
            let mut bearing = Bearing::default();
            let one_us = best_us(24, || {
                for index in 0..24 {
                    bearing.go(&grid, antenna, antenna_m, index as f64 * 15.0, range_m);
                    (0..bearing.len()).for_each(|index| { black_box(bearing.path(index, level, wave, |_| 0.0)); });
                }
            });
            println!("{name}, {what}: {:.3} ms a bearing of {} places, 720 bearings in {:.0} ms of one core", one_us / 1000.0, bearing.len(), one_us * 0.72);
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
        ("L, 200 NM", 0.23, 370_400.0, 15_000.0, [-14_807.9, 30_002.4]),
        ("VHF, 200 NM", 1.6, 370_400.0, 15_000.0, [-14_807.9, 30_002.4]),
    ] {
        let scene = Scene::for_picture(Wave { length_m, polarisation: Horizontal }, 25.0, range_m, ceiling_m);
        let make_us = best_us(1, || { black_box(Equation::new(scene, 800, 400, |_| 0.0)); });
        let mut equation = Equation::new(scene, 800, 400, |_| 0.0);
        let solve_us = best_us(1, || { equation.start(&grid, antenna, 35.0); equation.advance(usize::MAX); });
        let paint_us = best_us(1, || { black_box(equation.picture()); });
        println!("{name}: {:.0} ms once, {:.0} ms a bearing of {} steps, {:.0} ms for the picture", make_us / 1e3, solve_us / 1e3, equation.steps(), paint_us / 1e3);
    }
}
