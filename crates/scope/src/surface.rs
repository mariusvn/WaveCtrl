//! The ground of an airport, once one looks closely enough: its plan, then what the surface radar shows on it. Drawn as the displays of
//! control towers: edges and axes in thin lines, and plots with their vector and their trail, no picture of an aircraft.

use crate::canvas::{Canvas, text_width};
use crate::theme::{Theme, at_brightness};
use crate::view::View;
use egui::{Color32, Pos2, Rect, Stroke, Vec2, vec2};
use picture::geometry::{METRES_PER_FOOT, MPS_PER_KNOT, distance_m, offset};
use picture::Flat;
use picture::surface::{Line, Pavement, Plan, RunwayAxis, Strip, Target};

/// Metres in a point: farther than this, an airport is only its runway.
const PLAN_FROM: f64 = 16.0;
const RUNWAY_NAMES_FROM: f64 = 10.0;
/// Axes of the taxiways, marks of the runways.
const AXES_FROM: f64 = 5.0;
const STANDS_FROM: f64 = 2.6;
/// No airport is larger.
pub const AIRPORT_WITHIN_M: f64 = 8000.0;
const ON_STAND_M: f64 = 15.0;
/// Slower, an aircraft stands: no vector.
const TAXIING_KT: f64 = 2.0;
/// The vector shows where it will be then. A minute, as in the air, would cross the airport.
const VECTOR_S: f64 = 15.0;
/// Pilots count what is left of a runway in thousands of feet.
const MARK_EVERY_M: f64 = 1000.0 * METRES_PER_FOOT;

pub fn is_shown(view: &View) -> bool {
    view.metres_per_point < PLAN_FROM
}

fn between(from: Color32, to: Color32, part: f32) -> Color32 {
    Color32::from(egui::Rgba::from(from) * (1.0 - part) + egui::Rgba::from(to) * part)
}

/// Many points of one view: the same as `View::to_screen`, whose sine and cosine are worked out once.
struct Projection {
    centre: Flat,
    middle: Pos2,
    /// Points to the right and down for one metre east, then for one metre north.
    east: [f64; 2],
    north: [f64; 2],
}

impl Projection {
    fn new(view: &View) -> Projection {
        let (sine, cosine) = view.up_deg.to_radians().sin_cos();
        let scale = 1.0 / view.metres_per_point;
        Projection { centre: view.centre, middle: view.rect.center(), east: [cosine * scale, -sine * scale], north: [-sine * scale, -cosine * scale] }
    }

    fn at(&self, place: Flat) -> Pos2 {
        let (east_m, north_m) = (place[0] - self.centre[0], place[1] - self.centre[1]);
        let along = |axis: usize| (east_m * self.east[axis] + north_m * self.north[axis]) as f32;
        self.middle + vec2(along(0), along(1))
    }
}

/// Lines thinner than this are drawn as wide: from far, the axes would vanish, for the renderer pales what is under a pixel.
const FINEST_LINE: f32 = 0.75;
/// Wider than the lines that aircraft follow: the signs of a runway.
const SIGN_FROM_M: f64 = 0.45;
/// Metres in a point from which the thin lines come, and where they are all there: more of them would be a grey cloud.
const LINES_FADE: [f64; 2] = [9.0, 4.0];

fn draw_pavement(canvas: &mut Canvas, view: &View, theme: &Theme, pavement: &Pavement, brightness: u8) {
    let to_screen = Projection::new(view);
    let color = |to: Color32, part: f32| at_brightness(between(theme.land, to, part), brightness);
    let (concrete, edge, sign, axis) = (color(theme.map_text, 0.13), color(theme.map_text, 0.42), color(theme.runway, 0.72), color(theme.caution, 0.5));
    let is_in_view = |corners: &[Pos2]| Rect::from_points(corners).expand(2.0).intersects(view.rect);
    for triangle in &pavement.surface {
        let corners = triangle.map(|place| to_screen.at(place));
        if is_in_view(&corners) {
            canvas.fill_triangle(corners, concrete);
        }
    }
    // the triangles have sharp edges, which a line smooths
    for side in &pavement.outline {
        let ends = side.map(|place| to_screen.at(place));
        if is_in_view(&ends) {
            canvas.line(ends[0], ends[1], 1.0, edge);
        }
    }
    let mut draw_line = |line: &Line, finest: f32, color: Color32| {
        let ends = [to_screen.at(line.from), to_screen.at(line.to)];
        if is_in_view(&ends) {
            canvas.line(ends[0], ends[1], ((line.width_m / view.metres_per_point) as f32).max(finest), color);
        }
    };
    pavement.edges.iter().for_each(|line| draw_line(line, 1.0, edge));
    let [none_from, all_from] = LINES_FADE;
    let fade = ((none_from - view.metres_per_point) / (none_from - all_from)).clamp(0.0, 1.0) as f32;
    for line in &pavement.paint {
        if line.width_m >= SIGN_FROM_M {
            draw_line(line, 0.5, sign);
        } else if fade > 0.0 {
            draw_line(line, FINEST_LINE, axis.gamma_multiply(fade));
        }
    }
    for triangle in &pavement.signs {
        let corners = triangle.map(|place| to_screen.at(place));
        if is_in_view(&corners) {
            canvas.triangle(corners, sign);
        }
    }
}

/// The plans on the map, before the traffic; `pavement`: of the airport in view, better than its plan. `brightness`: in percent.
pub fn draw_plans(canvas: &mut Canvas, view: &View, theme: &Theme, plans: &[Plan], pavement: Option<&Pavement>, targets: &[Target], brightness: u8) {
    if !is_shown(view) {
        return;
    }
    let shade = |part: f32| at_brightness(between(theme.land, theme.map_text, part), brightness);
    let (concrete, concrete_edge, axis_color) = (shade(0.045), shade(0.27), shade(0.2));
    let (runway, runway_edge) = (at_brightness(theme.sea, brightness), at_brightness(theme.map_text, brightness));
    let is_near = |plan: &&Plan| {
        let place = plan.strips.first().and_then(|strip| strip.line.first());
        place.is_some_and(|&place| distance_m(place, view.centre) < view.visible_radius_m() + AIRPORT_WITHIN_M)
    };
    if let Some(pavement) = pavement {
        draw_pavement(canvas, view, theme, pavement, brightness);
    }
    for plan in plans.iter().filter(is_near) {
        if pavement.is_none() {
            draw_strips(canvas, view, plan, [concrete, concrete_edge, axis_color, runway, runway_edge]);
        }
        draw_names(canvas, view, plan, targets, runway_edge, shade(0.75));
    }
}

/// Without the files of the map: what the network of its taxiways says.
fn draw_strips(canvas: &mut Canvas, view: &View, plan: &Plan, [concrete, concrete_edge, axis_color, runway, runway_edge]: [Color32; 5]) {
    // all of them wider in the colour of the edge, then all of them again: one outline around the whole
    for (is_runway, margin, color) in [(false, 1.0, concrete_edge), (false, 0.0, concrete), (true, 1.0, runway_edge), (true, 0.0, runway)] {
        plan.strips.iter().filter(|strip| strip.is_runway == is_runway).for_each(|strip| draw_strip(canvas, view, strip, margin, color));
    }
    if view.metres_per_point < AXES_FROM {
        for strip in plan.strips.iter().filter(|strip| !strip.is_runway) {
            canvas.clipped_polyline(strip.line.iter().map(|&place| view.to_screen(place)), Stroke::new(1.0_f32, axis_color), None, view.rect);
        }
    }
    for axis in &plan.runways {
        draw_runway_marks(canvas, view, axis, runway_edge);
    }
}

/// Of the runways, before their thresholds, and of the stands.
fn draw_names(canvas: &mut Canvas, view: &View, plan: &Plan, targets: &[Target], of_runways: Color32, of_stands: Color32) {
    if view.metres_per_point < RUNWAY_NAMES_FROM {
        for axis in &plan.runways {
            let [threshold, end] = [axis.threshold, axis.end].map(|place| view.to_screen(place));
            let place = threshold - (end - threshold).normalized() * 18.0;
            if view.is_visible(place, 20.0) {
                canvas.centred_text(place + vec2(0.0, 4.5), &axis.name, 13.0, true, of_runways);
            }
        }
    }
    if view.metres_per_point < STANDS_FROM {
        for stand in &plan.stands {
            let centre = view.to_screen(stand.position);
            if view.is_visible(centre, 20.0) {
                // above whoever is on it
                let is_taken = targets.iter().any(|target| distance_m(target.position, stand.position) < ON_STAND_M);
                canvas.centred_text(centre + vec2(0.0, if is_taken { -9.0 } else { 3.2 }), &stand.name, 9.0, false, of_stands);
            }
        }
    }
}

/// `margin`: points added on each side.
fn draw_strip(canvas: &mut Canvas, view: &View, strip: &Strip, margin: f32, color: Color32) {
    let width = (strip.width_m / view.metres_per_point).max(1.0) as f32 + 2.0 * margin;
    canvas.clipped_polyline(strip.line.iter().map(|&place| view.to_screen(place)), Stroke::new(width, color), None, view.rect);
    // no notch in the bends; ends are straight, but for those that meet another strip
    if !strip.is_runway && width > 2.0 {
        let last = strip.line.len().saturating_sub(1);
        for (index, &place) in strip.line.iter().enumerate() {
            let is_open_end = (index == 0 && !strip.joins[0]) || (index == last && !strip.joins[1]);
            let corner = view.to_screen(place);
            if !is_open_end && view.is_visible(corner, width) {
                canvas.disc(corner, width / 2.0, color);
            }
        }
    }
}

/// Its middle line, and a tick on its edge each 1,000 ft from that threshold.
fn draw_runway_marks(canvas: &mut Canvas, view: &View, axis: &RunwayAxis, color: Color32) {
    let [threshold, end] = [axis.threshold, axis.end].map(|place| view.to_screen(place));
    let along = (end - threshold).normalized();
    let half_width = (axis.width_m / 2.0 / view.metres_per_point) as f32;
    if view.metres_per_point >= AXES_FROM {
        return;
    }
    let faint = color.gamma_multiply(0.55);
    // each end draws its half, from the middle, so that the dashes meet
    let middle = threshold + (end - threshold) / 2.0;
    canvas.clipped_polyline([middle, threshold + along * half_width], Stroke::new(1.0_f32, faint), Some([10.0, 7.0]), view.rect);
    let left = along.rot90() * -half_width;
    canvas.clipped_polyline([threshold + left, threshold - left], Stroke::new(2.0_f32, color), None, view.rect);
    let length_m = distance_m(axis.threshold, axis.end);
    let step = along * (MARK_EVERY_M / view.metres_per_point) as f32;
    for i in 1..(length_m / MARK_EVERY_M) as usize {
        let edge = threshold + left + step * i as f32;
        canvas.clipped_polyline([edge, edge + left.normalized() * 5.0], Stroke::new(1.0_f32, faint), None, view.rect);
    }
}

/// A runway where somebody is, outlined; it is an alert when somebody else lands on it.
pub fn draw_occupied(canvas: &mut Canvas, view: &View, theme: &Theme, axis: &RunwayAxis, is_alert: bool) {
    let [from, to] = [axis.threshold, axis.end].map(|place| view.to_screen(place));
    let half_width = ((axis.width_m / 2.0 / view.metres_per_point) as f32).max(2.5) + 2.0;
    let beside = (to - from).normalized().rot90() * half_width;
    let (width, color) = if is_alert { (2.0, theme.conflict) } else { (1.0_f32, theme.caution) };
    let outline = [from + beside, to + beside, to - beside, from - beside, from + beside];
    canvas.clipped_polyline(outline, Stroke::new(width, color), None, view.rect);
}

/// `name`: its callsign or its code, empty when nothing answers. Returns what it covers, for the labels of the traffic to avoid.
pub fn draw_target(canvas: &mut Canvas, view: &View, theme: &Theme, target: &Target, name: &str, is_speaking: bool) -> Option<Rect> {
    let centre = view.to_screen(target.position);
    if !is_shown(view) || !view.is_visible(centre, 60.0) {
        return None;
    }
    let color = if name.is_empty() { theme.runway } else { theme.assumed };
    for (index, &place) in target.trail.iter().enumerate() {
        canvas.disc(view.to_screen(place), 1.3, color.gamma_multiply(0.7 - 0.11 * index as f32));
    }
    let forward = view.direction_to_screen(offset([0.0, 0.0], target.heading_deg, 1000.0)).normalized();
    let half_length = (target.length_m / view.metres_per_point) as f32 / 2.0;
    let half_span = (target.span_m / view.metres_per_point) as f32 / 2.0;
    // what it covers at its true size, once that is more than the plot itself
    if half_length > 7.0 {
        let (nose, wing) = (forward * half_length, forward.rot90() * half_span);
        let outline = [centre + nose, centre + wing, centre - nose, centre - wing, centre + nose];
        canvas.polyline(&outline, 1.0, color.gamma_multiply(0.7));
    }
    // where it points; as far as it goes in `VECTOR_S` once it moves
    let ahead = if target.speed_kt > TAXIING_KT { (target.speed_kt * MPS_PER_KNOT * VECTOR_S / view.metres_per_point) as f32 } else { 0.0 };
    canvas.line(centre, centre + forward * ahead.max(half_length.max(9.0)), 1.0, color);
    canvas.rect(Rect::from_center_size(centre, Vec2::splat(5.0)), color, Stroke::NONE);
    if is_speaking {
        canvas.ring(centre, 11.0, 1.6, theme.speaking);
    }
    let mut covered = Rect::from_center_size(centre, Vec2::splat(2.0 * half_length.max(9.0)));
    let speed = if target.speed_kt > TAXIING_KT { format!("{:02.0}", target.speed_kt) } else { String::new() };
    // name, then speed, joined to the plot as the labels of the air are
    let lines: Vec<&str> = [name, &speed].into_iter().filter(|line| !line.is_empty()).collect();
    if !lines.is_empty() {
        let size = theme.label_size - 1.0;
        let corner: Pos2 = centre + vec2(14.0, -14.0 - size * 1.2 * (lines.len() - 1) as f32);
        canvas.line(centre + vec2(4.0, -4.0), centre + vec2(12.0, -12.0), 1.0, color.gamma_multiply(0.5));
        for (index, line) in lines.iter().enumerate() {
            let baseline = corner + vec2(0.0, size * 1.2 * index as f32);
            canvas.text(baseline, line, size, false, color);
            covered = covered.union(Rect::from_min_max(baseline - vec2(0.0, size), baseline + vec2(text_width(line, size), 3.0)));
        }
    }
    Some(covered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_points_are_projected_as_one() {
        let view = View { centre: [221_000.0, -35_000.0], metres_per_point: 0.7, up_deg: 37.0, ..View::default() };
        let to_screen = Projection::new(&view);
        for place in [[221_000.0, -35_000.0], [222_345.6, -36_789.0], [218_000.0, -31_000.0]] {
            assert!(to_screen.at(place).distance(view.to_screen(place)) < 0.01);
        }
    }

    #[test]
    fn nothing_of_the_ground_is_drawn_from_far() {
        let target = Target { length_m: 15.0, span_m: 10.0, ..Target::default() };
        let covered = |metres_per_point| draw_target(&mut Canvas::new(), &View { metres_per_point, ..View::default() }, &Theme::night(), &target, "4201", false);
        assert!(covered(200.0).is_none());
        // its label with it
        assert!(covered(2.0).is_some_and(|covered| covered.width() > 40.0));
    }
}
