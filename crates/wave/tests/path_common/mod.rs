//! What the tests of `path` share. Each takes only a part of it.
#![allow(dead_code)]

use std::sync::OnceLock;
use wave::path::Grid;

struct Terrain {
    heights: Vec<i16>,
    columns: usize,
    rows: usize,
    corner: [f64; 2],
    cell_m: f64,
}

/// `samples/senaki.terrain`, as its `README.md` describes it.
pub fn terrain() -> Grid<'static> {
    static TERRAIN: OnceLock<Terrain> = OnceLock::new();
    let terrain = TERRAIN.get_or_init(|| {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.terrain")).unwrap();
        let side = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let number = |at: usize| f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let heights = bytes[40..].chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
        Terrain { heights, columns: side(8), rows: side(12), corner: [number(16), number(24)], cell_m: number(32) }
    });
    let [west_m, south_m] = terrain.corner;
    Grid { heights: &terrain.heights, columns: terrain.columns, rows: terrain.rows, west_m, south_m, cell_m: terrain.cell_m }
}

/// The two rays over a sphere, the mirror found by halving.
pub fn two_rays_db(antenna_m: f64, distance_m: f64, altitude_m: f64, length_m: f64) -> f64 {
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
