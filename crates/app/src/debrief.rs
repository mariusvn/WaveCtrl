//! Debrief: what was seen, what was hidden and why. The only view that reads the truth, once the work is over.

mod summary;
mod timeline;
pub mod words;

use crate::app::App;
use crate::mode::Panel;
use crate::widgets::{self, Cell, Column};
use egui::{Color32, FontId, Rect, Stroke, Ui, Vec2};
use i18n::tr;
use picture::geometry::{self, METRES_PER_FOOT, METRES_PER_NM, MPS_PER_KNOT};
use radar::{Hidden, Reason};
use scope::Canvas;
use scope::canvas::text_width;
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
    summary: Option<Summary>,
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

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    crate::bars::tool_palette(app, ui);
    follow_summary(app, ui);
    ui::panels::docks(app, ui, "Debrief");
    let boxes = if app.debrief.shown == Shown::WhatYouSaw { Vec::new() } else { explanation_boxes(app) };
    app.obstacles.extend(boxes.iter().map(|explained| explained.rect));
    let nothing: &[picture::Contact] = &[];
    let contacts = (app.debrief.shown == Shown::WhatNoRadarSaw).then_some(nothing);
    let (response, click) = crate::scope_area::show(app, ui, contacts, |_, _| {}, |app, canvas| draw_hidden(app, canvas, &boxes));
    if let Some(at) = click.as_ref().and(response.interact_pointer_pos())
        && let Some(explained) = boxes.iter().find(|explained| explained.rect.contains(at) || explained.symbol.distance(at) < 12.0)
    {
        app.debrief.chosen = Some((explained.kind.clone(), explained.position));
    } else {
        crate::work::follow(app, ui, &response, click);
    }
    switches(app, ui, response.rect);
}

fn follow_summary(app: &mut App, ui: &Ui) {
    let Some(session) = &app.session else { return };
    if app.debrief.summary.as_ref().is_none_or(|summary| !summary.is_of(session)) {
        app.debrief.summary = Some(Summary::start(session, ui.ctx()));
    }
    if let Some(summary) = &mut app.debrief.summary {
        summary.receive();
    }
}

/// One aircraft that no radar saw, as it is explained on the scope.
struct Explained {
    kind: String,
    text: String,
    position: picture::Flat,
    symbol: egui::Pos2,
    trail_end: egui::Pos2,
    rect: Rect,
}

fn explanation_boxes(app: &App) -> Vec<Explained> {
    let size = app.theme.label_size;
    let mut placed: Vec<Explained> = Vec::new();
    for aircraft in hidden(app) {
        let symbol = app.view.to_screen(aircraft.position);
        if !app.view.is_visible(symbol, 40.0) {
            continue;
        }
        let text = words::sentence(&aircraft.reason, &words::radar_of(aircraft));
        let box_size = egui::vec2(text_width(&text, size - 0.5).max(text_width(&aircraft.kind, size)) + 14.0, 40.0);
        // to the right, else to the left; then down until nothing is under it
        let is_left = symbol.x + 16.0 + box_size.x > app.view.rect.right();
        let left = if is_left { symbol.x - 16.0 - box_size.x } else { symbol.x + 16.0 };
        let mut rect = Rect::from_min_size(egui::pos2(left, symbol.y - 22.0), box_size);
        while let Some(other) = placed.iter().find(|other| other.rect.expand(3.0).intersects(rect)) {
            rect = rect.translate(egui::vec2(0.0, other.rect.bottom() + 6.0 - rect.top()));
        }
        // where it was a minute ago
        let backwards = aircraft.velocity_mps.map(|part| -part * 60.0);
        placed.push(Explained { kind: aircraft.kind.clone(), text, position: aircraft.position, symbol, trail_end: symbol + app.view.direction_to_screen(backwards), rect });
    }
    placed
}

fn draw_hidden(app: &App, canvas: &mut Canvas, boxes: &[Explained]) {
    let (color, size) = (app.theme.unseen, app.theme.label_size);
    let chosen = chosen_index(app).map(|i| hidden(app)[i].position);
    for explained in boxes {
        canvas.dashed_line(explained.symbol, explained.trail_end, 1.5, color, 5.0, 4.0);
        dashed_circle(canvas, explained.symbol, 7.0, color);
        let is_chosen = chosen == Some(explained.position);
        canvas.rect(explained.rect, BOX_FILL, Stroke::new(if is_chosen { 2.0 } else { 1.0_f32 }, color));
        let left = explained.rect.left() + 7.0;
        canvas.text(egui::pos2(left, explained.rect.top() + 16.0), &explained.kind, size, true, NAME);
        canvas.text(egui::pos2(left, explained.rect.top() + 33.0), &explained.text, size - 0.5, false, Color32::from_rgb(0xd2, 0xb5, 0xf5));
    }
}

fn dashed_circle(canvas: &mut Canvas, centre: egui::Pos2, radius: f32, color: Color32) {
    const SEGMENTS: usize = 36;
    let points: Vec<egui::Pos2> = (0..=SEGMENTS).map(|i| centre + Vec2::angled(i as f32 / SEGMENTS as f32 * std::f32::consts::TAU) * radius).collect();
    canvas.dashed_polyline(&points, 2.0, color, 4.0, 3.33);
}

/// What to show: seen, hidden, both.
fn switches(app: &mut App, ui: &Ui, scope_rect: Rect) {
    if app.session.is_none() {
        return;
    }
    let area = egui::Area::new(egui::Id::new("debrief-shown")).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(scope_rect.left_bottom() + egui::vec2(12.0, -12.0));
    area.show(ui.ctx(), |ui| {
        ui::dialog::frame().corner_radius(3).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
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
        return ui::panels::message(ui, tr!("The radars see every aircraft"));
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
    }
    let height = tr!("{altitude}, ground at {ground}", altitude = widgets::feet(aircraft.altitude_ft), ground = widgets::feet(aircraft.ground_ft));
    widgets::pair(ui, 92.0, tr!("Height"), &height, theme::TEXT);
    let speed_kt = aircraft.velocity_mps[0].hypot(aircraft.velocity_mps[1]) / MPS_PER_KNOT;
    widgets::pair(ui, 92.0, tr!("Speed"), &tr!("{speed} kt", speed = speed_kt.round()), theme::TEXT);
    ui.add_space(6.0);
    let row = |(radar, reason): &(String, Reason)| {
        let is_dead = matches!(reason, Reason::Destroyed { .. } | Reason::Off { .. });
        let cause = words::cause(reason, |time_s| session.short_clock(time_s));
        let needed = words::needed(reason);
        let needed = if is_dead || needed.is_empty() { Cell::weak(if is_dead { tr!("nothing").to_string() } else { needed }) } else { Cell::new(needed) };
        vec![Cell::new(radar), if is_dead { Cell::colored(cause, theme::ERROR) } else { Cell::new(cause) }, needed]
    };
    let rows: Vec<Vec<Cell>> = aircraft.by_radar.iter().map(row).collect();
    let columns = [Column::left(tr!("Radar"), 110.0), Column::left(tr!("Hidden by"), 170.0), Column::right(tr!("Sees from"), 100.0)];
    widgets::table(ui, &columns, &rows, None);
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
