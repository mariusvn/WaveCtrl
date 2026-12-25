//! The terrain between the chosen radar and the chosen point, cut open: what lies under the line of sight is hidden.

use super::{is_working, radars};
use crate::app::App;
use crate::widgets;
use egui::{Align2, Color32, FontId, Mesh, Pos2, Sense, Shape, Stroke, Ui, Vec2};
use i18n::tr;
use picture::geometry::{self, METRES_PER_FOOT, METRES_PER_NM};
use ui::theme;

const LINE: Color32 = Color32::from_rgb(0x5e, 0x8d, 0xf6);
const GROUND: Color32 = Color32::from_rgb(0x2b, 0x34, 0x3a);
const GROUND_LINE: Color32 = Color32::from_rgb(0x71, 0x82, 0x8a);
const GRID: Color32 = Color32::from_rgb(0x2a, 0x2e, 0x34);
/// The drawing goes a little beyond the point.
const BEYOND: f64 = 1.12;

/// The area between two lines that have the same x.
fn band(upper: &[Pos2], lower: &[Pos2], color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for (above, below) in upper.iter().zip(lower) {
        let first = mesh.vertices.len() as u32;
        mesh.colored_vertex(*above, color);
        mesh.colored_vertex(*below, color);
        if first >= 2 {
            mesh.add_triangle(first - 2, first - 1, first);
            mesh.add_triangle(first - 1, first, first + 1);
        }
    }
    Shape::mesh(mesh)
}

/// The first of 1, 2, 5, 10… times `unit` that gives at most `most` steps.
fn round_step(whole: f64, unit: f64, most: f64) -> f64 {
    let mut step = unit;
    for factor in [2.0, 2.5, 2.0].into_iter().cycle() {
        if whole / step <= most {
            break;
        }
        step *= factor;
    }
    step
}

pub fn show(app: &App, ui: &mut Ui) {
    let (Some(session), Some(point)) = (&app.session, app.coverage.point) else { return ui::panels::message(ui, tr!("Click the map to choose a point")) };
    let Some(radar) = radars(app).get(app.coverage.chosen_radar) else { return };
    if !is_working(radar) {
        return ui::panels::message(ui, tr!("This radar is lost"));
    }
    let terrain = &session.player.world.terrain;
    let to_point_m = geometry::distance_m(radar.position, point);
    let end = [0, 1].map(|axis| radar.position[axis] + (point[axis] - radar.position[axis]) * BEYOND);
    let profile = radar::sight_profile(terrain, radar.position, radar.antenna_altitude_m, end);
    if profile.len() < 2 {
        return;
    }
    let sight = radar::lowest_visible(terrain, radar.position, radar.antenna_altitude_m, point);

    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ui.available_height().max(150.0)), Sense::hover());
    let (left, right, top, bottom) = (rect.left() + 60.0, rect.right() - 30.0, rect.top() + 8.0, rect.bottom() - 26.0);
    let whole_nm = to_point_m * BEYOND / METRES_PER_NM;
    let highest_ft = profile.iter().map(|point| point.line_m.max(point.ground_m)).fold(0.0, f64::max).max(300.0) / METRES_PER_FOOT * 1.35;
    let x_of = |distance_m: f64| left + (right - left) * (distance_m / METRES_PER_NM / whole_nm) as f32;
    let y_of = |altitude_m: f64| bottom - (bottom - top) * (altitude_m / METRES_PER_FOOT / highest_ft) as f32;
    let painter = ui.painter();
    let small = FontId::proportional(11.0);

    let height_step_ft = round_step(highest_ft, 500.0, 4.5);
    for i in 1..=(highest_ft / height_step_ft) as u32 {
        let height_ft = i as f64 * height_step_ft;
        let y = y_of(height_ft * METRES_PER_FOOT);
        painter.hline(left..=right, y, Stroke::new(1.0_f32, GRID));
        painter.text(egui::pos2(left - 10.0, y), Align2::RIGHT_CENTER, i18n::group_digits(height_ft as i64), small.clone(), theme::WEAK);
    }
    let points = |altitude_m: fn(&radar::ProfilePoint) -> f64| -> Vec<Pos2> { profile.iter().map(|point| egui::pos2(x_of(point.distance_m), y_of(altitude_m(point)))).collect() };
    let ground = points(|point| point.ground_m);
    let line = points(|point| point.line_m);
    let sea: Vec<Pos2> = ground.iter().map(|point| egui::pos2(point.x, bottom)).collect();
    painter.add(band(&line, &ground, Color32::from_rgb(0xc1, 0x12, 0x1c).gamma_multiply(0.28)));
    painter.add(band(&ground, &sea, GROUND));
    painter.line(ground, Stroke::new(1.2_f32, GROUND_LINE));
    painter.line(line, Stroke::new(1.6_f32, LINE));

    let point_place = egui::pos2(x_of(to_point_m), y_of(sight.lowest_visible_m));
    painter.vline(point_place.x, top..=bottom, Stroke::new(1.0_f32, app.theme.caution));
    painter.circle_filled(point_place, 4.5, LINE);
    let sees_from = tr!("{radar} sees from {height}", radar = radar.name, height = widgets::feet(sight.lowest_visible_m / METRES_PER_FOOT));
    painter.text(point_place + egui::vec2(-11.0, -12.0), Align2::RIGHT_CENTER, sees_from, FontId::proportional(12.5), Color32::from_rgb(0xd3, 0xe0, 0xff));
    let is_near_the_end = point_place.x + 90.0 > rect.right();
    let (align, shift) = if is_near_the_end { (Align2::RIGHT_CENTER, -9.0) } else { (Align2::LEFT_CENTER, 9.0) };
    painter.text(egui::pos2(point_place.x + shift, top + 22.0), align, tr!("Chosen point"), FontId::proportional(12.5), app.theme.caution);
    painter.text(egui::pos2(left + 33.0, bottom - 20.0), Align2::LEFT_CENTER, tr!("Seen above the blue line"), FontId::proportional(12.5), Color32::from_rgb(0x8f, 0xb2, 0xfa));

    let distance_step_nm = round_step(whole_nm, 1.0, 9.0);
    for i in 0..=(whole_nm / distance_step_nm) as u32 {
        let distance_nm = i as f64 * distance_step_nm;
        painter.text(egui::pos2(x_of(distance_nm * METRES_PER_NM), bottom + 14.0), Align2::CENTER_CENTER, distance_nm.to_string(), small.clone(), theme::WEAK);
    }
}

#[cfg(test)]
mod tests {
    use super::round_step;

    #[test]
    fn steps_are_round() {
        assert_eq!([4.0, 40.0, 90.0, 250.0].map(|whole| round_step(whole, 1.0, 9.0)), [1.0, 5.0, 10.0, 50.0]);
    }
}
