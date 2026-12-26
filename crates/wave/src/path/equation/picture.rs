//! From the heights of the equation to the points of a picture.

use super::Scene;
use super::sine::Parts;
use crate::path::elementary::smooth_step;
use crate::path::strength::{FLOOR_DB, knife_loss_db};
use crate::{TWICE_BENT_RADIUS_M, drop_m};

/// Elevations at which the pattern of the antenna is kept, a tenth of a degree apart.
const ELEVATIONS: usize = 1801;

/// Strength over a whole vertical plane.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub columns: usize,
    pub rows: usize,
    /// One way, in decibels against empty space at the same distance, in the axis of the beam, and never under `FLOOR_DB`. Row by row from
    /// the sea, each from the antenna: point (column, row) covers the distances from column / columns to (column + 1) / columns of the
    /// range, and so for the heights up to the ceiling.
    pub strength_db: Vec<f32>,
    /// Ground above the sea at the middle of each column.
    pub ground_m: Vec<f32>,
}

#[derive(Clone, Debug)]
pub(super) struct Painter {
    columns: usize,
    rows: usize,
    column_m: f64,
    row_m: f64,
    length_m: f64,
    pattern_db: Vec<f32>,
    antenna_m: f64,
    /// Column by column here: they are painted in that order.
    strength_db: Vec<f32>,
    ground_m: Vec<f32>,
    painted: usize,
    /// One column at the last step and at the one before.
    now: Vec<f32>,
    before: Vec<f32>,
    before_at: (f64, f64),
}

impl Painter {
    pub fn new(columns: usize, rows: usize, scene: &Scene, pattern_db: &impl Fn(f64) -> f64) -> Painter {
        Painter {
            columns,
            rows,
            column_m: scene.range_m / columns.max(1) as f64,
            row_m: scene.ceiling_m / rows.max(1) as f64,
            length_m: scene.wave.length_m,
            pattern_db: (0..ELEVATIONS).map(|index| pattern_db(index as f64 * 0.1 - 90.0) as f32).collect(),
            antenna_m: 0.0,
            strength_db: vec![FLOOR_DB as f32; columns * rows],
            ground_m: vec![0.0; columns],
            painted: 0,
            now: vec![FLOOR_DB as f32; rows],
            before: vec![FLOOR_DB as f32; rows],
            before_at: (0.0, 0.0),
        }
    }

    pub fn start(&mut self, antenna_m: f64) {
        self.antenna_m = antenna_m;
        self.strength_db.fill(FLOOR_DB as f32);
        self.ground_m.fill(0.0);
        self.painted = 0;
        self.before_at = (0.0, 0.0);
    }

    /// The field at a step of the equation, over the ground there: mean power over the height of each point.
    pub fn paint(&mut self, walked_m: f64, ground_m: f64, height_step_m: f64, first_m: f64, field: &Parts, count: usize) {
        if self.columns * self.rows == 0 {
            return;
        }
        let index_at = |altitude_m: f64| ((altitude_m - ground_m - first_m) / height_step_m).ceil().max(0.0) as usize;
        let scale = (self.length_m * walked_m) as f32;
        let mut from = index_at(0.0);
        for (row, value) in self.now.iter_mut().enumerate() {
            let to = index_at((row + 1) as f64 * self.row_m).min(count);
            // a point thinner than the heights of the field takes the nearest of them
            let here = if to > from { from..to } else { from.min(count - 1)..from.min(count - 1) + 1 };
            let is_ground = to == 0;
            let (re, im) = (&field.re[here.clone()], &field.im[here.clone()]);
            let power = re.iter().zip(im).map(|(re, im)| re * re + im * im).sum::<f32>() / here.len() as f32;
            *value = if is_ground { FLOOR_DB as f32 } else { (10.0 * (power * scale).max(1e-12).log10()).max(FLOOR_DB as f32) };
            from = from.max(to);
        }
        if self.painted == 0 {
            self.before.copy_from_slice(&self.now);
            self.before_at.1 = ground_m;
        }
        while self.painted < self.columns && (self.painted as f64 + 0.5) * self.column_m <= walked_m {
            let at_m = (self.painted as f64 + 0.5) * self.column_m;
            let part = ((at_m - self.before_at.0) / (walked_m - self.before_at.0)).clamp(0.0, 1.0);
            self.ground_m[self.painted] = (self.before_at.1 + (ground_m - self.before_at.1) * part) as f32;
            let column = &mut self.strength_db[self.painted * self.rows..][..self.rows];
            for ((point, before), now) in column.iter_mut().zip(&self.before).zip(&self.now) {
                *point = before + (now - before) * part as f32;
            }
            self.painted += 1;
        }
        std::mem::swap(&mut self.before, &mut self.now);
        self.before_at = (walked_m, ground_m);
    }

    /// Above the steepest rays that were followed, and behind a mountain that stands higher than them, the straight ray and one sharp edge
    /// take over: there the lobes are finer than the points of a picture.
    pub fn picture(&self, scene: &Scene) -> Picture {
        let mut strength_db = vec![FLOOR_DB as f32; self.columns * self.rows];
        let last = scene.highest_deg.to_radians().tan();
        let is_steep = |slope: f64| smooth_step(slope.abs(), 0.8 * last, last);
        let (mut skyline, mut ridge_m) = (f64::NEG_INFINITY, 1.0);
        for column in 0..self.painted {
            let walked_m = (column as f64 + 0.5) * self.column_m;
            let ground_m = f64::from(self.ground_m[column]);
            for row in 0..self.rows {
                let altitude_m = (row as f64 + 0.5) * self.row_m;
                if altitude_m <= ground_m {
                    continue;
                }
                let followed = self.strength_db[column * self.rows + row];
                let slope = (altitude_m - drop_m(walked_m) - self.antenna_m) / walked_m;
                let steep = is_steep(slope).max(if slope < skyline { is_steep(skyline) } else { 0.0 });
                let point = &mut strength_db[row * self.columns + column];
                *point = followed;
                if steep > 0.0 {
                    let leaves = slope.max(skyline);
                    let elevation = ((leaves.atan().to_degrees() + 90.0) * 10.0).round() as usize;
                    let rest_m = (walked_m - ridge_m).max(1.0);
                    let nu = (skyline - slope) * ridge_m * (2.0 * walked_m / (self.length_m * ridge_m * rest_m)).sqrt();
                    let straight = (f64::from(self.pattern_db[elevation.min(ELEVATIONS - 1)]) - knife_loss_db(nu)).max(FLOOR_DB);
                    *point += (straight as f32 - followed) * steep as f32;
                }
            }
            let slope = (ground_m - walked_m * walked_m / TWICE_BENT_RADIUS_M - self.antenna_m) / walked_m;
            if slope > skyline {
                (skyline, ridge_m) = (slope, walked_m);
            }
        }
        Picture { columns: self.columns, rows: self.rows, strength_db, ground_m: self.ground_m.clone() }
    }
}
