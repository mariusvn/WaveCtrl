//! Sine transform of a complex sequence (DST-IV: both ends half a sample away), with a product in between: what one step of the wave
//! equation is made of. Two transforms of Fourier of half the length do it. Real and imaginary parts are kept apart, for the compiler to
//! use all the lanes it finds.

use std::f64::consts::{PI, TAU};

/// A complex sequence.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    pub re: Vec<f32>,
    pub im: Vec<f32>,
}

impl Parts {
    pub fn zeros(length: usize) -> Parts {
        Parts { re: vec![0.0; length], im: vec![0.0; length] }
    }

    pub fn from(values: impl Iterator<Item = (f64, f64)>) -> Parts {
        let (re, im) = values.map(|(re, im)| (re as f32, im as f32)).unzip();
        Parts { re, im }
    }
}

fn turned(angle: f64) -> (f64, f64) {
    (angle.cos(), angle.sin())
}

/// Smallest length of at least `least` that the transform takes: 16 times a power of two, or three times that.
pub fn length_of(least: usize) -> usize {
    let two = least.max(16).next_power_of_two();
    let three = 48 * least.div_ceil(48).next_power_of_two();
    two.min(three)
}

/// Fourier's transform, by fours, then by two or by three; Stockham's order, which needs no shuffling.
#[derive(Clone, Debug)]
struct Fourier {
    /// Length of the blocks, distance between two neighbours, and three factors for each block.
    stages: Vec<(usize, usize, Vec<[f32; 6]>)>,
    /// What is left for a stage by two.
    pairs: Option<(usize, Vec<[f32; 2]>)>,
    is_by_three: bool,
}

impl Fourier {
    fn new(length: usize) -> Fourier {
        let (mut block, mut stride) = (length, 1);
        let mut stages = Vec::new();
        while block.is_multiple_of(4) {
            let factors = (0..block / 4).map(|index| {
                let factor = |power: usize| turned(-TAU * (index * power) as f64 / block as f64);
                let [a, b, c] = [1, 2, 3].map(factor);
                [a.0, a.1, b.0, b.1, c.0, c.1].map(|part| part as f32)
            });
            stages.push((block, stride, factors.collect()));
            block /= 4;
            stride *= 4;
        }
        let pairs = block.is_multiple_of(2).then(|| {
            let whole = block as f64;
            block /= 2;
            let factors = (0..block).map(|index| turned(-TAU * index as f64 / whole));
            (stride, factors.map(|(re, im)| [re as f32, im as f32]).collect())
        });
        assert!(block == 1 || block == 3, "a transform of {length}");
        Fourier { stages, pairs, is_by_three: block == 3 }
    }

    fn run(&self, values: &mut Parts, room: &mut Parts) {
        for (block, stride, factors) in &self.stages {
            by_four(*block, *stride, factors, values, room);
            std::mem::swap(values, room);
        }
        if let Some((stride, factors)) = &self.pairs {
            by_two(*stride, factors, values, room);
            std::mem::swap(values, room);
        }
        if self.is_by_three {
            by_three(values, room);
            std::mem::swap(values, room);
        }
    }
}

fn quarters<const N: usize>(values: &[f32]) -> [&[f32]; N] {
    let part = values.len() / N;
    std::array::from_fn(|index| &values[index * part..(index + 1) * part])
}

fn quarters_mut<const N: usize>(values: &mut [f32]) -> [&mut [f32]; N] {
    let part = values.len() / N;
    let mut parts = values.chunks_exact_mut(part);
    std::array::from_fn(|_| parts.next().expect("as many parts as asked for"))
}

fn by_four(block: usize, stride: usize, factors: &[[f32; 6]], values: &Parts, room: &mut Parts) {
    let (re, im) = (quarters::<4>(&values.re), quarters::<4>(&values.im));
    if stride == 1 {
        let outputs = room.re.as_chunks_mut::<4>().0.iter_mut().zip(room.im.as_chunks_mut::<4>().0);
        for (index, ((out_re, out_im), factor)) in outputs.zip(factors).enumerate() {
            (*out_re, *out_im) = butterfly(re.map(|part| part[index]), im.map(|part| part[index]), factor);
        }
        return;
    }
    let outputs = room.re.chunks_exact_mut(4 * stride).zip(room.im.chunks_exact_mut(4 * stride));
    for (index, ((out_re, out_im), factor)) in outputs.zip(factors).enumerate().take(block / 4) {
        let here = index * stride..(index + 1) * stride;
        let ([a, b, c, d], [e, f, g, h]) = (re.map(|part| &part[here.clone()]), im.map(|part| &part[here.clone()]));
        let ([p, q, r, s], [t, u, v, w]) = (quarters_mut::<4>(out_re), quarters_mut::<4>(out_im));
        for lane in 0..stride {
            let (re, im) = butterfly([a[lane], b[lane], c[lane], d[lane]], [e[lane], f[lane], g[lane], h[lane]], factor);
            (p[lane], q[lane], r[lane], s[lane]) = (re[0], re[1], re[2], re[3]);
            (t[lane], u[lane], v[lane], w[lane]) = (im[0], im[1], im[2], im[3]);
        }
    }
}

#[inline(always)]
fn butterfly(re: [f32; 4], im: [f32; 4], factor: &[f32; 6]) -> ([f32; 4], [f32; 4]) {
    let (even, even_im, odd, odd_im) = (re[0] + re[2], im[0] + im[2], re[0] - re[2], im[0] - im[2]);
    let (sum, sum_im, gap, gap_im) = (re[1] + re[3], im[1] + im[3], re[1] - re[3], im[1] - im[3]);
    let times = |re: f32, im: f32, at: usize| (re * factor[at] - im * factor[at + 1], re * factor[at + 1] + im * factor[at]);
    let (b, b_im) = times(odd + gap_im, odd_im - gap, 0);
    let (c, c_im) = times(even - sum, even_im - sum_im, 2);
    let (d, d_im) = times(odd - gap_im, odd_im + gap, 4);
    ([even + sum, b, c, d], [even_im + sum_im, b_im, c_im, d_im])
}

fn by_two(stride: usize, factors: &[[f32; 2]], values: &Parts, room: &mut Parts) {
    let ([a, b], [c, d]) = (quarters::<2>(&values.re), quarters::<2>(&values.im));
    let outputs = room.re.chunks_exact_mut(2 * stride).zip(room.im.chunks_exact_mut(2 * stride));
    for (index, ((out_re, out_im), factor)) in outputs.zip(factors).enumerate() {
        let here = index * stride..(index + 1) * stride;
        let [a, b, c, d] = [a, b, c, d].map(|part| &part[here.clone()]);
        let ([sum, gap], [sum_im, gap_im]) = (quarters_mut::<2>(out_re), quarters_mut::<2>(out_im));
        for lane in 0..stride {
            (sum[lane], sum_im[lane]) = (a[lane] + b[lane], c[lane] + d[lane]);
            let (re, im) = (a[lane] - b[lane], c[lane] - d[lane]);
            (gap[lane], gap_im[lane]) = (re * factor[0] - im * factor[1], re * factor[1] + im * factor[0]);
        }
    }
}

fn by_three(values: &Parts, room: &mut Parts) {
    let half_root = 0.75f32.sqrt();
    let ([a, b, c], [d, e, f]) = (quarters::<3>(&values.re), quarters::<3>(&values.im));
    let ([p, q, r], [s, t, u]) = (quarters_mut::<3>(&mut room.re), quarters_mut::<3>(&mut room.im));
    for lane in 0..a.len() {
        let (sum, sum_im) = (b[lane] + c[lane], e[lane] + f[lane]);
        let (side, side_im) = ((e[lane] - f[lane]) * half_root, (c[lane] - b[lane]) * half_root);
        let (middle, middle_im) = (a[lane] - 0.5 * sum, d[lane] - 0.5 * sum_im);
        (p[lane], s[lane]) = (a[lane] + sum, d[lane] + sum_im);
        (q[lane], t[lane]) = (middle + side, middle_im + side_im);
        (r[lane], u[lane]) = (middle - side, middle_im - side_im);
    }
}

/// The sum of values[i] exp(-2πi · i j / length), for each j.
pub fn transform(mut values: Parts) -> Parts {
    let mut room = values.clone();
    Fourier::new(values.re.len()).run(&mut values, &mut room);
    values
}

/// The transform, the product by what each angle becomes, and the transform back.
#[derive(Clone, Debug)]
pub struct Filter {
    fourier: Fourier,
    /// Factors before and after each transform of Fourier.
    before: Parts,
    after: Parts,
    /// The product, for the even angles and for the odd ones from the last.
    even: Parts,
    odd: Parts,
    /// The real part of the field and its imaginary part travel apart.
    fields: [Parts; 2],
    room: Parts,
}

impl Filter {
    /// `product` for each of the `length` angles, the one of index i being that of (i + 1/2) half-waves over the height.
    pub fn new(length: usize, product: impl Fn(usize) -> (f64, f64)) -> Filter {
        let half = length / 2;
        let whole = 2.0 / length as f64;
        let scaled = |index: usize| {
            let (re, im) = product(index);
            (re * whole, im * whole)
        };
        Filter {
            fourier: Fourier::new(half),
            before: Parts::from((0..half).map(|index| turned(-PI * (4 * index + 1) as f64 / (4 * length) as f64))),
            after: Parts::from((0..half).map(|index| turned(-PI * index as f64 / length as f64))),
            even: Parts::from((0..half).map(|index| scaled(2 * index))),
            odd: Parts::from((0..half).map(|index| scaled(length - 1 - 2 * index))),
            fields: [Parts::zeros(half), Parts::zeros(half)],
            room: Parts::zeros(half),
        }
    }

    /// To the first `count` values, the length it was made for.
    pub fn apply(&mut self, field: &mut Parts, count: usize) {
        let half = self.before.re.len();
        debug_assert_eq!(count, 2 * half);
        for (part, values) in self.fields.iter_mut().zip([&field.re[..count], &field.im[..count]]) {
            let (cosines, sines) = (&self.before.re[..half], &self.before.im[..half]);
            let (re, im) = (&mut part.re[..half], &mut part.im[..half]);
            for (index, pair) in values.as_chunks::<2>().0.iter().enumerate() {
                re[index] = pair[0];
                im[half - 1 - index] = pair[1];
            }
            // re holds the even heights, im the odd ones from the top
            for lane in 0..half {
                let (even, odd) = (re[lane], im[lane]);
                re[lane] = odd * cosines[lane] - even * sines[lane];
                im[lane] = odd * sines[lane] + even * cosines[lane];
            }
            self.fourier.run(part, &mut self.room);
        }
        self.multiply();
        for part in &mut self.fields {
            self.fourier.run(part, &mut self.room);
        }
        for (part, values) in self.fields.iter().zip([&mut field.re[..count], &mut field.im[..count]]) {
            let (cosines, sines) = (&self.after.re[..half], &self.after.im[..half]);
            let (re, im) = (&part.re[..half], &part.im[..half]);
            let (even, odd) = (&mut self.room.re[..half], &mut self.room.im[..half]);
            for lane in 0..half {
                even[lane] = re[lane] * cosines[lane] - im[lane] * sines[lane];
                odd[lane] = re[lane] * sines[lane] + im[lane] * cosines[lane];
            }
            for (index, pair) in values.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                *pair = [even[index], odd[half - 1 - index]];
            }
        }
    }

    /// The angles stay in the order the transform left them in, which is the one it wants on the way back.
    fn multiply(&mut self) {
        let half = self.before.re.len();
        let [first, second] = &mut self.fields;
        let (a, b, c, d) = (&mut first.re[..half], &mut first.im[..half], &mut second.re[..half], &mut second.im[..half]);
        let (after, after_im) = (&self.after.re[..half], &self.after.im[..half]);
        let (before, before_im) = (&self.before.re[..half], &self.before.im[..half]);
        let (even, even_im) = (&self.even.re[..half], &self.even.im[..half]);
        let (odd, odd_im) = (&self.odd.re[..half], &self.odd.im[..half]);
        for lane in 0..half {
            let (re_even, re_odd) = (a[lane] * after[lane] - b[lane] * after_im[lane], a[lane] * after_im[lane] + b[lane] * after[lane]);
            let (im_even, im_odd) = (c[lane] * after[lane] - d[lane] * after_im[lane], c[lane] * after_im[lane] + d[lane] * after[lane]);
            let (p, q) = (re_even * even[lane] - im_even * even_im[lane], re_even * even_im[lane] + im_even * even[lane]);
            let (r, s) = (re_odd * odd[lane] - im_odd * odd_im[lane], re_odd * odd_im[lane] + im_odd * odd[lane]);
            (a[lane], b[lane]) = (r * before[lane] - p * before_im[lane], r * before_im[lane] + p * before[lane]);
            (c[lane], d[lane]) = (s * before[lane] - q * before_im[lane], s * before_im[lane] + q * before[lane]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_sum_of_sines() {
        for length in [48, 64, 128, 192] {
            let sine = |height: usize, angle: usize| (PI / length as f64 * (height as f64 + 0.5) * (angle as f64 + 0.5)).sin();
            let product = |angle: usize| (0.3 + angle as f64 / 100.0, 1.0 - angle as f64 / 70.0);
            let field: Vec<(f64, f64)> = (0..length).map(|index| ((index as f64 * 1.7).sin(), (index as f64 * 0.9).cos())).collect();
            let expected = |height: usize| {
                (0..length).fold((0.0, 0.0), |sum, angle| {
                    let part = |value: fn(&(f64, f64)) -> f64| field.iter().enumerate().map(|(at, both)| value(both) * sine(at, angle)).sum::<f64>();
                    let (re, im) = (part(|both| both.0), part(|both| both.1));
                    let (a, b) = product(angle);
                    let scale = 2.0 / length as f64 * sine(height, angle);
                    (sum.0 + (re * a - im * b) * scale, sum.1 + (re * b + im * a) * scale)
                })
            };
            let mut found = Parts::from(field.iter().copied());
            Filter::new(length, product).apply(&mut found, length);
            for height in 0..length {
                let (re, im) = expected(height);
                assert!((f64::from(found.re[height]) - re).abs() < 1e-5 && (f64::from(found.im[height]) - im).abs() < 1e-5, "{length}: {height}");
            }
        }
    }

    #[test]
    fn lengths() {
        assert_eq!([1, 17, 40, 48, 49, 65, 97, 5000].map(length_of), [16, 32, 48, 48, 64, 96, 128, 6144]);
    }
}
