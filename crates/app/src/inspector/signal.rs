//! The signal along the beam, before and after the filters, and the threshold that an echo must pass.

use super::{bearing_deg, target_name, target_place, working_radar};
use crate::app::App;
use crate::charts;
use egui::{Align2, Color32, Pos2, Rect, Stroke, Ui, pos2, vec2};
use i18n::tr;
use picture::RadarStatus;
use picture::geometry::distance_m;
use radar::inspection::{Beam, SignalLine};
use scope::{Canvas, Theme, View};
use std::sync::Arc;
use ui::theme;

const HIGHEST_DB: f32 = 80.0;
const THRESHOLD: Color32 = theme::WARN;
const GROUND: Color32 = theme::APP_BG;

/// The threshold is drawn as the highest of this many cells on each side: from cell to cell it jumps, and would hide what passes it.
const ENVELOPE_CELLS: usize = 4;
/// Cells on each side of the strongest one that are drawn as the echo.
const ECHO_CELLS: usize = 2;

/// What the lines depend on.
#[derive(PartialEq)]
pub struct Key {
    /// Held, so that no other one takes its place in memory.
    beam: Arc<Beam>,
    plot: Rect,
    range_m: f64,
    strongest: Option<usize>,
    caution: Color32,
}

/// The highest threshold around each cell; at an echo its own, or it would not seem to pass.
fn envelope(threshold_db: &[f32], strongest: Option<usize>) -> Vec<f32> {
    let around = |cell: usize| cell.saturating_sub(ENVELOPE_CELLS)..(cell + ENVELOPE_CELLS + 1).min(threshold_db.len());
    let highest = |cell: usize| threshold_db[around(cell)].iter().copied().fold(f32::MIN, f32::max);
    let own = |cell: usize| strongest.filter(|strongest| cell.abs_diff(*strongest) <= ENVELOPE_CELLS).map(|strongest| threshold_db[strongest]);
    (0..threshold_db.len()).map(|cell| own(cell).unwrap_or_else(|| highest(cell))).collect()
}

fn draw_lines(canvas: &mut Canvas, signal: &SignalLine, axes: &charts::Axes, strongest: Option<usize>, caution: Color32) {
    let place = |cell: usize, decibels: f32| pos2(axes.x((cell as f64 + 0.5) * signal.cell_m), axes.y(decibels.clamp(0.0, HIGHEST_DB).into()));
    let places = |values: &[f32]| values.iter().enumerate().map(|(cell, decibels)| place(cell, *decibels)).collect::<Vec<_>>();
    canvas.polyline(&places(&signal.raw_db), 1.0, charts::GREY);
    canvas.polyline(&places(&envelope(&signal.threshold_db, strongest)), 1.0, THRESHOLD);
    canvas.polyline(&places(&signal.filtered_db), 1.2, charts::BLUE);
    if let Some(strongest) = strongest {
        let echo = strongest.saturating_sub(ECHO_CELLS)..(strongest + ECHO_CELLS + 1).min(signal.filtered_db.len());
        let echo: Vec<Pos2> = echo.map(|cell| place(cell, signal.filtered_db[cell])).collect();
        canvas.polyline(&echo, 2.0, caution);
    }
}

/// The cell of the aircraft that rises most over its threshold: it moved a little since the beam passed.
fn strongest_cell(app: &App, radar: &RadarStatus, signal: &SignalLine) -> Option<usize> {
    let from_radar_m = distance_m(radar.position, target_place(app)?);
    let count = signal.filtered_db.len();
    if from_radar_m > radar.echo_range_m || count == 0 {
        return None;
    }
    let cell = ((from_radar_m / signal.cell_m) as usize).min(count - 1);
    let over_db = |cell: usize| signal.filtered_db[cell] - signal.threshold_db[cell];
    (cell.saturating_sub(4)..(cell + 5).min(count)).max_by(|&a, &b| over_db(a).total_cmp(&over_db(b)))
}

pub fn show(app: &mut App, ui: &mut Ui, body: Rect) {
    ui.painter().rect_filled(body, 0.0, GROUND);
    let Some(radar) = working_radar(app).cloned() else { return };
    let Some(beam) = app.session.as_ref().and_then(|session| session.moment.beam.clone()).filter(|beam| beam.radar == app.inspector.radar) else { return };
    if bearing_deg(app).is_none() {
        return;
    }
    let plot = Rect::from_min_max(body.min + vec2(46.0, 13.0), body.max - vec2(17.0, 27.0));
    let axes = charts::Axes { plot, range_m: radar.echo_range_m, ceiling_m: HIGHEST_DB.into() };
    // hundreds of short pieces: the renderer of the scope takes them as they are
    let mut canvas = Canvas::new();
    let steps_db = || (0..=HIGHEST_DB as usize).step_by(if plot.height() < 90.0 { 40 } else { 20 });
    for decibels in steps_db() {
        let y = axes.y(decibels as f64).round() + 0.5;
        canvas.line(pos2(plot.left(), y), pos2(plot.right(), y), 1.0, charts::GRID);
    }
    let signal = &beam.signal;
    let strongest = strongest_cell(app, &radar, signal);
    let caution = app.theme.caution;
    let key = Key { beam: beam.clone(), plot, range_m: axes.range_m, strongest, caution };
    app.inspector.signal.draw(&mut canvas, key, |canvas| draw_lines(canvas, signal, &axes, strongest, caution));
    let ground = Theme { land: GROUND, ..app.theme.clone() };
    scope::render::paint(ui.painter(), &View { rect: body, ..View::default() }, None, &ground, canvas);
    for decibels in steps_db() {
        let y = axes.y(decibels as f64);
        charts::text(ui, pos2(plot.left() - 7.0, y), Align2::RIGHT_CENTER, &decibels.to_string(), 11.0, theme::WEAK);
    }
    axes.draw_distances(ui);
    draw_legend(ui, plot);
    let Some((name, strongest)) = target_name(app).zip(strongest) else { return };
    let passes = signal.filtered_db[strongest] >= signal.threshold_db[strongest];
    let peak = pos2(axes.x((strongest as f64 + 0.5) * signal.cell_m), axes.y(signal.filtered_db[strongest].clamp(0.0, HIGHEST_DB).into()));
    ui.painter().circle(peak, 4.0, app.theme.caution, Stroke::new(2.0_f32, theme::APP_BG));
    let study = app.session.as_ref().and_then(|session| session.moment.study.as_ref()).filter(|study| study.radar == app.inspector.radar);
    let is_seen_otherwise = study.and_then(|study| study.passes.last()).is_some_and(|pass| pass.is_seen);
    // of a mission that goes on, the strength of one aircraft is not told: only where it should be
    let says = match (app.session.as_ref().is_some_and(|session| session.is_live()), passes) {
        (true, _) => name,
        (false, true) => tr!("{name} passes the threshold", name = name),
        // this is one burst of pulses among those of the passage, each at its own rate
        (false, false) if is_seen_otherwise => tr!("{name}: hidden from this burst, seen by the next", name = name),
        (false, false) => tr!("{name} does not pass the threshold", name = name),
    };
    let is_left = peak.x + 190.0 > plot.right();
    let (align, shift) = if is_left { (Align2::RIGHT_CENTER, -9.0) } else { (Align2::LEFT_CENTER, 9.0) };
    // under the legend
    let words = crate::control::draw::cut(ui, &says, egui::FontId::proportional(12.0), app.theme.caution, 260.0);
    let place = align.anchor_size(pos2(peak.x + shift, (peak.y.min(axes.y(signal.threshold_db[strongest].into())) - 11.0).max(plot.top() + 26.0)), words.size());
    ui.painter().rect_filled(place.expand2(vec2(3.0, 0.0)), 2.0, theme::APP_BG.gamma_multiply(0.75));
    ui.painter().galley(place.min, words, theme::TEXT);
}

fn draw_legend(ui: &Ui, plot: Rect) {
    let entries = [(tr!("Received"), charts::GREY), (tr!("Filtered"), charts::BLUE), (tr!("Threshold"), THRESHOLD)];
    let galleys = entries.map(|(name, color)| (ui.painter().layout_no_wrap(name.to_string(), charts::small(), theme::MENU_TEXT), color));
    const LINE: f32 = 16.0;
    const GAP: f32 = 18.0;
    let width: f32 = galleys.iter().map(|(galley, _)| galley.size().x + LINE + 6.0 + GAP).sum();
    let place = Rect::from_min_size(pos2(plot.right() - width, plot.top() - 7.0), vec2(width, 20.0));
    ui.painter().rect_filled(place, 0.0, theme::APP_BG.gamma_multiply(0.85));
    let mut left = place.left() + 6.0;
    for (galley, color) in galleys {
        ui.painter().hline(left..=left + LINE, place.center().y, Stroke::new(2.0_f32, color));
        let at = pos2(left + LINE + 6.0, place.center().y - galley.size().y / 2.0);
        left = at.x + galley.size().x + GAP;
        ui.painter().galley(at, galley, theme::MENU_TEXT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_threshold_goes_over_its_jumps_and_leaves_the_echo_alone() {
        let mut threshold_db = vec![10.0; 40];
        (threshold_db[20], threshold_db[23]) = (40.0, 30.0);
        let free = envelope(&threshold_db, None);
        assert_eq!((free[15], free[16], free[24], free[25], free[28]), (10.0, 40.0, 40.0, 30.0, 10.0));
        let with_echo = envelope(&threshold_db, Some(21));
        assert_eq!((with_echo[16], with_echo[17], with_echo[25], with_echo[26]), (40.0, 10.0, 10.0, 30.0));
    }
}
