//! Distance against speed around the aircraft: one line for each cell of distance, the nearest in front. The ground stands still in the
//! middle, and hides what is no faster than it.

use super::target_name;
use crate::app::App;
use crate::charts;
use egui::{Align2, Color32, Pos2, Rect, Sense, Ui, pos2, vec2};
use i18n::tr;
use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT};
use radar::inspection::{EchoStudy, RangeDoppler};
use scope::{Canvas, Theme, View};
use std::sync::Arc;
use ui::theme;

/// Under this, in decibels over the noise, everything is flat.
const FLOOR_DB: f32 = -6.0;
/// The greatest echo of the ground takes this many.
const HIGHEST_DB: f32 = 58.0;
/// From there on, the echo of the ground is one.
const GROUND_DB: f32 = 15.0;
const TEXT_LEFT: f32 = 74.0;
const TEXT_RIGHT: f32 = 84.0;

fn study(app: &App) -> Option<&Arc<EchoStudy>> {
    app.session.as_ref()?.moment.study.as_ref().filter(|study| study.radar == app.inspector.radar)
}

pub fn note(app: &App) -> String {
    let Some((name, speeds)) = target_name(app).zip(study(app).and_then(|study| study.speeds.as_ref())) else { return String::new() };
    tr!("{pulses} pulses around {name}, one line for each {cell} m", pulses = speeds.pulses, name = name, cell = speeds.cell_m.round())
}

/// Slower than this towards the radar or away from it, it stands still for whoever reads.
const STILL_KT: f64 = 5.0;

/// What the lines depend on.
#[derive(PartialEq)]
pub struct Key {
    /// Held, so that no other study takes its place in memory.
    study: Arc<EchoStudy>,
    plot: Rect,
    caution: Color32,
}

/// Where each line stands, and how high a decibel is.
struct Relief {
    plot: Rect,
    row_step: f32,
    per_db: f32,
}

impl Relief {
    fn new(plot: Rect, speeds: &RangeDoppler) -> Relief {
        // lines go up by half of the chart, and the ground stands over the last one
        let row_step = plot.height() * 0.5 / speeds.cells as f32;
        Relief { plot, row_step, per_db: plot.height() * 0.5 / (HIGHEST_DB - FLOOR_DB) }
    }

    fn baseline(&self, cell: usize) -> f32 {
        self.plot.bottom() - cell as f32 * self.row_step
    }

    fn point(&self, speeds: &RangeDoppler, cell: usize, speed: usize) -> Pos2 {
        let decibels = speeds.strength_db[cell * speeds.speeds + speed].clamp(FLOOR_DB, HIGHEST_DB);
        pos2(self.plot.left() + self.plot.width() * speed as f32 / (speeds.speeds - 1) as f32, self.baseline(cell) - (decibels - FLOOR_DB) * self.per_db)
    }
}

/// The part of a line that is above what stands in front of it. `horizon`: the highest place so far of each speed.
fn draw_line(canvas: &mut Canvas, line: &[Pos2], horizon: &mut [f32], width: f32, color: egui::Color32) {
    for (i, ends) in line.windows(2).enumerate() {
        let hidden = [ends[0].y - horizon[i], ends[1].y - horizon[i + 1]];
        // where it goes behind, or comes out
        let crossing = || ends[0].lerp(ends[1], hidden[0] / (hidden[0] - hidden[1]));
        match hidden.map(|depth| depth > 0.0) {
            [false, false] => canvas.line(ends[0], ends[1], width, color),
            [false, true] => canvas.line(ends[0], crossing(), width, color),
            [true, false] => canvas.line(crossing(), ends[1], width, color),
            [true, true] => {}
        }
    }
    for (highest, place) in horizon.iter_mut().zip(line) {
        *highest = highest.min(place.y);
    }
}

fn draw_lines(canvas: &mut Canvas, relief: &Relief, speeds: &RangeDoppler, chosen_cell: usize, caution: Color32) {
    let line = |cell: usize| -> Vec<Pos2> { (0..speeds.speeds).map(|speed| relief.point(speeds, cell, speed)).collect() };
    let mut horizon = vec![f32::INFINITY; speeds.speeds];
    for cell in (0..speeds.cells).filter(|cell| *cell != chosen_cell) {
        // the farther, the fainter
        let strength = 0.95 - 0.6 * cell as f32 / speeds.cells as f32;
        draw_line(canvas, &line(cell), &mut horizon, 1.0, charts::BLUE.gamma_multiply(strength));
    }
    // that of the aircraft, whole, over all the others
    canvas.polyline(&line(chosen_cell), 1.7, caution);
}

/// "P4019, 290 kt towards the radar, folded to −44 kt".
fn speed_text(name: &str, closing_mps: f64, fastest_mps: f64) -> String {
    let speed_kt = closing_mps / MPS_PER_KNOT;
    if speed_kt.abs() < STILL_KT {
        return tr!("{name}, still", name = name);
    }
    let speed = i18n::group_digits(speed_kt.abs().round() as i64);
    let folded = charts::signed(folded_mps(closing_mps, fastest_mps) / MPS_PER_KNOT, 0);
    match (speed_kt > 0.0, closing_mps.abs() > fastest_mps) {
        (true, false) => tr!("{name}, {speed} kt towards the radar", name = name, speed = speed),
        (false, false) => tr!("{name}, {speed} kt away from the radar", name = name, speed = speed),
        (true, true) => tr!("{name}, {speed} kt towards the radar, folded to {folded} kt", name = name, speed = speed, folded = folded),
        (false, true) => tr!("{name}, {speed} kt away from the radar, folded to {folded} kt", name = name, speed = speed, folded = folded),
    }
}

/// The speed that is read for a true one: the same, more or less a whole number of folds.
fn folded_mps(closing_mps: f64, fastest_mps: f64) -> f64 {
    (closing_mps + fastest_mps).rem_euclid(2.0 * fastest_mps) - fastest_mps
}

pub fn show(app: &mut App, ui: &mut Ui, body: Rect) {
    ui.painter().rect_filled(body, 0.0, charts::PLOT_GROUND);
    if !app.inspector.has_aircraft() {
        return charts::message(ui, body, tr!("Choose an aircraft to see its speed"));
    }
    let study = study(app).cloned();
    let Some((study, speeds)) = study.as_ref().and_then(|study| Some((study, study.speeds.as_ref()?))) else {
        return charts::message(ui, body, tr!("The beam has not passed over this aircraft"));
    };
    let plot = Rect::from_min_max(body.min + vec2(TEXT_LEFT, 26.0), body.max - vec2(TEXT_RIGHT, 29.0));
    if plot.width() < 60.0 || plot.height() < 40.0 {
        return;
    }
    let relief = Relief::new(plot, speeds);
    let chosen_cell = (((study.distance_m - speeds.first_m) / speeds.cell_m) as usize).min(speeds.cells - 1);
    let caution = app.theme.caution;
    let mut canvas = Canvas::new();
    let key = Key { study: study.clone(), plot, caution };
    app.inspector.speeds.draw(&mut canvas, key, |canvas| draw_lines(canvas, &relief, speeds, chosen_cell, caution));
    // the aircraft: the highest place of its line that is not the ground
    let shown = ((folded_mps(study.closing_mps, speeds.fastest_mps) / speeds.fastest_mps + 1.0) / 2.0) as f32;
    let peak = relief.point(speeds, chosen_cell, (shown * (speeds.speeds - 1) as f32).round() as usize);
    canvas.disc(peak, 5.0, charts::PLOT_GROUND);
    canvas.disc(peak, 4.0, caution);
    let ground = Theme { land: charts::PLOT_GROUND, ..app.theme.clone() };
    scope::render::paint(ui.painter(), &View { rect: body, ..View::default() }, None, &ground, canvas);

    let fastest_kt = speeds.fastest_mps / MPS_PER_KNOT;
    let step_kt = charts::round_step(2.0 * fastest_kt, 5.0, 5.0);
    let steps = (fastest_kt / step_kt) as i32;
    for step in -steps..=steps {
        let speed_kt = f64::from(step) * step_kt;
        let x = plot.left() + plot.width() * ((speed_kt / fastest_kt + 1.0) / 2.0) as f32;
        ui.painter().vline(x, plot.bottom() + 3.0..=plot.bottom() + 7.0, egui::Stroke::new(1.0_f32, theme::WEAK));
        charts::text(ui, pos2(x, plot.bottom() + 16.0), Align2::CENTER_CENTER, &charts::signed(speed_kt, 0), 11.0, theme::WEAK);
    }
    charts::text(ui, pos2(plot.right() + 14.0, plot.bottom() + 16.0), Align2::LEFT_CENTER, tr!("knots"), 11.0, theme::WEAK);
    for (cell, is_unit) in [(0, false), (speeds.cells / 2, true), (speeds.cells - 1, false)] {
        let distance_nm = (speeds.first_m + cell as f64 * speeds.cell_m) / METRES_PER_NM;
        let label = if is_unit { "NM".to_string() } else { i18n::format_decimal(distance_nm, 1) };
        charts::text(ui, pos2(plot.left() - 9.0, relief.baseline(cell)), Align2::RIGHT_CENTER, &label, 11.0, theme::WEAK);
    }
    // behind a ridge there may be none
    let has_ground = (0..speeds.cells).filter(|cell| cell.abs_diff(chosen_cell) > 2).any(|cell| speeds.strength_db[cell * speeds.speeds + speeds.speeds / 2] > GROUND_DB);
    if has_ground {
        charts::text(ui, pos2(plot.center().x - 0.13 * plot.width(), body.top() + 18.0), Align2::RIGHT_CENTER, tr!("The ground, still"), 12.0, theme::MENU_TEXT);
    }
    let name = target_name(app).unwrap_or_default();
    let says = if study.pulse_db < 0.0 { tr!("{name}, lost in the noise", name = name) } else { speed_text(&name, study.closing_mps, speeds.fastest_mps) };
    // on its side of the ground, on as many lines as that takes: over the ground nobody could read it
    let half_ground = 0.1 * plot.width();
    let (from, to) = if shown >= 0.5 { (plot.center().x + half_ground, body.right() - 6.0) } else { (body.left() + 6.0, plot.center().x - half_ground) };
    let words = ui.painter().layout(says, egui::FontId::proportional(12.0), caution, to - from);
    let wanted = if shown >= 0.5 { peak.x + 10.0 } else { peak.x - 10.0 - words.size().x };
    let place = Rect::from_min_size(pos2(wanted.min(to - words.size().x).max(from), (peak.y - 7.0 - words.size().y).max(body.top() + 4.0)), words.size());
    ui.painter().rect_filled(place.expand(2.0), 2.0, charts::PLOT_GROUND.gamma_multiply(0.75));
    ui.painter().galley(place.min, words, caution);
    let apart = tr!("For this radar, speeds {step} kt apart are the same: a fast aircraft is read among the slow ones", step = (2.0 * fastest_kt).round());
    ui.interact(plot, ui.id().with("speeds"), Sense::hover()).on_hover_text_at_pointer(apart);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_speed_is_said_with_the_true_one() {
        let kt = |speed: f64| speed * MPS_PER_KNOT;
        assert_eq!(speed_text("P1", kt(2.0), kt(50.0)), "P1, still");
        assert_eq!(speed_text("P1", kt(30.0), kt(50.0)), "P1, 30 kt towards the radar");
        assert!((folded_mps(kt(256.0), kt(50.0)) - kt(-44.0)).abs() < 1e-9 && (folded_mps(kt(-30.0), kt(50.0)) - kt(-30.0)).abs() < 1e-9);
        let said = speed_text("P1", kt(256.0), kt(50.0));
        assert!(said.starts_with("P1, 256 kt towards the radar, folded to") && said.ends_with("44 kt"), "{said}");
    }

    #[test]
    fn a_line_goes_behind_those_in_front() {
        let line = |heights: [f32; 4]| -> Vec<Pos2> { heights.iter().enumerate().map(|(i, height)| pos2(i as f32 * 10.0, 100.0 - height)).collect() };
        let mut canvas = Canvas::default();
        let mut horizon = vec![f32::INFINITY; 4];
        draw_line(&mut canvas, &line([10.0, 50.0, 10.0, 10.0]), &mut horizon, 1.0, egui::Color32::WHITE);
        assert_eq!(canvas.instances.len(), 3);
        canvas.clear();
        draw_line(&mut canvas, &line([20.0, 20.0, 20.0, 5.0]), &mut horizon, 1.0, egui::Color32::WHITE);
        // seen until it meets the hill, then after it, then under the first line
        assert_eq!(canvas.instances.iter().map(|line| [line.a[0], line.b[0]].map(|x| (x * 10.0).round() / 10.0)).collect::<Vec<_>>(), [[0.0, 2.5], [17.5, 20.0], [20.0, 26.7]]);
        assert_eq!(horizon, [80.0, 50.0, 80.0, 90.0]);
    }
}
