//! The rays that the ground sends up again. Along the way the path by the ground is the shortest or the longest around at each mirror; each
//! one counts for the part of a Fresnel zone that it holds, so that none appears or goes at once as an aircraft climbs.

use super::elementary::{amplitude, amplitude_db, elevation_deg, scaled_bessel_i0, sin_cos, smooth_step};
use super::strength::{LANES, Wave, largest};
use super::walk::Walk;
use crate::TWICE_BENT_RADIUS_M;
use crate::radar::Polarisation;
use std::f64::consts::{PI, TAU};

/// Mirrors weaker than this change nothing worth its cost.
const FAINTEST_MIRROR: f64 = 0.004;
/// Roughness the grid does not hold, one standard deviation: a sea of force 3, bare soil, then a tenth of the relief between two heights.
/// Assumed.
const SEA_ROUGHNESS_M: f64 = 0.3;
const SOIL_ROUGHNESS_M: f64 = 0.5;
const RELIEF_ROUGHNESS: f64 = 0.1;
/// Height or relief, in metres, above which a place is no longer the sea.
const SHORE_M: f64 = 2.0;

#[derive(Clone, Debug)]
pub struct Mirror {
    walked_m: f64,
    flat_m: f64,
    /// Of the ray that comes and of the one that leaves.
    slopes: [f64; 2],
    /// Half the angle between them.
    grazing: f64,
    /// A path longer than those around it, not shorter: the wave is a quarter of a turn behind.
    is_longest: bool,
    /// Strength of its ray, as real and imaginary parts before the way is counted.
    ray: [f64; 2],
}

/// A mirror, how much the wave turns on its way more than on the direct one, and how much the mirror counts.
#[derive(Clone, Debug)]
pub struct Edge {
    mirror: Mirror,
    turns: f64,
    weight: f64,
}

/// Between two steps, or in the first or last one, where the mirror is still to be searched.
#[derive(Clone, Copy)]
enum Spot {
    First,
    Within { step: usize, part: f64, is_longest: bool },
    Last,
}

/// Where a ray leaves for a place, and what is asked of it.
pub(super) struct Aim<'a, F> {
    pub height_m: f64,
    /// Of the elevation of the direct ray.
    pub cosine: f64,
    pub wave: Wave,
    /// Amplitude of the direct ray.
    pub direct: f64,
    pub pattern_db: &'a F,
}

impl Walk {
    /// Decibels that the mirrored rays add to the direct one.
    pub(super) fn mirrors_db<F: Fn(f64) -> f64>(&mut self, aim: &Aim<F>) -> f64 {
        let mut mirrors = std::mem::take(&mut self.mirrors);
        mirrors.clear();
        self.find_mirrors(aim, &mut mirrors);
        self.dim_hidden(&mut mirrors, aim.height_m, aim.wave);
        let mut sum = [aim.direct, 0.0];
        for mirror in &mirrors {
            let (sine, cosine) = sin_cos(self.way(mirror, aim));
            let [re, im] = [mirror.ray[0] * cosine - mirror.ray[1] * sine, mirror.ray[0] * sine + mirror.ray[1] * cosine];
            let [re, im] = if mirror.is_longest { [im, -re] } else { [re, im] };
            sum[0] += re;
            sum[1] += im;
        }
        self.mirrors = mirrors;
        let ratio = (sum[0] * sum[0] + sum[1] * sum[1]).sqrt() / aim.direct.max(1e-9);
        // no null is deeper on a real ground, nor does a beam that looks away gain more than this
        amplitude_db(ratio).clamp(-40.0, 40.0)
    }

    /// Reads the tilts of `Walk::weigh`: the way by the ground is the shortest or the longest around wherever their sign changes. A
    /// shortest and a longest that differ by less than half a turn of the wave are one bump, too small to mirror as a whole: the smaller,
    /// the less both count.
    fn find_mirrors<F: Fn(f64) -> f64>(&mut self, aim: &Aim<F>, mirrors: &mut Vec<Mirror>) {
        let mut edges = std::mem::take(&mut self.edges);
        edges.clear();
        let mut keep = |spot: Spot| {
            let mirror = self.mirror(spot, aim.height_m);
            edges.push(Edge { turns: self.way(&mirror, aim), mirror, weight: 1.0 });
        };
        // next to the antenna the ray goes down more steeply than any ground
        let (mut is_rising, mut previous) = (false, f32::NEG_INFINITY);
        for (block, tilts) in self.tilts[1..].chunks(LANES).enumerate() {
            let before = std::mem::replace(&mut previous, tilts[tilts.len() - 1]);
            if tilts.iter().fold(true, |same, &tilt| same & ((tilt > 0.0) == is_rising)) {
                continue;
            }
            for (lane, &tilt) in tilts.iter().enumerate() {
                if (tilt > 0.0) != is_rising {
                    let step = block * LANES + lane;
                    let start = f64::from(if lane == 0 { before } else { tilts[lane - 1] });
                    let part = start / (start - f64::from(tilt));
                    keep(if step == 0 { Spot::First } else { Spot::Within { step, part, is_longest: is_rising } });
                    is_rising = !is_rising;
                }
            }
        }
        // and next to the place it goes up more steeply than any
        if !is_rising {
            keep(if self.last == 0 { Spot::First } else { Spot::Last });
        }

        // Of four in a row, when the middle two are the closest to each other they are a pair, and the outer two become neighbours. The way
        // is endless at both ends, hence one shortest is left in the end, which counts in full.
        let open = &mut self.open;
        open.clear();
        for index in 0..=edges.len() {
            while let &[.., first, second] = &open[..] {
                let before = if open.len() > 2 { turns(&edges, open[open.len() - 3]) } else { f64::INFINITY };
                let step = (turns(&edges, second) - turns(&edges, first)).abs();
                if step > (turns(&edges, first) - before).abs() || step > (turns(&edges, index) - turns(&edges, second)).abs() {
                    break;
                }
                let weight = smooth_step(step, 0.0, PI);
                (edges[first].weight, edges[second].weight) = (weight, weight);
                open.truncate(open.len() - 2);
            }
            open.push(index);
        }
        for edge in edges.drain(..) {
            if edge.weight >= FAINTEST_MIRROR {
                mirrors.extend(self.lit(edge.mirror, edge.weight, aim));
            }
        }
        self.edges = edges;
    }

    /// How much longer than the direct way the one by a mirror is, in radians of the wave.
    fn way<F>(&self, mirror: &Mirror, aim: &Aim<F>) -> f64 {
        let longer_m = 2.0 * mirror.grazing * mirror.grazing * mirror.walked_m * (self.distance_m - mirror.walked_m) / self.distance_m * aim.cosine;
        TAU / aim.wave.length_m * longer_m
    }

    fn mirror(&self, spot: Spot, height_m: f64) -> Mirror {
        let flat = |step: usize| f64::from(self.flat[step]);
        let (walked_m, flat_m) = match spot {
            Spot::Within { step, mut part, .. } => {
                // close to the antenna the ray that comes turns fast from one step to the next: a straight line between two tilts is not
                // enough
                if step < 8 {
                    let slopes = [self.slope_at(step), self.slope_at(step + 1)];
                    let tilt = |part: f64| {
                        let (walked_m, flat_m) = ((step as f64 + part) * self.step_m, flat(step) + part * (flat(step + 1) - flat(step)));
                        let rays = (flat_m - self.antenna_m) / walked_m + (height_m - flat_m) / (self.distance_m - walked_m);
                        rays - 2.0 * (slopes[0] + (slopes[1] - slopes[0]) * part)
                    };
                    let (start, end, middle) = (tilt(0.0), tilt(1.0), tilt(part));
                    let other = if (middle > 0.0) == (start > 0.0) { (1.0, end) } else { (0.0, start) };
                    if middle != other.1 {
                        part += (other.0 - part) * middle / (middle - other.1);
                    }
                }
                ((step as f64 + part) * self.step_m, flat(step) + part * (flat(step + 1) - flat(step)))
            }
            Spot::First => {
                let length_m = self.step_m.min(self.distance_m);
                let rise = (flat(1) - flat(0)) / length_m;
                let next = if self.last == 0 { rise } else { self.slope_at(1) };
                let mut walked_m = 0.5 * length_m;
                for _ in 0..4 {
                    let leaves = (height_m - flat(0) - rise * walked_m) / (self.distance_m - walked_m);
                    let steepness = leaves - 2.0 * (rise + (next - rise) * walked_m / length_m) + rise;
                    walked_m = within(self.antenna_m - flat(0), steepness, length_m);
                }
                (walked_m, flat(0) + rise * walked_m)
            }
            Spot::Last => {
                let (place_m, length_m) = (flat(self.last + 1), self.distance_m - self.last as f64 * self.step_m);
                let rise = (place_m - flat(self.last)) / length_m;
                let before = self.slope_at(self.last);
                let mut rest_m = 0.5 * length_m;
                for _ in 0..4 {
                    let comes = (place_m - rise * rest_m - self.antenna_m) / (self.distance_m - rest_m);
                    let steepness = 2.0 * (rise + (before - rise) * rest_m / length_m) - comes - rise;
                    rest_m = within(height_m - place_m, steepness, length_m);
                }
                (self.distance_m - rest_m, place_m - rise * rest_m)
            }
        };
        let slopes = [(flat_m - self.antenna_m) / walked_m, (height_m - flat_m) / (self.distance_m - walked_m)];
        let is_longest = matches!(spot, Spot::Within { is_longest: true, .. });
        Mirror { walked_m, flat_m, slopes, grazing: (0.5 * (slopes[1] - slopes[0])).max(0.0), is_longest, ray: [0.0; 2] }
    }

    /// The mirror with the strength of its ray, unless it is too weak to count.
    fn lit<F: Fn(f64) -> f64>(&self, mut mirror: Mirror, weight: f64, aim: &Aim<F>) -> Option<Mirror> {
        let index = ((mirror.walked_m / self.step_m) as usize).min(self.last);
        let part = mirror.walked_m / self.step_m - index as f64;
        let mix = |start: f64, end: f64| start + (end - start) * part;
        let ((start_relief_m, start_bend), (end_relief_m, end_bend)) = (self.shape(index), self.shape(index + 1));
        // a hollow gathers the wave, the curve of the Earth spreads it: how fast the tilt changes there, against a flat ground
        let flat_change = mirror.grazing * (1.0 / mirror.walked_m + 1.0 / (self.distance_m - mirror.walked_m));
        let change = (flat_change - 2.0 * (mix(start_bend, end_bend) - 2.0 / TWICE_BENT_RADIUS_M)).abs();
        let spread = (flat_change / change.max(1e-12)).min(2.0).sqrt();
        let size = weight * spread * amplitude((aim.pattern_db)(elevation_deg(mirror.slopes[0])));
        if size < FAINTEST_MIRROR {
            return None;
        }
        let ground_m = mix(f64::from(self.ground[index]), f64::from(self.ground[index + 1]));
        let sine = mirror.grazing / (1.0 + mirror.grazing * mirror.grazing).sqrt();
        mirror.ray = coefficient(ground_m, mix(start_relief_m, end_relief_m), sine, aim.wave).map(|part| part * size);
        (mirror.strength_squared() >= FAINTEST_MIRROR * FAINTEST_MIRROR).then_some(mirror)
    }

    /// Of the ground around one step, the curve of the Earth included.
    fn slope_at(&self, step: usize) -> f64 {
        let across_m = if step == self.last { self.distance_m - (step - 1) as f64 * self.step_m } else { 2.0 * self.step_m };
        (f64::from(self.flat[step + 1]) - f64::from(self.flat[step - 1])) / across_m
    }

    /// Relief from one step to the next, and how much the slope changes in a metre, around one step.
    fn shape(&self, step: usize) -> (f64, f64) {
        let ground = |step: usize| f64::from(self.ground[step]);
        if step == 0 || step > self.last {
            let edge = step.min(self.last);
            return (ground(edge + 1) - ground(edge), 0.0);
        }
        let (before, here, after) = (ground(step - 1), ground(step), ground(step + 1));
        (0.5 * (after - before), (after - 2.0 * here + before) / (self.step_m * self.step_m))
    }

    /// Takes away the part of each mirrored ray that other ground stops, on either side. The mirrors come in order of distance.
    fn dim_hidden(&self, mirrors: &mut [Mirror], height_m: f64, wave: Wave) {
        let (from_m, to_m, distance_m, step_m) = (self.antenna_m as f32, height_m as f32, self.distance_m as f32, self.step_m as f32);
        let from = |ground_m: f32, step: f32| (ground_m - from_m) / (step * step_m);
        let back = |ground_m: f32, step: f32| (ground_m - to_m) / (distance_m - step * step_m);
        let after = |mirror: &Mirror| ((mirror.walked_m / self.step_m) as usize).min(self.last) + 1;

        // the steepest ground so far tells at once that most mirrors are in full view, and that most others are not at all
        let mut skyline = Skyline::default();
        let mut done = 1;
        for mirror in mirrors.iter_mut() {
            let next = after(mirror);
            skyline.pass(&self.flat, done..next, from);
            done = done.max(next);
            if f64::from(skyline.slope) > mirror.slopes[0] {
                let step = skyline.step(&self.flat, from);
                mirror.dim(self.open(1..next, step, (0.0, self.antenna_m), (mirror.walked_m, mirror.flat_m), wave));
            }
        }
        let mut skyline = Skyline::default();
        let mut done = self.last + 1;
        for mirror in mirrors.iter_mut().rev() {
            let next = after(mirror);
            skyline.pass(&self.flat, next..done, back);
            done = done.min(next);
            if f64::from(skyline.slope) > -mirror.slopes[1] {
                let step = skyline.step(&self.flat, back);
                mirror.dim(self.open(next..self.last + 1, step, (mirror.walked_m, mirror.flat_m), (self.distance_m, height_m), wave));
            }
        }
    }

    /// How much of a ray passes over the ground between two points, from 0 to 1; `steepest` is one step that stands in the way.
    fn open(&self, steps: std::ops::Range<usize>, steepest: usize, from: (f64, f64), to: (f64, f64), wave: Wave) -> f64 {
        const CLOSED: f64 = 0.8;
        if self.between(steepest..steepest + 1, from, to, wave) >= CLOSED {
            return 0.0;
        }
        1.0 - smooth_step(self.between(steps, from, to, wave), 0.0, CLOSED)
    }
}

/// The steepest ground met so far, as seen from one end.
struct Skyline {
    slope: f32,
    /// Where it stands, to one stretch, then to one step once that was asked.
    steps: std::ops::Range<usize>,
}

impl Default for Skyline {
    fn default() -> Skyline {
        Skyline { slope: f32::NEG_INFINITY, steps: 0..0 }
    }
}

impl Skyline {
    fn pass(&mut self, flat: &[f32], steps: std::ops::Range<usize>, slope: impl Fn(f32, f32) -> f32) {
        if !steps.is_empty() {
            let steepest = largest(&flat[steps.clone()], steps.start, slope);
            if steepest > self.slope {
                (self.slope, self.steps) = (steepest, steps);
            }
        }
    }

    fn step(&mut self, flat: &[f32], slope: impl Fn(f32, f32) -> f32) -> usize {
        let step = self.steps.clone().find(|&step| slope(flat[step], step as f32) >= self.slope).unwrap_or(self.steps.start);
        self.steps = step..step + 1;
        step
    }
}

impl Mirror {
    fn strength_squared(&self) -> f64 {
        self.ray[0] * self.ray[0] + self.ray[1] * self.ray[1]
    }

    fn dim(&mut self, kept: f64) {
        self.ray = self.ray.map(|part| part * kept);
    }
}

/// How much longer than the direct way the one by an edge is; endless beyond the last one.
fn turns(edges: &[Edge], index: usize) -> f64 {
    edges.get(index).map_or(f64::INFINITY, |edge| edge.turns)
}

/// Where a ray of that steepness comes down from that height, inside a step.
fn within(height_m: f64, steepness: f64, length_m: f64) -> f64 {
    if steepness > 0.0 { (height_m / steepness).clamp(0.001 * length_m, 0.999 * length_m) } else { 0.999 * length_m }
}

/// How the ground sends the wave back: Fresnel's coefficient, less what its roughness scatters (Miller and Brown).
pub(super) fn coefficient(ground_m: f64, relief_m: f64, sine: f64, wave: Wave) -> [f64; 2] {
    let land = ((ground_m.max(0.0) + relief_m.abs()) / SHORE_M).min(1.0);
    let roughness_m = SEA_ROUGHNESS_M + land * (SOIL_ROUGHNESS_M - SEA_ROUGHNESS_M) + RELIEF_ROUGHNESS * relief_m.abs();
    let phase = TAU / wave.length_m * roughness_m * sine;
    let kept = scaled_bessel_i0(2.0 * phase * phase);
    // permittivity, and conductivity in S/m, of sea water and of moist soil: assumed, 70 and 5, 15 and 0.01
    let permittivity = 70.0 + land * (15.0 - 70.0);
    let loss = 60.0 * wave.length_m * (5.0 + land * (0.01 - 5.0));
    // √(ε - cos²)
    let real = permittivity - 1.0 + sine * sine;
    let size = (real * real + loss * loss).sqrt();
    let root = [((size + real) * 0.5).sqrt(), ((size - real) * 0.5).max(0.0).sqrt()];
    let first = match wave.polarisation {
        Polarisation::Horizontal => [sine, 0.0],
        Polarisation::Vertical => [permittivity * sine, loss * sine],
    };
    let (top, bottom) = ([first[0] - root[0], first[1] - root[1]], [first[0] + root[0], first[1] + root[1]]);
    let scale = kept / (bottom[0] * bottom[0] + bottom[1] * bottom[1]);
    [(top[0] * bottom[0] + top[1] * bottom[1]) * scale, (top[1] * bottom[0] - top[0] * bottom[1]) * scale]
}
