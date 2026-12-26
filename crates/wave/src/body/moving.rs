//! What turns on an aircraft: the blades of a rotor flash when they stand square to the beam, propellers and engines add their lines.

use super::angles::{hash, sin_cos, turn_part, unit_of};
use super::shapes::{Engine, Rotor, Shape};
use super::{View, dot};
use crate::radar::Polarisation;
use std::f32::consts::{FRAC_1_PI, PI};

/// Near the hub a blade is thin or hidden.
const ROOT_PART: f32 = 0.25;
/// Of the echo of the nose of a blade: that of its sharp edge, seen when it goes away. Assumed.
const TRAILING_PART: f32 = 0.5;
/// Of the echo of a blade along the electric field: that of one across it. Assumed.
const ACROSS_FIELD_PART: f32 = 0.3;
/// Of the power that a duct sends back: that of its first line, 15 dB under. Assumed, as is the fall of the next ones.
const LINE_SHARE: f32 = 0.03;
/// Three on each side.
const LINES: usize = 6;
/// No rotor has more blades that shine: the fan in the tail of a Gazelle counts as one of eight.
const LANES: usize = 8;
/// Blades are seen in the duct up to 60 degrees from its axis.
const LEAST_COSINE: f32 = 0.5;

#[expect(clippy::too_many_arguments, reason = "those of `Body::add_moving` and the body itself")]
pub fn add(shape: &Shape, scale: f32, view: &View, wavelength_m: f64, polarisation: Polarisation, seed: u64, times_s: &[f64], pulses: &mut [[f32; 2]]) {
    let turns_a_metre = (2.0 / wavelength_m) as f32;
    let field = match polarisation {
        Polarisation::Horizontal => view.across,
        Polarisation::Vertical => view.above,
    };
    let from_seed = |part: usize| unit_of(hash(seed ^ hash(part as u64 + 1000)));
    for (index, rotor) in shape.rotors.iter().enumerate() {
        add_rotor(rotor, scale, view, field, turns_a_metre, from_seed(index), times_s, pulses);
        let facing = dot(rotor.axis, view.towards_radar);
        // the blades of a propeller, from ahead or behind, cut the wave as those of an engine do
        let disc = Engine {
            centre: rotor.centre,
            axis: rotor.axis,
            area_m2: rotor.blades as f32 * rotor.chord_m * rotor.radius_m * 0.25,
            blades_hz: rotor.blades as f32 * rotor.turns_per_s,
        };
        if facing.abs() > LEAST_COSINE {
            add_lines(&disc, facing.abs(), scale, view, turns_a_metre, hash(seed ^ (index as u64 + 1)), times_s, pulses);
        }
    }
    for (index, engine) in shape.engines.iter().enumerate() {
        let facing = dot(engine.axis, view.towards_radar);
        if facing > LEAST_COSINE {
            add_lines(engine, facing, scale, view, turns_a_metre, hash(seed ^ (index as u64 + 101)), times_s, pulses);
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "one call, above")]
fn add_rotor(rotor: &Rotor, scale: f32, view: &View, field: [f32; 3], turns_a_metre: f32, start_turns: f32, times_s: &[f64], pulses: &mut [[f32; 2]]) {
    let (forward, sideways) = plane_of(rotor.axis);
    let [radar_forward, radar_sideways] = [dot(forward, view.towards_radar), dot(sideways, view.towards_radar)];
    let [field_forward, field_sideways] = [dot(forward, field), dot(sideways, field)];
    let radius_m = rotor.radius_m * scale;
    let (length_m, middle_m) = (radius_m * (1.0 - ROOT_PART), radius_m * (1.0 + ROOT_PART) / 2.0);
    // a round nose of that radius, or an edge when the wave is much longer
    let nose_m = 1.1 * rotor.thickness * rotor.thickness * rotor.chord_m * scale;
    let strength = length_m * (PI * turns_a_metre * nose_m).max(FRAC_1_PI).sqrt();
    let centre_turns = turns_a_metre * scale * dot(rotor.centre, view.towards_radar);
    let blade_count = (rotor.blades as usize).min(LANES);
    let blades: [f32; LANES] = std::array::from_fn(|blade| blade as f32 / blade_count as f32);
    for (time_s, pulse) in times_s.iter().zip(pulses) {
        let turned = turns_since(*time_s, rotor.turns_per_s) + start_turns;
        // all blades at once: the same instructions for each, whatever the processor makes of it
        let (mut real, mut imaginary) = ([0f32; LANES], [0f32; LANES]);
        for blade in 0..LANES {
            let (sine, cosine) = sin_cos(turn_part(turned + blades[blade]));
            let towards_radar = cosine * radar_forward + sine * radar_sideways;
            let along_field = cosine * field_forward + sine * field_sideways;
            // its nose looks where it goes
            let face = if cosine * radar_sideways - sine * radar_forward > 0.0 { 1.0 } else { TRAILING_PART };
            let polarised = ACROSS_FIELD_PART + (1.0 - ACROSS_FIELD_PART) * along_field * along_field;
            let blade_strength = strength * face * polarised * sinc_turns(turns_a_metre * length_m * towards_radar / 2.0);
            let (sine, cosine) = sin_cos(turn_part(centre_turns + turns_a_metre * middle_m * towards_radar));
            (real[blade], imaginary[blade]) = (blade_strength * cosine, blade_strength * sine);
        }
        for blade in 0..blade_count {
            pulse[0] += real[blade];
            pulse[1] += imaginary[blade];
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "two calls, above")]
fn add_lines(engine: &Engine, facing: f32, scale: f32, view: &View, turns_a_metre: f32, seed: u64, times_s: &[f64], pulses: &mut [[f32; 2]]) {
    let duct_m2 = 4.0 * engine.area_m2 * scale * scale * facing * facing;
    let centre_turns = turns_a_metre * scale * dot(engine.centre, view.towards_radar);
    // one on each side of the speed of the aircraft for each line, of unlike strengths
    let sides: [f32; LINES] = std::array::from_fn(|line| if line % 2 == 0 { 1.0 } else { -1.0 });
    let orders: [f32; LINES] = std::array::from_fn(|line| (line / 2 + 1) as f32);
    let strengths: [f32; LINES] = std::array::from_fn(|line| (duct_m2 * LINE_SHARE).sqrt() / orders[line] * if line % 2 == 0 { 0.8 } else { 0.6 });
    let start_turns: [f32; LINES] = std::array::from_fn(|line| centre_turns + unit_of(hash(seed ^ hash(line as u64))));
    for (time_s, pulse) in times_s.iter().zip(pulses.iter_mut()) {
        let turned = turns_since(*time_s, engine.blades_hz);
        let (mut real, mut imaginary) = ([0f32; LINES], [0f32; LINES]);
        for line in 0..LINES {
            let (sine, cosine) = sin_cos(turn_part(sides[line] * orders[line] * turned + start_turns[line]));
            (real[line], imaginary[line]) = (strengths[line] * cosine, strengths[line] * sine);
        }
        for line in 0..LINES {
            pulse[0] += real[line];
            pulse[1] += imaginary[line];
        }
    }
}

/// Without the whole turns, hours after the beginning too.
fn turns_since(time_s: f64, turns_per_s: f32) -> f32 {
    let turns = time_s * f64::from(turns_per_s);
    // a conversion, not `floor`: it is a call on old processors
    (turns - turns as i64 as f64) as f32
}

/// Two directions square to an axis and to each other.
fn plane_of(axis: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let helper = if axis[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let first = cross(helper, axis);
    let length = dot(first, first).sqrt();
    let first = first.map(|part| part / length);
    (first, cross(axis, first))
}

/// sin(x) / x, for x in turns of any number.
#[inline(always)]
fn sinc_turns(turns: f32) -> f32 {
    let angle = 2.0 * PI * turns;
    let is_small = angle.abs() < 0.01;
    // never a division by zero, though its result would not be used
    let quotient = sin_cos(turn_part(turns)).0 / if is_small { 1.0 } else { angle };
    if is_small { 1.0 - angle * angle / 6.0 } else { quotient }
}
