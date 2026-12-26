//! The two estimators of a track: where it is and how it moves over the ground, and its height.
//!
//! The height that the first one supposes is another matter: a radar measures along the slant, and nobody knows how far a silent echo is over
//! the ground without an idea of its height. That idea stays in there (rule 1): several radars may make it good, but no sensor said it.

use crate::model::RadarModel;
use crate::plot::{Height, Plot, RadialSpeed};
use crate::sight::drop_m;
use picture::geometry::METRES_PER_FOOT;
use world::Flat;

/// How an aircraft may move until the next plot.
struct Mood {
    /// Noise on its acceleration, in m²/s³.
    acceleration: f64,
    /// Usual rate of turn, in degrees a second.
    turn_rate_deg: f64,
    /// How little one expects it to turn as hard as it can before the next plot: twice the logarithm of the odds.
    hard_turn_cost: f64,
}

/// Flying straight, turning, fighting. The rates are in degrees; chosen on a real DCS flight of half an hour (JOURNAL.md).
const MOODS: [Mood; 3] = [
    Mood { acceleration: 2.0, turn_rate_deg: 0.3, hard_turn_cost: 6.0 },
    Mood { acceleration: 10.0, turn_rate_deg: 3.0, hard_turn_cost: 4.0 },
    Mood { acceleration: 100.0, turn_rate_deg: 8.0, hard_turn_cost: 2.0 },
];
/// What is known of a turn is worth a third of it after this time.
const TURN_LIFE_S: f64 = 10.0;
/// The way flown is drawn again this many times, to follow the arc rather than its tangent.
const PASSES: usize = 2;
/// Normalised square of a surprise above which the aircraft must be turning: one plot in 250 says so by mistake.
const SURPRISE: f64 = 11.0;
/// Same, above which even the hardest turn does not lead there: the track had followed something else.
const LOST: f64 = 40.0;
/// Under this it flies straighter than was thought.
const NO_SURPRISE: f64 = 2.0;
/// Speed of an aircraft just discovered: anything a jet does.
const FIRST_SPEED_ERROR_MPS: f64 = 200.0;
/// Nobody flies much faster; it bounds the search for the next plot.
const FASTEST_MPS: f64 = 900.0;
const SEARCH_MARGIN_M: f64 = 6000.0;
/// A hard turn that may begin at any time, to one side or the other, and its error: from none to what a fighter does.
const HARD_TURN_DEG: f64 = 12.0;
const HARD_TURN_ERROR_DEG: f64 = 8.0;
/// What this does not say between two plots, as an arc is no straight line. One standard deviation: metres for one second, then growing
/// with the square of time.
const TURN_ALLOWANCE_M: f64 = 8.0;
const LARGEST_TURN_ALLOWANCE_M: f64 = 1500.0;
/// Even between two radars that look at nearly the same moment: the track may not have noticed yet that the aircraft turns.
const SMALLEST_TURN_ALLOWANCE_M: f64 = 100.0;
/// Squared standard deviations within which a plot may belong to a track: four of them.
pub(crate) const GATE: f64 = 16.0;
/// Radial speeds that a false plot may have, from one end to the other.
const FALSE_SPEEDS_MPS: f64 = 600.0;
/// A speed known by its remainder is of use once the right turn of the dial is sure: errors in a turn of it.
const SURE_FOLD_ERRORS: f64 = 5.0;

/// Errors, in squared standard deviations, above which a radial speed is not that of the aircraft: a radar that takes the wrong turn of the
/// dial is wrong by hundreds of knots. It is then left out; twice the logarithm of the odds of it.
const WRONG_SPEED: f64 = 12.0;
const COST_OF_WRONG_SPEED: f64 = 6.0;
/// Of a first plot, above which no speed is believed.
const FASTEST_FIRST_MPS: f64 = 600.0;

/// Climb of an aircraft that nobody told, one standard deviation.
const CLIMB_MPS: f64 = 15.0;
/// Sine of the elevation above which a radial speed is left out while the height is not known within that.
const STEEP_RAY: f64 = 0.35;
const KNOWN_ALTITUDE_ERROR_M: f64 = 1000.0;
/// Nothing flies faster, and nobody holds more than so many g between two plots, that many standard deviations of the speed aside.
const FASTEST_HELD_MPS: f64 = 850.0;
const MOST_LOAD_G: f64 = 10.0;
const HELD_ERRORS: f64 = 3.0;

/// Altitude of an aircraft of which nothing says it, and its error: from the ground to where jets fly.
const FIRST_ALTITUDE_M: f64 = 5000.0;
const FIRST_ALTITUDE_ERROR_M: f64 = 3500.0;
/// Same, in parts of the height of the beam there, when it is lower.
const FIRST_PART_OF_BEAM: f64 = 0.45;
const FIRST_PART_OF_BEAM_ERROR: f64 = 0.3;
/// Nobody flies higher but for some seconds.
const HIGHEST_M: f64 = 20_000.0;
/// Growth of the error on a height, in m²/s: 250 m after 10 s.
const ALTITUDE_RESTLESSNESS: f64 = 6000.0;

/// East, north, their speeds, and the rate of turn in radians a second, from east to north.
const SIZE: usize = 5;
const TURN: usize = 4;
type State = [f64; SIZE];
type Matrix = [[f64; SIZE]; SIZE];
/// Lines of the lower half of the covariances of the state, then those with the height.
const PACKED: usize = (SIZE + 1) * (SIZE + 2) / 2;

/// Position and velocity, by a Kalman filter: each radar counts for what its error is worth, so that several refresh one track
/// without a zigzag. An aircraft turns fast and changes its speed slowly: a turn carries the velocity round and leaves its length.
///
/// Kept small, for the copies of a whole replay.
#[derive(Clone, Debug)]
pub(crate) struct Movement {
    pub time_s: f64,
    state: State,
    /// Private, and never shown.
    altitude_m: f32,
    covariances: [f32; PACKED],
    restlessness: u8,
    /// Of its last plot.
    radar: u16,
}

/// The same, at work.
#[derive(Clone)]
struct Flight {
    state: State,
    covariance: Matrix,
    altitude_m: f64,
    altitude_variance: f64,
    /// Between the height and each value of the state: whoever places an echo by supposing its height is wrong of both together.
    with_altitude: State,
    restlessness: usize,
    radar: usize,
}

/// Variances along east and north and their covariance, in square metres.
#[derive(Clone, Copy, Debug, Default)]
struct Spread {
    east: f64,
    both: f64,
    north: f64,
}

/// A plot laid on the ground.
struct Place {
    position: Flat,
    spread: Spread,
    /// How much it moves for each metre that the aircraft flies higher than supposed.
    lean: Flat,
    /// Its radial speed, if it tells one over the ground.
    speed: Option<GroundSpeed>,
}

/// A speed along the ray, as a part of the speed over the ground.
#[derive(Clone, Copy)]
struct GroundSpeed {
    away: RadialSpeed,
    /// How much of the speed east and north is along the ray.
    along: Flat,
}

impl GroundSpeed {
    /// The ray climbs with the aircraft: the higher it is above the antenna, the less its speed over the ground shows, and the more its climb.
    /// None when nobody knows how steep the ray is.
    fn of(plot: &Plot, farther: f64, altitude_error_m: f64) -> Option<GroundSpeed> {
        let cosine = 1.0 / (1.0 + farther * farther).sqrt();
        let steepest = (farther.abs() * cosine + 2.0 * altitude_error_m / plot.slant_range_m.max(1.0)).min(1.0);
        if altitude_error_m > KNOWN_ALTITUDE_ERROR_M && steepest > STEEP_RAY {
            return None;
        }
        let away = plot.away.map(|away| RadialSpeed { error_mps: away.error_mps.hypot(CLIMB_MPS * farther * cosine), ..away })?;
        Some(GroundSpeed { away, along: plot.outwards.map(|part| part * cosine) })
    }
}

/// A place set against what was expected.
struct Surprise {
    offset: Flat,
    /// Inverse of the covariance of `offset`.
    weight: [[f64; 2]; 2],
    /// Squared distance in standard deviations.
    squared: f64,
    determinant: f64,
}

/// How well a plot goes with a track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fit {
    /// In squared standard deviations, with room for a hard turn: to compare with `GATE`.
    pub squared: f64,
    /// Same, for an aircraft that goes on as it does.
    pub strain: f64,
    pub distance_m: f64,
    /// Minus twice the logarithm of the density of chance there, for each square metre: the smaller the better.
    pub cost: f64,
}

/// After `elapsed_s` on an arc, and how much each value of the result depends on each value of the start.
fn flown(state: &State, elapsed_s: f64) -> (State, Matrix) {
    let [east, north, east_mps, north_mps, rate] = *state;
    let angle = rate * elapsed_s;
    let (sine, cosine) = angle.sin_cos();
    // metres along and aside for each m/s, and their growth with the rate of turn
    let (along, aside, along_growth, aside_growth) = if angle.abs() < 1e-3 {
        (elapsed_s, angle * elapsed_s / 2.0, -angle * elapsed_s * elapsed_s / 3.0, elapsed_s * elapsed_s / 2.0)
    } else {
        let (along, aside) = (sine / rate, (1.0 - cosine) / rate);
        (along, aside, (elapsed_s * cosine - along) / rate, (elapsed_s * sine - aside) / rate)
    };
    let velocity = [east_mps * cosine - north_mps * sine, east_mps * sine + north_mps * cosine];
    let flown = [east + east_mps * along - north_mps * aside, north + east_mps * aside + north_mps * along, velocity[0], velocity[1], rate];
    let growth = [
        [1.0, 0.0, along, -aside, east_mps * along_growth - north_mps * aside_growth],
        [0.0, 1.0, aside, along, east_mps * aside_growth + north_mps * along_growth],
        [0.0, 0.0, cosine, -sine, -elapsed_s * velocity[1]],
        [0.0, 0.0, sine, cosine, elapsed_s * velocity[0]],
        [0.0, 0.0, 0.0, 0.0, 1.0],
    ];
    (flown, growth)
}

/// `growth` applied to one column, leaving out what is always 0 or 1 in it.
fn grown(growth: &Matrix, column: &State) -> State {
    let moving = |row: usize| growth[row][2] * column[2] + growth[row][3] * column[3] + growth[row][4] * column[4];
    [column[0] + moving(0), column[1] + moving(1), moving(2), moving(3), column[4]]
}

/// The covariance after that growth. It has no side: rows are columns.
fn grown_covariance(growth: &Matrix, covariance: &Matrix) -> Matrix {
    let half = covariance.map(|column| grown(growth, &column));
    let transposed: Matrix = std::array::from_fn(|row| std::array::from_fn(|column| half[column][row]));
    transposed.map(|column| grown(growth, &column))
}

impl Place {
    /// Supposing that altitude, unless the plot comes with one.
    fn of(plot: &Plot, altitude_m: f64, altitude_variance: f64) -> Place {
        let [east, north] = plot.outwards;
        let mut along_variance = plot.error_along_m * plot.error_along_m;
        let (position, lean, speed) = match plot.height {
            Some(height) => {
                let (position, farther) = plot.place_at(height.altitude_ft * METRES_PER_FOOT);
                along_variance += (farther * height.error_ft * METRES_PER_FOOT).powi(2);
                (position, [0.0, 0.0], GroundSpeed::of(plot, farther, height.error_ft * METRES_PER_FOOT))
            }
            None => {
                let (position, farther) = plot.place_at(altitude_m);
                // right above the antenna, a line is no good likeness of a circle
                let curve = (1.0 + farther * farther).powf(1.5) / plot.slant_range_m.max(1.0);
                along_variance += (0.5 * curve * altitude_variance).powi(2);
                (position, [farther * east, farther * north], GroundSpeed::of(plot, farther, altitude_variance.max(0.0).sqrt()))
            }
        };
        let across_variance = plot.error_across_m * plot.error_across_m;
        let spread = Spread {
            east: east * east * along_variance + north * north * across_variance,
            both: east * north * (along_variance - across_variance),
            north: north * north * along_variance + east * east * across_variance,
        };
        Place { position, spread, lean, speed }
    }
}

impl Flight {
    /// Just found, going anywhere, and supposed to fly at that altitude.
    fn found(plot: &Plot, altitude_m: f64, altitude_variance: f64) -> Flight {
        let Place { position, spread, lean, speed } = Place::of(plot, altitude_m, altitude_variance);
        let speed_variance = FIRST_SPEED_ERROR_MPS * FIRST_SPEED_ERROR_MPS;
        let mut covariance = [[0.0; SIZE]; SIZE];
        covariance[0][0] = spread.east + lean[0] * lean[0] * altitude_variance;
        covariance[1][1] = spread.north + lean[1] * lean[1] * altitude_variance;
        let both = spread.both + lean[0] * lean[1] * altitude_variance;
        (covariance[0][1], covariance[1][0]) = (both, both);
        (covariance[2][2], covariance[3][3]) = (speed_variance, speed_variance);
        // higher than supposed, it is nearer
        let with_altitude = [-lean[0] * altitude_variance, -lean[1] * altitude_variance, 0.0, 0.0, 0.0];
        let state = [position[0], position[1], 0.0, 0.0, 0.0];
        let mut flight = Flight { state, covariance, altitude_m, altitude_variance, with_altitude, restlessness: 0, radar: plot.radar };
        if let Some(speed) = speed.filter(|speed| speed.away.away_mps.abs() < FASTEST_FIRST_MPS) {
            flight.learn_speed(speed);
        }
        flight
    }

    /// What is known of its turn fades with the time to fly, and the height supposed gets old.
    fn in_mood(&self, elapsed_s: f64, restlessness: usize) -> Flight {
        let fading = (-elapsed_s / TURN_LIFE_S).exp();
        let usual = MOODS[restlessness].turn_rate_deg.to_radians();
        let mut start = Flight { restlessness, ..self.clone() };
        start.state[TURN] *= fading;
        for index in 0..SIZE {
            start.covariance[index][TURN] *= fading;
            start.covariance[TURN][index] *= fading;
        }
        start.covariance[TURN][TURN] += usual * usual * (1.0 - fading * fading);
        start.with_altitude[TURN] *= fading;
        start.altitude_variance = (start.altitude_variance + ALTITUDE_RESTLESSNESS * elapsed_s).min(FIRST_ALTITUDE_ERROR_M * FIRST_ALTITUDE_ERROR_M);
        start
    }

    /// Same, if it begins to turn hard: to the right with `side` 1 and to the left with -1.
    fn in_hard_turn(&self, elapsed_s: f64, side: f64) -> Flight {
        let mut start = self.in_mood(elapsed_s, MOODS.len() - 1);
        for index in 0..SIZE {
            (start.covariance[index][TURN], start.covariance[TURN][index]) = (0.0, 0.0);
        }
        start.with_altitude[TURN] = 0.0;
        // from east to north
        start.state[TURN] = -side * HARD_TURN_DEG.to_radians();
        start.covariance[TURN][TURN] = HARD_TURN_ERROR_DEG.to_radians().powi(2);
        start
    }

    fn arrived(&self, elapsed_s: f64) -> Flight {
        self.flown(elapsed_s, &self.state).0
    }

    /// Where it is led from `from`: its own state, or a better idea of it.
    fn flown(&self, elapsed_s: f64, from: &State) -> (Flight, Matrix) {
        let (state, growth) = flown(from, elapsed_s);
        let mut covariance = grown_covariance(&growth, &self.covariance);
        let noise = MOODS[self.restlessness].acceleration;
        let square = elapsed_s * elapsed_s;
        for axis in 0..2 {
            covariance[axis][axis] += noise * square * elapsed_s / 3.0;
            covariance[axis][axis + 2] += noise * square / 2.0;
            covariance[axis + 2][axis] += noise * square / 2.0;
            covariance[axis + 2][axis + 2] += noise * elapsed_s;
        }
        (Flight { state, covariance, with_altitude: grown(&growth, &self.with_altitude), ..*self }, growth)
    }

    /// How each value of the state goes with a place, and how the height does.
    fn with_place(&self, lean: Flat) -> ([Flat; SIZE], Flat) {
        let of_state = std::array::from_fn(|row| [0, 1].map(|axis| self.covariance[row][axis] + self.with_altitude[row] * lean[axis]));
        (of_state, [0, 1].map(|axis| self.with_altitude[axis] + self.altitude_variance * lean[axis]))
    }

    fn surprise(&self, position: Flat, place: &Place, allowance_m2: f64) -> Surprise {
        let offset = [position[0] - self.state[0], position[1] - self.state[1]];
        let (of_state, of_altitude) = self.with_place(place.lean);
        let east = of_state[0][0] + of_altitude[0] * place.lean[0] + place.spread.east + allowance_m2;
        let north = of_state[1][1] + of_altitude[1] * place.lean[1] + place.spread.north + allowance_m2;
        let both = of_state[0][1] + of_altitude[1] * place.lean[0] + place.spread.both;
        let determinant = east * north - both * both;
        let weight = [[north / determinant, -both / determinant], [-both / determinant, east / determinant]];
        let squared = weight[0][0] * offset[0] * offset[0] + 2.0 * weight[0][1] * offset[0] * offset[1] + weight[1][1] * offset[1] * offset[1];
        Surprise { offset, weight, squared, determinant }
    }

    /// How the state and the height go with the speed along a ray, and the variance of that speed.
    fn with_speed(&self, along: Flat) -> (State, f64, f64) {
        let of_state: State = std::array::from_fn(|row| self.covariance[row][2] * along[0] + self.covariance[row][3] * along[1]);
        let of_altitude = self.with_altitude[2] * along[0] + self.with_altitude[3] * along[1];
        (of_state, of_altitude, of_state[2] * along[0] + of_state[3] * along[1])
    }

    /// A radial speed set against what was expected: the difference and its variance. None when it may be several speeds.
    fn speed_surprise(&self, GroundSpeed { away, along }: GroundSpeed) -> Option<(f64, f64)> {
        let variance = self.with_speed(along).2 + away.error_mps * away.error_mps;
        let offset_mps = away.away_mps - self.state[2] * along[0] - self.state[3] * along[1];
        match away.fold_mps {
            Some(fold_mps) if SURE_FOLD_ERRORS * variance.sqrt() > fold_mps => None,
            Some(fold_mps) => Some((offset_mps - (offset_mps / fold_mps).round() * fold_mps, variance)),
            None => Some((offset_mps, variance)),
        }
    }

    fn learn_speed(&mut self, speed: GroundSpeed) {
        let Some((offset_mps, variance)) = self.speed_surprise(speed) else { return };
        let (of_state, of_altitude, _) = self.with_speed(speed.along);
        self.learn(&of_state, of_altitude, offset_mps, variance);
    }

    fn learn_likely_speed(&mut self, speed: GroundSpeed) {
        if self.speed_surprise(speed).is_some_and(|(offset_mps, variance)| offset_mps * offset_mps < WRONG_SPEED * variance) {
            self.learn_speed(speed);
        }
    }

    fn learn_altitude(&mut self, height: Height) {
        let (altitude_m, error_m) = (height.altitude_ft * METRES_PER_FOOT, height.error_ft * METRES_PER_FOOT);
        let (of_state, of_altitude) = (self.with_altitude, self.altitude_variance);
        self.learn(&of_state, of_altitude, altitude_m - self.altitude_m, of_altitude + error_m * error_m);
    }

    /// Takes in one number: how the state and the height go with it, how far it is from what was expected, and the variance of that.
    fn learn(&mut self, of_state: &State, of_altitude: f64, offset: f64, variance: f64) {
        for row in 0..SIZE {
            self.state[row] += of_state[row] / variance * offset;
            for column in 0..SIZE {
                self.covariance[row][column] -= of_state[row] * of_state[column] / variance;
            }
            self.with_altitude[row] -= of_state[row] * of_altitude / variance;
        }
        self.altitude_m += of_altitude / variance * offset;
        self.altitude_variance -= of_altitude * of_altitude / variance;
    }

    fn packed(&self, time_s: f64) -> Movement {
        let mut covariances = [0.0; PACKED];
        let lines = self.covariance.iter().enumerate().flat_map(|(row, line)| line[..=row].iter()).chain(&self.with_altitude).chain([&self.altitude_variance]);
        covariances.iter_mut().zip(lines).for_each(|(packed, &value)| *packed = value as f32);
        Movement { time_s, state: self.state, altitude_m: self.altitude_m as f32, covariances, restlessness: self.restlessness as u8, radar: self.radar as u16 }
    }
}

impl Movement {
    /// `model` is the radar that found it.
    pub fn new(plot: &Plot, model: &RadarModel) -> Movement {
        let top_m = plot.antenna.altitude_m + plot.slant_range_m * model.highest_elevation_deg.to_radians().sin() + drop_m(plot.slant_range_m);
        let top_m = top_m.min(model.ceiling_m());
        let (altitude_m, altitude_error_m) = match plot.height {
            Some(height) => (height.altitude_ft * METRES_PER_FOOT, height.error_ft * METRES_PER_FOOT),
            None => (FIRST_ALTITUDE_M.min(FIRST_PART_OF_BEAM * top_m), FIRST_ALTITUDE_ERROR_M.min(FIRST_PART_OF_BEAM_ERROR * top_m)),
        };
        Flight::found(plot, altitude_m, altitude_error_m * altitude_error_m).packed(plot.time_s)
    }

    fn flight(&self) -> Flight {
        let mut covariance = [[0.0; SIZE]; SIZE];
        let mut packed = self.covariances.iter().map(|&value| f64::from(value));
        for row in 0..SIZE {
            for column in 0..=row {
                let value = packed.next().unwrap_or(0.0);
                (covariance[row][column], covariance[column][row]) = (value, value);
            }
        }
        let with_altitude = std::array::from_fn(|_| packed.next().unwrap_or(0.0));
        let altitude_variance = packed.next().unwrap_or(0.0);
        Flight { state: self.state, covariance, altitude_m: f64::from(self.altitude_m), altitude_variance, with_altitude, restlessness: self.restlessness.into(), radar: self.radar.into() }
    }

    /// Of one value of the state.
    fn variance(&self, index: usize) -> f64 {
        f64::from(self.covariances[index * (index + 3) / 2])
    }

    pub fn velocity_mps(&self) -> Flat {
        [self.state[2], self.state[3]]
    }

    pub fn speed_error_mps(&self) -> f64 {
        ((self.variance(2) + self.variance(3)) / 2.0).max(0.0).sqrt()
    }

    /// Plots of different radars may come slightly out of order: time never goes back.
    fn elapsed_s(&self, time_s: f64) -> f64 {
        (time_s - self.time_s).max(0.0)
    }

    /// At the time of its last plot.
    pub fn last_position(&self) -> Flat {
        [self.state[0], self.state[1]]
    }

    pub fn position_at(&self, time_s: f64) -> Flat {
        let (state, _) = flown(&self.state, self.elapsed_s(time_s));
        [state[0], state[1]]
    }

    /// Where a plot is on the ground, if it is of this aircraft.
    pub fn place_of(&self, plot: &Plot) -> Flat {
        let altitude_m = plot.height.map_or(f64::from(self.altitude_m), |height| height.altitude_ft * METRES_PER_FOOT);
        plot.place_at(altitude_m).0
    }

    fn predicted(&self, time_s: f64, restlessness: usize) -> Flight {
        let elapsed_s = self.elapsed_s(time_s);
        self.flight().in_mood(elapsed_s, restlessness).arrived(elapsed_s)
    }

    /// No plot farther than this from where it is expected may fit, but for its own error: quick to know, and never too short.
    pub fn reach_m(&self, time_s: f64) -> f64 {
        let elapsed_s = self.elapsed_s(time_s);
        let mood = &MOODS[MOODS.len() - 1];
        let turn = self.variance(TURN).max(0.0).sqrt() + (HARD_TURN_DEG + HARD_TURN_ERROR_DEG).to_radians();
        let error_m = (self.variance(0) + self.variance(1)).max(0.0).sqrt()
            + (self.variance(2) + self.variance(3)).max(0.0).sqrt() * elapsed_s
            + (self.state[2].abs() + self.state[3].abs()) * turn * elapsed_s * elapsed_s
            + mood.acceleration.sqrt() * elapsed_s * elapsed_s.sqrt();
        // twice the allowance: in a corner, one for each axis
        (GATE.sqrt() * (error_m + 2.0 * turn_allowance_m(elapsed_s))).min(SEARCH_MARGIN_M + FASTEST_MPS * elapsed_s)
    }

    /// None when no aircraft could have gone there.
    pub fn fit(&self, plot: &Plot) -> Option<Fit> {
        let elapsed_s = self.elapsed_s(plot.time_s);
        let fit_of = |flight: Flight, allowance_m: f64| {
            let place = Place::of(plot, flight.altitude_m, flight.altitude_variance);
            let surprise = flight.surprise(place.position, &place, allowance_m * allowance_m);
            let speed = place.speed.and_then(|speed| flight.speed_surprise(speed));
            // against a speed taken by chance among all of them
            let speed_cost = speed.map_or(0.0, |(offset_mps, variance)| {
                let likely = offset_mps * offset_mps / variance + (std::f64::consts::TAU * variance).ln() - 2.0 * FALSE_SPEEDS_MPS.ln();
                likely.min(COST_OF_WRONG_SPEED)
            });
            let cost = surprise.squared + surprise.determinant.ln() + 2.0 * std::f64::consts::TAU.ln() + speed_cost;
            Fit { squared: surprise.squared, strain: surprise.squared, distance_m: surprise.offset[0].hypot(surprise.offset[1]), cost }
        };
        let flight = self.flight();
        let as_expected = fit_of(flight.in_mood(elapsed_s, flight.restlessness).arrived(elapsed_s), 0.0);
        if as_expected.distance_m > SEARCH_MARGIN_M + FASTEST_MPS * elapsed_s {
            return None;
        }
        // nothing better can be found when it is where it was expected
        let hard_turn_cost = MOODS[usize::from(self.restlessness)].hard_turn_cost;
        if as_expected.squared <= hard_turn_cost {
            return Some(as_expected);
        }
        let allowance_m = turn_allowance_m(elapsed_s);
        let turning = |side: f64| fit_of(flight.in_hard_turn(elapsed_s, side).arrived(elapsed_s), allowance_m);
        let (left, right) = (turning(-1.0), turning(1.0));
        let cost = as_expected.cost.min(left.cost.min(right.cost) + hard_turn_cost);
        Some(Fit { squared: as_expected.squared.min(left.squared).min(right.squared), cost, ..as_expected })
    }

    /// Of two tracks at the same moment, in squared standard deviations.
    pub fn distance_to_track(&self, other: &Movement, time_s: f64) -> f64 {
        let other = other.predicted(time_s, 0);
        let spread = Spread { east: other.covariance[0][0], both: other.covariance[0][1], north: other.covariance[1][1] };
        let place = Place { position: [other.state[0], other.state[1]], spread, lean: [0.0, 0.0], speed: None };
        self.predicted(time_s, 0).surprise(place.position, &place, 0.0).squared
    }

    /// It is there, but how it goes is to be learnt again.
    pub fn restart(&mut self, plot: &Plot) {
        let mut flight = self.flight().in_mood(self.elapsed_s(plot.time_s), 0);
        if let Some(height) = plot.height {
            flight.learn_altitude(height);
        }
        *self = Flight::found(plot, flight.altitude_m, flight.altitude_variance).packed(self.time_s.max(plot.time_s));
    }

    /// False, and nothing done, when the plot is too far from any way it could have gone.
    pub fn update(&mut self, plot: &Plot) -> bool {
        let elapsed_s = self.elapsed_s(plot.time_s);
        let flight = self.flight();
        // it calms down one step at a time, and only when that explains the plot well; it stirs as much as needed at once
        let former_restlessness = flight.restlessness;
        let mut restlessness = former_restlessness.saturating_sub(1);
        // where it would then arrive, laid against the plot
        let surprise = |start: Flight| {
            let mut start = start;
            if let Some(height) = plot.height {
                start.learn_altitude(height);
            }
            let place = Place::of(plot, start.altitude_m, start.altitude_variance);
            let expected = start.arrived(elapsed_s);
            let speed = place.speed.and_then(|speed| expected.speed_surprise(speed));
            let speed = speed.map_or(0.0, |(offset_mps, variance)| offset_mps * offset_mps / variance);
            let squared = expected.surprise(place.position, &place, 0.0).squared + if speed < WRONG_SPEED { speed } else { 0.0 };
            (squared, start, place)
        };
        let (start, place) = loop {
            let (squared, start, place) = surprise(flight.in_mood(elapsed_s, restlessness));
            if squared < if restlessness < former_restlessness { NO_SURPRISE } else { SURPRISE } {
                break (start, place);
            }
            if restlessness + 1 == MOODS.len() {
                if squared < LOST {
                    break (start, place);
                }
                // it can still have begun to turn as hard as it may
                let [left, right] = [-1.0, 1.0].map(|side| surprise(flight.in_hard_turn(elapsed_s, side)));
                let (squared, start, place) = if left.0 < right.0 { left } else { right };
                if squared > LOST {
                    return false;
                }
                break (start, place);
            }
            restlessness += 1;
        };
        // a turn is not a straight line: the plot corrects how the aircraft left, then its way is flown again
        let (mut left, mut pull) = (start.state, [0.0; 2]);
        for _ in 0..PASSES {
            let (arrived, growth) = start.flown(elapsed_s, &left);
            // where the first idea would lead, along the present way
            let moved = grown(&growth, &std::array::from_fn(|index| start.state[index] - left[index]));
            let Surprise { offset, weight, .. } = arrived.surprise([place.position[0] - moved[0], place.position[1] - moved[1]], &place, 0.0);
            pull = weight.map(|row| row[0] * offset[0] + row[1] * offset[1]);
            left = std::array::from_fn(|row| {
                let of_arrival = grown(&growth, &start.covariance[row]);
                start.state[row] + [0, 1].map(|axis| (of_arrival[axis] + start.with_altitude[row] * place.lean[axis]) * pull[axis]).iter().sum::<f64>()
            });
        }
        let (mut arrived, _) = start.flown(elapsed_s, &left);
        // the rest is a change of speed on the way
        let noise = MOODS[restlessness].acceleration;
        for axis in 0..2 {
            arrived.state[axis] += noise * elapsed_s * elapsed_s * elapsed_s / 3.0 * pull[axis];
            arrived.state[axis + 2] += noise * elapsed_s * elapsed_s / 2.0 * pull[axis];
        }
        let (of_state, of_altitude) = arrived.with_place(place.lean);
        let weight = arrived.surprise(place.position, &place, 0.0).weight;
        // one radar alone says nothing of a height: what looks like it is a turn, or the echo of somebody else. The doubt stays
        let tells_altitude = plot.height.is_none() && plot.radar != start.radar;
        let gain = |with: Flat| [0, 1].map(|axis| with[0] * weight[0][axis] + with[1] * weight[1][axis]);
        if tells_altitude {
            arrived.altitude_m = (arrived.altitude_m + of_altitude[0] * pull[0] + of_altitude[1] * pull[1]).clamp(0.0, HIGHEST_M);
        }
        for row in 0..SIZE {
            let gain = gain(of_state[row]);
            for column in 0..SIZE {
                arrived.covariance[row][column] -= gain[0] * of_state[column][0] + gain[1] * of_state[column][1];
            }
            arrived.with_altitude[row] -= gain[0] * of_altitude[0] + gain[1] * of_altitude[1];
        }
        if tells_altitude {
            let gain = gain(of_altitude);
            arrived.altitude_variance -= gain[0] * of_altitude[0] + gain[1] * of_altitude[1];
        }
        arrived.radar = plot.radar;
        if let Some(speed) = place.speed {
            arrived.learn_likely_speed(speed);
        }
        if !is_held(&flight, &arrived, elapsed_s) {
            return false;
        }
        *self = arrived.packed(self.time_s.max(plot.time_s));
        true
    }
}

/// Whether an aircraft can have gone from one to the other. An error on the speed is no load.
fn is_held(before: &Flight, after: &Flight, elapsed_s: f64) -> bool {
    let change_mps = (after.state[2] - before.state[2]).hypot(after.state[3] - before.state[3]);
    let error_mps = (before.covariance[2][2] + before.covariance[3][3]).max(0.0).sqrt();
    after.state[2].hypot(after.state[3]) < FASTEST_HELD_MPS && change_mps < MOST_LOAD_G * 9.81 * elapsed_s + HELD_ERRORS * error_mps
}

fn turn_allowance_m(elapsed_s: f64) -> f64 {
    (TURN_ALLOWANCE_M * elapsed_s * elapsed_s).clamp(SMALLEST_TURN_ALLOWANCE_M, LARGEST_TURN_ALLOWANCE_M)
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
    use crate::detection::Antenna;
    use crate::model::radar_model;
    use crate::plot::Reply;
    use picture::geometry::distance_m;

    /// As a radar 100 km away would put it there, with the same error every way.
    fn plot(time_s: f64, position: Flat, error_m: f64) -> Plot {
        let antenna = Antenna { position: [0.0, -100_000.0], altitude_m: 0.0, facing_deg: 0.0 };
        let offset = [position[0], position[1] + 100_000.0];
        let slant_range_m = offset[0].hypot(offset[1]);
        let level = Height { altitude_ft: drop_m(slant_range_m) / METRES_PER_FOOT, error_ft: 1.0, is_mode_c: true };
        Plot {
            time_s,
            radar: 0,
            antenna,
            slant_range_m,
            outwards: offset.map(|part| part / slant_range_m),
            error_along_m: error_m,
            error_across_m: error_m,
            height: Some(level),
            away: None,
            reply: Reply::NotExpected,
            has_echo: true,
            chance: 1.0,
            false_per_m2: 0.0,
        }
    }

    fn found(plot: &Plot) -> Movement {
        Movement::new(plot, radar_model("Approach").unwrap())
    }

    #[test]
    fn it_learns_a_speed_then_follows_a_turn() {
        let east_at = |time_s: f64| if time_s < 60.0 { 200.0 * time_s } else { 12_000.0 };
        let north_at = |time_s: f64| if time_s < 60.0 { 0.0 } else { 200.0 * (time_s - 60.0) };
        let mut movement = found(&plot(0.0, [0.0, 0.0], 100.0));
        for turn in 1..=20 {
            let time_s = turn as f64 * 5.0;
            // a corner is no way for an aircraft
            let corner = plot(time_s, [east_at(time_s), north_at(time_s)], 100.0);
            if !movement.update(&corner) {
                movement.restart(&corner);
            }
            if turn == 10 {
                let velocity_mps = movement.velocity_mps();
                assert!((velocity_mps[0] - 200.0).abs() < 1.0 && velocity_mps[1].abs() < 1.0, "{velocity_mps:?}");
            }
        }
        let velocity_mps = movement.velocity_mps();
        assert!(velocity_mps[0].abs() < 25.0 && (velocity_mps[1] - 200.0).abs() < 25.0, "{velocity_mps:?}");
    }

    /// A tanker's half turn, seen every 10 s by a radar that errs by 300 m: with straight lines alone it was shown at 560 kt instead of 390.
    #[test]
    fn a_turn_does_not_change_the_speed() {
        const SPEED_MPS: f64 = 200.0;
        let rate = 1.5f64.to_radians();
        let place = |time_s: f64| {
            let angle = (time_s - 100.0).clamp(0.0, 120.0) * rate;
            let (straight_m, radius_m) = (SPEED_MPS * time_s.min(100.0), SPEED_MPS / rate);
            let after_m = SPEED_MPS * (time_s - 220.0).max(0.0);
            [straight_m + radius_m * angle.sin() - after_m, radius_m * (1.0 - angle.cos())]
        };
        let errors = [[210.0, -240.0], [-330.0, 90.0], [60.0, 300.0], [-150.0, -120.0], [270.0, 30.0], [-60.0, -210.0], [30.0, 180.0]];
        let mut movement = found(&plot(0.0, place(0.0), 300.0));
        for turn in 1..=30 {
            let time_s = turn as f64 * 10.0;
            let (there, error) = (place(time_s), errors[turn % errors.len()]);
            movement.update(&plot(time_s, [there[0] + error[0], there[1] + error[1]], 300.0));
            let [east_mps, north_mps] = movement.velocity_mps();
            assert!(turn < 8 || (east_mps.hypot(north_mps) - SPEED_MPS).abs() < 40.0, "at {time_s} s: {:.0} m/s", east_mps.hypot(north_mps));
        }
    }

    /// What a radar at `antenna_m` measures of an aircraft, without its height.
    fn seen_from(antenna_m: Flat, time_s: f64, position: Flat, altitude_m: f64) -> Plot {
        let offset = [0, 1].map(|axis| position[axis] - antenna_m[axis]);
        let ground_m = offset[0].hypot(offset[1]);
        Plot {
            antenna: Antenna { position: antenna_m, altitude_m: 0.0, facing_deg: 0.0 },
            slant_range_m: ground_m.hypot(altitude_m - drop_m(ground_m)),
            outwards: offset.map(|part| part / ground_m),
            height: None,
            ..plot(time_s, position, 50.0)
        }
    }

    #[test]
    fn several_radars_find_the_height_that_one_alone_does_not() {
        let place = |time_s: f64| [150.0 * time_s, 20_000.0];
        const ALTITUDE_M: f64 = 9000.0;
        let after = |radars: &[Flat]| {
            let mut movement = found(&seen_from(radars[0], 0.0, place(0.0), ALTITUDE_M));
            for step in 1..30 {
                let time_s = step as f64 * 2.4;
                movement.update(&seen_from(radars[step % radars.len()], time_s, place(time_s), ALTITUDE_M));
            }
            (f64::from(movement.altitude_m), movement.flight().altitude_variance.sqrt(), distance_m(movement.position_at(69.6), place(69.6)))
        };
        let (altitude_m, error_m, gap_m) = after(&[[0.0, 0.0], [30_000.0, 30_000.0]]);
        assert!((altitude_m - ALTITUDE_M).abs() < 3.0 * error_m && error_m < 2500.0 && gap_m < 300.0, "{altitude_m} m, {error_m} m, {gap_m} m away");
        // one alone keeps doubting, and is wrong by less than what it says
        let (altitude_m, error_m, gap_m) = after(&[[0.0, 0.0]]);
        assert!(altitude_m < 5000.0 && error_m > 2000.0 && gap_m < 2000.0, "alone: {altitude_m} m, {error_m} m, {gap_m} m away");
    }

    #[test]
    fn a_radial_speed_gives_a_speed_at_the_first_plot() {
        let away = |away_mps: f64, fold_mps: Option<f64>| Some(RadialSpeed { away_mps, error_mps: 2.0, fold_mps });
        // due north, away from the radar
        let first = Plot { away: away(220.0, None), ..plot(0.0, [0.0, 0.0], 100.0) };
        let mut movement = found(&first);
        assert!((movement.velocity_mps()[1] - 220.0).abs() < 1.0 && movement.velocity_mps()[0].abs() < 1.0);
        // the next one says its speed but for a multiple of 60 m/s
        movement.update(&Plot { away: away(-20.0, Some(60.0)), ..plot(5.0, [0.0, 1100.0], 100.0) });
        assert!((movement.velocity_mps()[1] - 220.0).abs() < 2.0, "{:?}", movement.velocity_mps());
        // a plot in the right place with another speed is less likely, and the speed is not believed
        let mut followed = movement.clone();
        assert!(followed.update(&Plot { away: away(-700.0, None), ..plot(10.0, [0.0, 2200.0], 100.0) }));
        assert!((followed.velocity_mps()[1] - 220.0).abs() < 5.0);
        let cost = |away_mps: f64| movement.fit(&Plot { away: away(away_mps, None), ..plot(10.0, [0.0, 2200.0], 100.0) }).unwrap().cost;
        assert!(cost(220.0) + 4.0 < cost(-100.0));
    }

    #[test]
    fn a_steep_ray_shows_less_of_the_speed() {
        // 45 degrees above the antenna, level, straight away from it at 200 m/s: the ray sees 141 of them
        let antenna_m = [0.0, 0.0];
        let seen = |knows_height: bool| {
            let mut plot = seen_from(antenna_m, 0.0, [10_000.0, 0.0], 10_000.0);
            plot.height = knows_height.then_some(Height { altitude_ft: 10_000.0 / METRES_PER_FOOT, error_ft: 100.0, is_mode_c: true });
            plot.away = Some(RadialSpeed { away_mps: 200.0 / 2f64.sqrt(), error_mps: 2.0, fold_mps: None });
            found(&plot).velocity_mps()[0]
        };
        assert!((seen(true) - 200.0).abs() < 10.0, "{}", seen(true));
        assert!(seen(false).abs() < 1.0, "nobody knows how steep the ray is: {}", seen(false));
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
