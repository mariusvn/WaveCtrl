//! Pictures in bearing and distance around an antenna, kept as the radar makes them: the graphics card turns, zooms and fades them
//! (`polar.wgsl`). A sweep then costs no more than a frame without it.

use crate::view::View;
use egui::{Color32, Pos2};
use picture::Flat;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// What every graphics card accepts.
const LARGEST_SIDE: usize = 8192;
/// Half of the depth of the smallest echo on the screen.
const SPOT_POINTS: f64 = 3.0;
/// Bytes of echoes from there on are what a radar found: they keep their strength in smaller copies, and their spot on the screen. `found` in
/// polar.wgsl begins just under it.
pub const FOUND_FROM: u8 = 208;
/// The turn under way and the one before.
pub(crate) const BYTES_PER_TEXEL: usize = 2;

/// One byte for each cell: strength of an echo, or a chance.
#[derive(Clone)]
pub struct PolarImage(Arc<PolarData>);

pub(crate) struct PolarData {
    /// Never the same twice in one run: the renderer knows what it has already sent.
    pub id: u64,
    pub cells: usize,
    pub bearings: usize,
    /// Whole size, then each half the one before.
    pub levels: Vec<(u32, u32, Vec<u8>)>,
}

impl PolarImage {
    /// Bearing after bearing, clockwise from north, each from the antenna outwards. `before` is the turn before: the same when nothing turns.
    pub fn new(cells: usize, bearings: usize, now: &[u8], before: &[u8]) -> PolarImage {
        PolarImage::with_peaks(cells, bearings, now, before, 0.0)
    }

    /// Same, for echoes: smaller than a pixel, they would melt into the mean of what surrounds them. `peaks`: how much of the strongest of
    /// four cells their smaller copy keeps instead of their mean, 0 to 1.
    pub fn with_peaks(cells: usize, bearings: usize, now: &[u8], before: &[u8], peaks: f32) -> PolarImage {
        assert!(cells > 0 && bearings > 0 && now.len() == cells * bearings && before.len() == now.len(), "{cells} by {bearings} cells expected, not {}", now.len());
        assert!(cells <= LARGEST_SIDE && bearings <= LARGEST_SIDE, "{cells} by {bearings} cells are too many");
        let whole: Vec<u8> = now.iter().zip(before).flat_map(|(&now, &before)| [now, before]).collect();
        let mut levels = vec![(cells as u32, bearings as u32, whole)];
        while let Some((width, height, texels)) = levels.last().filter(|(width, height, _)| *width > 1 || *height > 1) {
            let next = half(*width as usize, *height as usize, texels, (peaks * 256.0) as u32);
            levels.push(next);
        }
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        PolarImage(Arc::new(PolarData { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), cells, bearings, levels }))
    }

    pub(crate) fn data(&self) -> &Arc<PolarData> {
        &self.0
    }
}

/// The mean of each two by two, or between it and the strongest as `peaks` says, out of 256; an odd last one stands for two.
fn half(width: usize, height: usize, texels: &[u8], peaks: u32) -> (u32, u32, Vec<u8>) {
    let (half_width, half_height) = ((width / 2).max(1), (height / 2).max(1));
    let mut smaller = Vec::with_capacity(half_width * half_height * BYTES_PER_TEXEL);
    for row in 0..half_height {
        let rows = [2 * row, 2 * row + 1].map(|row| row.min(height - 1) * width);
        for column in 0..half_width {
            let columns = [2 * column, 2 * column + 1].map(|column| column.min(width - 1));
            for channel in 0..BYTES_PER_TEXEL {
                let (mut sum, mut strongest) = (0, 0);
                for texel in rows.iter().flat_map(|row| columns.map(|column| texels[(row + column) * BYTES_PER_TEXEL + channel] as u32)) {
                    sum += texel;
                    strongest = strongest.max(texel);
                }
                let mean = (sum + 2) / 4;
                let is_found = peaks > 0 && strongest >= u32::from(FOUND_FROM);
                let kept = if is_found { strongest } else { mean + (strongest - mean.min(strongest)) * peaks / 256 };
                smaller.push(kept as u8);
            }
        }
    }
    (half_width as u32, half_height as u32, smaller)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PolarLook {
    /// The stronger the echo, the more opaque; the strongest go towards `strongest`.
    Video {
        color: Color32,
        strongest: Color32,
        /// 1: a full byte is opaque.
        strength: f32,
        /// Where the beam is, degrees from true north.
        beam_deg: f64,
        /// What is left of an echo after a whole turn, 0 to 1.
        afterglow: f32,
    },
    /// Filled as much as the chance is high, with a line at one half.
    Chance { fill: Color32, line: Color32 },
}

/// A picture and where it lies.
#[derive(Clone)]
pub struct PolarLayer {
    pub image: PolarImage,
    pub centre: Flat,
    /// Distance of the far side of the last cell.
    pub range_m: f64,
    pub look: PolarLook,
}

/// `Polar` in polar.wgsl.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Uniforms {
    origin_m: [f32; 2],
    right_m: [f32; 2],
    down_m: [f32; 2],
    range_m: f32,
    metres_per_pixel: f32,
    cells: [f32; 2],
    beam: f32,
    afterglow: f32,
    strength: f32,
    kind: u32,
    levels: f32,
    spot_m: f32,
    color: [f32; 4],
    second_color: [f32; 4],
}

impl PolarLayer {
    pub(crate) fn uniforms(&self, view: &View, pixels_per_point: f32) -> Uniforms {
        // measured over a long way: the positions of the window have few digits
        const MEASURED_PX: f64 = 4096.0;
        let far = MEASURED_PX as f32 / pixels_per_point;
        let [origin, right, down] = [Pos2::ZERO, Pos2::new(far, 0.0), Pos2::new(0.0, far)].map(|corner| view.to_flat(corner));
        let per_pixel = |end: Flat| [0, 1].map(|axis| ((end[axis] - origin[axis]) / MEASURED_PX) as f32);
        let data = self.image.data();
        let rgba = |color: Color32| color.to_array().map(|channel| channel as f32 / 255.0);
        let (kind, beam, afterglow, strength, color, second_color) = match self.look {
            PolarLook::Video { color, strongest, strength, beam_deg, afterglow } => (0, (beam_deg / 360.0).rem_euclid(1.0) as f32, afterglow, strength, color, strongest),
            PolarLook::Chance { fill, line } => (1, 1.0, 1.0, 1.0, fill, line),
        };
        Uniforms {
            origin_m: [0, 1].map(|axis| (origin[axis] - self.centre[axis]) as f32),
            right_m: per_pixel(right),
            down_m: per_pixel(down),
            range_m: self.range_m as f32,
            metres_per_pixel: (view.metres_per_point / pixels_per_point as f64) as f32,
            cells: [data.cells as f32, data.bearings as f32],
            beam,
            afterglow,
            strength,
            kind,
            levels: data.levels.len() as f32,
            spot_m: (view.metres_per_point * SPOT_POINTS) as f32,
            color: rgba(color),
            second_color: rgba(second_color),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_copies_keep_the_mean_of_each_turn() {
        let image = PolarImage::new(4, 2, &[0, 100, 200, 200, 100, 200, 0, 0], &[10; 8]);
        let levels = &image.data().levels;
        assert_eq!(levels.iter().map(|(width, height, _)| (*width, *height)).collect::<Vec<_>>(), [(4, 2), (2, 1), (1, 1)]);
        assert_eq!(levels[1].2, [100, 10, 100, 10]);
        assert_eq!(levels[2].2, [100, 10]);
        // an echo alone among nothing stays
        let echo = PolarImage::with_peaks(4, 2, &[0, 0, 200, 0, 0, 0, 0, 0], &[0; 8], 0.5);
        assert_eq!(echo.data().levels[1].2, [0, 0, 125, 0]);
        let found = PolarImage::with_peaks(4, 2, &[0, 0, 230, 0, 0, 0, 0, 0], &[0; 8], 0.5);
        assert_eq!(found.data().levels[1].2, [0, 0, 230, 0]);
    }

    #[test]
    fn a_layer_follows_the_view() {
        let view = View { centre: [31_000.0, -12_000.0], up_deg: 25.0, metres_per_point: 90.0, ..View::default() };
        let look = PolarLook::Chance { fill: Color32::BLUE, line: Color32::WHITE };
        let layer = PolarLayer { image: PolarImage::new(1, 1, &[0], &[0]), centre: [20_000.0, 5000.0], range_m: 100_000.0, look };
        let uniforms = layer.uniforms(&view, 2.0);
        let there = [47_000.0, 9000.0];
        let pixel = view.to_screen(there) * 2.0;
        for axis in [0, 1] {
            let place_m = uniforms.origin_m[axis] + uniforms.right_m[axis] * pixel.x + uniforms.down_m[axis] * pixel.y;
            assert!((place_m as f64 - (there[axis] - layer.centre[axis])).abs() < 1.0, "{axis}: {place_m}");
        }
        assert_eq!(uniforms.metres_per_pixel, 45.0);
    }
}
