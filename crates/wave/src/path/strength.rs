//! Strength of the wave at one place, from one walk over the ground. Clear of the ground: the direct ray and those the ground mirrors, each
//! with its own gain. Near the ground or behind it: diffraction, after ITU-R P.526-16. The weights that join the two were set against the
//! wave equation, over the Caucasus and the sample; over seven other places it keeps within 2 dB of it half of the time, 3 dB in the
//! shadow.

use super::elementary::{amplitude, elevation_deg, exp, log10, power, smooth_step};
use super::mirrors::Aim;
use super::walk::Walk;
use crate::radar::Polarisation;
use std::f64::consts::PI;

/// Nothing is said weaker than this against empty space: no radar sees there, and no formula holds.
pub const FLOOR_DB: f64 = -50.0;
/// Clearance under which diffraction begins, in Fresnel's parameter: the ground raised by its first zone over √π touches the ray, √(2/π).
const GRAZING: f64 = -0.797_884_560_802_865;
/// Difference of Fresnel's parameter under which two edges share the first place.
const NEARLY_AS_BAD: f64 = 0.4;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wave {
    pub length_m: f64,
    pub polarisation: Polarisation,
}

/// One way, in decibels against the strength at the same distance in empty space, in the axis of the beam. An echo loses twice that.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Path {
    /// All that follows together, never under `FLOOR_DB` for the ground's part.
    pub strength_db: f64,
    /// Gain of the antenna towards the ray that leaves for that place, over the ridge if there is one.
    pub pattern_db: f64,
    /// Lost in the shadow of the ground or close to it, zero or less.
    pub shadow_db: f64,
    /// What the rays mirrored by the ground add or take away.
    pub mirror_db: f64,
    /// Between the ray and the ground where it comes closest, in radii of the first Fresnel zone there. Negative behind a ridge.
    pub clearance: f64,
}

impl Path {
    /// Between two lobes: the mirrored ray takes away half of the strength or more, and a small climb would give it back.
    pub fn is_in_null(&self) -> bool {
        self.mirror_db < -6.0
    }

    pub fn is_hidden(&self) -> bool {
        self.clearance < 0.0
    }
}

/// The numbers of one ray, in single precision for the loops.
#[derive(Clone, Copy)]
pub(super) struct Ray {
    pub from_m: f32,
    pub slope: f32,
    pub distance_m: f32,
    pub step_m: f32,
}

impl Ray {
    /// Height over the ray times itself, over the product of the distances to both ends: Fresnel's parameter squared, but for a constant.
    #[inline(always)]
    fn intrusion(self, height_m: f32, step: f32) -> f32 {
        let walked_m = step * self.step_m;
        let over_m = height_m - self.from_m - self.slope * walked_m;
        // in the same order as `Walk::weigh`, which looks for the step that gave the largest
        over_m / (walked_m * (self.distance_m - walked_m)) * over_m.abs()
    }
}

pub(super) const LANES: usize = 8;

/// Largest value of `of(height, step)` over heights of which the first stands at step `start`.
#[inline(always)]
pub(super) fn largest(heights: &[f32], start: usize, of: impl Fn(f32, f32) -> f32) -> f32 {
    let larger = |a: f32, b: f32| if b > a { b } else { a };
    let mut best = [f32::NEG_INFINITY; LANES];
    let mut steps: [f32; LANES] = std::array::from_fn(|lane| (start + lane) as f32);
    let (blocks, rest) = heights.as_chunks::<LANES>();
    for block in blocks {
        for lane in 0..LANES {
            best[lane] = larger(best[lane], of(block[lane], steps[lane]));
            steps[lane] += LANES as f32;
        }
    }
    let all = best.iter().fold(f32::NEG_INFINITY, |a, &b| larger(a, b));
    rest.iter().zip(steps).fold(all, |all, (&height, step)| larger(all, of(height, step)))
}

/// Calls `found` for each step, the first of the heights being step 1, where `of` is a local maximum of at least `floor`.
#[inline(always)]
fn tops(heights: &[f32], of: impl Fn(f32, f32) -> f32, floor: f32, mut found: impl FnMut(usize, f32)) {
    for (block, chunk) in heights.chunks(LANES).enumerate() {
        let start = block * LANES;
        let value = |index: usize| of(heights[index], (index + 1) as f32);
        let mut values = [f32::NEG_INFINITY; LANES];
        if let Ok(chunk) = <&[f32; LANES]>::try_from(chunk) {
            let steps: [f32; LANES] = std::array::from_fn(|lane| (start + lane + 1) as i32 as f32);
            values = std::array::from_fn(|lane| of(chunk[lane], steps[lane]));
        } else {
            (0..chunk.len()).for_each(|lane| values[lane] = value(start + lane));
        }
        if !values.iter().fold(false, |any, &value| any | (value >= floor)) {
            continue;
        }
        for lane in 0..chunk.len() {
            let (index, here) = (start + lane, values[lane]);
            if here >= floor && (index == 0 || here >= value(index - 1)) && (index + 1 == heights.len() || here > value(index + 1)) {
                found(index + 1, here);
            }
        }
    }
}

/// A mean by weights.
#[derive(Default)]
struct Mean {
    sum: f64,
    weight: f64,
}

impl Mean {
    fn add(&mut self, weight: f64, value: f64) {
        self.sum += weight * value;
        self.weight += weight;
    }

    fn value(&self) -> Option<f64> {
        (self.weight > 0.0).then(|| self.sum / self.weight)
    }
}

impl Walk {
    /// `altitude_m` above the sea; `pattern_db` gives the gain towards an elevation in degrees, from the axis of the beam.
    pub fn strength(&mut self, altitude_m: f64, wave: Wave, pattern_db: impl Fn(f64) -> f64) -> Path {
        let distance_m = self.distance_m;
        // a place under the ground is taken on it
        let height_m = altitude_m.max(self.place_ground_m + 0.5) - crate::drop_m(distance_m);
        let slope = (height_m - self.antenna_m) / distance_m;
        let cosine = 1.0 / (1.0 + slope * slope).sqrt();
        // heights are measured across the ray and distances along it
        let scale = 2.0 * distance_m / wave.length_m * cosine * cosine * cosine;
        let ray = Ray { from_m: self.antenna_m as f32, slope: slope as f32, distance_m: distance_m as f32, step_m: self.step_m as f32 };
        let worst = self.weigh(ray);
        let nu = fresnel(f64::from(worst), scale);
        let clearance = -nu * std::f64::consts::FRAC_1_SQRT_2;

        let direct_db = pattern_db(elevation_deg(slope));
        if nu > 0.0 {
            let (steepest, shadow_db) = self.shadow(height_m, slope, nu, scale, wave);
            let pattern_db = pattern_db(elevation_deg(steepest));
            return Path { strength_db: pattern_db + shadow_db, pattern_db, shadow_db, mirror_db: 0.0, clearance };
        }
        let shadow_db = if nu > GRAZING { self.shadow(height_m, slope, nu, scale, wave).1 } else { 0.0 };
        // close to the ground the diffraction formulas already hold the mirrored ray
        let weight = smooth_step(-nu, 0.4, -GRAZING);
        let aim = Aim { height_m, cosine, wave, direct: amplitude(direct_db), pattern_db: &pattern_db };
        let mirror_db = if weight > 0.0 { weight * self.mirrors_db(&aim) } else { 0.0 };
        Path { strength_db: direct_db + shadow_db + mirror_db, pattern_db: direct_db, shadow_db, mirror_db, clearance }
    }

    /// The largest intrusion of the ground on the ray. On the way, how far each step is from being a mirror: the slope of the ray that
    /// comes plus that of the one that leaves, less twice the slope of the ground.
    fn weigh(&mut self, ray: Ray) -> f32 {
        let last = self.last;
        let (per_step, curve) = (1.0 / ray.step_m, 4.0 * ray.step_m / crate::TWICE_BENT_RADIUS_M as f32);
        let of = |height_m: f32, relief_m: f32, step: f32| {
            let walked_m = step * ray.step_m;
            let rest_m = ray.distance_m - walked_m;
            let over_m = height_m - ray.from_m - ray.slope * walked_m;
            let part = over_m / (walked_m * rest_m);
            (part * over_m.abs(), part * (rest_m - walked_m) + 2.0 * ray.slope - relief_m * per_step + step * curve)
        };
        let larger = |a: f32, b: f32| if b > a { b } else { a };
        self.tilts.clear();
        self.tilts.resize(last + 1, 0.0);
        let mut worst = [f32::NEG_INFINITY; LANES];
        let mut start = 1;
        let blocks = self.tilts[1..].as_chunks_mut::<LANES>().0.iter_mut();
        let heights = self.flat[1..].as_chunks::<LANES>().0;
        let (before, after) = (self.ground.as_chunks::<LANES>().0, self.ground[2.min(last)..].as_chunks::<LANES>().0);
        // the last step is not a whole one: it is left to what follows
        for (((tilts, heights), before), after) in blocks.zip(heights).zip(before).zip(after) {
            if start + LANES > last {
                break;
            }
            let steps: [f32; LANES] = std::array::from_fn(|lane| (start + lane) as i32 as f32);
            // one operation at a time over the lanes: written together, the compiler does not see that they are the same for all
            let walked_m = steps.map(|step| step * ray.step_m);
            let rest_m = walked_m.map(|walked_m| ray.distance_m - walked_m);
            let over_m: [f32; LANES] = std::array::from_fn(|lane| heights[lane] - ray.from_m - ray.slope * walked_m[lane]);
            let part: [f32; LANES] = std::array::from_fn(|lane| over_m[lane] / (walked_m[lane] * rest_m[lane]));
            for lane in 0..LANES {
                worst[lane] = larger(worst[lane], part[lane] * over_m[lane].abs());
            }
            let rays: [f32; LANES] = std::array::from_fn(|lane| part[lane] * (rest_m[lane] - walked_m[lane]) + 2.0 * ray.slope);
            *tilts = std::array::from_fn(|lane| rays[lane] - (after[lane] - before[lane]) * per_step + steps[lane] * curve);
            start += LANES;
        }
        let mut all = worst.iter().fold(f32::NEG_INFINITY, |a, &b| larger(a, b));
        for step in start..last + 1 {
            let across = if step == last { ray.distance_m - (step - 1) as f32 * ray.step_m } else { 2.0 * ray.step_m };
            let relief_m = (self.ground[step + 1] - self.ground[step - 1]) * (2.0 * ray.step_m / across);
            let (intrusion, tilt) = of(self.flat[step], relief_m, step as f32);
            all = larger(all, intrusion);
            self.tilts[step] = tilt;
        }
        all
    }

    /// Fresnel's parameter of the worst ground strictly between two points of the walk, given by distance and flattened height.
    pub(super) fn between(&self, steps: std::ops::Range<usize>, from: (f64, f64), to: (f64, f64), wave: Wave) -> f64 {
        if steps.is_empty() {
            return f64::NEG_INFINITY;
        }
        let length_m = to.0 - from.0;
        let slope = ((to.1 - from.1) / length_m) as f32;
        let (start_m, end_m, base_m, step_m) = (from.0 as f32, to.0 as f32, from.1 as f32, self.step_m as f32);
        let worst = largest(&self.flat[steps.clone()], steps.start, |height_m, step| {
            let walked_m = step * step_m;
            let over_m = height_m - base_m - slope * (walked_m - start_m);
            over_m * over_m.abs() / ((walked_m - start_m) * (end_m - walked_m))
        });
        fresnel(f64::from(worst), 2.0 * length_m / wave.length_m)
    }
}

/// The straight way between an edge and one end of the path. Within four steps of the edge the ground is more and more the same top: what
/// stands there is lowered, until it takes nothing more away.
#[derive(Clone, Copy)]
struct Leg {
    start_m: f32,
    end_m: f32,
    base_m: f32,
    slope: f32,
    edge_step: f32,
    step_m: f32,
    length_m: f64,
    wave_m: f64,
}

impl Leg {
    /// From one point to another, given by distance and flattened height; `edge` is the step of one of them.
    fn new(from: (f64, f64), to: (f64, f64), edge: usize, step_m: f64, wave: Wave) -> Leg {
        let length_m = to.0 - from.0;
        Leg {
            start_m: from.0 as f32,
            end_m: to.0 as f32,
            base_m: from.1 as f32,
            slope: ((to.1 - from.1) / length_m) as f32,
            edge_step: edge as f32,
            step_m: step_m as f32,
            length_m,
            wave_m: wave.length_m,
        }
    }

    /// Height of the ground over the leg, and distances to both ends.
    #[inline(always)]
    fn over(self, height_m: f32, step: f32, lowered: f32) -> (f32, f32, f32) {
        let walked_m = step * self.step_m;
        let (past_m, rest_m) = (walked_m - self.start_m, self.end_m - walked_m);
        let apart = ((step - self.edge_step).abs() - 1.0) * (1.0 / 3.0);
        let near = if apart < 1.0 { 1.0 - apart } else { 0.0 };
        (height_m - self.base_m - self.slope * past_m - lowered * near * (past_m * rest_m).sqrt(), past_m, rest_m)
    }

    fn lowered(self) -> f32 {
        0.78 * (0.5 * self.wave_m / self.length_m).sqrt() as f32
    }

    /// Fresnel's parameter of the worst ground, the first of the heights standing at step `start`.
    fn fresnel(self, ground: &[f32], start: usize) -> f64 {
        let lowered = self.lowered();
        let worst = largest(ground, start, |height_m, step| {
            let (over_m, past_m, rest_m) = self.over(height_m, step, lowered);
            over_m * over_m.abs() / (past_m * rest_m)
        });
        fresnel(f64::from(worst), 2.0 * self.length_m / self.wave_m)
    }

    /// Equation 67 over the leg, as `Walk::plane_loss_db` over the whole.
    fn plain_loss_db(self, ground: &[f32], start: usize) -> f64 {
        let (lowered, raise) = (self.lowered(), (self.wave_m / (PI * self.length_m)).sqrt() as f32);
        let over = |height_m: f32, step: f32| {
            let (over_m, past_m, rest_m) = self.over(height_m, step, lowered);
            (over_m + raise * (past_m * rest_m).sqrt(), past_m, rest_m)
        };
        let from_start = largest(ground, start, |height_m, step| { let (over_m, past_m, _) = over(height_m, step); over_m / past_m });
        let from_end = largest(ground, start, |height_m, step| { let (over_m, _, rest_m) = over(height_m, step); over_m / rest_m });
        plane_earth_db(f64::from(from_start).max(0.0) * f64::from(from_end).max(0.0), self.length_m, self.wave_m)
    }
}

/// P.526-16, equation 67, from the product of the two angles by which the raised ground stands over the ray.
fn plane_earth_db(angles: f64, distance_m: f64, length_m: f64) -> f64 {
    let q = PI * angles * distance_m / length_m;
    -40.0 * log10((q + 1.0).sqrt() - q.sqrt())
}

/// Fresnel's parameter from what `Ray::intrusion` gives.
#[inline]
fn fresnel(intrusion: f64, scale: f64) -> f64 {
    let size = (intrusion.abs() * scale).sqrt();
    if intrusion < 0.0 { -size } else { size }
}

/// What `fresnel` turns into that parameter.
fn fresnel_inverse(nu: f64, scale: f64) -> f64 {
    nu * nu.abs() / scale
}

/// Loss over a sharp edge, P.526-16 equation 31.
pub(super) fn knife_loss_db(nu: f64) -> f64 {
    if nu <= -0.78 {
        return 0.0;
    }
    let shifted = nu - 0.1;
    (6.9 + 20.0 * log10((shifted * shifted + 1.0).sqrt() + shifted)).max(0.0)
}

/// Gain over a sphere beyond its horizon, first term of the residue series, P.526-16 equations 13 to 18 (β = 1).
fn sphere_gain_db(length_m: f64, radius_m: f64, distance_m: f64, heights_m: [f64; 2]) -> f64 {
    let cube_root = |x: f64| power(x, 1.0 / 3.0);
    let x = cube_root(PI / (length_m * radius_m * radius_m)) * distance_m;
    let per_metre = 2.0 * cube_root(PI * PI / (length_m * length_m * radius_m));
    let height_gain_db = |height_m: f64| {
        let b = (per_metre * height_m).max(1e-3);
        if b > 2.0 { 17.6 * (b - 1.1).sqrt() - 5.0 * log10(b - 1.1) - 8.0 } else { 20.0 * log10(b + 0.1 * b * b * b) }
    };
    let distance_gain_db = if x >= 1.6 { 11.0 + 10.0 * log10(x) - 17.6 * x } else { -20.0 * log10(x) - 5.6488 * power(x, 1.425) };
    distance_gain_db + height_gain_db(heights_m[0]) + height_gain_db(heights_m[1])
}

impl Walk {
    /// Slope of the ray that leaves the antenna, and the strength behind the ground or just above it, zero or less.
    fn shadow(&self, height_m: f64, slope: f64, nu: f64, scale: f64, wave: Wave) -> (f64, f64) {
        let (distance_m, step_m) = (self.distance_m, self.step_m);
        let ray = Ray { from_m: self.antenna_m as f32, slope: slope as f32, distance_m: distance_m as f32, step_m: step_m as f32 };
        let ground = &self.flat[1..=self.last];
        let slope_from = |height_m: f32, step: f32| (height_m - ray.from_m) / (step * ray.step_m);
        let steepest_from = largest(ground, 1, slope_from);
        let steepest = f64::from(steepest_from);
        if knife_loss_db(nu) > -FLOOR_DB {
            return (steepest, FLOOR_DB);
        }

        // Deygout: the worst edge, then the worst on each side of it. Every edge nearly as bad takes its turn as the worst, so that the
        // climb from one to the next has no step
        let intrusion = |height_m: f32, step: f32| ray.intrusion(height_m, step);
        let (mut edges, mut plains) = (Mean::default(), Mean::default());
        tops(ground, intrusion, fresnel_inverse(nu - NEARLY_AS_BAD, scale) as f32, |step, intrusion| {
            let nu_there = fresnel(f64::from(intrusion), scale);
            let share = (1.0 - (nu - nu_there) / NEARLY_AS_BAD).clamp(0.0, 1.0);
            if share > 0.0 {
                let (loss_db, plain_db) = self.three_edges(step, nu_there, height_m, wave);
                edges.add(share * share, loss_db);
                plains.add(share * share, plain_db);
            }
        });
        let edges_db = edges.value().unwrap_or(knife_loss_db(nu));
        // where even less than what is computed below reaches the floor
        if nu > 1.0 && 0.8 * edges_db + 0.2 * knife_loss_db(nu) > -FLOOR_DB {
            return (steepest, FLOOR_DB);
        }
        let near_db = if nu < 1.0 { 0.5 * (self.plane_loss_db(ray, height_m, slope, wave) + edges_db) } else { 0.0 };
        if nu <= 0.0 {
            return (slope, (-near_db).max(FLOOR_DB));
        }

        // Bullington's triangle over the horizons of both ends
        let to_m = height_m as f32;
        let slope_back = |height_m: f32, step: f32| (height_m - to_m) / (ray.distance_m - step * ray.step_m);
        let steepest_back = f64::from(largest(ground, 1, slope_back));
        let bend = steepest + steepest_back;
        let crossing_m = ((height_m - self.antenna_m + steepest_back * distance_m) / bend).clamp(1.0, distance_m - 1.0);
        let over_m = (steepest - slope) * crossing_m;
        let nu = fresnel(over_m * over_m / (crossing_m * (distance_m - crossing_m)), scale);
        let knife_db = knife_loss_db(nu);
        let bullington_db = knife_db + (1.0 - exp(-knife_db / 6.0)) * (10.0 + 0.02e-3 * distance_m);
        let far_db = 0.8 * edges_db + 0.2 * bullington_db + plains.value().unwrap_or(0.0);
        let depth = smooth_step(nu, 0.0, 1.0);
        let ridges_db = depth * far_db + (1.0 - depth) * near_db;

        // several ridges can be the horizon of the place but for a hair: each counts, so that the climb from one to the next has no step
        let mut first_m = 0.0;
        tops(ground, slope_from, steepest_from, |step, _| if first_m == 0.0 { first_m = (step as f64 + self.peak(step, slope_from)) * step_m });
        let hair = |rest_m: f64| 0.3 * (wave.length_m / (rest_m + 2000.0)).sqrt();
        let mut loss = Mean::default();
        tops(ground, slope_back, (steepest_back - hair(0.0)) as f32, |step, slope| {
            let share = 1.0 - (steepest_back - f64::from(slope)) / hair(distance_m - step as f64 * step_m);
            if share > 0.0 && step as f64 * step_m > first_m - 0.75 * step_m {
                let final_m = (step as f64 + self.peak(step, slope_back)) * step_m;
                let (roundness, sphere_db) = self.sphere([first_m, final_m], bend, wave);
                loss.add(share * share, roundness * sphere_db.max(edges_db) + (1.0 - roundness) * ridges_db);
            }
        });
        (steepest, (-loss.value().unwrap_or(ridges_db)).max(FLOOR_DB))
    }

    /// Loss close to the ground, taken as a plane: equation 67, whose ground is raised by the first Fresnel radius over √π.
    fn plane_loss_db(&self, ray: Ray, height_m: f64, slope: f64, wave: Wave) -> f64 {
        let ground = &self.flat[1..=self.last];
        let raise = (wave.length_m / (PI * self.distance_m)) as f32;
        let to_m = height_m as f32;
        let raised = |height_m: f32, walked_m: f32| height_m + (raise * walked_m * (ray.distance_m - walked_m)).sqrt();
        let from = largest(ground, 1, |height_m, step| (raised(height_m, step * ray.step_m) - ray.from_m) / (step * ray.step_m));
        let back = largest(ground, 1, |height_m, step| (raised(height_m, step * ray.step_m) - to_m) / (ray.distance_m - step * ray.step_m));
        let bends = (f64::from(from) - slope).max(0.0) * (f64::from(back) + slope).max(0.0);
        plane_earth_db(bends, self.distance_m, wave.length_m)
    }

    /// Loss over the edge at one step, whose parameter is `nu`, and over the worst on each side of it. Then what a long plain takes away before
    /// the wave reaches that edge, on the side of the antenna, which is the low one.
    fn three_edges(&self, at: usize, nu: f64, height_m: f64, wave: Wave) -> (f64, f64) {
        let main_db = knife_loss_db(nu);
        let top = (at as f64 * self.step_m, f64::from(self.flat[at]));
        let come = Leg::new((0.0, self.antenna_m), top, at, self.step_m, wave);
        let leave = Leg::new(top, (self.distance_m, height_m), at, self.step_m, wave);
        let (before, after) = (come.fresnel(&self.flat[1..at], 1), leave.fresnel(&self.flat[at + 1..=self.last], at + 1));
        let counts = 1.0 - exp(-main_db / 6.0);
        // an edge at the height of the ray takes 6 dB, and is already in the first loss
        let plain_db = if (GRAZING..1.0).contains(&before) {
            (1.0 - smooth_step(before, 0.0, 1.0)) * (come.plain_loss_db(&self.flat[1..at], 1) - knife_loss_db(before) - 6.0).max(0.0)
        } else {
            0.0
        };
        (main_db + counts * (knife_loss_db(before) + knife_loss_db(after)), counts * plain_db)
    }

    /// Where the top of a parabola through three steps stands from the middle one, the highest: between -0.5 and 0.5.
    fn peak(&self, step: usize, of: impl Fn(f32, f32) -> f32) -> f64 {
        if step < 2 || step >= self.last {
            return 0.0;
        }
        let [before, here, after] = [step - 1, step, step + 1].map(|step| f64::from(of(self.flat[step], step as f32)));
        let bend = before - 2.0 * here + after;
        if bend < 0.0 { (0.5 * (before - after) / bend).clamp(-0.5, 0.5) } else { 0.0 }
    }

    /// Whether the ground follows an arc between two horizons, as the Earth itself or a rounded hill, from 0 to 1; and the loss over a
    /// sphere of that radius, which has the same horizons.
    fn sphere(&self, horizons_m: [f64; 2], bend: f64, wave: Wave) -> (f64, f64) {
        let length_m = horizons_m[1] - horizons_m[0];
        let is_long_enough = smooth_step(length_m / self.step_m, 1.0, 3.0);
        if is_long_enough == 0.0 {
            return (0.0, 0.0);
        }
        let radius_m = length_m / bend;
        let flat_at = |walked_m: f64| {
            let index = (walked_m / self.step_m) as usize;
            let (start, end) = (f64::from(self.flat[index]), f64::from(self.flat[index + 1]));
            start + (end - start) * (walked_m / self.step_m - index as f64)
        };
        let (start, end) = (flat_at(horizons_m[0]), flat_at(horizons_m[1]));
        let fullness = [0.25, 0.5, 0.75].iter().fold(f64::INFINITY, |least, part| {
            let arc_m = 0.5 * length_m * length_m * part * (1.0 - part) / radius_m;
            least.min((flat_at(horizons_m[0] + length_m * part) - start - (end - start) * part) / arc_m)
        });
        let roundness = is_long_enough * smooth_step(fullness, 0.3, 0.8);
        if roundness == 0.0 {
            return (0.0, 0.0);
        }
        let heights_m = [horizons_m[0], self.distance_m - horizons_m[1]].map(|far_m| far_m * far_m / (2.0 * radius_m));
        (roundness, -sphere_gain_db(wave.length_m, radius_m, self.distance_m, heights_m))
    }
}
