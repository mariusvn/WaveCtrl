// A picture in bearing and distance around an antenna: the raw video of a radar, or the chance to be seen by it.

struct Polar {
    /// Metres east and north of the antenna: at the first pixel of the window, then for one pixel to the right and one down.
    origin_m: vec2<f32>,
    right_m: vec2<f32>,
    down_m: vec2<f32>,
    range_m: f32,
    metres_per_pixel: f32,
    /// Distance cells, then bearings.
    cells: vec2<f32>,
    /// Bearing of the beam, 0 to 1 clockwise from north.
    beam: f32,
    /// What is left of an echo after a whole turn, 0 to 1.
    afterglow: f32,
    strength: f32,
    /// 0: video. 1: chance.
    kind: u32,
    levels: f32,
    /// Half of the spot that an echo leaves on the screen, however small it is.
    spot_m: f32,
    color: vec4<f32>,
    second_color: vec4<f32>,
};

@group(1) @binding(0) var<uniform> polar: Polar;
@group(1) @binding(1) var polar_texture: texture_2d<f32>;
@group(1) @binding(2) var polar_sampler: sampler;

const TURN: f32 = 6.2831853;

/// The turn under way, then the one before, with the precision of steps of `step_m`.
fn polar_cell(distance: f32, bearing: f32, step_m: f32) -> vec2<f32> {
    let across_m = max(distance, step_m) * TURN / polar.cells.y;
    let along_m = polar.range_m / polar.cells.x;
    let level = clamp(log2(step_m / min(across_m, along_m)), 0.0, polar.levels - 1.0);
    return textureSampleLevel(polar_texture, polar_sampler, vec2<f32>(distance / polar.range_m, bearing), level).rg;
}

/// How much of a line `width` pixels wide follows `level` there, from the values around.
fn contour(value: f32, level: f32, steepness: f32, width: f32) -> f32 {
    return clamp(0.5 * width + 0.5 - abs(value - level) / max(steepness, 1e-4), 0.0, 1.0);
}

/// 1 for what a radar found (`FOUND_FROM` in polar.rs), 0 for all the rest.
fn found(echo: vec2<f32>) -> vec2<f32> {
    return smoothstep(vec2<f32>(0.79), vec2<f32>(0.815), echo);
}

/// What is found leaves a spot, as on a tube: its cells are less than a pixel deep on a whole scope, and would hardly be seen.
fn spot(distance: f32, bearing: f32) -> vec2<f32> {
    // steps no longer than what each look holds, or the spot would have holes
    let step_m = max(polar.spot_m / 3.0, polar.metres_per_pixel);
    let aside = 2.0 * step_m / (TURN * max(distance, 2.0 * step_m));
    var brightest = polar_cell(distance, bearing, polar.metres_per_pixel);
    for (var side = -1.0; side < 2.0; side += 2.0) {
        let near = polar_cell(abs(distance + side * step_m), bearing, step_m);
        let far = polar_cell(abs(distance + 2.0 * side * step_m), bearing, step_m);
        let beside = polar_cell(distance, fract(bearing + side * aside), step_m);
        brightest = max(brightest, max(near * found(near), 0.75 * max(far * found(far), beside * found(beside))));
    }
    return brightest;
}

fn polar_color(position: vec2<f32>) -> vec4<f32> {
    let place = polar.origin_m + polar.right_m * position.x + polar.down_m * position.y;
    let distance = length(place);
    let edge = clamp((polar.range_m - distance) / polar.metres_per_pixel + 0.5, 0.0, 1.0);
    if edge <= 0.0 {
        return vec4<f32>(0.0);
    }
    let bearing = fract(atan2(place.x, place.y) / TURN);
    if polar.kind == 1u {
        let step_m = polar.metres_per_pixel;
        let both = polar_cell(distance, bearing, step_m);
        let farther = polar_cell(min(distance + step_m, polar.range_m), bearing, step_m).r;
        let aside = polar_cell(distance, fract(bearing + step_m / (TURN * max(distance, step_m))), step_m).r;
        let steepness = length(vec2<f32>(farther - both.r, aside - both.r));
        let line = contour(both.r, 0.5, steepness, 1.6) * edge;
        let fill = polar.color * both.r * polar.strength * edge;
        return fill * (1.0 - line) + polar.second_color * line;
    }
    let both = spot(distance, bearing);
    // since the beam was there, 0 to 1 turn; what it did not reach yet is still that of the turn before
    let age = fract(polar.beam - bearing);
    let is_this_turn = bearing <= polar.beam;
    let echo = select(both.g, both.r, is_this_turn);
    let left = mix(1.0, polar.afterglow, age);
    // what is found stands out of the ground, however strong that is
    let is_found = found(vec2<f32>(echo)).x;
    let strength = mix(polar.strength, clamp(2.0 * polar.strength, 0.0, 1.0), is_found);
    let shown = clamp(echo * left * strength, 0.0, 1.0) * edge;
    return mix(polar.color, polar.second_color, is_found * left) * shown;
}

@fragment
fn fs_polar_gamma(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return polar_color(position.xy);
}

@fragment
fn fs_polar_linear(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return linear_from_gamma(polar_color(position.xy));
}
