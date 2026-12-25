//! The two estimators of a track: where it is and how it moves over the ground, and its height.

use crate::plot::{Height, Spread};
use world::Flat;

/// How much an aircraft may change its speed, as noise on its acceleration, in m²/s³: flying straight, turning, fighting.
const RESTLESSNESS: [f64; 3] = [2.0, 200.0, 5000.0];
/// Normalised square of a surprise above which the aircraft must be turning: one plot in 250 says so by mistake.
const SURPRISE: f64 = 11.0;
/// Under this it flies straighter than was thought.
const NO_SURPRISE: f64 = 2.0;
/// Speed of an aircraft just discovered: anything a jet does.
const FIRST_SPEED_ERROR_MPS: f64 = 200.0;
/// Nobody flies much faster; it bounds the search for the next plot.
const FASTEST_MPS: f64 = 900.0;
const SEARCH_MARGIN_M: f64 = 6000.0;
/// What a hard turn may add between two plots, one standard deviation: metres for one second, then growing with the square of time.
const TURN_ALLOWANCE_M: f64 = 16.0;
const LARGEST_TURN_ALLOWANCE_M: f64 = 1500.0;
/// Even between two radars that look at nearly the same moment: the track may not have noticed yet that the aircraft turns.
const SMALLEST_TURN_ALLOWANCE_M: f64 = 100.0;

/// Position and velocity, by a Kalman filter: each radar counts for what its error is worth, so that several refresh one track
/// without a zigzag.
#[derive(Clone, Debug)]
pub(crate) struct Movement {
    pub time_s: f64,
    /// East, north, then their speeds.
    state: [f64; 4],
    covariance: [[f64; 4]; 4],
    restlessness: usize,
}

/// A plot set against what was expected.
struct Surprise {
    offset: Flat,
    /// Inverse of the covariance of `offset`.
    weight: [[f64; 2]; 2],
    /// Squared distance in standard deviations.
    squared: f64,
}

impl Movement {
    pub fn new(time_s: f64, position: Flat, spread: &Spread) -> Movement {
        let speed_variance = FIRST_SPEED_ERROR_MPS * FIRST_SPEED_ERROR_MPS;
        Movement {
            time_s,
            state: [position[0], position[1], 0.0, 0.0],
            covariance: [
                [spread.east, spread.both, 0.0, 0.0],
                [spread.both, spread.north, 0.0, 0.0],
                [0.0, 0.0, speed_variance, 0.0],
                [0.0, 0.0, 0.0, speed_variance],
            ],
            restlessness: 0,
        }
    }

    pub fn velocity_mps(&self) -> Flat {
        [self.state[2], self.state[3]]
    }

    pub fn speed_error_mps(&self) -> f64 {
        ((self.covariance[2][2] + self.covariance[3][3]) / 2.0).max(0.0).sqrt()
    }

    pub fn position_at(&self, time_s: f64) -> Flat {
        let elapsed_s = (time_s - self.time_s).max(0.0);
        [self.state[0] + self.state[2] * elapsed_s, self.state[1] + self.state[3] * elapsed_s]
    }

    /// Plots of different radars may come slightly out of order: time never goes back.
    fn predicted(&self, time_s: f64, restlessness: usize) -> Movement {
        let elapsed_s = (time_s - self.time_s).max(0.0);
        let from = &self.covariance;
        // F P Fᵀ, F adding the speed times the elapsed time to the position
        let mut half = *from;
        for axis in 0..2 {
            for column in 0..4 {
                half[axis][column] += elapsed_s * from[axis + 2][column];
            }
        }
        let mut covariance = half;
        for row in 0..4 {
            for axis in 0..2 {
                covariance[row][axis] += elapsed_s * half[row][axis + 2];
            }
        }
        let noise = RESTLESSNESS[restlessness];
        for axis in 0..2 {
            covariance[axis][axis] += noise * elapsed_s.powi(3) / 3.0;
            covariance[axis][axis + 2] += noise * elapsed_s.powi(2) / 2.0;
            covariance[axis + 2][axis] += noise * elapsed_s.powi(2) / 2.0;
            covariance[axis + 2][axis + 2] += noise * elapsed_s;
        }
        let position = self.position_at(time_s);
        Movement { time_s: self.time_s.max(time_s), state: [position[0], position[1], self.state[2], self.state[3]], covariance, restlessness }
    }

    fn surprise(&self, position: Flat, spread: &Spread, allowance_m2: f64) -> Surprise {
        let offset = [position[0] - self.state[0], position[1] - self.state[1]];
        let east = self.covariance[0][0] + spread.east + allowance_m2;
        let north = self.covariance[1][1] + spread.north + allowance_m2;
        let both = self.covariance[0][1] + spread.both;
        let determinant = east * north - both * both;
        let weight = [[north / determinant, -both / determinant], [-both / determinant, east / determinant]];
        let squared = weight[0][0] * offset[0] * offset[0] + 2.0 * weight[0][1] * offset[0] * offset[1] + weight[1][1] * offset[1] * offset[1];
        Surprise { offset, weight, squared }
    }

    /// How far a plot is from where the track is expected, in squared standard deviations and in metres, leaving room for a turn.
    /// None when no aircraft could have gone there.
    pub fn distance_to(&self, time_s: f64, position: Flat, spread: &Spread) -> Option<(f64, f64)> {
        let elapsed_s = (time_s - self.time_s).max(0.0);
        let expected = self.position_at(time_s);
        let distance_m = (position[0] - expected[0]).hypot(position[1] - expected[1]);
        if distance_m > SEARCH_MARGIN_M + FASTEST_MPS * elapsed_s {
            return None;
        }
        let allowance_m = (TURN_ALLOWANCE_M * elapsed_s * elapsed_s).clamp(SMALLEST_TURN_ALLOWANCE_M, LARGEST_TURN_ALLOWANCE_M);
        let surprise = self.predicted(time_s, self.restlessness).surprise(position, spread, allowance_m * allowance_m);
        Some((surprise.squared, distance_m))
    }

    /// Of two tracks at the same moment, in squared standard deviations.
    pub fn distance_to_track(&self, other: &Movement, time_s: f64) -> f64 {
        let other = other.predicted(time_s, 0);
        let spread = Spread { east: other.covariance[0][0], both: other.covariance[0][1], north: other.covariance[1][1] };
        self.predicted(time_s, 0).surprise([other.state[0], other.state[1]], &spread, 0.0).squared
    }

    pub fn update(&mut self, time_s: f64, position: Flat, spread: &Spread) {
        // it calms down one step at a time, and only when that explains the plot well; it stirs as much as needed at once
        let mut restlessness = self.restlessness.saturating_sub(1);
        let (mut predicted, mut surprise);
        loop {
            predicted = self.predicted(time_s, restlessness);
            surprise = predicted.surprise(position, spread, 0.0);
            let bearable = if restlessness < self.restlessness { NO_SURPRISE } else { SURPRISE };
            if surprise.squared < bearable || restlessness + 1 == RESTLESSNESS.len() {
                break;
            }
            restlessness += 1;
        }
        let before = predicted.covariance;
        let Surprise { offset, weight, .. } = surprise;
        let gain = before.map(|row| [0, 1].map(|axis| row[0] * weight[0][axis] + row[1] * weight[1][axis]));
        for row in 0..4 {
            predicted.state[row] += gain[row][0] * offset[0] + gain[row][1] * offset[1];
            for column in 0..4 {
                predicted.covariance[row][column] -= gain[row][0] * before[0][column] + gain[row][1] * before[1][column];
            }
        }
        *self = predicted;
    }
}

/// Speed of climb of an aircraft whose height was just heard, in ft/s.
const FIRST_CLIMB_ERROR_FPS: f64 = 100.0;
/// Noise on the vertical acceleration, in ft²/s³: the heights of a 3D radar are too rough to follow small changes.
const MODE_C_RESTLESSNESS: f64 = 1.0;
const MEASURED_RESTLESSNESS: f64 = 0.1;
/// Once a height is this many standard deviations away, the climb has changed.
const CHANGE_OF_CLIMB: f64 = 3.0;
const CHANGING_RESTLESSNESS: f64 = 30.0;
/// A height that nobody refreshes is not believed longer.
const HEIGHT_LIFE_S: f64 = 30.0;
/// A climb is said once it is known this well.
const CLIMB_ERROR_FPM: f64 = 250.0;

/// Altitude in feet and climb in feet per second, by the same filter with one axis.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Climb {
    time_s: f64,
    altitude_ft: f64,
    climb_fps: f64,
    altitude_variance: f64,
    both: f64,
    climb_variance: f64,
    is_mode_c: bool,
}

impl Climb {
    pub fn new(time_s: f64, height: Height) -> Climb {
        Climb {
            time_s,
            altitude_ft: height.altitude_ft,
            climb_fps: 0.0,
            altitude_variance: height.error_ft * height.error_ft,
            both: 0.0,
            climb_variance: FIRST_CLIMB_ERROR_FPS * FIRST_CLIMB_ERROR_FPS,
            is_mode_c: height.is_mode_c,
        }
    }

    pub fn update(&mut self, time_s: f64, height: Height) {
        let is_old = time_s - self.time_s > HEIGHT_LIFE_S;
        if self.is_mode_c && !height.is_mode_c && !is_old {
            // the transponder knows better
            return;
        }
        if is_old || height.is_mode_c != self.is_mode_c {
            *self = Climb::new(time_s, height);
            return;
        }
        let elapsed_s = (time_s - self.time_s).max(0.0);
        let error_variance = height.error_ft * height.error_ft;
        let offset_ft = height.altitude_ft - self.altitude_ft - self.climb_fps * elapsed_s;
        let altitude_variance_with =
            |noise: f64| self.altitude_variance + elapsed_s * (2.0 * self.both + elapsed_s * self.climb_variance) + noise * elapsed_s.powi(3) / 3.0;
        let mut noise = if height.is_mode_c { MODE_C_RESTLESSNESS } else { MEASURED_RESTLESSNESS };
        if offset_ft * offset_ft > CHANGE_OF_CLIMB * CHANGE_OF_CLIMB * (altitude_variance_with(noise) + error_variance) {
            noise = CHANGING_RESTLESSNESS;
        }
        let altitude_variance = altitude_variance_with(noise);
        let both = self.both + elapsed_s * self.climb_variance + noise * elapsed_s.powi(2) / 2.0;
        let climb_variance = self.climb_variance + noise * elapsed_s;
        let (altitude_gain, climb_gain) = (altitude_variance / (altitude_variance + error_variance), both / (altitude_variance + error_variance));
        *self = Climb {
            time_s: self.time_s.max(time_s),
            altitude_ft: self.altitude_ft + self.climb_fps * elapsed_s + altitude_gain * offset_ft,
            climb_fps: self.climb_fps + climb_gain * offset_ft,
            altitude_variance: (1.0 - altitude_gain) * altitude_variance,
            both: (1.0 - altitude_gain) * both,
            climb_variance: climb_variance - climb_gain * both,
            is_mode_c: height.is_mode_c,
        };
    }

    fn is_alive(&self, time_s: f64) -> bool {
        time_s - self.time_s <= HEIGHT_LIFE_S
    }

    pub fn altitude_ft_at(&self, time_s: f64) -> Option<f64> {
        let climb_fps = self.climb_fpm_at(time_s).unwrap_or(0.0) / 60.0;
        self.is_alive(time_s).then(|| self.altitude_ft + climb_fps * (time_s - self.time_s).max(0.0))
    }

    pub fn climb_fpm_at(&self, time_s: f64) -> Option<f64> {
        let is_known = self.is_alive(time_s) && self.climb_variance.max(0.0).sqrt() * 60.0 < CLIMB_ERROR_FPM;
        is_known.then_some(self.climb_fps * 60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPREAD: Spread = Spread { east: 10_000.0, both: 0.0, north: 10_000.0 };

    #[test]
    fn it_learns_a_speed_then_follows_a_turn() {
        let east_at = |time_s: f64| if time_s < 60.0 { 200.0 * time_s } else { 12_000.0 };
        let north_at = |time_s: f64| if time_s < 60.0 { 0.0 } else { 200.0 * (time_s - 60.0) };
        let mut movement = Movement::new(0.0, [0.0, 0.0], &SPREAD);
        for turn in 1..=20 {
            let time_s = turn as f64 * 5.0;
            movement.update(time_s, [east_at(time_s), north_at(time_s)], &SPREAD);
            if turn == 10 {
                let velocity_mps = movement.velocity_mps();
                assert!((velocity_mps[0] - 200.0).abs() < 1.0 && velocity_mps[1].abs() < 1.0, "{velocity_mps:?}");
            }
        }
        let velocity_mps = movement.velocity_mps();
        assert!(velocity_mps[0].abs() < 25.0 && (velocity_mps[1] - 200.0).abs() < 25.0, "{velocity_mps:?}");
    }

    #[test]
    fn a_height_is_forgotten_and_a_climb_waits_to_be_known() {
        let mode_c = |altitude_ft: f64| Height { altitude_ft, error_ft: 40.0, is_mode_c: true };
        let mut climb = Climb::new(0.0, mode_c(10_000.0));
        assert_eq!((climb.altitude_ft_at(1.0), climb.climb_fpm_at(1.0)), (Some(10_000.0), None));
        for turn in 1..=12 {
            let time_s = turn as f64 * 4.8;
            climb.update(time_s, mode_c(((10_000.0 + 20.0 * time_s) / 100.0).round() * 100.0));
        }
        assert!((climb.climb_fpm_at(58.0).unwrap() - 1200.0).abs() < 250.0, "{climb:?}");
        // a rougher source does not replace it, and it lives half a minute
        climb.update(60.0, Height { altitude_ft: 5000.0, error_ft: 700.0, is_mode_c: false });
        assert!((climb.altitude_ft_at(60.0).unwrap() - 11_200.0).abs() < 120.0);
        assert_eq!(climb.altitude_ft_at(90.0), None);
    }
}
