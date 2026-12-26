//! The direct method on the terrain of the sample.

mod path_common;

use path_common::terrain;
use wave::path::{Path, Walk, Wave};
use wave::radar::Polarisation::{Horizontal, Vertical};

/// Jumps of more than `most_db` along a climb over one place, found by halving every step that changes by more.
fn jumps(walk: &mut Walk, wave: Wave, most_db: f64) -> Vec<(f64, Path, Path)> {
    let ground_m = walk.place_ground_m();
    let mut at = |altitude_m: f64| walk.strength(altitude_m, wave, |_| 0.0);
    let mut found = Vec::new();
    let mut low = (ground_m + 5.0, at(ground_m + 5.0));
    while low.0 < 9000.0 {
        let next_m = low.0 + 2.0 + (low.0 - ground_m) * 0.004;
        let high = (next_m, at(next_m));
        let (mut a, mut b) = (low, high);
        while (a.1.strength_db - b.1.strength_db).abs() > most_db && b.0 - a.0 > 1e-3 {
            let middle_m = 0.5 * (a.0 + b.0);
            let middle = (middle_m, at(middle_m));
            if (middle.1.strength_db - a.1.strength_db).abs() > (middle.1.strength_db - b.1.strength_db).abs() { b = middle } else { a = middle }
        }
        if (a.1.strength_db - b.1.strength_db).abs() > most_db {
            found.push((a.0, a.1, b.1));
        }
        low = high;
    }
    found
}

#[test]
fn a_climb_has_no_step() {
    let grid = terrain();
    for (length_m, range_m, mast_m) in [(0.107, 111_000.0, 25.0), (0.23, 200_000.0, 25.0), (1.6, 200_000.0, 45.0)] {
        let wave = Wave { length_m, polarisation: Horizontal };
        let mut stepped = Vec::new();
        for index in 0..150 {
            let bearing = f64::from(index) * 2.399_963;
            let distance_m = range_m * (0.05 + 0.95 * f64::from(index * 37 % 150) / 150.0);
            let mut walk = Walk::new(&grid, [0.0, 0.0], mast_m, [bearing.sin() * distance_m, bearing.cos() * distance_m]);
            let found = jumps(&mut walk, wave, 1.0);
            // under -25 dB, that is -50 for an echo, no radar of ours looks
            stepped.extend(found.into_iter().find(|(_, a, b)| a.strength_db.max(b.strength_db) > -25.0).map(|jump| (index, jump)));
        }
        // Over broken ground, two neighbours of one top or two bumps of the same length still change places at once: 2 to 12 dB, all under
        // -13 dB, in one climb of 75.
        assert!(stepped.len() <= 3, "{length_m} m: {stepped:#?}");
    }
}

#[test]
fn over_the_sea_every_climb_is_smooth() {
    for (length_m, distance_m) in [(0.107, 30_000.0), (0.107, 90_000.0), (0.23, 150_000.0), (1.6, 60_000.0), (1.6, 250_000.0)] {
        let mut walk = Walk::new(&wave::path::Grid::SEA, [0.0, 0.0], 25.0, [0.0, distance_m]);
        let found = jumps(&mut walk, Wave { length_m, polarisation: Horizontal }, 0.5);
        assert!(found.is_empty(), "{length_m} m, {distance_m} m: {found:?}");
    }
}

#[test]
fn odd_places_give_a_number() {
    let grid = terrain();
    let mut walk = Walk::default();
    let places = [[0.0, 0.0], [0.001, 0.0], [120.0, 5.0], [463.0, 0.0], [926.0, 0.0], [927.0, 0.0], [5e5, 5e5], [-4e6, 0.0]];
    for length_m in [0.03, 0.107, 1.6] {
        for polarisation in [Horizontal, Vertical] {
            // under the ground, on it, at the height of an aircraft
            for antenna_m in [-50.0, 0.0, 25.0, 9000.0] {
                for place in places {
                    walk.go(&grid, [0.0, 0.0], antenna_m, place);
                    for altitude_m in [-100.0, 0.0, 10.0, 25.0, 3000.0, 30_000.0] {
                        let path = walk.strength(altitude_m, Wave { length_m, polarisation }, |elevation_deg| -elevation_deg.abs() / 3.0);
                        let is_sound = path.strength_db.is_finite() && path.strength_db < 45.0 && !path.clearance.is_nan();
                        assert!(is_sound, "{antenna_m}, {place:?}, {altitude_m}: {path:?}");
                    }
                    assert!(walk.sight(&grid).lowest_visible_m.is_finite());
                }
            }
        }
    }
}

/// The same bits in every build, on every machine: a sum of what 2000 looks give, that must only change with the method.
#[test]
fn the_same_bits_everywhere() {
    let grid = terrain();
    let mut walk = Walk::default();
    let mut sum = 0u64;
    for index in 0..2000u32 {
        let spread = |step: u32, size: f64| f64::from(index * step % 2003) / 2003.0 * size;
        let place = [spread(37, 220_000.0) - 110_000.0, spread(101, 200_000.0) - 100_000.0];
        let wave = Wave { length_m: [0.107, 0.23, 1.6][index as usize % 3], polarisation: if index % 2 == 0 { Horizontal } else { Vertical } };
        walk.go(&grid, [0.0, 0.0], 25.0, place);
        let path = walk.strength(spread(53, 6000.0), wave, |elevation_deg| -0.5 * elevation_deg.abs());
        sum = sum.rotate_left(5) ^ path.strength_db.to_bits() ^ path.clearance.to_bits();
    }
    assert_eq!(sum, 0xab2a_ceb5_3bc5_5d20, "{sum:#x}");
}
