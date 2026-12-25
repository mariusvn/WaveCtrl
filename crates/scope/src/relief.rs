//! The mountains under the map: slopes and heights prepared once for the graphics card, which lights them (`relief.wgsl`).
//!
//! Slopes are kept rather than a finished picture: the light then comes from the top left of the screen however the map is turned (lit from
//! below, valleys look like ridges), and the colours follow the theme at once.

use picture::Flat;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Slope, in metres per metre, held by the ends of a byte. Steeper ones are as bright or as dark as it gets anyway.
pub const STEEPEST_SLOPE: f32 = 1.0;
/// Height held by a full byte. The tint does not change above.
pub const HIGHEST_M: f32 = 6000.0;

/// Texels between two heights of the terrain at most: finer, the curve is already smooth.
const FINEST: usize = 4;
/// What every graphics card accepts.
const LARGEST_SIDE: usize = 8192;
/// 64 MB on the graphics card, a third more with the smaller copies.
const LARGEST_AREA: usize = 16 << 20;
/// Slope to the east, slope to the north, height, nothing.
const BYTES_PER_TEXEL: usize = 4;

#[derive(Clone)]
pub struct Relief(Arc<ReliefData>);

pub(crate) struct ReliefData {
    /// Never the same twice in one run: the renderer knows what it has already sent.
    pub id: u64,
    pub columns: usize,
    pub rows: usize,
    /// Of the first height of the first row, which is the southern one.
    pub first: Flat,
    pub cell_m: f64,
    /// Whole size, then each half the one before, down to one texel. Rows from the south.
    pub levels: Vec<Level>,
}

pub(crate) struct Level {
    pub width: usize,
    pub height: usize,
    pub texels: Vec<u8>,
}

impl Relief {
    /// `heights` in metres, row by row from the south, each from the west; the first one is at `west_m`, `south_m`. Takes a fraction of a
    /// second: not for the thread of the interface.
    pub fn new(columns: usize, rows: usize, west_m: f64, south_m: f64, cell_m: f64, heights: &[i16]) -> Relief {
        assert!(columns > 0 && rows > 0 && heights.len() == columns * rows, "{columns} by {rows} heights expected, not {}", heights.len());
        let step = columns.max(rows).div_ceil(LARGEST_SIDE);
        if step > 1 {
            let middle_m = (step - 1) as f64 / 2.0 * cell_m;
            let (coarse_columns, coarse) = coarser(columns, heights, step);
            return Relief::new(coarse_columns, rows / step, west_m + middle_m, south_m + middle_m, cell_m * step as f64, &coarse);
        }
        let texels_per_cell = finest_for(columns, rows);
        let mut levels = vec![slopes(columns, rows, cell_m as f32, heights, texels_per_cell)];
        while let Some(level) = levels.last().filter(|level| level.width.max(level.height) > 1) {
            let next = half(level);
            levels.push(next);
        }
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        Relief(Arc::new(ReliefData { id, columns, rows, first: [west_m, south_m], cell_m, levels }))
    }

    pub(crate) fn data(&self) -> &Arc<ReliefData> {
        &self.0
    }
}

impl ReliefData {
    /// Place of a position in the texture, 0 to 1 inside the terrain, the south at 0.
    pub fn texture_position(&self, position: Flat) -> [f64; 2] {
        // a height stands at the middle of its cell
        let place = |axis: usize, count: usize| ((position[axis] - self.first[axis]) / self.cell_m + 0.5) / count as f64;
        [place(0, self.columns), place(1, self.rows)]
    }
}

fn finest_for(columns: usize, rows: usize) -> usize {
    let fits = |texels: &usize| columns.max(rows) * texels <= LARGEST_SIDE && columns * rows * texels * texels <= LARGEST_AREA;
    (2..=FINEST).rev().find(fits).unwrap_or(1)
}

/// The mean of each `step` by `step` heights; what is left over at the east and the north is dropped.
fn coarser(columns: usize, heights: &[i16], step: usize) -> (usize, Vec<i16>) {
    let coarse_columns = columns / step;
    let mut coarse = Vec::with_capacity(coarse_columns * (heights.len() / columns / step));
    for band in heights.chunks_exact(columns * step) {
        coarse.extend((0..coarse_columns).map(|column| {
            let sum: i64 = band.chunks_exact(columns).flat_map(|row| &row[column * step..][..step]).map(|&height| height as i64).sum();
            (sum / (step * step) as i64) as i16
        }));
    }
    (coarse_columns, coarse)
}

/// Cubic B-spline around one texel: weights of four heights in a row, and of their slope.
#[derive(Clone, Copy)]
struct Weights {
    /// Index of the first of the four, counted from two before the height the texel belongs to.
    first: usize,
    height: [f32; 4],
    slope: [f32; 4],
}

impl Weights {
    /// `texel` of the `count` that share a height, which stands in their middle.
    fn new(texel: usize, count: usize) -> Weights {
        let from_height = (texel as f32 + 0.5) / count as f32 - 0.5;
        let (first, u) = if from_height < 0.0 { (0, from_height + 1.0) } else { (1, from_height) };
        let v = 1.0 - u;
        Weights {
            first,
            height: [v * v * v / 6.0, (3.0 * u * u * u - 6.0 * u * u + 4.0) / 6.0, (3.0 * v * v * v - 6.0 * v * v + 4.0) / 6.0, u * u * u / 6.0],
            slope: [-v * v / 2.0, (3.0 * u * u - 4.0 * u) / 2.0, (4.0 * v - 3.0 * v * v) / 2.0, u * u / 2.0],
        }
    }
}

fn weighted(weights: &[f32; 4], values: &[f32]) -> f32 {
    weights[0] * values[0] + weights[1] * values[1] + weights[2] * values[2] + weights[3] * values[3]
}

fn slopes(columns: usize, rows: usize, cell_m: f32, heights: &[i16], texels_per_cell: usize) -> Level {
    let weights: Vec<Weights> = (0..texels_per_cell).map(|texel| Weights::new(texel, texels_per_cell)).collect();
    let (width, height) = (columns * texels_per_cell, rows * texels_per_cell);
    let texels = in_bands(width, height, |first_row, band| {
        // one row of the terrain at the height of the texels, two more heights at each end
        let mut across = vec![0.0f32; columns + 4];
        let mut across_slope = vec![0.0f32; columns + 4];
        for (y, texel_row) in band.chunks_exact_mut(width * BYTES_PER_TEXEL).enumerate() {
            let y = first_row + y;
            let weights_y = &weights[y % texels_per_cell];
            let four_rows = [0, 1, 2, 3].map(|i| {
                let row = (y / texels_per_cell + weights_y.first + i).saturating_sub(2).min(rows - 1);
                &heights[row * columns..][..columns]
            });
            for column in 0..columns {
                let four = four_rows.map(|row| row[column] as f32);
                across[column + 2] = weighted(&weights_y.height, &four);
                across_slope[column + 2] = weighted(&weights_y.slope, &four);
            }
            for row in [&mut across, &mut across_slope] {
                let (west, east) = (row[2], row[columns + 1]);
                row[..2].fill(west);
                row[columns + 2..].fill(east);
            }
            for (column, cell) in texel_row.chunks_exact_mut(texels_per_cell * BYTES_PER_TEXEL).enumerate() {
                for (texel, weights_x) in cell.chunks_exact_mut(BYTES_PER_TEXEL).zip(&weights) {
                    let start = column + weights_x.first;
                    let (heights, slopes) = (&across[start..start + 4], &across_slope[start..start + 4]);
                    texel[0] = slope_byte(weighted(&weights_x.slope, heights) / cell_m);
                    texel[1] = slope_byte(weighted(&weights_x.height, slopes) / cell_m);
                    texel[2] = (weighted(&weights_x.height, heights) / HIGHEST_M * 255.0 + 0.5) as u8;
                }
            }
        }
    });
    Level { width, height, texels }
}

/// 128: flat ground, exactly.
fn slope_byte(slope: f32) -> u8 {
    (slope / STEEPEST_SLOPE * 127.0 + 128.5).clamp(1.0, 255.0) as u8
}

fn half(level: &Level) -> Level {
    let (width, height) = ((level.width / 2).max(1), (level.height / 2).max(1));
    let row_bytes = level.width * BYTES_PER_TEXEL;
    // a level of one row or one column has no neighbour to be averaged with
    let (next_row, next_texel) = (if level.height > 1 { row_bytes } else { 0 }, if level.width > 1 { BYTES_PER_TEXEL } else { 0 });
    let texels = in_bands(width, height, |first_row, band| {
        for (y, row) in band.chunks_exact_mut(width * BYTES_PER_TEXEL).enumerate() {
            let from_row = &level.texels[(first_row + y) * 2 * row_bytes..];
            for (x, texel) in row.chunks_exact_mut(BYTES_PER_TEXEL).enumerate() {
                let corner = x * 2 * BYTES_PER_TEXEL;
                for (i, byte) in texel.iter_mut().enumerate() {
                    let four = [0, next_texel, next_row, next_row + next_texel].map(|offset| from_row[corner + i + offset] as u32);
                    *byte = ((four.iter().sum::<u32>() + 2) / 4) as u8;
                }
            }
        }
    });
    Level { width, height, texels }
}

/// Fills an image from several threads: `fill` gets the number of the first row of its band, and the band.
fn in_bands(width: usize, height: usize, fill: impl Fn(usize, &mut [u8]) + Sync) -> Vec<u8> {
    let mut texels = vec![0; width * height * BYTES_PER_TEXEL];
    let threads = std::thread::available_parallelism().map_or(4, |count| count.get()).min(16);
    // a small image is done before a thread has started
    if width * height < 64 * 64 || threads == 1 {
        fill(0, &mut texels);
        return texels;
    }
    let rows_per_thread = height.div_ceil(threads);
    std::thread::scope(|scope| {
        for (i, band) in texels.chunks_mut(rows_per_thread * width * BYTES_PER_TEXEL).enumerate() {
            let fill = &fill;
            scope.spawn(move || fill(i * rows_per_thread, band));
        }
    });
    texels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texel(relief: &Relief, position: Flat) -> [u8; 3] {
        let data = relief.data();
        let level = &data.levels[0];
        let [u, v] = data.texture_position(position);
        let (x, y) = ((u * level.width as f64) as usize, (v * level.height as f64) as usize);
        let texel = &level.texels[(y * level.width + x) * BYTES_PER_TEXEL..];
        [texel[0], texel[1], texel[2]]
    }

    #[test]
    fn a_slope_is_kept_where_it_is_and_flat_ground_stays_flat() {
        // climbs 20 m per cell of 100 m to the east, from the middle on
        let heights: Vec<i16> = (0..40).flat_map(|_| (0..60).map(|column: i16| (column - 30).max(0) * 20)).collect();
        let relief = Relief::new(60, 40, 1000.0, -2000.0, 100.0, &heights);
        assert_eq!(texel(&relief, [2000.0, 0.0]), [128, 128, 0]);
        let [east, north, height] = texel(&relief, [6000.0, 0.0]);
        assert_eq!((east, north), (128 + 25, 128));
        // 400 m
        assert_eq!(height, 17);
        assert_eq!(relief.data().levels[0].width, 240);
        let last = relief.data().levels.last().unwrap();
        assert_eq!((last.width, last.height, last.texels.len()), (1, 1, 4));
    }

    #[test]
    fn ground_that_climbs_to_the_north_does_not_climb_to_the_south() {
        let heights: Vec<i16> = (0..40).flat_map(|row: i16| [row * 30; 50]).collect();
        let [east, north, _] = texel(&Relief::new(50, 40, 0.0, 0.0, 100.0, &heights), [2500.0, 2000.0]);
        assert_eq!((east, north), (128, 128 + 38));
    }

    #[test]
    fn a_very_large_terrain_is_made_coarser() {
        assert_eq!((finest_for(672, 512), finest_for(3000, 2000), finest_for(8192, 100)), (4, 1, 1));
        let heights: Vec<i16> = (0..9000 * 4).map(|i| (i % 9000 / 100) as i16).collect();
        let relief = Relief::new(9000, 4, 0.0, 0.0, 10.0, &heights);
        let data = relief.data();
        assert_eq!((data.columns, data.rows, data.cell_m, data.first), (4500, 2, 20.0, [5.0, 5.0]));
    }
}
