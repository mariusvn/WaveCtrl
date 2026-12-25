// The shapes of `canvas.rs`: one rectangle each, whose pixels measure their distance to the shape. All in physical pixels, y down.
// `relief.wgsl` follows in the same module and shares what is declared here.

struct Globals {
    screen_px: vec2<f32>,
    pixels_per_point: f32,
    /// Slope of a full byte, for the relief.
    steepest_slope: f32,
    /// Top of every glyph from its baseline in ems, texels of the atlas per em, texels held by half a byte.
    glyph_top_em: f32,
    glyph_texels_per_em: f32,
    glyph_distance_range: f32,
    highest_m: f32,
    /// Place in the relief of the top left of the window, and what one pixel to the right and one pixel down add to it.
    relief_origin: vec2<f32>,
    relief_right: vec2<f32>,
    relief_down: vec2<f32>,
    /// East and north, length 1: where the light goes.
    light_direction: vec2<f32>,
    /// Columns and rows of the terrain.
    relief_cells: vec2<f32>,
    /// 0: no terrain, plain ground.
    relief_strength: f32,
    padding: f32,
    land: vec4<f32>,
    relief_light: vec4<f32>,
    relief_shade: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var glyph_atlas: texture_2d<f32>;
@group(0) @binding(2) var glyph_sampler: sampler;

// `canvas::kind`
const LINE: u32 = 0u;
const DISC: u32 = 1u;
const RING: u32 = 2u;
const RECT: u32 = 3u;
const TRIANGLE: u32 = 4u;
const GLYPH: u32 = 5u;
const FILL: u32 = 6u;

fn clip_position(position_px: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(2.0 * position_px.x / globals.screen_px.x - 1.0, 1.0 - 2.0 * position_px.y / globals.screen_px.y, 0.0, 1.0);
}

// egui writes sRGB values and blends them as they are. A framebuffer that converts by itself wants linear ones: same choice as egui's.
fn linear_from_gamma(color: vec4<f32>) -> vec4<f32> {
    let low = color.rgb / 12.92;
    let high = pow((max(color.rgb, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return vec4<f32>(select(high, low, color.rgb < vec3<f32>(0.04045)), color.a);
}

struct Shape {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) a: vec2<f32>,
    @location(1) @interpolate(flat) b: vec2<f32>,
    @location(2) @interpolate(flat) size: vec4<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) second_color: vec4<f32>,
    @location(5) @interpolate(flat) kind: u32,
    @location(6) @interpolate(flat) em: f32,
    @location(7) atlas_place: vec2<f32>,
}

@vertex
fn vs_shape(
    @builtin(vertex_index) vertex: u32,
    @location(0) a_points: vec2<f32>,
    @location(1) b_points: vec2<f32>,
    @location(2) size_points: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) second_color: vec4<f32>,
    @location(5) kind: u32,
    @location(6) em_points: f32,
) -> Shape {
    let scale = globals.pixels_per_point;
    var a = a_points * scale;
    var b = b_points * scale;
    var size = size_points * scale;
    let em = em_points * scale;
    // two triangles: corners 0 1 2, then 2 1 3
    let corner = vec2<f32>(f32((50u >> vertex) & 1u), f32((44u >> vertex) & 1u));
    var position = vec2<f32>(0.0);
    var atlas_place = vec2<f32>(0.0);
    switch kind {
        case LINE: {
            let along = b - a;
            let line_length = length(along);
            var direction = vec2<f32>(1.0, 0.0);
            if line_length > 0.0 {
                direction = along / line_length;
            }
            let half_width = max(size.x, 1.0) * 0.5 + 1.0;
            position = a + direction * mix(-1.5, line_length + 1.5, corner.x) + vec2<f32>(-direction.y, direction.x) * mix(-half_width, half_width, corner.y);
        }
        case DISC: {
            position = a + (corner * 2.0 - 1.0) * (size.x + 1.0);
        }
        case RING: {
            position = a + (corner * 2.0 - 1.0) * (size.x + max(size.y, 1.0) * 0.5 + 1.0);
        }
        case RECT: {
            // whole pixels, as the text inside: a thin border stays thin and the margins stay even
            a.y = round(a.y);
            b.y = round(b.y);
            position = mix(a - 1.0, b + 1.0, corner);
        }
        case TRIANGLE: {
            position = mix(min(min(a, b), size.xy) - 1.0, max(max(a, b), size.xy) + 1.0, corner);
        }
        case GLYPH: {
            // the baseline on a whole pixel, or the feet of the letters are blurred
            let baseline = a.y - globals.glyph_top_em * em;
            let shift = vec2<f32>(0.0, round(baseline) - baseline);
            position = mix(a, b, corner) + shift;
            atlas_place = mix(size_points.xy, size_points.zw, corner);
        }
        default: {
            // FILL: a real triangle; the last three vertices are one point and draw nothing
            position = select(select(size.xy, b, vertex == 1u), a, vertex == 0u);
        }
    }
    var shape: Shape;
    shape.position = clip_position(position);
    shape.a = a;
    shape.b = b;
    shape.size = size;
    shape.color = color;
    shape.second_color = second_color;
    shape.kind = kind;
    shape.em = em;
    shape.atlas_place = atlas_place;
    return shape;
}

/// How much of a pixel is covered by a shape whose edge is `inside` pixels away, positive inside.
fn coverage(inside: f32) -> f32 {
    return clamp(inside + 0.5, 0.0, 1.0);
}

/// A line thinner than a pixel is one pixel wide and paler.
fn stroke_coverage(from_middle: f32, width: f32) -> f32 {
    return coverage(max(width, 1.0) * 0.5 - from_middle) * min(width, 1.0);
}

/// Distance to the right of the edge from `start` to `end`.
fn beside(point: vec2<f32>, start: vec2<f32>, end: vec2<f32>) -> f32 {
    let along = end - start;
    let away = point - start;
    return (along.x * away.y - along.y * away.x) / max(length(along), 0.000001);
}

fn line_coverage(shape: Shape) -> f32 {
    let line_length = distance(shape.a, shape.b);
    let direction = (shape.b - shape.a) / max(line_length, 0.000001);
    let away = shape.position.xy - shape.a;
    let along = dot(away, direction);
    let across = abs(direction.x * away.y - direction.y * away.x);
    // Two lines that follow each other share the pixels of their joint. Each covers as much of them as makes, once blended over the
    // other, the opacity of the rest of the line: no gap, no dot.
    let opacity = clamp(shape.color.a, 0.001, 1.0);
    let at_joint = (1.0 - sqrt(1.0 - opacity)) / opacity;
    var ends = clamp(min(along, line_length - along) + at_joint, 0.0, 1.0);
    let dash = shape.size.y;
    if dash > 0.0 {
        let period = dash + shape.size.z;
        let walked = along + shape.size.w;
        let in_period = walked - floor(walked / period) * period;
        let inside = select(-min(in_period - dash, period - in_period), min(in_period, dash - in_period), in_period < dash);
        ends = min(ends, coverage(inside));
    }
    return stroke_coverage(across, shape.size.x) * ends;
}

fn rect_color(shape: Shape) -> vec4<f32> {
    let half_size = (shape.b - shape.a) * 0.5;
    let border = shape.size.x;
    let radius = min(shape.size.y, min(half_size.x, half_size.y));
    let beyond = abs(shape.position.xy - (shape.a + shape.b) * 0.5) - half_size + radius;
    let inside = radius - length(max(beyond, vec2<f32>(0.0))) - min(max(beyond.x, beyond.y), 0.0);
    if border <= 0.0 {
        return shape.color * coverage(inside);
    }
    return mix(shape.second_color, shape.color, coverage(inside - border)) * coverage(inside);
}

fn triangle_coverage(shape: Shape) -> f32 {
    let point = shape.position.xy;
    let c = shape.size.xy;
    // whichever way its corners turn
    let turn = select(-1.0, 1.0, beside(c, shape.a, shape.b) > 0.0);
    return coverage(min(min(beside(point, shape.a, shape.b) * turn, beside(point, shape.b, c) * turn), beside(point, c, shape.a) * turn));
}

fn glyph_coverage(shape: Shape) -> f32 {
    let texel = textureSampleLevel(glyph_atlas, glyph_sampler, shape.atlas_place, 0.0).r;
    let inside_texels = (texel * 255.0 - 128.0) / 127.0 * globals.glyph_distance_range;
    let covered = coverage(inside_texels * shape.em / globals.glyph_texels_per_em);
    // Colours are blended as sRGB values, which makes light letters look thinner than they are, and dark ones hardly. The strength was
    // measured on a browser's rendering of the same font (docs/mockups/control.png), for light and for dark text.
    let brightness = dot(shape.color.rgb, vec3<f32>(0.299, 0.587, 0.114)) / max(shape.color.a, 0.001);
    return 1.0 - pow(1.0 - covered, mix(1.35, 2.1, brightness));
}

fn shape_color(shape: Shape) -> vec4<f32> {
    var covered = 1.0;
    switch shape.kind {
        case LINE: {
            covered = line_coverage(shape);
        }
        case DISC: {
            covered = coverage(shape.size.x - distance(shape.position.xy, shape.a));
        }
        case RING: {
            covered = stroke_coverage(abs(distance(shape.position.xy, shape.a) - shape.size.x), shape.size.y);
        }
        case RECT: {
            return rect_color(shape);
        }
        case TRIANGLE: {
            covered = triangle_coverage(shape);
        }
        case GLYPH: {
            covered = glyph_coverage(shape);
        }
        default: {
        }
    }
    return shape.color * covered;
}

@fragment
fn fs_shape_gamma(shape: Shape) -> @location(0) vec4<f32> {
    return shape_color(shape);
}

@fragment
fn fs_shape_linear(shape: Shape) -> @location(0) vec4<f32> {
    return linear_from_gamma(shape_color(shape));
}
