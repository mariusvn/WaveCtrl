//! The ground under one path, read once, and what plain geometry says of it.

use super::strength::{LANES, largest};
use crate::TWICE_BENT_RADIUS_M;

/// Without heights there is only the curve of the Earth to follow.
const FLAT_STEP_M: f64 = 500.0;
/// A finer grid than this would cost much and tell nothing more.
const SHORTEST_STEP_M: f64 = 10.0;
/// What hides is the horizon rather than a ridge when the ground stands no higher there: sea or coastal plain.
const HORIZON_GROUND_M: f64 = 10.0;
/// One cell in the fixed point of a walk.
const ONE: f64 = 4_294_967_296.0;

/// Heights of the ground, in metres above the sea, row by row from the south, each from the west. Without heights: the sea everywhere.
#[derive(Clone, Copy, Debug)]
pub struct Grid<'a> {
    pub heights: &'a [i16],
    pub columns: usize,
    pub rows: usize,
    pub west_m: f64,
    pub south_m: f64,
    pub cell_m: f64,
}

impl Grid<'_> {
    pub const SEA: Grid<'static> = Grid { heights: &[], columns: 0, rows: 0, west_m: 0.0, south_m: 0.0, cell_m: 1.0 };

    pub fn is_sea(&self) -> bool {
        self.heights.is_empty()
    }

    pub(super) fn step_m(&self) -> f64 {
        if self.is_sea() { FLAT_STEP_M } else { self.cell_m.max(SHORTEST_STEP_M) }
    }

    /// Bilinear, clamped to the edges: the arithmetic of the references of `samples/senaki.sight.csv`.
    #[inline]
    pub fn height_m(&self, place: [f64; 2]) -> f64 {
        let u = ((place[0] - self.west_m) / self.cell_m).max(0.0).min(self.columns as f64 - 1.001);
        let v = ((place[1] - self.south_m) / self.cell_m).max(0.0).min(self.rows as f64 - 1.001);
        let (column, row) = (u as usize, v as usize);
        let (u, v) = (u - column as f64, v - row as f64);
        let south_west = row * self.columns + column;
        let north_west = south_west + self.columns;
        let (Some(&[low_west, low_east]), Some(&[high_west, high_east])) =
            (self.heights.get(south_west..south_west + 2), self.heights.get(north_west..north_west + 2))
        else {
            return 0.0;
        };
        let low = f64::from(low_west) * (1.0 - u) + f64::from(low_east) * u;
        let high = f64::from(high_west) * (1.0 - u) + f64::from(high_east) * u;
        low * (1.0 - v) + high * v
    }
}

/// Bilinear height at a place in the fixed point of a walk.
#[inline(always)]
fn between_four(grid: &Grid, column: u64, row: u64) -> f32 {
    let south_west = (row >> 32) as usize * grid.columns + (column >> 32) as usize;
    let (Some(south), Some(north)) = (grid.heights.get(south_west..), grid.heights.get(south_west + grid.columns..)) else {
        return 0.0;
    };
    let (&[south_west, south_east, ..], &[north_west, north_east, ..]) = (south, north) else {
        return 0.0;
    };
    // in integers: heights times 2^16, then times 2^32
    let (east, north) = ((column as u32 >> 16) as i32, i64::from(row as u32 >> 16));
    let mix = |west: i16, other: i16| (i32::from(west) << 16) + (i32::from(other) - i32::from(west)) * east;
    let (low, high) = (mix(south_west, south_east), mix(north_west, north_east));
    ((i64::from(low) << 16) + i64::from(high.wrapping_sub(low)) * north) as f32 * (1.0 / ONE as f32)
}

/// The highest point of the ground on the way, as the antenna sees it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ridge {
    /// From the antenna.
    pub distance_m: f64,
    pub place: [f64; 2],
    pub ground_m: f64,
}

impl Ridge {
    /// No relief stands there: the curve of the Earth hides by itself.
    pub fn is_horizon(&self) -> bool {
        self.ground_m <= HORIZON_GROUND_M
    }
}

/// What a straight ray sees over the bent Earth: `lowest_visible` of the crate `radar`, to the last bit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sight {
    /// Above the sea.
    pub lowest_visible_m: f64,
    /// None when it is the ground under the target itself.
    pub ridge: Option<Ridge>,
    pub distance_m: f64,
}

/// The ground between an antenna and a place, kept from one use to the next so that nothing is allocated. One walk serves all altitudes
/// above the place and all wavelengths.
#[derive(Clone, Debug, Default)]
pub struct Walk {
    pub(super) antenna: [f64; 2],
    pub(super) antenna_m: f64,
    target: [f64; 2],
    pub(super) distance_m: f64,
    pub(super) step_m: f64,
    /// Steps strictly before the place.
    pub(super) last: usize,
    /// Every step from the foot of the antenna, then the place itself.
    pub(super) ground: Vec<f32>,
    /// The same, less the drop of the Earth.
    pub(super) flat: Vec<f32>,
    pub(super) place_ground_m: f64,
    is_sea: bool,
    /// Room for `strength`.
    pub(super) tilts: Vec<f32>,
    pub(super) mirrors: Vec<super::mirrors::Mirror>,
    pub(super) edges: Vec<super::mirrors::Edge>,
    pub(super) open: Vec<usize>,
}

impl Walk {
    /// `antenna_m` above the sea.
    pub fn new(grid: &Grid, antenna: [f64; 2], antenna_m: f64, place: [f64; 2]) -> Walk {
        let mut walk = Walk::default();
        walk.go(grid, antenna, antenna_m, place);
        walk
    }

    pub fn go(&mut self, grid: &Grid, antenna: [f64; 2], antenna_m: f64, place: [f64; 2]) {
        let step_m = grid.step_m();
        let (east, north) = (place[0] - antenna[0], place[1] - antenna[1]);
        // a target right over the antenna still has a direction
        let distance_m = (east * east + north * north).sqrt().max(0.01);
        let mut last = (distance_m / step_m) as usize;
        if last as f64 * step_m >= distance_m {
            last -= 1;
        }
        *self = Walk {
            antenna,
            antenna_m,
            target: place,
            distance_m,
            step_m,
            last,
            ground: std::mem::take(&mut self.ground),
            flat: std::mem::take(&mut self.flat),
            place_ground_m: if grid.is_sea() { 0.0 } else { grid.height_m(place) },
            is_sea: grid.is_sea(),
            tilts: std::mem::take(&mut self.tilts),
            mirrors: std::mem::take(&mut self.mirrors),
            edges: std::mem::take(&mut self.edges),
            open: std::mem::take(&mut self.open),
        };
        self.ground.clear();
        self.read(grid, [east, north]);
        self.ground.push(self.place_ground_m as f32);
        let curve = (step_m * step_m / TWICE_BENT_RADIUS_M) as f32;
        self.flat.clear();
        self.flat.extend(self.ground.iter().enumerate().map(|(index, ground_m)| {
            let index = index as i32 as f32;
            ground_m - index * index * curve
        }));
        self.flat[last + 1] = (self.place_ground_m - crate::drop_m(distance_m)) as f32;
    }

    fn read(&mut self, grid: &Grid, way: [f64; 2]) {
        let count = self.last + 1;
        if grid.is_sea() {
            self.ground.resize(count, 0.0);
            return;
        }
        // in cells from the south-west corner, in fixed point: exact, and turned into an index by a shift
        let fixed = |cells: f64| (cells * ONE) as i64;
        let start = [(self.antenna[0] - grid.west_m) / grid.cell_m, (self.antenna[1] - grid.south_m) / grid.cell_m];
        let most = [fixed(grid.columns as f64 - 1.001), fixed(grid.rows as f64 - 1.001)];
        let per_step = self.step_m / self.distance_m / grid.cell_m;
        let (mut u, mut v) = (fixed(start[0]), fixed(start[1]));
        let (du, dv) = (fixed(way[0] * per_step), fixed(way[1] * per_step));
        let ends = [[u, v], [u + du * self.last as i64, v + dv * self.last as i64]];
        let is_inside = ends.iter().all(|end| (0..=most[0]).contains(&end[0]) && (0..=most[1]).contains(&end[1]));
        self.ground.resize(count, 0.0);
        if is_inside {
            for ground_m in &mut self.ground {
                *ground_m = between_four(grid, u as u64, v as u64);
                u += du;
                v += dv;
            }
        } else {
            for ground_m in &mut self.ground {
                *ground_m = between_four(grid, u.clamp(0, most[0]) as u64, v.clamp(0, most[1]) as u64);
                u += du;
                v += dv;
            }
        }
    }

    /// Makes a step already read the place itself.
    pub(super) fn stop_at(&mut self, step: usize) {
        self.last = step - 1;
        self.distance_m = step as f64 * self.step_m;
        self.place_ground_m = f64::from(self.ground[step]);
    }

    pub fn distance_m(&self) -> f64 {
        self.distance_m
    }

    /// Ground at the place itself, above the sea.
    pub fn place_ground_m(&self) -> f64 {
        self.place_ground_m
    }

    /// Where the straight ray to that place is stopped, and how high one must be to be seen there.
    pub fn sight(&self, grid: &Grid) -> Sight {
        let distance_m = self.distance_m;
        if self.is_sea {
            let horizon_m = (self.antenna_m.max(0.0) * TWICE_BENT_RADIUS_M).sqrt();
            let is_beyond = distance_m > horizon_m;
            let ridge = is_beyond.then(|| Ridge { distance_m: horizon_m, place: self.along(horizon_m), ground_m: 0.0 });
            return Sight { lowest_visible_m: if is_beyond { crate::drop_m(distance_m - horizon_m) } else { 0.0 }, ridge, distance_m };
        }
        let mut slope = f64::NEG_INFINITY;
        let mut highest = None;
        let step = self.step_m as f32;
        let antenna_m = self.antenna_m as f32;
        let near = |flat_m: f32, step_index: f32| (flat_m - antenna_m) / (step_index * step);
        let steepest = largest(&self.flat[1..=self.last], 1, near);
        // the walk is in f32: the few steps that could be the steepest are weighed again as the reference does
        let close = steepest - 1e-6 - steepest.abs() * 1e-6;
        for (block, flat) in self.flat[1..=self.last].chunks(LANES).enumerate() {
            let start = block * LANES + 1;
            if largest(flat, start, near) < close {
                continue;
            }
            for index in (start..start + flat.len()).filter(|&index| near(self.flat[index], index as f32) >= close) {
                let walked_m = index as f64 * self.step_m;
                let ground_m = grid.height_m(self.along(walked_m));
                let exact = (ground_m - crate::drop_m(walked_m) - self.antenna_m) / walked_m;
                if exact > slope {
                    slope = exact;
                    highest = Some((walked_m, ground_m));
                }
            }
        }
        let seen_m = self.antenna_m + slope * distance_m + crate::drop_m(distance_m);
        let highest = highest.filter(|_| seen_m > self.place_ground_m);
        let ridge = highest.map(|(ridge_m, ground_m)| Ridge { distance_m: ridge_m, place: self.along(ridge_m), ground_m });
        Sight { lowest_visible_m: if ridge.is_some() { seen_m } else { self.place_ground_m }, ridge, distance_m }
    }

    fn along(&self, walked_m: f64) -> [f64; 2] {
        let part = walked_m / self.distance_m;
        [0, 1].map(|axis| self.antenna[axis] + (self.target[axis] - self.antenna[axis]) * part)
    }
}
