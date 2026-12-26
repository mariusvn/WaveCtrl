//! Heights of the ground on a regular grid, its slopes, and where the sea is.

use crate::Flat;
use std::sync::{Arc, OnceLock};

const MAGIC: &[u8; 8] = b"WCTERR01";
const HEADER_BYTES: usize = 40;
/// Far beyond any theatre; it keeps a damaged header from asking for a huge grid.
const MAX_SIDE_CELLS: u32 = 32_768;
const MAX_EXTENT_M: f64 = 1e8;

/// Cells of the mask of the sea on each side of one of the heights: 175 to 280 m in the theatres.
const SEA_CELLS: usize = 2;
/// The slope of a place is that of its surroundings over so many metres, whatever the grid.
const SLOPE_SPAN_M: f64 = 900.0;
/// Slopes are kept as tangents, in steps of 1/256: a quarter of a degree, up to 45.
const SLOPE_STEPS: f64 = 256.0;

/// A copy shares the heights, the sea and the slopes: it costs nothing.
#[derive(Clone, Debug)]
pub struct Terrain {
    columns: usize,
    rows: usize,
    west_m: f64,
    south_m: f64,
    cell_m: f64,
    /// Row by row from the south, each from the west; empty when the ground is flat.
    heights: Arc<[i16]>,
    /// One bit for each cell of the mask, by rows of whole words, from the south-west; empty when nobody said where the sea is.
    sea: Arc<[u64]>,
    /// One for each height, found when first asked.
    slopes: Arc<OnceLock<Vec<u8>>>,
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
        Ok(Terrain { columns: columns as usize, rows: rows as usize, west_m, south_m, cell_m, heights, sea: Arc::default(), slopes: Arc::default() })
    }

    /// `heights` row by row from the south, each from the west; the first one stands at `west_m`, `south_m`. Two of each at least.
    pub fn from_heights(columns: usize, rows: usize, west_m: f64, south_m: f64, cell_m: f64, heights: Vec<i16>) -> Terrain {
        assert!(columns > 1 && rows > 1 && heights.len() == columns * rows, "{columns} by {rows} heights expected, not {}", heights.len());
        Terrain { columns, rows, west_m, south_m, cell_m, heights: heights.into(), sea: Arc::default(), slopes: Arc::default() }
    }

    /// Height 0 everywhere: for a recording that comes without its terrain. The ground is unknown rather than flat: it hides nothing but what
    /// the curve of the Earth hides, and is said to be neither the sea nor a plain that would send echoes back.
    pub fn flat() -> Terrain {
        Terrain { columns: 0, rows: 0, west_m: 0.0, south_m: 0.0, cell_m: 1.0, heights: Arc::default(), sea: Arc::default(), slopes: Arc::default() }
    }

    /// The same with the sea inside these closed polygons, which may overlap.
    pub fn with_sea(self, polygons: &[Vec<Flat>]) -> Terrain {
        if self.is_flat() || polygons.is_empty() {
            return self;
        }
        let (columns, rows) = (self.columns * SEA_CELLS, self.rows * SEA_CELLS);
        let words = columns.div_ceil(64);
        let cell_m = self.cell_m / SEA_CELLS as f64;
        // in cells of the mask, whose middles are at whole numbers
        let on_mask = |place: Flat| [(place[0] - self.west_m) / cell_m, (place[1] - self.south_m) / cell_m];
        let mut sea = vec![0u64; words * rows];
        let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); rows];
        for polygon in polygons {
            let ends = polygon.iter().zip(polygon.iter().cycle().skip(1));
            for (from, to) in ends.map(|(&from, &to)| (on_mask(from), on_mask(to))) {
                let (low, high) = if from[1] <= to[1] { (from, to) } else { (to, from) };
                let first = low[1].ceil().max(0.0);
                let mut row = first;
                // the higher end belongs to the next side
                while row < high[1] && row < rows as f64 {
                    crossings[row as usize].push(low[0] + (high[0] - low[0]) * (row - low[1]) / (high[1] - low[1]));
                    row += 1.0;
                }
            }
            for (row, crossings) in crossings.iter_mut().enumerate().filter(|(_, crossings)| !crossings.is_empty()) {
                crossings.sort_unstable_by(f64::total_cmp);
                for pair in crossings.chunks_exact(2) {
                    let column = |crossing: f64| crossing.ceil().clamp(0.0, columns as f64) as usize;
                    fill(&mut sea[row * words..][..words], column(pair[0]), column(pair[1]));
                }
                crossings.clear();
            }
        }
        Terrain { sea: sea.into(), ..self }
    }

    /// From the coast, and not from the heights: some of the land is at zero or under it. Beyond the edges, as at the edge.
    #[inline]
    pub fn is_sea(&self, position: Flat) -> bool {
        if self.sea.is_empty() {
            return false;
        }
        let cells = SEA_CELLS as f64 / self.cell_m;
        let (columns, rows) = (self.columns * SEA_CELLS, self.rows * SEA_CELLS);
        // a number that is negative or not one gives the first cell
        let column = (((position[0] - self.west_m) * cells + 0.5) as usize).min(columns - 1);
        let row = (((position[1] - self.south_m) * cells + 0.5) as usize).min(rows - 1);
        self.sea[row * columns.div_ceil(64) + column / 64] >> (column % 64) & 1 == 1
    }

    /// Of the steepest way up, over `SLOPE_SPAN_M`. The first call reads the whole terrain.
    #[inline]
    pub fn slope_deg(&self, position: Flat) -> f64 {
        static DEGREES: OnceLock<[f64; 256]> = OnceLock::new();
        if self.is_flat() {
            return 0.0;
        }
        let slopes = self.slopes.get_or_init(|| self.find_slopes());
        let column = (((position[0] - self.west_m) / self.cell_m + 0.5) as usize).min(self.columns - 1);
        let row = (((position[1] - self.south_m) / self.cell_m + 0.5) as usize).min(self.rows - 1);
        // rounded, so that every machine has the same
        let degrees = DEGREES.get_or_init(|| std::array::from_fn(|steps| ((steps as f64 / SLOPE_STEPS).atan().to_degrees() * 1e6).round() / 1e6));
        degrees[usize::from(slopes[row * self.columns + column])]
    }

    fn find_slopes(&self) -> Vec<u8> {
        let (columns, rows) = (self.columns, self.rows);
        let reach = SLOPE_SPAN_M / 2.0 / self.cell_m;
        let (whole, part) = (reach as usize, (reach - reach.floor()) as f32);
        // the height so many cells away is between two of them, the same two for every place; no farther than the edge
        let near = |index: usize, last: usize| [index.saturating_sub(whole), index.saturating_sub(whole + 1), (index + whole).min(last), (index + whole + 1).min(last)];
        let by_metre = (SLOPE_STEPS / SLOPE_SPAN_M) as f32;
        let across = |[low, lower, high, higher]: [i16; 4]| {
            let [low, lower, high, higher] = [low, lower, high, higher].map(f32::from);
            (high + (higher - high) * part - low - (lower - low) * part) * by_metre
        };
        let steps = |east: f32, north: f32| ((east * east + north * north).sqrt() + 0.5) as u8;

        let mut slopes = vec![0u8; columns * rows];
        for (row, slopes) in slopes.chunks_exact_mut(columns).enumerate() {
            let line = &self.heights[row * columns..][..columns];
            let around = near(row, rows - 1).map(|row| &self.heights[row * columns..][..columns]);
            // far from the edges the four are at a constant distance: the processor takes several places at once
            let inside = (whole + 1).min(columns)..columns.saturating_sub(whole + 1).max((whole + 1).min(columns));
            for column in (0..inside.start).chain(inside.end..columns) {
                slopes[column] = steps(across(near(column, columns - 1).map(|column| line[column])), across(around.map(|line| line[column])));
            }
            let count = inside.len();
            if count == 0 {
                continue;
            }
            let first = inside.start;
            let beside = [first - whole, first - whole - 1, first + whole, first + whole + 1].map(|from| &line[from..][..count]);
            let around = around.map(|line| &line[first..][..count]);
            for (index, slope) in slopes[first..][..count].iter_mut().enumerate() {
                *slope = steps(across([beside[0][index], beside[1][index], beside[2][index], beside[3][index]]), across([around[0][index], around[1][index], around[2][index], around[3][index]]));
            }
        }
        slopes
    }

    /// Whether they are copies of each other.
    pub fn is_same(&self, other: &Terrain) -> bool {
        Arc::ptr_eq(&self.heights, &other.heights) && Arc::ptr_eq(&self.sea, &other.sea) || self.is_flat() && other.is_flat()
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

/// Sets the bits from one, included, to another, not included.
fn fill(words: &mut [u64], from: usize, to: usize) {
    if from >= to {
        return;
    }
    let (first, last) = (from / 64, (to - 1) / 64);
    let (after, until) = (u64::MAX << (from % 64), u64::MAX >> (63 - (to - 1) % 64));
    if first == last {
        words[first] |= after & until;
        return;
    }
    words[first] |= after;
    words[first + 1..last].fill(u64::MAX);
    words[last] |= until;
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

    /// Heights of a plane that climbs to the east, 100 cells wide and high.
    fn inclined(cell_m: f64, by_cell: i16) -> Terrain {
        Terrain::from_heights(100, 100, -1000.0, 2000.0, cell_m, (0..10_000).map(|index| index % 100 * by_cell).collect())
    }

    #[test]
    fn the_sea_is_where_the_polygons_are_whatever_the_heights() {
        let square = |west: f64, south: f64, side: f64| vec![[west, south], [west + side, south], [west + side, south + side], [west, south + side]];
        // two squares that overlap, a triangle cut by the edge, and one that turns the other way
        let mut turned = square(30_000.0, 30_000.0, 5000.0);
        turned.reverse();
        let polygons = [square(0.0, 5000.0, 10_000.0), square(5000.0, 5000.0, 10_000.0), vec![[-9000.0, 20_000.0], [9000.0, 30_000.0], [-9000.0, 40_000.0]], turned];
        let terrain = inclined(500.0, 10).with_sea(&polygons);
        let is_inside = |polygon: &[Flat], place: Flat| {
            let sides = polygon.iter().zip(polygon.iter().cycle().skip(1));
            sides.filter(|(a, b)| (a[1] > place[1]) != (b[1] > place[1]) && place[0] < (b[0] - a[0]) * (place[1] - a[1]) / (b[1] - a[1]) + a[0]).count() % 2 == 1
        };
        let mut wrong = 0;
        for index in 0..40_000 {
            let place = [-990.0 + f64::from(index % 200) * 245.0, 2010.0 + f64::from(index / 200) * 245.0];
            wrong += u32::from(terrain.is_sea(place) != polygons.iter().any(|polygon| is_inside(polygon, place)));
        }
        assert!(wrong < 400, "{wrong} of 40,000 places are on the wrong side of the coast");
        assert!(terrain.is_sea([7000.0, 9000.0]) && !terrain.is_sea([20_000.0, 9000.0]) && terrain.is_sea([-1e9, 30_000.0]));
        assert!(!inclined(500.0, 10).is_sea([7000.0, 9000.0]) && !Terrain::flat().with_sea(&polygons).is_sea([7000.0, 9000.0]));
        assert!(!terrain.is_sea([f64::NAN, f64::NAN]));
    }

    #[test]
    fn a_slope_is_the_same_on_a_fine_and_on_a_coarse_grid() {
        for (cell_m, by_cell) in [(350.0, 35), (463.0, 46), (560.0, 56), (100.0, 10), (1000.0, 100)] {
            let slope_deg = inclined(cell_m, by_cell).slope_deg([-1000.0 + 50.0 * cell_m, 2000.0 + 50.0 * cell_m]);
            assert!((slope_deg - 5.71).abs() < 0.2, "{slope_deg} degrees with {cell_m} m");
        }
        // it does not see a step past the edge
        assert!(inclined(500.0, 50).slope_deg([-1000.0, 2000.0]) < 5.8);
        assert_eq!(Terrain::flat().slope_deg([0.0, 0.0]), 0.0);
        assert!(inclined(100.0, 300).slope_deg([4000.0, 7000.0]) > 44.0, "a cliff is no more than 45 degrees");
    }

    #[test]
    fn copies_are_the_same_terrain() {
        let terrain = inclined(500.0, 10);
        let with_sea = terrain.clone().with_sea(&[vec![[0.0, 5000.0], [9000.0, 5000.0], [0.0, 9000.0]]]);
        assert!(terrain.is_same(&terrain.clone()) && with_sea.is_same(&with_sea.clone()) && !with_sea.is_same(&terrain) && !terrain.is_same(&inclined(500.0, 10)));
        assert!(Terrain::flat().is_same(&Terrain::flat()));
    }

    #[test]
    #[ignore = "a measure, to run in release"]
    fn speed_of_the_slopes_of_a_theatre() {
        let heights = (0..3000 * 1750).map(|index: i32| (index.wrapping_mul(7919) % 3000) as i16).collect();
        let terrain = Terrain::from_heights(3000, 1750, 0.0, 0.0, 350.0, heights);
        let start = std::time::Instant::now();
        std::hint::black_box(terrain.find_slopes());
        println!("{:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    }
}
