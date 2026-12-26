//! What came out of the processing, by row of pulses and by cell: the ground of the decision, of the plots and of the video.

use super::kernel::MARGIN;
use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub(super) struct Map {
    pub first_row: i64,
    pub first_cell: i64,
    pub rows: usize,
    pub cells: usize,
    filters: usize,
    /// Strength over threshold. Once decided, over 1 means seen.
    pub score: Vec<f32>,
    /// The same against the threshold of a crossing that counts alone.
    pub alone: Vec<f32>,
    /// Strength over what is there without any echo: the noise, and what the ground leaves.
    pub power: Vec<f32>,
    /// That, over the noise alone.
    pub level: Vec<f32>,
    /// Which filter gave it.
    pub filter: Vec<u8>,
    /// Strength of the pulses as they come; empty unless wanted.
    pub raw: Vec<f32>,
    by_filter: Vec<f32>,
}

/// The cells of one row that a tile has just played.
pub(super) struct Cells<'a> {
    pub score: &'a mut [f32],
    pub alone: &'a mut [f32],
    pub power: &'a mut [f32],
    pub level: &'a mut [f32],
    pub filter: &'a mut [u8],
}

impl Map {
    pub fn reset(&mut self, first_row: i64, rows: usize, first_cell: i64, cells: usize, filters: usize, wants_raw: bool) {
        (self.first_row, self.rows, self.first_cell, self.cells, self.filters) = (first_row, rows, first_cell, cells, filters);
        let size = rows * cells;
        for (values, size) in [
            (&mut self.score, size),
            (&mut self.alone, size),
            (&mut self.power, size),
            (&mut self.level, size),
            (&mut self.raw, if wants_raw { size } else { 0 }),
            (&mut self.by_filter, size * filters),
        ] {
            values.clear();
            values.resize(size, 0.0);
        }
        self.filter.clear();
        self.filter.resize(size, 0);
    }

    pub fn at(&self, row: usize, cell: usize) -> usize {
        row * self.cells + cell
    }

    /// Whether every filter was kept, and not only the best.
    pub fn has_filters(&self) -> bool {
        self.filters > 0
    }

    pub fn power_of_filter(&self, row: usize, cell: usize, filter: usize) -> f32 {
        self.by_filter[(row * self.filters + filter) * self.cells + cell]
    }

    /// Cells of a row that a tile has tested, and the lanes where they are.
    fn overlap(&self, tile_first_cell: i64, width: usize) -> (Range<usize>, Range<usize>) {
        let first = (tile_first_cell + MARGIN as i64).max(self.first_cell);
        let last = (tile_first_cell + (width - MARGIN - 1) as i64).min(self.first_cell + self.cells as i64).max(first);
        let within = |origin: i64| (first - origin) as usize..(last - origin) as usize;
        (within(self.first_cell), within(tile_first_cell))
    }

    pub fn write(&mut self, row: usize, tile_first_cell: i64, width: usize, write: impl FnOnce(Cells, Range<usize>)) {
        let (cells, lanes) = self.overlap(tile_first_cell, width);
        let places = row * self.cells + cells.start..row * self.cells + cells.end;
        let cells = Cells {
            score: &mut self.score[places.clone()],
            alone: &mut self.alone[places.clone()],
            power: &mut self.power[places.clone()],
            level: &mut self.level[places.clone()],
            filter: &mut self.filter[places],
        };
        write(cells, lanes);
    }

    pub fn write_raw(&mut self, row: usize, tile_first_cell: i64, width: usize, write: impl FnOnce(Range<usize>, &mut [f32])) {
        let (cells, lanes) = self.overlap(tile_first_cell, width);
        let start = row * self.cells;
        write(lanes, &mut self.raw[start + cells.start..start + cells.end]);
    }

    /// Keeps every filter, for the speed; `only`: the lanes to write.
    pub fn write_filters<'a>(
        &mut self,
        row: usize,
        tile_first_cell: i64,
        width: usize,
        count: usize,
        only: Option<&[bool]>,
        power: impl Fn(usize) -> &'a [f32],
    ) {
        if self.filters < count {
            return;
        }
        let (cells, lanes) = self.overlap(tile_first_cell, width);
        for filter in 0..count {
            let start = (row * self.filters + filter) * self.cells;
            let to = &mut self.by_filter[start + cells.start..start + cells.end];
            let from = &power(filter)[lanes.clone()];
            match only {
                None => to.copy_from_slice(from),
                Some(only) => {
                    for ((to, from), is_wanted) in to.iter_mut().zip(from).zip(&only[lanes.clone()]) {
                        *to = if *is_wanted { *from } else { *to };
                    }
                }
            }
        }
    }

    /// Two crossings among three rows that follow each other, or one that is far over: the score is that of the weakest needed.
    pub fn decide_by_pairs(&mut self, scratch: &mut Vec<f32>) {
        scratch.clear();
        scratch.extend_from_slice(&self.score);
        for row in 0..self.rows {
            let start = row * self.cells;
            let scores = &mut self.score[start..start + self.cells];
            scores.copy_from_slice(&self.alone[start..start + self.cells]);
            let own = &scratch[start..start + self.cells];
            for other in row.saturating_sub(2)..(row + 3).min(self.rows) {
                if other == row {
                    continue;
                }
                let others = &scratch[other * self.cells..(other + 1) * self.cells];
                for ((score, &one), &two) in scores.iter_mut().zip(own).zip(others) {
                    let weakest = if one < two { one } else { two };
                    *score = if weakest > *score { weakest } else { *score };
                }
            }
        }
    }
}
