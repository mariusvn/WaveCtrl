//! Debrief: what was seen, what was hidden and why. The only view that reads the truth, once the work is over.

mod summary;
mod timeline;
pub mod words;

use crate::app::App;
use crate::mode::{Mode, Panel};
use crate::widgets::{self, Cell, Column};
use crate::control::draw::{self, ButtonKind};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::geometry::{self, METRES_PER_FOOT, METRES_PER_NM, MPS_PER_KNOT};
use radar::inspection::{Aim, Attempts};
use radar::{Hidden, Reason};
use scope::Canvas;
use scope::canvas::text_width;
use scope::traffic::Traffic;
use summary::Summary;
use ui::theme;

const BOX_FILL: Color32 = Color32::from_rgb(0x1a, 0x16, 0x22);
const NAME: Color32 = Color32::from_rgb(0xe6, 0xd3, 0xff);
const NAME_IN_TABLE: Color32 = Color32::from_rgb(0xd9, 0xba, 0xff);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Shown {
    WhatYouSaw,
    #[default]
    Both,
    WhatNoRadarSaw,
}

#[derive(Default)]
pub struct State {
    shown: Shown,
    /// Kind of the hidden aircraft whose reasons are detailed, and where it was: the truth's identifiers stop at the radar.
    chosen: Option<(String, picture::Flat)>,
    /// The radar whose turns are drawn, by its name; none: the one that came nearest to seeing it.
    radar: Option<String>,
    summary: Option<Summary>,
    /// Without any aircraft, for "What no radar saw": the labels wait in the other one.
    empty_traffic: Traffic,
}

/// Whether the scope shows more than the radars gave.
pub fn shows_unseen(app: &App) -> bool {
    app.debrief.shown != Shown::WhatYouSaw
}

fn hidden(app: &App) -> &[Hidden] {
    app.session.as_ref().map_or(&[], |session| &session.moment.hidden)
}

/// The one chosen, followed from moment to moment by its kind and its place; the first one by default.
fn chosen_index(app: &App) -> Option<usize> {
    let hidden = hidden(app);
    let Some((kind, position)) = &app.debrief.chosen else { return (!hidden.is_empty()).then_some(0) };
    let distance_m = |i: &usize| geometry::distance_m(hidden[*i].position, *position);
    (0..hidden.len()).filter(|&i| hidden[i].kind == *kind).min_by(|a, b| distance_m(a).total_cmp(&distance_m(b))).or((!hidden.is_empty()).then_some(0))
}

/// The aircraft of which this view explains why nobody sees it.
pub fn explained(app: &App) -> Option<(String, picture::Flat)> {
    let is_explained = !app.panels_hidden && app.arrangements[Mode::Debrief as usize].state(Panel::Why as usize).open;
    chosen_index(app).filter(|_| is_explained).map(|i| &hidden(app)[i]).map(|aircraft| (aircraft.kind.clone(), aircraft.position))
}

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    crate::bars::tool_palette(app, ui);
    follow_summary(app, ui);
    if !app.panels_hidden {
        crate::panels::docks(app, ui, "Debrief");
    }
    let shown = app.debrief.shown;
    let on_scope = if shown == Shown::WhatYouSaw { Vec::new() } else { unseen_on_scope(app) };
    app.obstacles.extend(on_scope.iter().filter_map(|unseen| Some(unseen.explanation.as_ref()?.rect)));
    let nothing: &[picture::Contact] = &[];
    let contacts = (shown == Shown::WhatNoRadarSaw).then_some(nothing);
    if contacts.is_some() {
        std::mem::swap(&mut app.traffic, &mut app.debrief.empty_traffic);
    }
    let (response, click) = crate::scope_area::show(app, ui, contacts, crate::plugins::on_scope::draw, |app, canvas| draw_hidden(app, canvas, &on_scope));
    if let Some(at) = click.as_ref().and(response.interact_pointer_pos())
        && let Some(unseen) = on_scope.iter().find(|unseen| unseen.is_at(at))
    {
        let aircraft = &hidden(app)[unseen.index];
        app.debrief.chosen = Some((aircraft.kind.clone(), aircraft.position));
    } else {
        crate::work::follow(app, ui, &response, click);
    }
    if contacts.is_some() {
        std::mem::swap(&mut app.traffic, &mut app.debrief.empty_traffic);
    }
    switches(app, ui, response.rect);
}

fn follow_summary(app: &mut App, ui: &Ui) {
    let Some(session) = &app.session else { return };
    if app.debrief.summary.as_ref().is_some_and(|summary| !summary.is_about(session)) {
        app.debrief.chosen = None;
    }
    if app.debrief.summary.as_ref().is_none_or(|summary| !summary.is_of(session)) {
        app.debrief.summary = Some(Summary::start(session, app.debrief.summary.as_ref(), ui.ctx()));
    }
    if let Some(summary) = &mut app.debrief.summary {
        summary.receive();
    }
}

/// An aircraft that no radar saw, on the scope.
struct Unseen {
    /// In `hidden`.
    index: usize,
    symbol: Pos2,
    trail_end: Pos2,
    explanation: Option<Explanation>,
}

impl Unseen {
    fn is_at(&self, pointer: Pos2) -> bool {
        self.symbol.distance(pointer) < 12.0 || self.explanation.as_ref().is_some_and(|explanation| explanation.rect.contains(pointer))
    }
}

/// Its box: the type, and why.
struct Explanation {
    text: String,
    rect: Rect,
    /// Others were in its place: a line then joins it to its aircraft.
    is_moved: bool,
}

/// More boxes would hide the map; the other aircraft have their type only, until they are clicked.
const MOST_EXPLAINED: usize = 12;

fn unseen_on_scope(app: &App) -> Vec<Unseen> {
    let size = app.theme.label_size;
    let bounds = app.view.rect;
    let chosen = chosen_index(app);
    let mut on_scope: Vec<Unseen> = Vec::new();
    let mut taken: Vec<Rect> = Vec::new();
    for (index, aircraft) in hidden(app).iter().enumerate() {
        let symbol = app.view.to_screen(aircraft.position);
        if !app.view.is_visible(symbol, 40.0) {
            continue;
        }
        let explanation = (on_scope.len() < MOST_EXPLAINED || chosen == Some(index)).then(|| {
            let text = words::sentence(&aircraft.reason, &aircraft.reason_radar);
            let box_size = vec2(text_width(&text, size - 0.5).max(text_width(&aircraft.kind, size)) + 14.0, 40.0);
            // to the right, else to the left
            let left = if symbol.x + 16.0 + box_size.x > bounds.right() { symbol.x - 16.0 - box_size.x } else { symbol.x + 16.0 };
            let wanted = Rect::from_min_size(pos2(left, symbol.y - 22.0), box_size);
            let rect = free_place(wanted, &taken, bounds);
            taken.push(rect);
            Explanation { text, rect, is_moved: rect != wanted }
        });
        // where it was a minute ago
        let backwards = aircraft.velocity_mps.map(|part| -part * 60.0);
        on_scope.push(Unseen { index, symbol, trail_end: symbol + app.view.direction_to_screen(backwards), explanation });
    }
    on_scope
}

/// `wanted`, moved down until nothing is under it, or up when that would leave `bounds` and moving up does not.
fn free_place(wanted: Rect, taken: &[Rect], bounds: Rect) -> Rect {
    const GAP: f32 = 6.0;
    let slide = |is_down: bool| {
        let mut rect = wanted;
        while let Some(other) = taken.iter().find(|other| other.expand(GAP / 2.0).intersects(rect)) {
            let shift = if is_down { other.bottom() + GAP - rect.top() } else { other.top() - GAP - rect.bottom() };
            rect = rect.translate(vec2(0.0, shift));
        }
        rect
    };
    let below = slide(true);
    if below == wanted || below.bottom() <= bounds.bottom() {
        return below;
    }
    let above = slide(false);
    if above.top() >= bounds.top() { above } else { below }
}

fn draw_hidden(app: &App, canvas: &mut Canvas, on_scope: &[Unseen]) {
    let (color, size) = (app.theme.unseen, app.theme.label_size);
    let (all, chosen) = (hidden(app), chosen_index(app));
    for unseen in on_scope {
        canvas.dashed_line(unseen.symbol, unseen.trail_end, 1.2, color, 4.0, 3.0);
        dashed_circle(canvas, unseen.symbol, 6.0, color);
        if unseen.explanation.is_none() {
            canvas.text(unseen.symbol + vec2(12.0, 4.0), &all[unseen.index].kind, size, false, NAME);
        }
    }
    for unseen in on_scope {
        let Some(Explanation { text, rect, is_moved }) = &unseen.explanation else { continue };
        if *is_moved {
            let end = rect.clamp(unseen.symbol);
            let towards = (end - unseen.symbol).normalized();
            canvas.line(unseen.symbol + towards * 8.0, end, 0.9, color.gamma_multiply(0.6));
        }
        // the border says which one the panel explains
        canvas.rect(*rect, BOX_FILL, if chosen == Some(unseen.index) { Stroke::new(1.0_f32, color) } else { Stroke::NONE });
        let left = rect.left() + 7.0;
        canvas.text(pos2(left, rect.top() + 16.0), &all[unseen.index].kind, size, true, NAME);
        canvas.text(pos2(left, rect.top() + 33.0), text, size - 0.5, false, Color32::from_rgb(0xd2, 0xb5, 0xf5));
    }
}

pub fn dashed_circle(canvas: &mut Canvas, centre: egui::Pos2, radius: f32, color: Color32) {
    const SEGMENTS: usize = 36;
    let points: Vec<egui::Pos2> = (0..=SEGMENTS).map(|i| centre + Vec2::angled(i as f32 / SEGMENTS as f32 * std::f32::consts::TAU) * radius).collect();
    canvas.dashed_polyline(&points, 1.3, color, 3.0, 2.0);
}

/// What to show: seen, hidden, both.
fn switches(app: &mut App, ui: &Ui, scope_rect: Rect) {
    if app.session.is_none() {
        return;
    }
    let area = egui::Area::new(egui::Id::new("debrief-shown")).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(scope_rect.left_bottom() + egui::vec2(12.0, -12.0));
    area.show(ui.ctx(), |ui| {
        ui::dialog::frame().shadow(egui::Shadow::NONE).corner_radius(3).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(tr!("Show"));
                let mut chosen = app.debrief.shown as usize;
                if ui::dialog::segmented(ui, &mut chosen, &[tr!("What you saw"), tr!("Both"), tr!("What no radar saw")]) {
                    app.debrief.shown = [Shown::WhatYouSaw, Shown::Both, Shown::WhatNoRadarSaw][chosen];
                }
            });
        });
    });
}

// ---------------- panels ----------------

pub fn panel(app: &mut App, ui: &mut Ui, panel: Panel) {
    if app.session.is_none() {
        return ui::panels::message(ui, tr!("No recording is open"));
    }
    match panel {
        Panel::Unseen => unseen(app, ui),
        Panel::Why => why(app, ui),
        Panel::Check => ui::panels::message(ui, tr!("DCS is not connected: nothing to compare")),
        Panel::Done => done(app, ui),
        Panel::Timeline => timeline::show(app, ui),
        _ => {}
    }
}

pub fn panel_note(app: &App, panel: Panel) -> String {
    let Some(session) = &app.session else { return String::new() };
    match panel {
        Panel::Unseen => match hidden(app).len() {
            0 => String::new(),
            1 => tr!("1 aircraft").to_string(),
            count => tr!("{count} aircraft", count = count),
        },
        Panel::Why => chosen_index(app).map(|i| hidden(app)[i].kind.clone()).unwrap_or_default(),
        Panel::Timeline => crate::work::duration_text(session.duration_s),
        _ => String::new(),
    }
}

fn unseen(app: &mut App, ui: &mut Ui) {
    let aircraft = hidden(app);
    if aircraft.is_empty() {
        // not known yet in the first frames
        if app.session.as_ref().is_some_and(|session| session.moment.is_explained) {
            ui::panels::message(ui, tr!("The radars see every aircraft"));
        }
        return;
    }
    let row = |aircraft: &Hidden| {
        let unseen_for = crate::work::duration_text(aircraft.unseen_for_s);
        vec![Cell::colored(&aircraft.kind, NAME_IN_TABLE), Cell::new(words::short(&aircraft.reason)), Cell::new(unseen_for)]
    };
    let rows: Vec<Vec<Cell>> = aircraft.iter().map(row).collect();
    let columns = [Column::left(tr!("Aircraft"), 88.0), Column::left(tr!("Reason"), 180.0), Column::right(tr!("Unseen for"), 112.0)];
    if let Some(clicked) = widgets::table(ui, &columns, &rows, chosen_index(app)) {
        let aircraft = &hidden(app)[clicked];
        app.debrief.chosen = Some((aircraft.kind.clone(), aircraft.position));
    }
}

fn why(app: &mut App, ui: &mut Ui) {
    let Some(aircraft) = chosen_index(app).map(|i| &hidden(app)[i]) else { return ui::panels::message(ui, tr!("Nothing is hidden now")) };
    let Some(session) = &app.session else { return };
    ui.add_space(6.0);
    let place = app.chart.airfields.iter().min_by(|a, b| geometry::distance_m(a.position, aircraft.position).total_cmp(&geometry::distance_m(b.position, aircraft.position)));
    if let Some(airfield) = place {
        let bearing_and_range = geometry::bearing_and_range_text(airfield.position, aircraft.position, app.chart.variation_deg);
        widgets::pair(ui, 92.0, tr!("Position"), &tr!("{bearing} from {place}", bearing = bearing_and_range, place = airfield.name), theme::TEXT);
    } else if let Some(bullseye) = app.chart.bullseye {
        let place = geometry::bearing_and_range_text(bullseye, aircraft.position, app.chart.variation_deg);
        widgets::pair(ui, 92.0, tr!("Position"), &tr!("Bullseye {place}", place = place), theme::TEXT);
    }
    let height = tr!("{altitude}, ground at {ground}", altitude = widgets::feet(aircraft.altitude_ft), ground = widgets::feet(aircraft.ground_ft));
    widgets::pair(ui, 92.0, tr!("Height"), &height, theme::TEXT);
    let speed_kt = aircraft.velocity_mps[0].hypot(aircraft.velocity_mps[1]) / MPS_PER_KNOT;
    widgets::pair(ui, 92.0, tr!("Speed"), &tr!("{speed} kt", speed = speed_kt.round()), theme::TEXT);
    ui.add_space(6.0);
    let attempts_of = |name: &str| session.moment.attempts.iter().find(|attempts| attempts.radar == name);
    let row = |(radar, reason): &(String, Reason)| {
        let is_dead = matches!(reason, Reason::Destroyed { .. } | Reason::Off { .. });
        let cause = words::cause(reason, |time_s| session.short_clock(time_s));
        let missing = match reason.missing_db().or_else(|| attempts_of(radar)?.missing_db()) {
            _ if is_dead => Cell::weak(tr!("nothing")),
            // its strength is not what fails
            _ if matches!(reason, Reason::TooSlow { is_hovering: true, .. }) => Cell::weak(tr!("does not move")),
            _ if matches!(reason, Reason::TooSlow { .. }) => Cell::weak(tr!("too slow")),
            // at least one, as in the sentence; an echo that lacks nothing is hidden by something else
            Some(missing_db) if missing_db > 0.0 => Cell::new(tr!("{strength} dB", strength = missing_db.round().max(1.0))),
            // out of its volume, or not worked out yet
            _ => Cell::new(""),
        };
        vec![Cell::new(radar), if is_dead { Cell::colored(cause, theme::ERROR) } else { Cell::new(cause) }, missing]
    };
    let rows: Vec<Vec<Cell>> = aircraft.by_radar.iter().map(row).collect();
    let columns = [Column::left(tr!("Radar"), 128.0), Column::left(tr!("Why not"), 160.0), Column::right(tr!("Missing"), 92.0)];
    let wanted = app.debrief.radar.as_deref().filter(|wanted| aircraft.by_radar.iter().any(|(name, _)| name == wanted)).unwrap_or(&aircraft.reason_radar);
    let chosen = aircraft.by_radar.iter().position(|(name, _)| name == wanted);
    let clicked = widgets::table(ui, &columns, &rows, chosen);
    let clicked = clicked.map(|row| aircraft.by_radar[row].0.clone());
    let mut asks_inspector = None;
    if let Some(attempts) = attempts_of(wanted) {
        turns(ui, session, attempts);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let radar = session.picture().radars.iter().position(|radar| radar.name == wanted && radar.state == picture::RadarState::Working);
            if let Some(radar) = radar && draw::button(ui, tr!("Open in the inspector"), ButtonKind::Plain, ui.available_width() - 8.0).clicked() {
                asks_inspector = Some((radar, Aim::Unseen { kind: aircraft.kind.clone(), position: aircraft.position }));
            }
        });
        ui.add_space(10.0);
    }
    if clicked.is_some() {
        app.debrief.radar = clicked;
    }
    if let Some((radar, aim)) = asks_inspector {
        crate::inspector::open(app, Some(radar), Some(aim));
        ui.ctx().request_repaint();
    }
}

/// How far each of its last turns was from what it takes, which is the line.
fn turns(ui: &mut Ui, session: &crate::session::Session, attempts: &Attempts) {
    let count = attempts.passes.len();
    if count == 0 {
        return;
    }
    /// Farther from the line, nothing more is learnt.
    const FARTHEST_DB: f32 = 30.0;
    let (name, _) = draw::row(ui, 26.0, Sense::hover());
    let seen = match attempts.passes.iter().filter(|pass| pass.is_seen).count() {
        0 => tr!("never seen").to_string(),
        1 => tr!("seen once").to_string(),
        seen => tr!("seen {seen} times", seen = seen),
    };
    let seen_rect = draw::put(ui, pos2(name.right() - 9.0, name.center().y + 2.0), Align2::RIGHT_CENTER, draw::figures(ui, &seen, draw::small(), theme::WEAK));
    let title = tr!("{radar}, last {count} turns, against what it needs", radar = attempts.radar, count = count);
    draw::put(ui, pos2(name.left() + 8.0, name.center().y + 2.0), Align2::LEFT_CENTER, draw::cut(ui, &title, draw::body(), theme::WEAK, seen_rect.left() - name.left() - 20.0));
    let (rect, response) = draw::row(ui, 58.0, Sense::hover());
    let line = Rect::from_min_max(rect.min + vec2(20.0, 0.0), rect.max - vec2(18.0, 0.0));
    let gaps_db: Vec<f32> = attempts.passes.iter().map(|pass| pass.strength_db - pass.needed_db).collect();
    let above_db = gaps_db.iter().copied().fold(4.0, f32::max).min(FARTHEST_DB);
    let below_db = gaps_db.iter().map(|gap| -gap).fold(8.0, f32::max).min(FARTHEST_DB);
    let per_db = (rect.height() - 16.0) / (above_db + below_db);
    let level = rect.top() + 8.0 + above_db * per_db;
    let step = line.width() / count as f32;
    let x = |i: usize| line.left() + (i as f32 + 0.5) * step;
    for (i, pass) in attempts.passes.iter().enumerate() {
        let end = level - gaps_db[i].clamp(-FARTHEST_DB, FARTHEST_DB) * per_db;
        // strong enough, and yet not seen: it must not look like a success
        if !pass.is_seen && gaps_db[i] > 0.0 {
            crate::inspector::draw_pass(ui, pos2(x(i), end), level, false);
            continue;
        }
        let color = if pass.is_seen { crate::charts::BLUE } else { crate::charts::GREY };
        ui.painter().vline(x(i), end.min(level)..=end.max(level), Stroke::new(2.0_f32, color));
        ui.painter().circle(pos2(x(i), end), 3.5, color, Stroke::new(1.5_f32, theme::PANEL));
    }
    ui.painter().hline(line.x_range(), level, Stroke::new(1.4_f32, theme::WARN));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{title}: {seen}")));
    let read = response.hover_pos().and_then(|pointer| attempts.passes.get(((pointer.x - line.left()) / step).max(0.0) as usize));
    if let Some(pass) = read {
        response.on_hover_text(crate::inspector::pass_text(session, pass));
    }
}

/// The commands until now, the last one first; a click goes back to it.
fn done(app: &mut App, ui: &mut Ui) {
    let Some(session) = &app.session else { return };
    let commands = session.board.until(session.time_s());
    if commands.is_empty() {
        return ui::panels::message(ui, tr!("Nothing yet"));
    }
    let mut jump_to_s = None;
    for command in commands.iter().rev().take(200) {
        let (row, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), widgets::ROW_HEIGHT), egui::Sense::click());
        if !ui.is_rect_visible(row) {
            continue;
        }
        if response.hovered() {
            ui.painter().rect_filled(row, 0.0, theme::HOVER);
        }
        let name = match &command.subject {
            picture::Subject::Callsign(callsign) => callsign.clone(),
            picture::Subject::Track(number) => format!("P{number}"),
        };
        let clock = session.clock(command.time_s);
        let clock_rect = ui::panels::fit_text(ui, egui::pos2(row.left() + 8.0, row.center().y), &clock, FontId::proportional(12.0), theme::WEAK, 70.0);
        let text_left = clock_rect.left() + 62.0;
        ui::panels::fit_text(ui, egui::pos2(text_left, row.center().y), &crate::work::speech::describe(&name, &command.order), FontId::proportional(12.0), theme::TEXT, row.right() - text_left - 8.0);
        if response.clicked() {
            jump_to_s = Some(command.time_s);
        }
    }
    if let Some(time_s) = jump_to_s {
        session.player.jump(time_s);
    }
}

/// Nautical miles, whole: "31 NM".
fn miles(distance_m: f64) -> String {
    tr!("{distance} NM", distance = (distance_m / METRES_PER_NM).round())
}

fn feet_of_metres(metres: f64) -> String {
    widgets::feet(metres / METRES_PER_FOOT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_never_cover_one_another_and_stay_on_the_scope() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        let wanted = Rect::from_min_size(pos2(300.0, 600.0), vec2(200.0, 40.0));
        let mut taken = vec![wanted];
        assert_eq!(free_place(wanted.translate(vec2(0.0, 100.0)), &taken, bounds), wanted.translate(vec2(0.0, 100.0)));
        for _ in 0..10 {
            let place = free_place(wanted, &taken, bounds);
            assert!(bounds.contains_rect(place) && taken.iter().all(|other| !other.intersects(place)), "{place:?}");
            taken.push(place);
        }
    }
}
