//! The signal along the beam, before and after the filters, and the threshold that an echo must pass.

use super::{bearing_deg, target_name, target_place, working_radar};
use crate::app::App;
use crate::charts;
use egui::{Align2, Color32, Rect, Stroke, Ui, pos2, vec2};
use i18n::tr;
use picture::geometry::distance_m;
use scope::{Canvas, Theme, View};
use ui::theme;

const HIGHEST_DB: f32 = 80.0;
const THRESHOLD: Color32 = theme::WARN;
const GROUND: Color32 = theme::APP_BG;

pub fn show(app: &mut App, ui: &mut Ui, body: Rect) {
    ui.painter().rect_filled(body, 0.0, GROUND);
    let Some(radar) = working_radar(app) else { return };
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
    let place = |(cell, decibels): (usize, f32)| pos2(axes.x((cell as f64 + 0.5) * signal.cell_m), axes.y(decibels.clamp(0.0, HIGHEST_DB).into()));
    for (values, width, color) in [(&signal.raw_db, 1.0_f32, charts::GREY), (&signal.filtered_db, 1.2, charts::BLUE), (&signal.threshold_db, 1.6, THRESHOLD)] {
        let mut places = values.iter().copied().enumerate().map(place);
        let Some(mut from) = places.next() else { continue };
        for to in places {
            canvas.line(from, to, width, color);
            from = to;
        }
    }
    let ground = Theme { land: GROUND, ..app.theme.clone() };
    scope::render::paint(ui.painter(), &View { rect: body, ..View::default() }, None, &ground, canvas);
    for decibels in steps_db() {
        let y = axes.y(decibels as f64);
        charts::text(ui, pos2(plot.left() - 7.0, y), Align2::RIGHT_CENTER, &decibels.to_string(), 11.0, theme::WEAK);
    }
    axes.draw_distances(ui);
    draw_legend(ui, plot);
    let Some((name, place)) = target_name(app).zip(target_place(app)) else { return };
    let from_radar_m = distance_m(radar.position, place);
    if from_radar_m > axes.range_m || signal.filtered_db.is_empty() {
        return;
    }
    // the strongest cell of its echo
    let cell = ((from_radar_m / signal.cell_m) as usize).min(signal.filtered_db.len() - 1);
    // it moved a little since the beam passed
    let cells = cell.saturating_sub(4)..(cell + 5).min(signal.filtered_db.len());
    let over_db = |cell: usize| signal.filtered_db[cell] - signal.threshold_db[cell];
    let strongest = cells.max_by(|&a, &b| over_db(a).total_cmp(&over_db(b))).unwrap_or(cell);
    let passes = signal.filtered_db[strongest] >= signal.threshold_db[strongest];
    let peak = pos2(axes.x((strongest as f64 + 0.5) * signal.cell_m), axes.y(signal.filtered_db[strongest].clamp(0.0, HIGHEST_DB).into()));
    ui.painter().circle(peak, 4.0, app.theme.caution, Stroke::new(2.0_f32, theme::APP_BG));
    // of a mission that goes on, the strength of one aircraft is not told: only where it should be
    let says = match (app.session.as_ref().is_some_and(|session| session.is_live()), passes) {
        (true, _) => name,
        (false, true) => tr!("{name} passes", name = name),
        (false, false) => tr!("{name} does not pass", name = name),
    };
    let is_left = peak.x + 130.0 > plot.right();
    let (align, shift) = if is_left { (Align2::RIGHT_CENTER, -9.0) } else { (Align2::LEFT_CENTER, 9.0) };
    // under the legend
    let words = crate::control::draw::cut(ui, &says, egui::FontId::proportional(12.0), app.theme.caution, 200.0);
    let place = align.anchor_size(pos2(peak.x + shift, (peak.y - 9.0).max(plot.top() + 26.0)), words.size());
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

