//! The column of the inspector: the radar itself, then how strong the echo of the aircraft is, turn after turn, and what the radar makes
//! of it.

use super::{Aim, bearing_text, contact_of, look_at, target_name, target_place};
use crate::app::App;
use crate::charts;
use crate::control::draw;
use crate::control::radars::kind_text;
use crate::debrief::words;
use crate::mode::Panel;
use crate::widgets::{self, Cell, Column, GOOD};
use egui::scroll_area::ScrollBarVisibility;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, bearing_deg, distance_m};
use picture::{RadarState, RadarStatus};
use radar::Reason;
use radar::inspection::{self, EchoStudy, Miss, Pass, Term};
use ui::icons::{self, icon};
use ui::theme;

pub fn panel(app: &mut App, ui: &mut Ui, panel: Panel) {
    if app.session.is_none() {
        return ui::panels::message(ui, tr!("No recording is open"));
    }
    match panel {
        Panel::InspectedRadar => radar(app, ui),
        Panel::EchoStrength => strength(app, ui),
        Panel::TurnAfterTurn => turns(app, ui),
        Panel::Measures => measures(app, ui),
        Panel::AircraftInRange => aircraft(app, ui),
        _ => {}
    }
}

pub fn note(app: &App, panel: Panel) -> String {
    let name = target_name(app).unwrap_or_default();
    match panel {
        Panel::InspectedRadar => crate::control::radars::note(app),
        Panel::EchoStrength if study(app).is_some() => tr!("{name}, last turn, in dB", name = name),
        Panel::TurnAfterTurn => match study(app) {
            Some(study) => tr!("{name}, last {duration}", name = name, duration = crate::work::duration_text(watched_s(study).round())),
            None => name,
        },
        Panel::AircraftInRange if app.session.as_ref().is_some_and(|session| session.is_live()) => tr!("click one to look at it").to_string(),
        Panel::AircraftInRange => tr!("click one to study its echo").to_string(),
        _ => name,
    }
}

fn study(app: &App) -> Option<&EchoStudy> {
    app.session.as_ref()?.moment.study.as_deref().filter(|study| study.radar == app.inspector.radar)
}

/// Where the beam did not pass yet.
fn nothing(ui: &mut Ui) {
    ui::panels::message(ui, tr!("The beam has not passed over this aircraft"));
}

// ---------------- radar ----------------

fn radar(app: &mut App, ui: &mut Ui) {
    ui.add_space(8.0);
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    let line = line.shrink2(vec2(8.0, 0.0));
    let target_width = (line.width() * 0.34).round();
    choose_radar(app, ui, line.with_max_x(line.right() - target_width - 6.0));
    choose_aircraft(app, ui, line.with_min_x(line.right() - target_width));
    ui.add_space(6.0);
    let Some(radar) = super::radars(app).get(app.inspector.radar) else { return };
    let sheet = inspection::sheet(radar);
    let top = ui.cursor().top();
    let watts = sheet.average_power_w;
    let power = if watts >= 1000.0 { tr!("{power} kW on average", power = i18n::format_decimal(watts / 1000.0, 1)) } else { tr!("{power} W on average", power = watts.round()) };
    let rates: Vec<String> = sheet.rates_hz.iter().map(|rate_hz| i18n::group_digits(rate_hz.round() as i64)).collect();
    let (reference_m2, reference_m, chance) = sheet.reference;
    let wave = if sheet.wavelength_m >= 1.0 { tr!("{length} m", length = i18n::format_decimal(sheet.wavelength_m, 2)) } else { tr!("{length} cm", length = i18n::format_decimal(sheet.wavelength_m * 100.0, 1)) };
    let reference = tr!("{size} m² at {distance} NM, {chance} %", size = trimmed(reference_m2), distance = (reference_m / METRES_PER_NM).round(), chance = (chance * 100.0).round());
    // the shape of the beam is beside them
    const PATTERN: Vec2 = Vec2::new(124.0, 132.0);
    let width = ui.available_width() - PATTERN.x - 8.0;
    ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(width, 0.0))), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let rows = [
            (tr!("Wave"), format!("{wave}, {}", tr!("{frequency} MHz", frequency = i18n::group_digits(sheet.frequency_mhz.round() as i64)))),
            (tr!("Power"), power),
            (tr!("Pulses"), tr!("{rate} /s", rate = rates.join(", "))),
            (tr!("Beam"), tr!("{width}° wide, {height}° high", width = i18n::format_decimal(sheet.beam_width_deg, 1), height = i18n::format_decimal(sheet.beam_height_deg, 1))),
            (tr!("Turns in"), tr!("{seconds} s", seconds = i18n::format_decimal(sheet.turn_s, 1))),
            (tr!("Known to see"), reference),
        ];
        let tooltips = [
            tr!("The shorter the wave, the thinner the beam; a long one bends more around the relief"),
            tr!("On average: a pulse is far stronger, and lasts a few millionths of a second"),
            tr!("The more pulses on an aircraft, the easier it is told from the ground; the rate changes so that no speed stays hidden"),
            tr!("Two aircraft closer than its width, at the same distance, are one echo"),
            tr!("An aircraft is seen once a turn at most"),
            tr!("The echo that this radar is known to see: the model is set on it"),
        ];
        for ((label, value), tooltip) in rows.into_iter().zip(tooltips) {
            let top = ui.cursor().min;
            widgets::pair(ui, 86.0, label, &value, theme::TEXT);
            let row = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
            ui.interact(row, ui.id().with(("sheet", label)), Sense::hover()).on_hover_text(tooltip);
        }
    });
    draw_pattern(ui, Rect::from_min_size(pos2(ui.max_rect().right() - PATTERN.x - 8.0, top - 4.0), PATTERN), &sheet.pattern);
    ui.add_space(8.0);
}

/// "2" or "0.5".
fn trimmed(value: f64) -> String {
    i18n::format_decimal(value, if value.fract() == 0.0 { 0 } else { 1 })
}

fn field(ui: &Ui, rect: Rect, name: &str) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(("inspector-field", name)), Sense::click());
    let is_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let border = if is_open || response.has_focus() { theme::FOCUS } else if response.hovered() { theme::DISABLED } else { draw::FIELD_LINE };
    ui.painter().rect(rect, 2.0, draw::FIELD, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    icons::paint(ui, icon!("chevron-down"), pos2(rect.right() - 12.0, rect.center().y), 10.0, theme::WEAK);
    response
}

fn choose_radar(app: &mut App, ui: &Ui, rect: Rect) {
    let radars: Vec<RadarStatus> = super::radars(app).to_vec();
    let response = field(ui, rect, "radar");
    let chosen = radars.get(app.inspector.radar);
    let square = Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), Vec2::splat(9.0));
    ui.painter().rect_filled(square, 0.0, crate::coverage::color(app.inspector.radar));
    if let Some(radar) = chosen {
        let name = draw::put(ui, pos2(rect.left() + 24.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &radar.name, draw::body(), charts::BRIGHT, rect.width() - 48.0));
        let room = rect.right() - 26.0 - name.right() - 8.0;
        if room > 30.0 {
            draw::put(ui, pos2(rect.right() - 24.0, rect.center().y), Align2::RIGHT_CENTER, draw::cut(ui, kind_text(radar), draw::body(), theme::WEAK, room));
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, format!("{}: {}", tr!("Radar"), radar.name)));
    }
    let mut clicked = None;
    draw::popup(&response).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (index, radar) in radars.iter().enumerate() {
            let note = if radar.state == RadarState::Working { kind_text(radar) } else { tr!("Lost") };
            if draw::menu_row(ui, rect.width(), &radar.name, note, index == app.inspector.radar) {
                clicked = Some(index);
            }
        }
    });
    if let Some(index) = clicked {
        app.inspector.radar = index;
        ui.ctx().request_repaint();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    Here,
    ByAnother,
    /// Only a recording tells.
    ByNone,
}

impl Seen {
    /// Under "Seen".
    fn text(self) -> &'static str {
        match self {
            Seen::Here => tr!("Yes"),
            Seen::ByAnother => tr!("by another"),
            Seen::ByNone => tr!("by none"),
        }
    }
}

struct InRange {
    aim: Aim,
    name: String,
    distance_m: f64,
    bearing_deg: f64,
    seen: Seen,
}

/// The tracks that the radar could have, the nearest first, then what no radar has: nothing while a mission goes on.
fn in_range(app: &App) -> Vec<InRange> {
    let (Some(session), Some(radar)) = (&app.session, super::radars(app).get(app.inspector.radar)) else { return Vec::new() };
    let place = |position| (distance_m(radar.position, position), bearing_deg(radar.position, position));
    let of_track = |contact: &picture::Contact| {
        let (distance_m, bearing_deg) = place(contact.track.position);
        let seen = if contact.track.seen_by.contains(&app.inspector.radar) { Seen::Here } else { Seen::ByAnother };
        InRange { aim: Aim::Track(contact.track.number), name: contact.name(), distance_m, bearing_deg, seen }
    };
    let of_unseen = |aircraft: &radar::Hidden| {
        let (distance_m, bearing_deg) = place(aircraft.position);
        InRange { aim: Aim::Unseen { kind: aircraft.kind.clone(), position: aircraft.position }, name: aircraft.kind.clone(), distance_m, bearing_deg, seen: Seen::ByNone }
    };
    let mut all: Vec<InRange> = session.contacts.iter().map(of_track).chain(session.moment.hidden.iter().map(of_unseen)).filter(|one| one.distance_m < radar.echo_range_m).collect();
    all.sort_by(|a, b| (a.seen == Seen::ByNone).cmp(&(b.seen == Seen::ByNone)).then(a.distance_m.total_cmp(&b.distance_m)));
    all
}

/// While one looks along a bearing: who is there to be looked at.
fn aircraft(app: &mut App, ui: &mut Ui) {
    let all = in_range(app);
    if all.is_empty() {
        return ui::panels::message(ui, tr!("No aircraft in range"));
    }
    let row = |one: &InRange| {
        let (name, seen) = match one.seen {
            Seen::Here => (Cell::new(&one.name), Cell::new(one.seen.text())),
            Seen::ByAnother => (Cell::new(&one.name), Cell::weak(one.seen.text())),
            Seen::ByNone => (Cell::colored(&one.name, app.theme.unseen), Cell::weak(one.seen.text())),
        };
        vec![name, Cell::new(charts::miles(one.distance_m)), Cell::new(bearing_text(app, one.bearing_deg)), seen]
    };
    let rows: Vec<Vec<Cell>> = all.iter().map(row).collect();
    let columns = [Column::left(tr!("Aircraft"), 120.0), Column::right(tr!("Distance"), 85.0), Column::right(tr!("Bearing"), 85.0), Column::right(tr!("Seen"), 90.0)];
    let chosen = all.iter().position(|one| app.inspector.aim.as_ref() == Some(&one.aim));
    if let Some(clicked) = widgets::table(ui, &columns, &rows, chosen) {
        look_at(app, all.into_iter().nth(clicked).expect("a row of the table").aim);
        ui.ctx().request_repaint();
    }
}

/// The same choice as on the round picture, for who does not use the mouse, and for echoes that lie one over the other.
fn choose_aircraft(app: &mut App, ui: &Ui, rect: Rect) {
    let response = field(ui, rect, "aircraft");
    let (chosen, color) = target_name(app).map_or((tr!("No aircraft").to_string(), theme::WEAK), |name| (name, app.theme.caution));
    draw::put(ui, pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &chosen, draw::body(), color, rect.width() - 30.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, format!("{}: {chosen}", tr!("Aircraft"))));
    let mut clicked = None;
    const WIDTH: f32 = 210.0;
    const ROWS_SHOWN: usize = 14;
    draw::popup(&response).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        let all = in_range(app);
        let first_unseen = all.iter().position(|one| one.seen == Seen::ByNone);
        let is_longer = all.len() + usize::from(first_unseen.is_some()) > ROWS_SHOWN;
        // a bar that waits for the mouse would not say that the list goes on
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        let bar = if is_longer { ScrollBarVisibility::AlwaysVisible } else { ScrollBarVisibility::AlwaysHidden };
        egui::ScrollArea::vertical().max_height(ROWS_SHOWN as f32 * widgets::ROW_HEIGHT).scroll_bar_visibility(bar).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (index, InRange { aim, name, distance_m, seen, .. }) in all.into_iter().enumerate() {
                if first_unseen == Some(index) {
                    draw::menu_title(ui, WIDTH, tr!("Seen by no radar"));
                }
                let note = if seen == Seen::Here { charts::miles(distance_m) } else { seen.text().to_string() };
                if draw::menu_row(ui, WIDTH, &name, &note, app.inspector.aim.as_ref() == Some(&aim)) {
                    clicked = Some(aim);
                }
            }
        });
    });
    if let Some(aim) = clicked {
        look_at(app, aim);
        egui::Popup::close_all(ui.ctx());
        ui.ctx().request_repaint();
    }
}

/// How strong the beam is at each height, from the side.
fn draw_pattern(ui: &Ui, rect: Rect, pattern: &[(f32, f32)]) {
    const SHOWN_DB: f32 = 30.0;
    // the angles are written around it, clear of the widest beam
    let length = (rect.width() - 30.0).min(rect.height() - 34.0);
    let origin = pos2(rect.left() + 4.0, rect.bottom() - 12.0);
    let towards = |elevation_deg: f32, length: f32| origin + Vec2::angled(-elevation_deg.to_radians()) * length;
    for elevation_deg in [0.0, 15.0, 30.0, 45.0] {
        ui.painter().line_segment([origin, towards(elevation_deg, length)], Stroke::new(1.0_f32, Color32::from_rgb(0x2f, 0x34, 0x3a)));
        if elevation_deg > 0.0 {
            charts::text(ui, towards(elevation_deg, length + 13.0), Align2::CENTER_CENTER, &format!("{elevation_deg}°"), 10.5, theme::WEAK);
        }
    }
    let edge = pattern.iter().filter(|(elevation_deg, _)| *elevation_deg <= 45.0).map(|&(elevation_deg, decibels)| towards(elevation_deg, length * (1.0 + decibels / SHOWN_DB).max(0.0)));
    let outline: Vec<egui::Pos2> = std::iter::once(origin).chain(edge).chain(std::iter::once(origin)).collect();
    // a fan from the antenna: the outline is not convex
    let mut fan = egui::Mesh::default();
    outline.iter().for_each(|&place| fan.colored_vertex(place, charts::BLUE.gamma_multiply(0.22)));
    (1..outline.len() as u32 - 1).for_each(|i| fan.add_triangle(0, i, i + 1));
    ui.painter().add(egui::Shape::mesh(fan));
    ui.painter().line(outline, Stroke::new(1.5_f32, charts::BLUE));
}

// ---------------- strength ----------------

fn term_text(term: Term) -> &'static str {
    match term {
        Term::Sent => tr!("Sent"),
        Term::Antenna => tr!("Antenna, twice"),
        Term::Distance => tr!("Distance, there and back"),
        Term::Path => tr!("Relief and reflections"),
        Term::Elevation => tr!("Height in the beam"),
        Term::Aircraft => tr!("Size of the aircraft"),
        Term::Losses => tr!("Losses in the radar"),
        Term::Filters => tr!("Taken away with the ground"),
    }
}

/// In plain words, for who does not count in decibels.
fn term_tooltip(term: Term) -> &'static str {
    match term {
        Term::Sent => tr!("Power of one pulse. Every 3 dB doubles the power, every 10 dB makes it ten times as strong"),
        Term::Antenna => tr!("The antenna gathers the wave in one direction, once when it sends and once when it listens"),
        Term::Distance => tr!("The wave spreads out on its way: twice as far, the echo is sixteen times as weak"),
        Term::Path => tr!("What the ridges hide, and what the ground sends back with the wave or against it"),
        Term::Elevation => tr!("Above or below the middle of the beam, less of it falls on the aircraft"),
        Term::Aircraft => tr!("What this aircraft sends back, seen from this side"),
        Term::Losses => tr!("What is lost in the radar itself, and its gain turned down close to it"),
        Term::Filters => tr!("The radar takes away what does not move: an aircraft that is slow, or flies across the beam, goes with it"),
    }
}

/// In one line, why it is seen or not.
fn verdict(app: &App, study: &EchoStudy) -> String {
    let radar = super::radars(app).get(study.radar).map(|radar| radar.name.as_str()).unwrap_or_default();
    match &study.reason {
        None => tr!("Seen at most turns").to_string(),
        // the sentence is about all radars
        Some(reason @ Reason::OutOfRange { .. }) => words::short(reason).to_string(),
        Some(reason) => words::sentence(reason, radar),
    }
}

fn strength(app: &App, ui: &mut Ui) {
    let Some(study) = study(app) else { return nothing(ui) };
    const ROW: f32 = 23.0;
    ui.add_space(4.0);
    let (row, response) = draw::row(ui, 22.0, Sense::hover());
    let verdict = verdict(app, study);
    let color = if study.reason.is_none() { GOOD } else { theme::ERROR };
    draw::put(ui, pos2(row.left() + 8.0, row.center().y), Align2::LEFT_CENTER, draw::cut(ui, &verdict, draw::body(), color, row.width() - 17.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &verdict));
    let terms: Vec<(Term, f64)> = study.budget.iter().copied().chain([(Term::Filters, -study.taken_db)]).collect();
    // each bar starts where the one before ended
    let mut ends = vec![0.0];
    for (_, decibels) in &terms {
        ends.push(ends[ends.len() - 1] + decibels);
    }
    let (least, most) = (ends.iter().copied().fold(0.0, f64::min), ends.iter().copied().fold(0.0, f64::max));
    for (i, &(term, decibels)) in terms.iter().enumerate() {
        let (row, response) = draw::row(ui, ROW, Sense::hover());
        response.on_hover_text(term_tooltip(term));
        let middle = row.center().y;
        let value = if i == 0 { i18n::format_decimal(decibels, 0) } else { charts::signed(decibels, if decibels.abs() < 9.95 { 1 } else { 0 }) };
        let bars = egui::Rangef::new(row.left() + row.width() * 0.47, row.right() - 48.0);
        draw::put(ui, pos2(row.left() + 8.0, middle), Align2::LEFT_CENTER, draw::cut(ui, term_text(term), draw::body(), theme::MENU_TEXT, bars.min - row.left() - 14.0));
        charts::text(ui, pos2(row.right() - 9.0, middle), Align2::RIGHT_CENTER, &value, 12.0, theme::MENU_TEXT);
        let x = |at: f64| egui::lerp(bars, ((at - least) / (most - least).max(1.0)) as f32);
        let (from, to) = (x(ends[i]), x(ends[i + 1]));
        let bar = Rect::from_x_y_ranges(from.min(to)..=from.max(to).max(from.min(to) + 2.0), middle - 6.0..=middle + 6.0);
        ui.painter().rect_filled(bar, 2.0, if decibels < 0.0 { charts::GREY } else { charts::BLUE });
        if i + 1 < terms.len() {
            ui.painter().vline(to, middle + 7.0..=middle + ROW - 7.0, Stroke::new(1.0_f32, theme::DISABLED));
        }
    }
    ui.add_space(5.0);
    let (rule, _) = draw::row(ui, 1.0, Sense::hover());
    ui.painter().hline(rule.x_range(), rule.center().y, Stroke::new(1.0_f32, theme::BORDER));
    ui.add_space(5.0);
    let decibels = |value: f64| charts::signed(value, 0).trim_start_matches('+').to_string();
    let chance = (study.chance * 100.0).round();
    let judged = |is_good: bool| if is_good { GOOD } else { theme::ERROR };
    for (name, value, color) in [
        (tr!("Received"), tr!("{power} dBm", power = decibels(study.received_dbm)), charts::BRIGHT),
        (tr!("Noise of the receiver"), tr!("{power} dBm", power = decibels(study.noise_dbm)), theme::MENU_TEXT),
        (tr!("One pulse over the noise"), tr!("{strength} dB", strength = decibels(study.pulse_db)), if study.pulse_db > 0.0 { theme::MENU_TEXT } else { theme::ERROR }),
        (tr!("Chance to be seen each turn"), tr!("{chance} %", chance = chance), judged(chance >= 50.0)),
    ] {
        let (row, _) = draw::row(ui, 22.0, Sense::hover());
        let value_rect = charts::text(ui, pos2(row.right() - 9.0, row.center().y), Align2::RIGHT_CENTER, &value, 12.0, color);
        let color = if color == theme::MENU_TEXT { theme::MENU_TEXT } else { charts::BRIGHT };
        draw::put(ui, pos2(row.left() + 8.0, row.center().y), Align2::LEFT_CENTER, draw::cut(ui, name, draw::body(), color, value_rect.left() - row.left() - 16.0));
    }
    ui.add_space(7.0);
}

// ---------------- turns ----------------

fn watched_s(study: &EchoStudy) -> f64 {
    let turn_s = study.passes.windows(2).last().map_or(0.0, |pair| pair[1].time_s - pair[0].time_s);
    study.passes.first().map_or(0.0, |first| study.time_s - first.time_s + turn_s)
}

fn turns(app: &App, ui: &mut Ui) {
    let Some(study) = study(app) else { return nothing(ui) };
    let (rect, response) = draw::row(ui, 104.0, Sense::hover());
    let plot = Rect::from_min_max(rect.min + vec2(30.0, 16.0), rect.max - vec2(9.0, 22.0));
    let highest_db = study.passes.iter().map(|pass| pass.strength_db.max(pass.needed_db)).fold(20.0, f32::max);
    let step_db = charts::round_step(f64::from(highest_db), 5.0, 2.9) as f32;
    let top_db = (highest_db / step_db).ceil() * step_db;
    let y = |decibels: f32| plot.bottom() - plot.height() * (decibels / top_db).clamp(0.0, 1.05);
    for step in 0..=(top_db / step_db).round() as u32 {
        let decibels = step as f32 * step_db;
        ui.painter().hline(plot.x_range(), y(decibels), Stroke::new(1.0_f32, theme::BORDER));
        charts::text(ui, pos2(plot.left() - 6.0, y(decibels)), Align2::RIGHT_CENTER, &decibels.to_string(), 11.0, theme::WEAK);
    }
    let count = study.passes.len();
    let step = plot.width() / count.max(1) as f32;
    let x = |i: usize| plot.left() + (i as f32 + 0.5) * step;
    let needed: Vec<egui::Pos2> = study.passes.iter().enumerate().flat_map(|(i, pass)| [-0.5, 0.5].map(|side| pos2(x(i) + side * step, y(pass.needed_db)))).collect();
    ui.painter().line(needed, Stroke::new(1.4_f32, theme::WARN));
    for (i, pass) in study.passes.iter().enumerate() {
        draw_pass(ui, pos2(x(i), y(pass.strength_db)), y(0.0), pass.is_seen);
    }
    let seen = study.passes.iter().filter(|pass| pass.is_seen).count();
    let under = rect.bottom() - 10.0;
    let ago = charts::text(ui, pos2(rect.left() + 8.0, under), Align2::LEFT_CENTER, &tr!("{duration} ago", duration = crate::work::duration_text(watched_s(study).round())), 11.0, theme::WEAK);
    let now = charts::text(ui, pos2(plot.right(), under), Align2::RIGHT_CENTER, tr!("last turn"), 11.0, theme::WEAK);
    let count_text = tr!("seen {seen} times out of {count}", seen = seen, count = count);
    charts::text(ui, pos2((ago.right() + now.left()) / 2.0, under), Align2::CENTER_CENTER, &count_text, 11.0, theme::MENU_TEXT);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &count_text));
    let read = response.hover_pos().filter(|pointer| plot.expand(8.0).contains(*pointer)).and_then(|pointer| study.passes.get(((pointer.x - plot.left()) / step).max(0.0) as usize));
    if let (Some(pass), Some(session)) = (read, &app.session) {
        response.on_hover_text(pass_text(session, pass));
    }
}

/// One turn: how strong the echo was, and whether that was enough.
pub fn draw_pass(ui: &Ui, top: egui::Pos2, foot: f32, is_seen: bool) {
    let color = if is_seen { charts::BLUE } else { charts::GREY };
    ui.painter().vline(top.x, top.y.min(foot)..=top.y.max(foot), Stroke::new(2.0_f32, color));
    if is_seen {
        ui.painter().circle(top, 4.0, color, Stroke::new(1.5_f32, theme::PANEL));
    } else {
        let stroke = Stroke::new(1.8_f32, theme::ERROR);
        ui.painter().line_segment([top - Vec2::splat(3.5), top + Vec2::splat(3.5)], stroke);
        ui.painter().line_segment([top + vec2(-3.5, 3.5), top + vec2(3.5, -3.5)], stroke);
    }
}

/// "09:42:14: 27 dB, 13 needed", and why it was not seen when that does not tell.
pub fn pass_text(session: &crate::session::Session, pass: &Pass) -> String {
    let [strength, needed] = [pass.strength_db, pass.needed_db].map(|decibels| charts::signed(decibels.into(), 0).trim_start_matches('+').to_string());
    let text = tr!("{time}: {strength} dB, {needed} needed", time = session.clock(pass.time_s), strength = strength, needed = needed);
    let why = match pass.miss {
        None | Some(Miss::Weak) => return text,
        Some(Miss::Still) => tr!("taken away with what does not move"),
        Some(Miss::Outside) => tr!("where the radar does not look"),
        Some(Miss::Rolling) => tr!("on the ground, among the houses"),
        Some(Miss::NoCrossing) => tr!("lost among its neighbours or the noise"),
    };
    format!("{text}\n{why}")
}

/// What the last plot said. While a mission goes on, where the track is, without the errors of one radar.
fn measures(app: &App, ui: &mut Ui) {
    let columns = [Column::left(tr!("Measure"), 117.0), Column::right(tr!("Value"), 92.0), Column::right(tr!("Error"), 171.0)];
    let unknown = |why: &str| [Cell::weak(tr!("not measured")), Cell::weak(why)];
    let Some(radar) = super::radars(app).get(app.inspector.radar) else { return };
    let why_no_altitude = if radar.measures_altitude { String::new() } else { tr!("2D radar").to_string() };
    let rows = if let Some(study) = study(app) {
        let Some(measured) = &study.measured else { return ui::panels::message(ui, tr!("Not seen in the last turn: nothing is measured")) };
        let error_nm = i18n::format_decimal(measured.error_distance_m / METRES_PER_NM, 2);
        let speed = measured.closing_mps.map_or_else(
            || unknown(""),
            |(closing_mps, error_mps)| {
                let error = tr!("± {error} kt", error = (error_mps / MPS_PER_KNOT).round());
                [Cell::new(tr!("{speed} kt", speed = charts::signed(closing_mps / MPS_PER_KNOT, 0).trim_start_matches('+'))), Cell::weak(error)]
            },
        );
        let altitude = measured.altitude_ft.map_or_else(|| unknown(&why_no_altitude), |(altitude_ft, error_ft)| [Cell::new(widgets::feet(altitude_ft)), Cell::weak(tr!("± {error} ft", error = i18n::group_digits(error_ft.round() as i64)))]);
        let is_friend = study.track.and_then(|number| contact_of(app, number)).is_some_and(|contact| contact.track.is_friend);
        let code = match measured.code {
            Some(code) => [Cell::new(format!("{code:04}")), Cell::new("")],
            None if is_friend => [Cell::new(tr!("Mode 4")), Cell::weak(tr!("Friend"))],
            None => [Cell::weak(tr!("no answer")), Cell::new("")],
        };
        vec![
            (tr!("Distance"), [Cell::new(charts::miles(measured.distance_m)), Cell::weak(tr!("± {error} NM", error = error_nm))]),
            (tr!("Bearing"), [Cell::new(precise_bearing(app, measured.bearing_deg)), Cell::weak(format!("± {}°", i18n::format_decimal(measured.error_bearing_deg, 2)))]),
            (tr!("Speed towards it"), speed),
            (tr!("Altitude"), altitude),
            (tr!("Code"), code),
        ]
    } else {
        let Some(Aim::Track(number)) = app.inspector.aim else { return nothing(ui) };
        let (Some(contact), Some(place)) = (contact_of(app, number), target_place(app)) else { return nothing(ui) };
        let altitude = contact.track.altitude_ft.map_or_else(|| unknown(&why_no_altitude), |altitude_ft| [Cell::new(widgets::feet(altitude_ft)), Cell::new("")]);
        let code = contact.track.code.map_or_else(|| [Cell::weak(tr!("no answer")), Cell::new("")], |code| [Cell::new(format!("{code:04}")), Cell::new("")]);
        vec![
            (tr!("Distance"), [Cell::new(charts::miles(distance_m(radar.position, place))), Cell::new("")]),
            (tr!("Bearing"), [Cell::new(bearing_text(app, bearing_deg(radar.position, place))), Cell::new("")]),
            (tr!("Altitude"), altitude),
            (tr!("Code"), code),
        ]
    };
    let rows: Vec<Vec<Cell>> = rows.into_iter().map(|(name, [value, error])| vec![Cell::new(name), value, error]).collect();
    widgets::table(ui, &columns, &rows, None);
}

/// "354.9°", magnetic.
fn precise_bearing(app: &App, bearing_deg: f64) -> String {
    let tenths = ((bearing_deg - app.chart.variation_deg).rem_euclid(360.0) * 10.0).round() as u32 % 3600;
    let tenths = if tenths == 0 { 3600 } else { tenths };
    format!("{}°", i18n::format_decimal(f64::from(tenths) / 10.0, 1))
}
