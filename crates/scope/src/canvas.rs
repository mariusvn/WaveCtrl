//! Shapes of one frame, in window points, in the order they are drawn. Each is one instance for the graphics card, antialiased in the
//! shader (`render.rs`).

use crate::font;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use std::sync::Mutex;

/// What `Instance::kind` tells the shader.
pub mod kind {
    pub const LINE: u32 = 0;
    pub const DISC: u32 = 1;
    pub const RING: u32 = 2;
    pub const RECT: u32 = 3;
    pub const TRIANGLE: u32 = 4;
    pub const GLYPH: u32 = 5;
    /// A triangle without antialiasing, so that neighbours leave no seam between them.
    pub const FILL: u32 = 6;
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Instance {
    /// LINE: from. DISC, RING: centre. RECT, GLYPH: smallest corner. TRIANGLE, FILL: first corner.
    pub a: [f32; 2],
    /// LINE: to. RECT, GLYPH: greatest corner. TRIANGLE, FILL: second corner.
    pub b: [f32; 2],
    /// LINE: width, dash, gap, phase (dash 0: a plain line). DISC: radius. RING: radius, width. RECT: border width, corner radius.
    /// TRIANGLE, FILL: third corner. GLYPH: its rectangle in the atlas, 0 to 1 (left, top, right, bottom).
    pub shape: [f32; 4],
    /// Premultiplied by its alpha, as egui's colours.
    pub color: [u8; 4],
    /// RECT: border, drawn inside the rectangle.
    pub second_color: [u8; 4],
    pub kind: u32,
    /// GLYPH: height of an em in points, to know how sharp to be.
    pub em: f32,
}

/// One or two frames are alive at once, each with the scope and a few small ones.
const SPARES_KEPT: usize = 8;
static SPARE_INSTANCES: Mutex<Vec<Vec<Instance>>> = Mutex::new(Vec::new());

#[derive(Default)]
pub struct Canvas {
    pub instances: Vec<Instance>,
    /// How many of the first ones are ground: what radars receive or see is drawn after them (`polar`).
    pub ground_count: usize,
}

impl Canvas {
    /// Empty, in the memory of a canvas already drawn when there is one: no allocation per frame.
    pub fn new() -> Canvas {
        Canvas { instances: SPARE_INSTANCES.lock().ok().and_then(|mut spares| spares.pop()).unwrap_or_default(), ground_count: 0 }
    }

    /// Called by the renderer once egui drops the frame.
    pub(crate) fn recycle(mut instances: Vec<Instance>) {
        if let Ok(mut spares) = SPARE_INSTANCES.lock()
            && spares.len() < SPARES_KEPT
        {
            instances.clear();
            spares.push(instances);
        }
    }

    pub fn clear(&mut self) {
        self.ground_count = 0;
        self.instances.clear();
    }

    fn push(&mut self, kind: u32, a: Pos2, b: Pos2, shape: [f32; 4], color: Color32) {
        self.instances.push(Instance { a: a.into(), b: b.into(), shape, color: color.to_array(), second_color: [0; 4], kind, em: 0.0 });
    }

    pub fn line(&mut self, from: Pos2, to: Pos2, width: f32, color: Color32) {
        self.push(kind::LINE, from, to, [width, 0.0, 0.0, 0.0], color);
    }

    pub fn dashed_line(&mut self, from: Pos2, to: Pos2, width: f32, color: Color32, dash: f32, gap: f32) {
        self.push(kind::LINE, from, to, [width, dash, gap, 0.0], color);
    }

    pub fn polyline(&mut self, points: &[Pos2], width: f32, color: Color32) {
        points.windows(2).for_each(|ends| self.line(ends[0], ends[1], width, color));
    }

    /// The dashes go on from one segment to the next.
    pub fn dashed_polyline(&mut self, points: &[Pos2], width: f32, color: Color32, dash: f32, gap: f32) {
        let mut walked = 0.0;
        for ends in points.windows(2) {
            self.push(kind::LINE, ends[0], ends[1], [width, dash, gap, walked], color);
            walked = (walked + ends[0].distance(ends[1])) % (dash + gap);
        }
    }

    /// For lines of the map, which may start and end far away: only what crosses `visible` is kept. `dash_and_gap` as in `dashed_polyline`.
    pub fn clipped_polyline(&mut self, points: impl IntoIterator<Item = Pos2>, stroke: Stroke, dash_and_gap: Option<[f32; 2]>, visible: Rect) {
        let reach = visible.expand(stroke.width + 1.0);
        let [dash, gap] = dash_and_gap.unwrap_or_default();
        let mut points = points.into_iter();
        let Some(mut from) = points.next() else { return };
        let mut walked = 0.0;
        for to in points {
            let length = from.distance(to);
            if let Some([start, end]) = part_inside(from, to, reach) {
                let phase = if dash > 0.0 { (walked + length * start) % (dash + gap) } else { 0.0 };
                self.push(kind::LINE, from.lerp(to, start), from.lerp(to, end), [stroke.width, dash, gap, phase], stroke.color);
            }
            if dash > 0.0 {
                walked = (walked + length) % (dash + gap);
            }
            from = to;
        }
    }

    pub fn disc(&mut self, centre: Pos2, radius: f32, color: Color32) {
        self.push(kind::DISC, centre, centre, [radius, 0.0, 0.0, 0.0], color);
    }

    /// For small circles: the whole square around it is filled by the graphics card. Large ones: `large_ring`.
    pub fn ring(&mut self, centre: Pos2, radius: f32, width: f32, color: Color32) {
        self.push(kind::RING, centre, centre, [radius, width, 0.0, 0.0], color);
    }

    /// A circle as short segments, only those that cross `visible`.
    pub fn large_ring(&mut self, centre: Pos2, radius: f32, width: f32, color: Color32, visible: Rect) {
        let reach = visible.expand(width + 1.0);
        let (nearest, farthest) = distances_to(reach, centre);
        if radius < nearest || radius > farthest {
            return;
        }
        // seen from outside, the rectangle fills less than half a turn: angles are counted from its middle
        let towards = (reach.center() - centre).angle();
        let half_turn = if reach.contains(centre) {
            std::f32::consts::PI
        } else {
            let corners = [reach.left_top(), reach.right_top(), reach.right_bottom(), reach.left_bottom()];
            corners.map(|corner| angle_between(corner - centre, reach.center() - centre)).into_iter().fold(0.0, f32::max)
        };
        // a segment stays within 0.05 point of the circle
        let segments = ((half_turn / (0.1 / radius.max(1.0)).sqrt()).ceil() as usize).max(3);
        let point = |i: usize| centre + Vec2::angled(towards + half_turn * (i as f32 / segments as f32 * 2.0 - 1.0)) * radius;
        let mut from = point(0);
        for i in 1..=segments {
            let to = point(i);
            if Rect::from_two_pos(from, to).intersects(reach) {
                self.line(from, to, width, color);
            }
            from = to;
        }
    }

    pub fn rect(&mut self, rect: Rect, fill: Color32, border: Stroke) {
        self.rounded_rect(rect, 0.0, fill, border);
    }

    pub fn rounded_rect(&mut self, rect: Rect, corner_radius: f32, fill: Color32, border: Stroke) {
        self.push(kind::RECT, rect.min, rect.max, [border.width, corner_radius, 0.0, 0.0], fill);
        self.instances.last_mut().expect("just pushed").second_color = border.color.to_array();
    }

    pub fn triangle(&mut self, corners: [Pos2; 3], color: Color32) {
        self.push(kind::TRIANGLE, corners[0], corners[1], [corners[2].x, corners[2].y, 0.0, 0.0], color);
    }

    /// For the pieces of a large surface: sharp edges, to be covered by a line.
    pub fn fill_triangle(&mut self, corners: [Pos2; 3], color: Color32) {
        self.push(kind::FILL, corners[0], corners[1], [corners[2].x, corners[2].y, 0.0, 0.0], color);
    }

    /// `baseline` is the left end of the line the letters stand on. B612 Mono; `size` in points; returns the x after the last letter.
    pub fn text(&mut self, baseline: Pos2, text: &str, size: f32, is_bold: bool, color: Color32) -> f32 {
        self.spaced_text(baseline, text, size, is_bold, color, 0.0)
    }

    /// `spacing`: points added after each letter.
    pub fn spaced_text(&mut self, baseline: Pos2, text: &str, size: f32, is_bold: bool, color: Color32, spacing: f32) -> f32 {
        let mut x = baseline.x;
        for character in text.chars() {
            if let Some(glyph) = font::glyph(character, is_bold) {
                let [left, top, right, bottom] = glyph.bounds_em;
                self.instances.push(Instance {
                    a: [x + left * size, baseline.y + top * size],
                    b: [x + right * size, baseline.y + bottom * size],
                    shape: glyph.atlas,
                    color: color.to_array(),
                    second_color: [0; 4],
                    kind: kind::GLYPH,
                    em: size,
                });
            }
            x += font::ADVANCE_EM * size + spacing;
        }
        x
    }

    pub fn centred_text(&mut self, baseline_centre: Pos2, text: &str, size: f32, is_bold: bool, color: Color32) {
        self.text(baseline_centre - egui::vec2(text_width(text, size) / 2.0, 0.0), text, size, is_bold, color);
    }
}

/// From `point` to the nearest and to the farthest point of `rect`.
fn distances_to(rect: Rect, point: Pos2) -> (f32, f32) {
    let farthest = Vec2::new((point.x - rect.left()).abs().max((point.x - rect.right()).abs()), (point.y - rect.top()).abs().max((point.y - rect.bottom()).abs()));
    (rect.distance_to_pos(point), farthest.length())
}

/// The part of a segment inside `rect`: where it starts and ends, from 0 at `from` to 1 at `to`.
fn part_inside(from: Pos2, to: Pos2, rect: Rect) -> Option<[f32; 2]> {
    let (mut start, mut end) = (0.0f32, 1.0f32);
    for (from, to, least, greatest) in [(from.x, to.x, rect.left(), rect.right()), (from.y, to.y, rect.top(), rect.bottom())] {
        if from == to {
            if from < least || from > greatest {
                return None;
            }
            continue;
        }
        let (one, other) = ((least - from) / (to - from), (greatest - from) / (to - from));
        start = start.max(one.min(other));
        end = end.min(one.max(other));
    }
    (start < end).then_some([start, end])
}

/// Without a sign, 0 to half a turn, in radians.
fn angle_between(one: Vec2, other: Vec2) -> f32 {
    (one.x * other.y - one.y * other.x).atan2(one.dot(other)).abs()
}

/// Every letter of B612 Mono has the same width.
pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * font::ADVANCE_EM * size
}

#[cfg(test)]
mod tests {
    use super::*;

    const VISIBLE: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(1000.0, 600.0) };

    fn ring(centre: Pos2, radius: f32) -> Vec<Instance> {
        let mut canvas = Canvas::default();
        canvas.large_ring(centre, radius, 1.0, Color32::WHITE, VISIBLE);
        canvas.instances
    }

    #[test]
    fn a_large_ring_is_whole_and_costs_only_what_is_visible() {
        let around = ring(Pos2::new(500.0, 300.0), 200.0);
        let walked: f32 = around.iter().map(|line| Pos2::from(line.a).distance(Pos2::from(line.b))).sum();
        assert!((walked - std::f32::consts::TAU * 200.0).abs() < 1.0);
        assert_eq!(ring(Pos2::new(500.0, 300.0), 2000.0).len(), 0);
        assert_eq!(ring(Pos2::new(-900.0, 300.0), 800.0).len(), 0);
        // a small part of a very large circle, still round
        let far = ring(Pos2::new(-90_000.0, 300.0), 90_500.0);
        assert!((2..60).contains(&far.len()), "{}", far.len());
        let ends = far.iter().flat_map(|line| [line.a[1], line.b[1]]);
        assert!(ends.clone().fold(f32::MAX, f32::min) <= 0.0 && ends.fold(f32::MIN, f32::max) >= 600.0);
    }

    #[test]
    fn a_clipped_line_keeps_its_dashes_in_place() {
        let mut canvas = Canvas::default();
        let points = [Pos2::new(-50.0, 100.0), Pos2::new(-20.0, 100.0), Pos2::new(5000.0, 100.0), Pos2::new(5000.0, 900.0)];
        canvas.clipped_polyline(points, Stroke::new(1.0_f32, Color32::WHITE), Some([9.0, 5.0]), VISIBLE);
        let [line] = canvas.instances[..] else { panic!("one visible piece, not {}", canvas.instances.len()) };
        assert!((line.a[0] + 2.0).abs() < 0.01 && (line.b[0] - 1002.0).abs() < 0.01);
        // 48 points walked since the first point: three periods of 14, and 6
        assert!((line.shape[3] - 6.0).abs() < 0.01, "{}", line.shape[3]);
    }

    #[test]
    fn letters_stand_on_the_same_line() {
        let mut canvas = Canvas::default();
        let end = canvas.text(Pos2::new(10.0, 50.0), "Ég. ▲", 12.5, false, Color32::WHITE);
        assert_eq!(canvas.instances.len(), 4);
        assert!((end - 10.0 - text_width("Ég. ▲", 12.5)).abs() < 1e-3);
        // the renderer finds the baseline again from the top of any letter
        assert!(canvas.instances.iter().all(|glyph| glyph.a[1] == canvas.instances[0].a[1]));
    }
}
