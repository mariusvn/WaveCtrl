//! What an aircraft sends back, from the attitude it shows to the radar: scattering centres summed with their phases.
//!
//! A shape is twelve centres, each with its place and its strength in every direction, computed beforehand from the outline of the aircraft
//! (`tools/signatures`). Their phases turn with the attitude: the echo fades, flashes and wanders by itself, no chance is added to it. What
//! turns on the aircraft is apart (`moving`), and chaff too. The study is docs/radar/targets.md.

mod angles;
mod chaff;
mod moving;
mod shapes;

pub use chaff::{Puff, puff};
pub use shapes::{Class, known_kinds};

use crate::LIGHT_MPS;
use crate::radar::Polarisation;
use angles::{hash, power_of_ten, sin_cos, turn_part};
use shapes::{AZIMUTHS, BAND_COUNT, CENTRES, ELEVATIONS, LOWEST_DB, STEP_DB, Shape};

/// Two points for each centre, a quarter of a wave apart, at both sides of its middle: it then has an extent, and its mean strength
/// whatever their phases.
const POINTS: usize = 2 * CENTRES;
/// A body whose mass lies evenly along its length has the spread of two points there, of its mean distance from the middle.
const POINT_PART: f32 = 1.15;

/// Metres; frequencies between two of them are read between their tables, those beyond keep the last.
const BAND_WAVELENGTHS_M: [f64; BAND_COUNT] = [LIGHT_MPS / 200e6, LIGHT_MPS / 1.3e9, LIGHT_MPS / 3e9];

/// The echo of an aircraft wanders by this much around the attitude that a recording gives in tenths of a degree. Assumed.
const SWAY_DEG: f32 = 0.25;
const SWAY_STEP_S: f64 = 2.0;

/// The shape of a type of aircraft, at its size.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    shape: &'static Shape,
    /// Its length over that of the shape.
    scale: f32,
}

/// How an aircraft shows itself to a radar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    // each in axes of the aircraft: aft, right, up
    towards_radar: [f32; 3],
    /// Across the beam, where bearings grow.
    across: [f32; 3],
    above: [f32; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Echo {
    /// Its square is in square metres. The way to the middle of the aircraft and back is not in its phase.
    pub amplitude: [f32; 2],
    /// Where the echo seems to come from, from the middle of the aircraft: to the right as the radar sees it, above, and farther.
    pub across_m: f32,
    pub above_m: f32,
    pub beyond_m: f32,
}

impl Echo {
    pub fn m2(&self) -> f32 {
        self.amplitude[0] * self.amplitude[0] + self.amplitude[1] * self.amplitude[1]
    }
}

/// The shape of a type of the simulator; for one that is unknown, that of its class, from the words that a recording gives ("Rotorcraft").
pub fn body_of(kind: &str, tags: &[String]) -> Body {
    match shapes::shape_of(kind) {
        Some((shape, length_m)) => Body { shape, scale: 1.0 }.with_length_m(length_m),
        None => Body::of_class(Class::from_tags(tags)),
    }
}

impl Body {
    pub fn of_class(class: Class) -> Body {
        let shape = shapes::shape_of_class(class);
        Body { shape, scale: 1.0 }.with_length_m(class.length_m())
    }

    /// The same shape at another size: its echo grows with the square of its length.
    pub fn with_length_m(self, length_m: f32) -> Body {
        Body { scale: length_m / self.shape.length_m, ..self }
    }

    pub fn length_m(&self) -> f32 {
        self.shape.length_m * self.scale
    }

    pub fn shape_name(&self) -> &'static str {
        &self.shape.name
    }

    /// The echo of all that does not turn. `seed` is any number of the caller for this aircraft, never one of the simulator: it chooses
    /// among echoes as likely as each other.
    pub fn echo(&self, view: &View, wavelength_m: f64, seed: u64) -> Echo {
        let shape = self.shape;
        let centres_m2 = self.centres_m2(view, wavelength_m);
        let mut strengths = [0f32; POINTS];
        for centre in 0..CENTRES {
            let strength = (centres_m2[centre] / 2.0).sqrt();
            (strengths[centre], strengths[centre + CENTRES]) = (strength, strength);
        }
        // the two sides of an aircraft are alike: seen from the left, it is its image seen from the right
        let side = if view.towards_radar[1] < 0.0 { -1.0 } else { 1.0 };
        let turns_a_metre = (2.0 / wavelength_m) as f32 * self.scale;
        let turns = [view.towards_radar[0] * turns_a_metre, view.towards_radar[1] * side * turns_a_metre, view.towards_radar[2] * turns_a_metre];
        let mut real = [0f32; POINTS];
        let mut imaginary = [0f32; POINTS];
        for point in 0..POINTS {
            let phase = turns[0] * shape.points[0][point] + turns[1] * shape.points[1][point] + turns[2] * shape.points[2][point];
            let quarter = if point < CENTRES { 0.0 } else { 0.25 };
            let (sine, cosine) = sin_cos(turn_part(phase + first_phase(seed, point % CENTRES) + quarter));
            (real[point], imaginary[point]) = (strengths[point] * cosine, strengths[point] * sine);
        }
        let sum = [sum(|point| real[point]), sum(|point| imaginary[point])];
        // the mean of the places, each with the part of the echo that it makes; near a fade it goes far, as it does for a true radar
        let echo_m2 = sum[0] * sum[0] + sum[1] * sum[1];
        let all_m2 = sum_of_squares(&strengths);
        let weight = self.scale / (echo_m2 + LEAST_SHARE * all_m2 + f32::MIN_POSITIVE);
        let place = [0, 1, 2].map(|axis: usize| {
            let places = &shape.points[axis];
            (self::sum(|point| real[point] * places[point]) * sum[0] + self::sum(|point| imaginary[point] * places[point]) * sum[1]) * weight
        });
        let place = [place[0], place[1] * side, place[2]];
        Echo { amplitude: sum, across_m: dot(place, view.across), above_m: dot(place, view.above), beyond_m: -dot(place, view.towards_radar) }
    }

    /// The same without its fading: the mean over small changes of attitude, for coverage and for explaining.
    pub fn mean_m2(&self, view: &View, wavelength_m: f64) -> f32 {
        self.centres_m2(view, wavelength_m).iter().sum()
    }

    /// Whether `add_moving` has anything to add.
    pub fn has_moving_parts(&self) -> bool {
        !(self.shape.rotors.is_empty() && self.shape.engines.is_empty())
    }

    /// Adds to each pulse, sent at `times_s`, what rotors, propellers and engines send back: amplitudes as in `Echo`, around the speed of
    /// the aircraft itself.
    pub fn add_moving(&self, view: &View, wavelength_m: f64, polarisation: Polarisation, seed: u64, times_s: &[f64], pulses: &mut [[f32; 2]]) {
        moving::add(self.shape, self.scale, view, wavelength_m, polarisation, seed, times_s, pulses);
    }

    /// The strength of each centre: in decibels between the four nearest directions, since flashes are steep; then a part of each of the two
    /// nearest bands.
    fn centres_m2(&self, view: &View, wavelength_m: f64) -> [f32; CENTRES] {
        let [aft, right, up] = view.towards_radar;
        let azimuth = angles::half_turn_part(right.abs(), -aft) * AZIMUTHS as f32 - 0.5;
        let level = (aft * aft + right * right).sqrt();
        // from straight below to straight above
        let elevation = (0.5 - angles::signed_half_turn_part(level, up)) * ELEVATIONS as f32 - 0.5;
        // both are above -1
        let [from_azimuth, from_elevation] = [azimuth, elevation].map(|index| ((index + 1.0) as i32 - 1) as f32);
        let parts = [azimuth - from_azimuth, elevation - from_elevation];
        let azimuths = [from_azimuth as i32, from_azimuth as i32 + 1].map(|index| index.clamp(0, AZIMUTHS as i32 - 1) as usize);
        let elevations = [from_elevation as i32, from_elevation as i32 + 1].map(|index| index.clamp(0, ELEVATIONS as i32 - 1) as usize);
        let weights = [(1.0 - parts[0]) * (1.0 - parts[1]), parts[0] * (1.0 - parts[1]), (1.0 - parts[0]) * parts[1], parts[0] * parts[1]];
        let mut centres_m2 = [0f32; CENTRES];
        for (band, band_part) in bands_at(wavelength_m) {
            if band_part == 0.0 {
                continue;
            }
            let mut levels = [0f32; CENTRES];
            for (corner, weight) in weights.iter().enumerate() {
                let cell = self.shape.cell(band, elevations[corner / 2], azimuths[corner % 2]);
                for centre in 0..CENTRES {
                    levels[centre] += weight * f32::from(cell[centre]);
                }
            }
            for centre in 0..CENTRES {
                centres_m2[centre] += band_part * self.scale * self.scale * power_of_ten((LOWEST_DB + STEP_DB * levels[centre]) / 10.0);
            }
        }
        centres_m2
    }
}

impl View {
    /// From the attitude of the aircraft, and from where the radar stands, seen from it: true or on the map, as long as both headings are.
    pub fn new(heading_deg: f64, roll_deg: f64, pitch_deg: f64, bearing_to_radar_deg: f64, elevation_to_radar_deg: f64) -> View {
        let [heading, roll, pitch] = [heading_deg, roll_deg, pitch_deg].map(angles::sin_cos_deg);
        let [bearing, elevation] = [bearing_to_radar_deg, elevation_to_radar_deg].map(angles::sin_cos_deg);
        // east, north, up
        let nose = [heading.0 * pitch.1, heading.1 * pitch.1, pitch.0];
        let level_right = [heading.1, -heading.0, 0.0];
        let level_up = [-heading.0 * pitch.0, -heading.1 * pitch.0, pitch.1];
        let right = [0, 1, 2].map(|axis: usize| level_right[axis] * roll.1 - level_up[axis] * roll.0);
        let up = [0, 1, 2].map(|axis: usize| level_up[axis] * roll.1 + level_right[axis] * roll.0);
        let in_aircraft = |line: [f64; 3]| {
            let along = |axis: [f64; 3]| line[0] * axis[0] + line[1] * axis[1] + line[2] * axis[2];
            [-along(nose) as f32, along(right) as f32, along(up) as f32]
        };
        View {
            towards_radar: in_aircraft([bearing.0 * elevation.1, bearing.1 * elevation.1, elevation.0]),
            across: in_aircraft([-bearing.1, bearing.0, 0.0]),
            // the radar is on the other side of its own line of sight: what is higher for it is higher here too
            above: in_aircraft([-bearing.0 * elevation.0, -bearing.1 * elevation.0, elevation.1]),
        }
    }

    /// Angles from the nose to the right, and above the plane of the wings.
    pub fn from_aircraft(azimuth_deg: f64, elevation_deg: f64) -> View {
        View::new(0.0, 0.0, 0.0, azimuth_deg, elevation_deg)
    }

    /// 1 when the radar is ahead, -1 behind.
    pub fn cosine_to_nose(&self) -> f32 {
        -self.towards_radar[0]
    }
}

/// What to add to heading, roll and pitch, in degrees: air is never still, and an attitude known by tenths of a degree would freeze an echo
/// that changes within one.
pub fn sway_deg(seed: u64, time_s: f64) -> [f64; 3] {
    let steps = time_s / SWAY_STEP_S;
    let (step, part) = (steps.floor(), (steps - steps.floor()) as f32);
    let eased = part * part * (3.0 - 2.0 * part);
    [0u64, 1, 2].map(|axis| {
        let at = |step: f64| angles::unit_of(hash(seed ^ hash((step as i64 as u64).wrapping_mul(4).wrapping_add(axis)))) * 2.0 - 1.0;
        let sway = (at(step) * (1.0 - eased) + at(step + 1.0) * eased) * SWAY_DEG;
        f64::from(sway)
    })
}

/// The place of an echo stays finite where all cancels out.
const LEAST_SHARE: f32 = 1e-2;

/// The two tables around a wavelength, each with its part.
fn bands_at(wavelength_m: f64) -> [(usize, f32); 2] {
    let last = BAND_COUNT - 1;
    if wavelength_m >= BAND_WAVELENGTHS_M[0] {
        return [(0, 1.0), (1, 0.0)];
    }
    if wavelength_m <= BAND_WAVELENGTHS_M[last] {
        return [(last, 1.0), (last - 1, 0.0)];
    }
    let below = usize::from(wavelength_m < BAND_WAVELENGTHS_M[1]);
    let [longer_m, shorter_m] = [BAND_WAVELENGTHS_M[below], BAND_WAVELENGTHS_M[below + 1]];
    // by octaves, as echoes change
    let part = angles::log2((longer_m / wavelength_m) as f32) / angles::log2((longer_m / shorter_m) as f32);
    [(below, 1.0 - part), (below + 1, part)]
}

fn first_phase(seed: u64, centre: usize) -> f32 {
    angles::unit_of(hash(seed.wrapping_add((centre as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15))))
}

/// In an order that does not depend on how wide the registers of the processor are.
fn sum(term: impl Fn(usize) -> f32) -> f32 {
    let mut lanes = [0f32; 8];
    for first in (0..POINTS).step_by(8) {
        for (lane, sum) in lanes.iter_mut().enumerate() {
            *sum += term(first + lane);
        }
    }
    ((lanes[0] + lanes[4]) + (lanes[2] + lanes[6])) + ((lanes[1] + lanes[5]) + (lanes[3] + lanes[7]))
}

fn sum_of_squares(values: &[f32; POINTS]) -> f32 {
    sum(|point| values[point] * values[point])
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests;
