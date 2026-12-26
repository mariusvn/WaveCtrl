//! A whole bearing at once: the ground is read a single time, and each distance looks at the part of it that lies before.

use super::elementary::sin_cos;
use super::strength::{Path, Wave};
use super::walk::{Grid, Walk};

/// The heights asked for along a bearing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level {
    /// Above the ground of each place, in metres: a few of them for what the ground itself sends back.
    AboveGround(f64),
    /// Above the sea: an aircraft that flies level.
    Altitude(f64),
}

/// The ground from an antenna in one direction. Kept from one bearing to the next, so that nothing is allocated.
#[derive(Clone, Debug, Default)]
pub struct Bearing {
    walk: Walk,
    steps: usize,
}

impl Bearing {
    /// `bearing_deg` clockwise from north; `antenna_m` above the sea.
    pub fn go(&mut self, grid: &Grid, antenna: [f64; 2], antenna_m: f64, bearing_deg: f64, range_m: f64) {
        let (sine, cosine) = sin_cos(bearing_deg.to_radians());
        let steps = (range_m / grid.step_m()).ceil().max(1.0);
        // one step more, so that the last place is a whole step as the others
        let far_m = (steps + 0.5) * grid.step_m();
        self.walk.go(grid, antenna, antenna_m, [antenna[0] + sine * far_m, antenna[1] + cosine * far_m]);
        self.steps = steps as usize;
    }

    /// Between two places of `each`.
    pub fn step_m(&self) -> f64 {
        self.walk.step_m
    }

    /// How many places there are, the first one step away from the antenna.
    pub fn len(&self) -> usize {
        self.steps
    }

    pub fn is_empty(&self) -> bool {
        self.steps == 0
    }

    /// Ground above the sea at place `index`.
    pub fn ground_m(&self, index: usize) -> f64 {
        f64::from(self.walk.ground[index + 1])
    }

    /// The path to place `index`, as `Walk::strength` gives it. Under the ground, `None`.
    pub fn path(&mut self, index: usize, level: Level, wave: Wave, pattern_db: impl Fn(f64) -> f64) -> Option<Path> {
        let ground_m = self.ground_m(index);
        let altitude_m = match level {
            Level::AboveGround(height_m) => ground_m + height_m,
            Level::Altitude(altitude_m) => altitude_m,
        };
        if altitude_m <= ground_m {
            return None;
        }
        self.walk.stop_at(index + 1);
        Some(self.walk.strength(altitude_m, wave, pattern_db))
    }
}
