// The ground: plain where it is flat, lit from the top left of the screen where it is not. The strengths were fitted on
// docs/mockups/source/relief.png: 3 levels out of 255 away from it on average.

@group(1) @binding(0) var relief_texture: texture_2d<f32>;
@group(1) @binding(1) var relief_sampler: sampler;

const LIGHT_ELEVATION_COSINE: f32 = 0.8660254;
const LIGHT_ELEVATION_SINE: f32 = 0.5;
/// Slopes look twice as steep as they are.
const EXAGGERATION: f32 = 2.0;

@vertex
fn vs_ground(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    // one triangle larger than the window; egui's scissor keeps the scope
    return vec4<f32>(f32((vertex << 1u) & 2u) * 2.0 - 1.0, f32(vertex & 2u) * 2.0 - 1.0, 0.0, 1.0);
}

/// Hides the steps between two neighbouring dark levels. A colour that is a whole level does not change.
fn dither(position: vec2<f32>) -> f32 {
    let noise = fract(52.9829189 * fract(dot(position, vec2<f32>(0.06711056, 0.00583715))));
    return (noise - 0.5) * 0.95 / 255.0;
}

fn ground_color(position: vec2<f32>) -> vec4<f32> {
    let place = globals.relief_origin + globals.relief_right * position.x + globals.relief_down * position.y;
    // slightly sharper than the graphics card would choose: ridges are what one looks for
    let texel = textureSampleBias(relief_texture, relief_sampler, place, -0.5);
    // the mountains fade out over the last cells of the terrain
    let from_edge = min(place, vec2<f32>(1.0) - place) * globals.relief_cells;
    let strength = smoothstep(0.0, 24.0, min(from_edge.x, from_edge.y)) * globals.relief_strength;
    let slope = (texel.rg * 255.0 - 128.0) / 127.0 * globals.steepest_slope * strength;
    let height_km = texel.b * globals.highest_m / 1000.0 * strength;

    let towards_light = EXAGGERATION * dot(slope, globals.light_direction);
    let steepness = EXAGGERATION * EXAGGERATION * dot(slope, slope);
    let received = (towards_light * LIGHT_ELEVATION_COSINE + LIGHT_ELEVATION_SINE) / sqrt(1.0 + steepness) - LIGHT_ELEVATION_SINE;
    let lit = 2.0 * received * mix(0.63, 1.0, min(height_km / 1.5, 1.0));

    let lighter = min(0.15 * height_km, 0.6) + 0.55 * max(lit, 0.0);
    let darker = 1.25 * max(-lit, 0.0);
    let land = globals.land.rgb;
    let color = land + (globals.relief_light.rgb - land) * lighter - (land - globals.relief_shade.rgb) * darker;
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)) + dither(position), 1.0);
}

@fragment
fn fs_ground_gamma(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return ground_color(position.xy);
}

@fragment
fn fs_ground_linear(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return linear_from_gamma(ground_color(position.xy));
}
