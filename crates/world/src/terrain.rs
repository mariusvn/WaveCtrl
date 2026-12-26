//! Heights of the ground on a regular grid.

use crate::Flat;
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"WCTERR01";
const HEADER_BYTES: usize = 40;
/// Far beyond any theatre; it keeps a damaged header from asking for a huge grid.
const MAX_SIDE_CELLS: u32 = 32_768;
const MAX_EXTENT_M: f64 = 1e8;

/// A copy shares the heights: it costs nothing.
#[derive(Clone, Debug)]
pub struct Terrain {
    columns: usize,
    rows: usize,
    west_m: f64,
    south_m: f64,
    cell_m: f64,
    /// Row by row from the south, each from the west; empty when the ground is flat.
    heights: Arc<[i16]>,
}

impl Terrain {
    /// Reads the format of `samples/README.md`.
    pub fn parse(bytes: &[u8]) -> Result<Terrain, String> {
        let Some(header) = bytes.first_chunk::<HEADER_BYTES>() else {
            return Err("the terrain file is too short for its header".into());
        };
        if !header.starts_with(MAGIC) {
            return Err("this is not a terrain file (WCTERR01)".into());
        }
        let columns = u32::from_le_bytes(field(header, 8));
        let rows = u32::from_le_bytes(field(header, 12));
        let west_m = f64::from_le_bytes(field(header, 16));
        let south_m = f64::from_le_bytes(field(header, 24));
        let cell_m = f64::from_le_bytes(field(header, 32));

        // two of each at least: a height is read between four corners
        let sides = 2..=MAX_SIDE_CELLS;
        if !sides.contains(&columns) || !sides.contains(&rows) {
            return Err(format!("absurd terrain size: {columns} by {rows}"));
        }
        let is_placed = west_m.abs() <= MAX_EXTENT_M && south_m.abs() <= MAX_EXTENT_M;
        if !is_placed || !(0.01..=MAX_EXTENT_M).contains(&cell_m) {
            return Err(format!("absurd terrain position: west {west_m} m, south {south_m} m, cell {cell_m} m"));
        }
        let expected_bytes = u64::from(columns) * u64::from(rows) * 2;
        let grid = &bytes[HEADER_BYTES..];
        if grid.len() as u64 != expected_bytes {
            return Err(format!("the terrain holds {} bytes of heights instead of {expected_bytes}", grid.len()));
        }
        let heights = grid.chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
        Ok(Terrain { columns: columns as usize, rows: rows as usize, west_m, south_m, cell_m, heights })
    }

    /// `heights` row by row from the south, each from the west; the first one stands at `west_m`, `south_m`. Two of each at least.
    pub fn from_heights(columns: usize, rows: usize, west_m: f64, south_m: f64, cell_m: f64, heights: Vec<i16>) -> Terrain {
        assert!(columns > 1 && rows > 1 && heights.len() == columns * rows, "{columns} by {rows} heights expected, not {}", heights.len());
        Terrain { columns, rows, west_m, south_m, cell_m, heights: heights.into() }
    }

    /// Height 0 everywhere: for a recording that comes without its terrain.
    pub fn flat() -> Terrain {
        Terrain { columns: 0, rows: 0, west_m: 0.0, south_m: 0.0, cell_m: 1.0, heights: Arc::default() }
    }

    pub fn is_flat(&self) -> bool {
        self.heights.is_empty()
    }

    /// Bilinear, clamped to the edges. The same arithmetic as `height` in `tools/make_samples.py`, which made the reference
    /// values of the line of sight.
    #[inline]
    pub fn height_m(&self, position: Flat) -> f64 {
        // stopping just short of the last column and row leaves a neighbour on the other side
        let u = ((position[0] - self.west_m) / self.cell_m).max(0.0).min(self.columns as f64 - 1.001);
        let v = ((position[1] - self.south_m) / self.cell_m).max(0.0).min(self.rows as f64 - 1.001);
        let (column, row) = (u as usize, v as usize);
        let (u, v) = (u - column as f64, v - row as f64);
        let south_west = row * self.columns + column;
        let north_west = south_west + self.columns;
        // a flat terrain has no heights and ends here
        let (Some(&[low_west, low_east]), Some(&[high_west, high_east])) =
            (self.heights.get(south_west..south_west + 2), self.heights.get(north_west..north_west + 2))
        else {
            return 0.0;
        };
        let low = f64::from(low_west) * (1.0 - u) + f64::from(low_east) * u;
        let high = f64::from(high_west) * (1.0 - u) + f64::from(high_east) * u;
        low * (1.0 - v) + high * v
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn west_m(&self) -> f64 {
        self.west_m
    }

    pub fn south_m(&self) -> f64 {
        self.south_m
    }

    pub fn cell_m(&self) -> f64 {
        self.cell_m
    }

    /// Row by row from the south, each from the west; empty when the ground is flat.
    pub fn heights(&self) -> &[i16] {
        &self.heights
    }
}

fn field<const N: usize>(header: &[u8; HEADER_BYTES], offset: usize) -> [u8; N] {
    std::array::from_fn(|index| header[offset + index])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terrain_bytes(columns: u32, rows: u32, cell_m: f64, heights: &[i16]) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(columns.to_le_bytes());
        bytes.extend(rows.to_le_bytes());
        bytes.extend((-100.0f64).to_le_bytes());
        bytes.extend(50.0f64.to_le_bytes());
        bytes.extend(cell_m.to_le_bytes());
        bytes.extend(heights.iter().flat_map(|height| height.to_le_bytes()));
        bytes
    }

    #[test]
    fn heights_are_bilinear_and_clamped() {
        let terrain = Terrain::parse(&terrain_bytes(3, 2, 10.0, &[0, 10, 20, 100, 110, 120])).unwrap();
        assert_eq!((terrain.columns(), terrain.rows(), terrain.is_flat()), (3, 2, false));
        assert_eq!(terrain.height_m([-100.0, 50.0]), 0.0);
        assert_eq!(terrain.height_m([-95.0, 55.0]), 55.0);
        assert_eq!(terrain.height_m([-1e12, -1e12]), 0.0);
        assert!((terrain.height_m([1e12, f64::INFINITY]) - 120.0).abs() < 0.2);
        assert!(terrain.height_m([f64::NAN, f64::NAN]).is_finite());
    }

    #[test]
    fn the_sample_gives_the_heights_of_the_script_that_made_the_references() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.terrain");
        let terrain = Terrain::parse(&std::fs::read(path).unwrap()).unwrap();
        for (position, expected_m) in [
            ([0.0, 0.0], 0.0),
            ([21152.9, 41080.4], 177.11727861771016),
            ([30000.5, 90000.25], 1660.6495400454342),
            ([1e9, 1e9], 4354.59228700001),
        ] {
            assert!((terrain.height_m(position) - expected_m).abs() < 1e-9, "{position:?}");
        }
    }

    #[test]
    fn absurd_or_truncated_files_are_refused() {
        let good = terrain_bytes(2, 2, 10.0, &[1, 2, 3, 4]);
        assert!(Terrain::parse(&good).is_ok());
        for length in 0..good.len() {
            assert!(Terrain::parse(&good[..length]).is_err());
        }
        assert!(Terrain::parse(&terrain_bytes(u32::MAX, u32::MAX, 10.0, &[1])).is_err());
        assert!(Terrain::parse(&terrain_bytes(1, 4, 10.0, &[1, 2, 3, 4])).is_err());
        for cell_m in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(Terrain::parse(&terrain_bytes(2, 2, cell_m, &[1, 2, 3, 4])).is_err());
        }
    }

    #[test]
    fn a_flat_terrain_is_at_sea_level_everywhere() {
        let terrain = Terrain::flat();
        assert!(terrain.is_flat());
        assert_eq!(terrain.height_m([12_345.0, -6_789.0]), 0.0);
    }

    #[test]
    fn a_copy_shares_the_heights() {
        let terrain = Terrain::from_heights(2, 2, 0.0, 0.0, 10.0, vec![1, 2, 3, 4]);
        assert_eq!(terrain.clone().heights().as_ptr(), terrain.heights().as_ptr());
    }
}
