//! The invented ground of the sample.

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
    Grid { heights: &terrain.heights, columns: terrain.columns, rows: terrain.rows, west_m: terrain.corner[0], south_m: terrain.corner[1], cell_m: terrain.cell_m }
}
