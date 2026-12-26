//! The wave equation itself, in one vertical plane, over the ground as it is: what the inspector draws, and what the direct method is
//! measured against. Never a detection: it is ten thousand times slower, and its last digits may differ from one machine to another.
//!
//! Wide-angle parabolic equation, solved step by step: between two steps the wave travels in empty space, angle by angle; at each one the
//! air bends it a little, and the ground cuts it. Heights are counted from the ground, and the sea is flattened: rays then bend upwards.

mod picture;
mod sine;

pub use picture::Picture;

use super::mirrors::coefficient;
use super::strength::Wave;
use super::walk::Grid;
use crate::TWICE_BENT_RADIUS_M;
use picture::Painter;
use sine::{Filter, Parts, length_of, transform};
use std::f64::consts::{PI, TAU};

/// Part of the height that swallows what goes up, so that nothing comes back from the top. The rough ground needs it too: without it the
/// recursion of `Equation::over_rough_ground` grows without end.
const SWALLOWING: f64 = 0.22;
/// Part of the angles kept whole. The rest is weakened, against those that the steps of the ground would send beyond the last.
const HELD: f64 = 0.8;
/// The shortest domain worth having.
const LEAST_HEIGHTS: usize = 256;

/// What is asked of the equation.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Scene {
    pub wave: Wave,
    /// Antenna above its ground.
    pub mast_m: f64,
    pub range_m: f64,
    /// Above the sea.
    pub ceiling_m: f64,
    /// Rays are followed up to that elevation, above the horizontal of the antenna and under it.
    pub highest_deg: f64,
    pub step_m: f64,
    pub surface: Surface,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    /// Sea or soil, with the roughness of the direct method.
    Real,
    /// Smooth and perfect, for the tests: exact solutions are known.
    Mirror,
}

impl Scene {
    /// Fast enough to be drawn while one waits. The steps are coarse for that: over real mountains, half of the places are 1 to 3 dB away
    /// from what steps of 60 m give, and one in ten 4 to 14 dB; over the sea, nothing changes.
    pub fn for_picture(wave: Wave, mast_m: f64, range_m: f64, ceiling_m: f64) -> Scene {
        let (highest_deg, steps) = if wave.length_m > 1.0 { (6.0, 800.0) } else { (2.0, 240.0) };
        Scene { wave, mast_m, range_m, ceiling_m, highest_deg, step_m: (range_m / steps).clamp(400.0, 1000.0), surface: Surface::Real }
    }
}

/// The equation for one antenna, ready to follow the wave in one direction after another. It owns all it needs, and can go to another
/// thread; to give up, stop calling `advance`.
#[derive(Clone, Debug)]
pub struct Equation {
    scene: Scene,
    height_step_m: f64,
    /// Of growing height: near the antenna the wave is still low.
    domains: Vec<Domain>,
    /// The wave as it leaves the antenna, and the first domain that holds it.
    source: Parts,
    first: usize,

    ground_m: Vec<f64>,
    cell_m: f64,
    domain: usize,
    step: usize,
    highest_ground_m: f64,
    field: Parts,
    /// The field as the rough ground wants it.
    leaning: Parts,
    painter: Painter,
}

#[derive(Clone, Debug)]
struct Domain {
    count: usize,
    filter: Filter,
    /// How the air turns each height in a step, and what the top swallows.
    air: Parts,
}

impl Domain {
    fn new(count: usize, height_step_m: f64, scene: &Scene) -> Domain {
        let wave_number = TAU / scene.wave.length_m;
        let height_m = count as f64 * height_step_m;
        let last_sine = scene.wave.length_m / (2.0 * height_step_m);
        let filter = Filter::new(count, |index| {
            let sine = PI * (index as f64 + 0.5) / height_m / wave_number;
            // k (cos θ - 1), written so that nothing is lost for small angles
            let phase = -scene.step_m * wave_number * sine * sine / (1.0 + (1.0 - sine * sine).max(0.0).sqrt());
            let beyond = ((sine / last_sine - 0.85) / 0.15).clamp(0.0, 1.0);
            let kept = 0.5 * (1.0 + (PI * beyond).cos());
            (kept * phase.cos(), kept * phase.sin())
        });
        let air = Parts::from((0..count).map(|index| {
            let above_m = index as f64 * height_step_m;
            let phase = wave_number * scene.step_m * above_m * 2.0 / TWICE_BENT_RADIUS_M;
            let depth = ((above_m / height_m - (1.0 - SWALLOWING)) / SWALLOWING).clamp(0.0, 1.0);
            let kept = (-0.006 * scene.step_m * (1.0 - (PI * depth).cos())).exp();
            (kept * phase.cos(), kept * phase.sin())
        }));
        Domain { count, filter, air }
    }
}

impl Equation {
    /// `pattern_db` gives the gain towards an elevation in degrees, from the axis of the beam. `columns` and `rows` are those of the
    /// picture.
    pub fn new(scene: Scene, columns: usize, rows: usize, pattern_db: impl Fn(f64) -> f64) -> Equation {
        // over the flattened sea a ray steepens as it climbs: its slope at a height is √(slope² + 2 height / radius)
        let steepest = (scene.highest_deg.to_radians().sin().powi(2) + 4.0 * scene.ceiling_m / TWICE_BENT_RADIUS_M).sqrt();
        let finest_m = scene.wave.length_m * HELD / (2.0 * steepest);
        let height_m = scene.ceiling_m / (1.0 - SWALLOWING);
        // few lengths are fast: a height step a little longer is worth going down to the one below
        let whole = length_of((0.95 * height_m / finest_m).ceil() as usize);
        let height_step_m = finest_m.max(height_m / whole as f64);
        let counts = [whole / 8, whole / 4, whole / 2, whole];
        let is_worth_it = |count: &usize| *count == whole || *count >= LEAST_HEIGHTS;
        let domains: Vec<Domain> = counts.into_iter().filter(is_worth_it).map(|count| Domain::new(count, height_step_m, &scene)).collect();
        let holds = |domain: &Domain| scene.mast_m + 60.0 * height_step_m < (1.0 - SWALLOWING) * domain.count as f64 * height_step_m;
        let first = domains.iter().position(holds).unwrap_or(domains.len() - 1);
        Equation {
            source: radiated(&scene, height_step_m, domains[first].count, &pattern_db),
            painter: Painter::new(columns, rows, &scene, &pattern_db),
            field: Parts::zeros(whole),
            leaning: Parts::zeros(whole),
            scene,
            height_step_m,
            domains,
            first,
            ground_m: Vec::new(),
            cell_m: 1.0,
            domain: first,
            step: 0,
            highest_ground_m: 0.0,
        }
    }

    /// Reads the ground in one direction, clockwise from north, and goes back to the antenna.
    pub fn start(&mut self, grid: &Grid, antenna: [f64; 2], bearing_deg: f64) {
        let (sine, cosine) = bearing_deg.to_radians().sin_cos();
        let steps = (self.scene.range_m / self.scene.step_m).ceil() as usize;
        self.ground_m.clear();
        self.ground_m.extend((0..=steps).map(|step| {
            let walked_m = step as f64 * self.scene.step_m;
            if grid.is_sea() { 0.0 } else { grid.height_m([antenna[0] + sine * walked_m, antenna[1] + cosine * walked_m]) }
        }));
        self.cell_m = grid.step_m();
        (self.domain, self.step, self.highest_ground_m) = (self.first, 0, self.ground_m[0]);
        let count = self.source.re.len();
        self.field.re[..count].copy_from_slice(&self.source.re);
        self.field.im[..count].copy_from_slice(&self.source.im);
        self.painter.start(self.ground_m[0] + self.scene.mast_m);
    }

    /// Follows the wave over at most that many steps; true once it has reached the end.
    pub fn advance(&mut self, steps: usize) -> bool {
        for _ in 0..steps {
            if self.step + 1 >= self.ground_m.len() {
                return true;
            }
            self.one_step();
            let (walked_m, ground_m) = (self.distance_m(), self.ground_m[self.step]);
            self.painter.paint(walked_m, ground_m, self.height_step_m, self.half_step_m(), &self.field, self.domains[self.domain].count);
        }
        self.step + 1 >= self.ground_m.len()
    }

    pub fn steps(&self) -> usize {
        self.ground_m.len().saturating_sub(1)
    }

    /// How far the wave has been followed.
    pub fn distance_m(&self) -> f64 {
        self.step as f64 * self.scene.step_m
    }

    /// Between two heights of the field.
    pub fn height_step_m(&self) -> f64 {
        self.height_step_m
    }

    /// Strength where the wave has come to, at that height above the ground there.
    pub fn strength_db(&self, above_ground_m: f64) -> f64 {
        let index = ((above_ground_m - self.half_step_m()) / self.height_step_m).round().max(0.0) as usize;
        let index = index.min(self.domains[self.domain].count - 1);
        let power = self.field.re[index] * self.field.re[index] + self.field.im[index] * self.field.im[index];
        10.0 * (f64::from(power) * self.scene.wave.length_m * self.distance_m()).max(1e-20).log10()
    }

    pub fn ground_m(&self) -> f64 {
        self.ground_m[self.step]
    }

    /// The picture as far as the wave has gone; the rest is at the floor.
    pub fn picture(&self) -> Picture {
        self.painter.picture(&self.scene)
    }

    /// Height of the first value of the field: the perfect mirror wants the ground half a step under it.
    fn half_step_m(&self) -> f64 {
        if self.scene.surface == Surface::Mirror { 0.5 * self.height_step_m } else { 0.0 }
    }

    fn one_step(&mut self) {
        self.step += 1;
        let walked_m = self.distance_m();
        let (from_m, to_m) = (self.ground_m[self.step - 1], self.ground_m[self.step]);
        self.highest_ground_m = self.highest_ground_m.max(from_m);
        self.grow(walked_m, from_m.min(to_m));

        let count = self.domains[self.domain].count;
        if self.scene.surface == Surface::Mirror {
            self.domains[self.domain].filter.apply(&mut self.field, count);
        } else {
            self.over_rough_ground(walked_m - 0.5 * self.scene.step_m, 0.5 * (from_m + to_m), (to_m - from_m) / self.scene.step_m);
        }

        let air = &self.domains[self.domain].air;
        let (re, im) = (&mut self.field.re[..count], &mut self.field.im[..count]);
        for ((re, im), (cosine, sine)) in re.iter_mut().zip(im).zip(air.re.iter().zip(&air.im)) {
            (*re, *im) = (*re * cosine - *im * sine, *re * sine + *im * cosine);
        }

        // heights are counted from the ground: where it rises it cuts the lowest, where it falls nothing is there yet
        let level = |ground_m: f64| (ground_m / self.height_step_m).round() as i64;
        let rise = level(to_m) - level(from_m);
        let by = (rise.unsigned_abs() as usize).min(count);
        for values in [&mut self.field.re[..count], &mut self.field.im[..count]] {
            if rise > 0 {
                values.copy_within(by.., 0);
                values[count - by..].fill(0.0);
            } else if rise < 0 {
                values.copy_within(..count - by, by);
                values[..by].fill(0.0);
            }
        }
    }

    /// Goes to a higher domain before the wave touches the top of this one.
    fn grow(&mut self, walked_m: f64, ground_m: f64) {
        let steepest = self.scene.wave.length_m / (2.0 * self.height_step_m);
        let antenna_m = self.ground_m[0] + self.scene.mast_m;
        let highest_m = antenna_m.max(self.highest_ground_m) - ground_m
            + walked_m * steepest * 1.02
            + walked_m * walked_m / TWICE_BENT_RADIUS_M
            + 40.0 * self.height_step_m;
        while self.domain + 1 < self.domains.len()
            && highest_m > (1.0 - SWALLOWING) * self.domains[self.domain].count as f64 * self.height_step_m
        {
            let (now, next) = (self.domains[self.domain].count, self.domains[self.domain + 1].count);
            self.field.re[now..next].fill(0.0);
            self.field.im[now..next].fill(0.0);
            self.domain += 1;
        }
    }

    /// A step over a ground that sends back less than a mirror. The sines apply to w = u' + a u, taken between two heights, where a is what
    /// makes the ground send back the right part at the angle the wave comes in; u is then found again from w by going down from the top.
    fn over_rough_ground(&mut self, walked_m: f64, ground_m: f64, slope: f64) {
        let count = self.domains[self.domain].count;
        let wave_number = TAU / self.scene.wave.length_m;
        let antenna_m = self.ground_m[0] + self.scene.mast_m;
        let steepest = self.scene.wave.length_m / (2.0 * self.height_step_m);
        let sine = ((antenna_m - ground_m) / walked_m - walked_m / TWICE_BENT_RADIUS_M + slope).clamp(0.0005, 0.6 * steepest);
        let [re, im] = coefficient(ground_m, slope * self.cell_m, sine, self.scene.wave);
        // a = i k sin θ (1 - R) / (1 + R), with the tangent that the distance between two heights makes of k sin θ
        let tangent = (0.5 * wave_number * sine * self.height_step_m).tan();
        // a perfect mirror would ask for a without end
        let re = re.max(-0.99);
        let below = (1.0 + re) * (1.0 + re) + im * im;
        let ratio = (((1.0 - re) * (1.0 + re) - im * im) / below, -2.0 * im / below);
        // nothing may grow on the way down
        let lean = ((-tangent * ratio.1).min(-1e-4 * tangent), tangent * ratio.0);
        let (up, down) = ((1.0 + lean.0, lean.1), (1.0 - lean.0, -lean.1));

        let (up_re, up_im, down_re, down_im) = (up.0 as f32, up.1 as f32, down.0 as f32, down.1 as f32);
        {
            let (re, im) = (&self.field.re[..count], &self.field.im[..count]);
            let (out_re, out_im) = (&mut self.leaning.re[..count], &mut self.leaning.im[..count]);
            for index in 0..count - 1 {
                let (a, b, c, d) = (re[index + 1], im[index + 1], re[index], im[index]);
                out_re[index] = a * up_re - b * up_im - (c * down_re - d * down_im);
                out_im[index] = a * up_im + b * up_re - (c * down_im + d * down_re);
            }
            let (c, d) = (re[count - 1], im[count - 1]);
            (out_re[count - 1], out_im[count - 1]) = (d * down_im - c * down_re, -(c * down_im + d * down_re));
        }
        self.domains[self.domain].filter.apply(&mut self.leaning, count);
        climb_down(&self.leaning, &mut self.field, count, up, down);
    }
}

/// u[i] = (up u[i + 1] - w[i]) / down, from the top. By blocks, whose sums are made by doubling, so that no value waits for the one above.
fn climb_down(leaning: &Parts, field: &mut Parts, count: usize, up: (f64, f64), down: (f64, f64)) {
    const BLOCK: usize = 8;
    let size = down.0 * down.0 + down.1 * down.1;
    let inverse = (down.0 / size, -down.1 / size);
    let times = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let ratio = times(up, inverse);
    let mut powers = [(1.0f32, 0.0f32); BLOCK + 1];
    let mut power = (1.0, 0.0);
    for slot in &mut powers {
        *slot = (power.0 as f32, power.1 as f32);
        power = times(power, ratio);
    }
    let (inverse_re, inverse_im) = (inverse.0 as f32, inverse.1 as f32);
    let (mut next_re, mut next_im) = (0.0f32, 0.0f32);
    for start in (0..count).step_by(BLOCK).rev() {
        // from the top of the block to its foot
        let mut re: [f32; BLOCK] = std::array::from_fn(|lane| leaning.re[start + BLOCK - 1 - lane]);
        let mut im: [f32; BLOCK] = std::array::from_fn(|lane| leaning.im[start + BLOCK - 1 - lane]);
        for lane in 0..BLOCK {
            (re[lane], im[lane]) = (re[lane] * inverse_re - im[lane] * inverse_im, re[lane] * inverse_im + im[lane] * inverse_re);
        }
        for shift in [1, 2, 4] {
            let (by_re, by_im) = powers[shift];
            let (old_re, old_im) = (re, im);
            for lane in shift..BLOCK {
                re[lane] = old_re[lane] + old_re[lane - shift] * by_re - old_im[lane - shift] * by_im;
                im[lane] = old_im[lane] + old_re[lane - shift] * by_im + old_im[lane - shift] * by_re;
            }
        }
        for lane in 0..BLOCK {
            let (by_re, by_im) = powers[lane + 1];
            re[lane] = next_re * by_re - next_im * by_im - re[lane];
            im[lane] = next_re * by_im + next_im * by_re - im[lane];
        }
        (next_re, next_im) = (re[BLOCK - 1], im[BLOCK - 1]);
        for lane in 0..BLOCK {
            field.re[start + BLOCK - 1 - lane] = re[lane];
            field.im[start + BLOCK - 1 - lane] = im[lane];
        }
    }
}

/// The wave over the antenna: a point that shines as its beam does, up to the last angle that is followed.
fn radiated(scene: &Scene, height_step_m: f64, count: usize, pattern_db: &impl Fn(f64) -> f64) -> Parts {
    let wave_number = TAU / scene.wave.length_m;
    let angles = 2 * count;
    let sine_step = scene.wave.length_m / (angles as f64 * height_step_m);
    let last = scene.highest_deg.to_radians().sin();
    let first_m = if scene.surface == Surface::Mirror { 0.5 * height_step_m } else { 0.0 };
    let field = transform(Parts::from((0..angles).map(|index| {
        // the transform turns the other way: the angles go down
        let sine = -sine_step * if index < count { index as f64 } else { index as f64 - angles as f64 };
        let beyond = ((sine.abs() / last - 1.0) / 0.25).clamp(0.0, 1.0);
        if beyond >= 1.0 {
            return (0.0, 0.0);
        }
        let gain = 10f64.powf(pattern_db(sine.asin().to_degrees()) / 20.0) * 0.5 * (1.0 + (PI * beyond).cos());
        // so that it is as strong at a distance as in empty space
        let size = gain * (1.0 - sine * sine).powf(-0.75) * sine_step / scene.wave.length_m;
        let phase = wave_number * sine * (first_m - scene.mast_m);
        (size * phase.cos(), size * phase.sin())
    })));
    let mut source = Parts::zeros(count);
    source.re.copy_from_slice(&field.re[..count]);
    source.im.copy_from_slice(&field.im[..count]);
    if scene.surface == Surface::Mirror {
        // what the source would put under a perfect ground comes back at once
        for index in 0..count {
            source.re[index] -= field.re[angles - 1 - index];
            source.im[index] -= field.im[angles - 1 - index];
        }
    }
    source
}
