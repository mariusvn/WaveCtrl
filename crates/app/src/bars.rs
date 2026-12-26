//! The information bar under the title, the tool palette on the left, the status bar.

mod scope_cells;

use crate::action::Action;
use crate::app::App;
use crate::control::draw::{self, own_icon};
use crate::control::floating::FloatingWindow;
use crate::control::playback;
use crate::mode::{Mode, Panel};
use crate::preferences;
use egui::{Align2, Color32, Galley, ImageSource, Rect, Response, Sense, Stroke, Ui, Vec2, pos2};
use i18n::tr;
use picture::{Chart, geometry};
use scope::map::{BRIGHTNESS_PERCENT, Brightness};
use std::sync::Arc;
use ui::icons::{self, icon};
use ui::keymap::Action as _;
use ui::theme;

pub const INFORMATION_HEIGHT: f32 = 44.0;

// ---------------- information bar ----------------

/// Side by side, a title over a value each; those that do not fit are left out.
struct Cells {
    bar: Rect,
    left: f32,
    right_limit: f32,
}

impl Cells {
    const MARGIN: f32 = 14.0;
    const VALUE_GAP: f32 = 7.0;

    /// None when there is no room for it.
    fn add(&mut self, ui: &mut Ui, id: impl std::hash::Hash, title: &str, icon: Option<ImageSource<'static>>, values: &[Arc<Galley>]) -> Option<Response> {
        let title = ui.painter().layout_no_wrap(title.to_string(), draw::small(), theme::WEAK);
        let icon_width = if icon.is_some() { 20.0 } else { 0.0 };
        let values_width = icon_width + values.iter().map(|value| value.size().x).sum::<f32>() + Self::VALUE_GAP * values.len().saturating_sub(1) as f32;
        let width = (title.size().x.max(values_width) + 2.0 * Self::MARGIN).ceil();
        if self.left + width > self.right_limit {
            return None;
        }
        let rect = Rect::from_x_y_ranges(self.left..=self.left + width, self.bar.y_range());
        self.left = rect.right();
        let response = ui.interact(rect, ui.id().with(id), Sense::click());
        ui.painter().vline(rect.right() - 0.5, rect.top()..=rect.bottom() - 1.0, Stroke::new(1.0_f32, theme::BORDER));
        let mut left = rect.left() + Self::MARGIN;
        draw::put(ui, egui::pos2(left, rect.top() + 14.0), Align2::LEFT_CENTER, title);
        let middle = rect.top() + 29.0;
        if let Some(icon) = icon {
            icons::paint(ui, icon, egui::pos2(left + 7.0, middle), 14.0, draw::VALUE);
            left += icon_width;
        }
        for value in values {
            left = draw::put(ui, egui::pos2(left, middle), Align2::LEFT_CENTER, value.clone()).right() + Self::VALUE_GAP;
        }
        Some(response)
    }
}

pub fn information(app: &mut App, ui: &mut Ui) {
    if let Some(session) = &app.session {
        app.control.follow(session, &app.plugins.alerts);
    }
    let bar = ui.max_rect();
    draw::underline(ui, bar);
    let tabs_left = tabs(app, ui, bar);
    // Control has the boxes of the alerts: elsewhere they are said here
    let tabs_left = if app.mode == Mode::Control { tabs_left } else { alert_sign(app, ui, bar, tabs_left) };
    // Debrief has its own, larger one
    let has_playback = app.session.as_ref().is_some_and(|session| session.shared.is_none()) && !(app.mode == Mode::Debrief && !app.panels_hidden && app.arrangements[Mode::Debrief as usize].state(Panel::Timeline as usize).open);
    const PLAYBACK_MARGIN: f32 = 14.0;

    let time = app.session.as_ref().map_or_else(|| "--:--:--".to_string(), |session| session.clock(session.time_s()));
    let clock = draw::figures(ui, &time, theme::semibold(21.0), draw::BRIGHT);
    let clock_width = (clock.size().x + 32.0).ceil();
    draw::put(ui, egui::pos2(bar.left() + 16.0, bar.center().y - 0.5), Align2::LEFT_CENTER, clock);
    ui.painter().vline(bar.left() + clock_width - 0.5, bar.top()..=bar.bottom() - 1.0, Stroke::new(1.0_f32, theme::BORDER));
    let left = bar.left() + clock_width;
    let playback_width = if has_playback { playback_width(tabs_left - 14.0 - left - 2.0 * PLAYBACK_MARGIN) + 2.0 * PLAYBACK_MARGIN } else { 0.0 };
    let mut cells = Cells { bar, left, right_limit: tabs_left - 14.0 - playback_width };

    // a recording of elsewhere has none
    if let Some(sector) = app.chart.sector(app.own_sector()) {
        let mut position = vec![ui.painter().layout_no_wrap(sector.name.clone(), draw::body(), draw::VALUE)];
        // the others by their letters, as on the labels
        let others = crate::shared::view(app).map(|shared| shared.mine.iter().skip(1).cloned().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        if !others.is_empty() {
            position.push(draw::cut(ui, &others, draw::body(), theme::TEXT, 96.0));
        }
        if let Some(response) = cells.add(ui, "position", tr!("Position"), None, &position)
            && crate::shared::view(app).is_some()
            && response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(Action::ChoosePosition.label()).clicked()
        {
            app.pending.push(Action::ChoosePosition);
        }
    } else if crate::shared::view(app).is_some() {
        let watching = [ui.painter().layout_no_wrap(tr!("Only watching").to_string(), draw::body(), theme::WARN)];
        if let Some(response) = cells.add(ui, "position", tr!("Position"), None, &watching)
            && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        {
            app.pending.push(Action::ChoosePosition);
        }
    }
    weather(app, ui, &mut cells);
    home_runway(app, ui, &mut cells);
    radar_picture(app, ui, &mut cells);
    if app.session.is_some() {
        let model = [ui.painter().layout_no_wrap(tr!("Our model").to_string(), draw::body(), draw::VALUE)];
        if let Some(response) = cells.add(ui, "detection", tr!("Detection"), Some(own_icon!("radar")), &model) {
            response.on_hover_ui(|ui| {
                ui.set_max_width(300.0);
                ui.label(tr!("What the radars see is computed here: a recording does not say what DCS showed."));
            });
        }
    }
    if has_playback {
        playback::show(app, ui, Rect::from_x_y_ranges(cells.left + PLAYBACK_MARGIN..=tabs_left - PLAYBACK_MARGIN, bar.y_range()));
    }
}

/// What is kept for playing, out of the room that it shares with the cells: the line to jump along comes before the last of them, not
/// before the position and the weather of one airfield.
fn playback_width(room: f32) -> f32 {
    const FIRST_CELLS: f32 = 300.0;
    if room >= FIRST_CELLS + playback::LEAST_WIDTH_WITH_LINE { playback::LEAST_WIDTH_WITH_LINE } else { playback::LEAST_WIDTH }
}

/// The most urgent alert, on red, left of the tabs. A click goes to it in Control. Returns what is left of the bar.
fn alert_sign(app: &mut App, ui: &mut Ui, bar: Rect, right: f32) -> f32 {
    // the same whatever the seconds say, so that nothing beside it moves
    const WIDTH: f32 = 220.0;
    let Some(urgent) = app.session.as_ref().and_then(|session| app.control.alerts.urgent(session)) else { return right };
    let sign = Rect::from_min_max(egui::pos2(right - 14.0 - WIDTH, bar.center().y - 12.5), egui::pos2(right - 14.0, bar.center().y + 11.5));
    let response = ui.interact(sign, ui.id().with("alert-sign"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let border = if response.hovered() { app.theme.conflict_text } else { app.theme.conflict };
    ui.painter().rect(sign, 3.0, app.theme.conflict_label, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    draw::put(ui, sign.center(), Align2::CENTER_CENTER, draw::cut(ui, &urgent.text, theme::semibold(12.0), app.theme.conflict_text, WIDTH - 16.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &urgent.text));
    if response.on_hover_text(tr!("{alert}. Click to see it in Control", alert = &urgent.text)).clicked() {
        app.mode = Mode::Control;
        let position = app.session.as_ref().and_then(|session| session.contact(&urgent.subject)).map(|contact| contact.track.position);
        app.selected = Some(urgent.subject);
        // the map does not move for what is on it
        if let Some(position) = position.filter(|&position| !app.view.is_visible(app.view.to_screen(position), -40.0)) {
            crate::work::centre_on(app, position);
        }
        ui.ctx().request_repaint();
    }
    sign.left()
}

/// What the radars give now, where no weather came with the recording to fill the bar.
fn radar_picture(app: &App, ui: &mut Ui, cells: &mut Cells) {
    let Some(session) = app.session.as_ref().filter(|session| session.exercise.weather.is_empty()) else { return };
    let radars = &session.picture().radars;
    let working = radars.iter().filter(|radar| radar.state == picture::RadarState::Working).count();
    let followed = session.contacts.iter().filter(|contact| contact.track.coasting_s.is_none()).count();
    let assumed = session.contacts.iter().filter(|contact| contact.work.state == picture::ControlState::Assumed).count();
    let counts = [
        ("radars", tr!("Radars working"), tr!("{working} of {all}", working = working, all = radars.len()), working < radars.len()),
        ("followed", tr!("On the radar"), crate::control::aircraft_text(followed), false),
        ("assumed", tr!("Assumed"), assumed.to_string(), false),
    ];
    for (id, title, value, is_caution) in counts {
        let value = draw::figures(ui, &value, draw::body(), if is_caution { theme::WARN } else { draw::VALUE });
        cells.add(ui, id, title, None, &[value]);
    }
}

/// Runway in use of the airfield one works from, when no weather came for it. A click chooses another end.
fn home_runway(app: &mut App, ui: &mut Ui, cells: &mut Cells) {
    let Some(session) = &app.session else { return };
    // the first one: the nearest to the side
    // together, that of the position one holds
    let desk = crate::shared::desk(app);
    let own = desk.as_ref().and_then(|desk| desk.airfield()).unwrap_or_default();
    let own = app.chart.airfields.iter().position(|airfield| airfield.name == own).unwrap_or_default();
    let Some(airfield) = app.chart.airfields.get(own).filter(|airfield| !airfield.other_runways.is_empty()) else { return };
    if session.exercise.weather.iter().any(|weather| weather.airfield == airfield.name) {
        return;
    }
    let runway = draw::figures(ui, &airfield.runway.name, theme::semibold(12.0), draw::BRIGHT);
    let Some(response) = cells.add(ui, "home-runway", &airfield.name, None, &[runway]) else { return };
    let text = tr!("Runway {runway} in use", runway = airfield.runway.name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{}: {text}", airfield.name)));
    if session.shared.is_some() {
        let name = airfield.name.clone();
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr!("Click to tell everybody of the runway, the wind and the pressure"));
        if response.clicked() {
            crate::shared::fields::open(app, Some(&name));
        }
        return;
    }
    let mut chosen = None;
    draw::popup(&response).show(|ui| {
        const WIDTH: f32 = 170.0;
        draw::menu_title(ui, WIDTH, tr!("Runway in use"));
        for (_, runway) in airfield.runway_ends() {
            let length = tr!("{length} ft", length = format!("{:.0}", runway.length_ft));
            if draw::menu_row(ui, WIDTH, &runway.name, &length, runway.name == airfield.runway.name) {
                chosen = Some(runway.name.clone());
                ui.close();
            }
        }
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.on_hover_ui(|ui| {
        ui.label(text);
        ui.label(tr!("The traffic seen landing changes it, until you choose one"));
    });
    if let (Some(name), Some(session)) = (chosen, &mut app.session) {
        session.use_runway(0, &name);
    }
}

/// Runway in use, wind and pressure of the airfields. A new pressure stays amber until it is clicked.
fn weather(app: &mut App, ui: &mut Ui, cells: &mut Cells) {
    let (mut read, mut opened) = (None, None);
    let Some(session) = &app.session else { return };
    for (i, weather) in session.exercise.weather.iter().enumerate() {
        let runway = app.chart.airfields.iter().find(|airfield| airfield.name == weather.airfield).map_or("", |airfield| airfield.runway.name.as_str());
        let wind = format!("{:03}/{:02}", weather.wind_from_deg, weather.wind_kt);
        let pressure = if weather.is_new { tr!("Q{pressure} new", pressure = weather.qnh_hpa) } else { format!("Q{}", weather.qnh_hpa) };
        let mut values = vec![
            draw::figures(ui, runway, theme::semibold(12.0), draw::BRIGHT),
            draw::figures(ui, &wind, draw::body(), theme::TEXT),
            draw::figures(ui, &pressure, draw::body(), if weather.is_new { theme::WARN } else { theme::TEXT }),
        ];
        if !weather.letter.is_empty() {
            values.push(draw::figures(ui, &weather.letter, theme::semibold(12.0), theme::TEXT));
        }
        if !weather.note.is_empty() {
            values.push(draw::cut(ui, &weather.note, draw::body(), theme::WARN, 110.0));
        }
        let Some(response) = cells.add(ui, ("weather", i), &weather.airfield, None, &values) else { continue };
        if response.clicked() {
            // what is read already is opened, to be changed
            if weather.is_new { read = Some(i) } else { opened = Some(weather.airfield.clone()) }
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, weather.is_new, format!("{} {runway} {wind} {pressure}", weather.airfield)));
        let response = if weather.is_new { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response };
        response.on_hover_ui(|ui| {
            ui.label(tr!("Runway {runway} in use", runway = runway));
            ui.label(tr!("Wind from {direction}° at {speed} kt", direction = format!("{:03}", weather.wind_from_deg), speed = weather.wind_kt));
            ui.label(tr!("QNH {pressure} hPa", pressure = weather.qnh_hpa));
            if !weather.letter.is_empty() {
                ui.label(tr!("Information {letter}", letter = weather.letter));
            }
            if !weather.note.is_empty() {
                ui.label(&weather.note);
            }
            if weather.is_new {
                ui.colored_label(theme::WARN, tr!("Click once you have read it"));
            }
        });
    }
    if let (Some(i), Some(session)) = (read, &mut app.session) {
        session.exercise.weather[i].is_new = false;
    }
    if let Some(airfield) = opened.filter(|_| crate::shared::view(app).is_some()) {
        crate::shared::fields::open(app, Some(&airfield));
    }
}

/// The five views, and the way out of the inspector; returns where they begin.
fn tabs(app: &mut App, ui: &mut Ui, bar: Rect) -> f32 {
    let segments = Mode::TABS.map(|mode| draw::Segment { text: mode.label(), is_on: mode == app.mode, fill_on: theme::SEL_BG, tooltip: "" });
    let (rect, clicked) = draw::segments(ui, egui::pos2(bar.right() - 14.0, bar.center().y - 0.5), ui.id().with("tabs"), &segments);
    if let Some(chosen) = clicked {
        app.mode = Mode::TABS[chosen];
        ui.ctx().request_repaint();
    }
    if app.mode != Mode::Inspector {
        return rect.left();
    }
    let (close, is_clicked) = draw::button_before(ui, pos2(rect.left() - 8.0, rect.center().y), ui.id().with("close-inspector"), tr!("Close the inspector"));
    if is_clicked.on_hover_text(tr!("Back to the last view (Esc)")).clicked() {
        crate::inspector::close(app);
        ui.ctx().request_repaint();
    }
    close.left()
}

// ---------------- status bar ----------------

/// "N42 31.4 E041 44.9".
fn coordinates_text([latitude, longitude]: [f64; 2]) -> String {
    let degrees_and_minutes = |degrees: f64| {
        // in tenths of a minute first: 59.96 minutes are the next degree
        let tenths = (degrees.abs() * 600.0).round() as u32;
        (tenths / 600, tenths % 600 / 10, tenths % 10)
    };
    let (north, north_minutes, north_tenths) = degrees_and_minutes(latitude);
    let (east, east_minutes, east_tenths) = degrees_and_minutes(longitude);
    let letters = [if latitude < 0.0 { 'S' } else { 'N' }, if longitude < 0.0 { 'W' } else { 'E' }];
    format!("{}{north:02} {north_minutes:02}.{north_tenths} {}{east:03} {east_minutes:02}.{east_tenths}", letters[0], letters[1])
}

/// The airfield the position is named after, else the first of the chart.
fn home_airfield<'a>(chart: &'a Chart, own_sector: &str) -> Option<&'a picture::chart::Airfield> {
    let sector_name = chart.sector(own_sector).map(|sector| sector.name.as_str()).unwrap_or_default();
    chart.airfields.iter().find(|airfield| sector_name.starts_with(&airfield.name)).or(chart.airfields.first())
}

/// A cell of the status bar and the line on its right.
struct StatusCells {
    bar: Rect,
    left: f32,
}

impl StatusCells {
    fn add(&mut self, ui: &mut Ui, width: f32, icon: Option<ImageSource<'static>>, text: &str, color: Color32, tooltip: Option<&str>) -> Response {
        let rect = Rect::from_x_y_ranges(self.left..=(self.left + width).round(), self.bar.y_range());
        self.left = rect.right();
        let response = ui.interact(rect, ui.id().with(("status", self.left as i32)), if tooltip.is_some() { Sense::click() } else { Sense::hover() });
        if tooltip.is_some() && response.hovered() {
            ui.painter().rect_filled(rect, 0.0, theme::HOVER);
        }
        let mut left = rect.left() + 10.0;
        if let Some(icon) = icon {
            icons::paint(ui, icon, egui::pos2(left + 6.0, rect.center().y), 12.0, theme::STATUS_TEXT);
            left += 18.0;
        }
        let painter = ui.painter().with_clip_rect(rect.shrink2(Vec2::new(3.0, 0.0)).intersect(ui.clip_rect()));
        let galley = draw::figures(ui, text, draw::small(), color);
        painter.galley(egui::pos2(left, rect.center().y - galley.size().y / 2.0), galley, color);
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0_f32, theme::BORDER));
        response.widget_info(|| egui::WidgetInfo::labeled(if tooltip.is_some() { egui::WidgetType::Button } else { egui::WidgetType::Label }, true, text));
        match tooltip {
            Some(tooltip) => response.on_hover_text(tooltip),
            None => response,
        }
    }

    /// As wide as `longest`: the cell keeps its width whatever it says.
    fn add_fixed(&mut self, ui: &mut Ui, longest: &str, text: &str) {
        let width = draw::figures(ui, longest, draw::small(), theme::STATUS_TEXT).size().x + 20.0;
        self.add(ui, width, None, text, theme::STATUS_TEXT, None);
    }

    /// As `add_fixed`, for a value that one can change.
    fn add_choice(&mut self, ui: &mut Ui, longest: &str, text: &str, color: Color32, tooltip: &str) -> Response {
        let width = [longest, text].map(|text| draw::figures(ui, text, draw::small(), color).size().x).into_iter().fold(0.0, f32::max) + 20.0;
        self.add(ui, width, None, text, color, Some(tooltip)).on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

pub fn status(app: &mut App, ui: &mut Ui) {
    let bar = ui.max_rect();
    ui.painter().hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0_f32, Color32::from_rgb(0x24, 0x27, 0x2b)));
    let mut cells = StatusCells { bar, left: bar.left() };
    // under the mouse; the centre of the scope when it is elsewhere
    let has_scope = matches!(app.mode, Mode::Control | Mode::Coverage | Mode::Debrief | Mode::Inspector);
    let view = *app.view_on_show();
    let pointer = ui.ctx().pointer_hover_pos().filter(|&pointer| has_scope && view.rect.contains(pointer));
    let place = pointer.map_or(view.centre, |pointer| view.to_flat(pointer));
    let variation_deg = app.chart.variation_deg;
    // elsewhere the chart has nothing to measure from
    let is_on_chart = app.session.as_ref().is_none_or(|session| session.is_on_chart);
    if has_scope && is_on_chart {
        cells.add(ui, 150.0, None, &coordinates_text(app.chart.latitude_longitude(place)), theme::STATUS_TEXT, None);
    }
    // together, that of whichever of one's positions has a field
    let own_field = crate::shared::desk(app).and_then(|desk| app.chart.airfields.iter().find(|airfield| Some(airfield.name.as_str()) == desk.airfield()));
    if has_scope && is_on_chart && let Some(airfield) = own_field.or_else(|| home_airfield(&app.chart, app.own_sector())) {
        cells.add_fixed(ui, &format!("{} 000/000.0", airfield.name), &format!("{} {}", airfield.name, geometry::bearing_and_range_text(airfield.position, place, variation_deg)));
    }
    if has_scope && let Some(bullseye) = app.chart.bullseye {
        let place_text = geometry::bearing_and_range_text(bullseye, place, variation_deg);
        cells.add_fixed(ui, &tr!("Bullseye {place}", place = "000/000.0"), &tr!("Bullseye {place}", place = place_text));
    }
    if has_scope {
        scope_cells::show(app, ui, &mut cells);
    }
    // what is played, and how fast, is said beside the button that plays it; a link has nowhere else to tell its state
    if let Some((text, _)) = app.session.as_ref().and_then(crate::connect::live_text)
        && cells.add(ui, 280.0, Some(own_icon!("plug")), &text, theme::STATUS_TEXT, Some(tr!("Server and link"))).clicked()
    {
        app.pending.push(Action::Connect);
    }
    // together, how many are there now
    if let Some(shared) = app.session.as_ref().and_then(|session| session.shared.as_ref()) {
        let controllers = shared.room.members.iter().filter(|member| member.lost_unix_s.is_none()).count();
        let text = if controllers == 1 { tr!("1 controller").to_string() } else { tr!("{count} controllers", count = controllers) };
        if controllers > 0 && cells.add_choice(ui, &text, &text, theme::STATUS_TEXT, tr!("Show the controllers")).clicked() {
            app.arrangements[Mode::Control as usize].show(Panel::Controllers as usize);
            app.panels_hidden = false;
            app.mode = Mode::Control;
        }
    }
    let message_right = terrain_notice(app, ui, cells.left + 10.0, bar.right() - 10.0, bar.center().y);
    let message_right = shows_truth(app, ui, cells.left + 10.0, message_right, bar.center().y);
    let damaged_lines = app.session.as_ref().map_or(0, |session| session.damaged_lines);
    let computed_part = app.session.as_ref().and_then(|session| session.moment.computed_part);
    let computing = computed_part.map(|part| (tr!("The radars are played until there: {percent} %", percent = (part * 100.0) as u32), false));
    let (message, color) = match computing.as_ref().or(app.status.as_ref()) {
        Some((message, true)) => (message.clone(), theme::ERROR),
        Some((message, false)) => (message.clone(), theme::STATUS_TEXT),
        None if damaged_lines > 0 => (tr!("{count} damaged lines were skipped", count = damaged_lines), theme::WARN),
        None => return,
    };
    let left = cells.left + 10.0;
    let room = message_right - left;
    if room > 40.0 {
        let galley = draw::cut(ui, &message, draw::small(), color, room);
        let is_cut = galley.elided;
        let rect = draw::put(ui, egui::pos2(left, bar.center().y), Align2::LEFT_CENTER, galley);
        let response = ui.interact(rect, ui.id().with("status-message"), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &message));
        if is_cut {
            response.on_hover_text(message);
        }
    }
}

/// Whose mountains hide aircraft, when no file came with the recording; without any, the scope shows what mountains would hide. Returns
/// what is left for the message, on its left.
fn terrain_notice(app: &App, ui: &mut Ui, left: f32, right: f32, middle: f32) -> f32 {
    let Some(session) = app.session.as_ref() else { return right };
    if right - left < 40.0 {
        return right;
    }
    if let Some(text) = session.terrain_text() {
        let rect = draw::put(ui, egui::pos2(right, middle), Align2::RIGHT_CENTER, draw::cut(ui, &text, draw::small(), theme::STATUS_TEXT, right - left));
        let response = ui.interact(rect, ui.id().with("terrain"), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
        response.on_hover_ui(|ui| {
            ui.set_max_width(300.0);
            ui.label(tr!("The mountains are the real ones, not those of DCS: a ridge may hide a little more or a little less. A file beside the recording would come first: {file}", file = session.terrain_name()));
        });
        return rect.left() - 20.0;
    }
    if session.relief.is_some() {
        return right;
    }
    let galley = draw::cut(ui, tr!("No terrain: relief hides nothing"), draw::small(), theme::WARN, right - left);
    let rect = draw::put(ui, egui::pos2(right, middle), Align2::RIGHT_CENTER, galley);
    let response = ui.interact(rect, ui.id().with("no-terrain"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, tr!("No terrain: relief hides nothing")));
    response.on_hover_ui(|ui| {
        ui.set_max_width(300.0);
        ui.label(tr!("The radars see as over a flat sea. The mountains come from a file beside the recording: {file}", file = session.terrain_name()));
    });
    rect.left() - 20.0
}

/// Debrief and the inspector are the only ones that show what no radar gave: it is said as long as they do. As `terrain_notice`.
fn shows_truth(app: &App, ui: &mut Ui, left: f32, right: f32, middle: f32) -> f32 {
    // closed as long as the mission is live
    if app.session.as_ref().is_none_or(|session| session.is_live()) || right - left < 40.0 {
        return right;
    }
    let text = match app.mode {
        Mode::Debrief if crate::debrief::shows_unseen(app) => tr!("Debrief: what no radar saw is shown"),
        Mode::Inspector => tr!("Recording: the inspector shows what the simulator knows"),
        _ => return right,
    };
    let rect = draw::put(ui, egui::pos2(right, middle), Align2::RIGHT_CENTER, draw::cut(ui, text, draw::small(), theme::WARN, right - left));
    let response = ui.interact(rect, ui.id().with("shows-truth"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    rect.left() - 20.0
}

// ---------------- tool palette ----------------

/// The strip on the left of the scope: tools, layers, search.
pub fn tool_palette(app: &mut App, ui: &mut Ui) {
    const BUTTON: f32 = 28.0;
    egui::Panel::left("tools").exact_size(36.0).resizable(false).show_separator_line(false).frame(egui::Frame::NONE.fill(theme::BAR)).show_inside(ui, |ui| {
        let strip = ui.max_rect();
        ui.painter().vline(strip.right() - 0.5, strip.y_range(), Stroke::new(1.0_f32, theme::BORDER));
        let mut top = strip.top() + 4.0;
        let mut place = || {
            let rect = Rect::from_min_size(egui::pos2(strip.left() + 4.0, top), Vec2::splat(BUTTON));
            top += BUTTON + 2.0;
            rect
        };
        let tools = [(Action::ToolSelect, icon!("select")), (Action::ToolMeasure, icon!("measure")), (Action::ToolSeparation, own_icon!("separation")), (Action::ToolCircle, own_icon!("circle"))];
        for (tool, icon) in tools {
            tool_button(app, ui, place(), tool, icon);
        }
        if crate::shared::view(app).is_some() {
            tool_button(app, ui, place(), Action::ToolDraw, icon!("draw-area"));
        }
        for (tool, icon, hint) in crate::plugins::on_scope::tools(app) {
            if icons::button_at(ui, place(), ui.id().with(("tool-of-plugin", &hint)), icon, &hint, true, app.work.tool == tool).clicked() {
                app.work.set_tool(tool);
            }
        }
        // a line between the tools and the rest
        let separator = place();
        ui.painter().hline(separator.left() + 4.0..=separator.right() - 4.0, separator.top() + 3.5, Stroke::new(1.0_f32, theme::GROUP_SEP));
        let raise = Vec2::new(0.0, -21.0);
        let layers = icons::button_at(ui, place().translate(raise), ui.id().with("layers"), icon!("layers"), tr!("Layers"), true, false);
        draw::popup(&layers).align(egui::RectAlign::RIGHT_START).gap(6.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| layers_menu(app, ui));
        tool_button(app, ui, place().translate(raise), Action::CommandPalette, icon!("search"));
    });
}

fn tool_button(app: &mut App, ui: &mut Ui, rect: Rect, action: Action, icon: ImageSource<'static>) {
    let keys = app.keymap.text(ui.ctx(), action);
    let tooltip = if keys.is_empty() { action.label().to_string() } else { tr!("{name} ({keys})", name = action.label(), keys = keys) };
    if icons::button_at(ui, rect, ui.id().with(("tool", action as usize)), icon, &tooltip, true, app.is_on(action)).clicked() {
        app.pending.push(action);
    }
}

/// What the scope shows; it stays open while one tries.
fn layers_menu(app: &mut App, ui: &mut Ui) {
    layers(app, ui);
    if app.mode == Mode::Control {
        draw::menu_title(ui, LAYERS_WIDTH, tr!("Windows"));
        for (window, name) in [(FloatingWindow::SectorInbound, tr!("Sector inbound")), (FloatingWindow::Final, tr!("Final from the side")), (FloatingWindow::Alerts, tr!("Alerts")), (FloatingWindow::RawVideo, tr!("Raw video"))] {
            if check_row(ui, LAYERS_WIDTH, name, app.control.floating.is_open(window)) {
                app.control.floating.toggle(window);
            }
        }
    }
}

const LAYERS_WIDTH: f32 = 300.0;

/// Each layer with its switch and its brightness, the length of the vectors and of the history. Also the Radar menu.
pub fn layers(app: &mut App, ui: &mut Ui) {
    draw::menu_title(ui, LAYERS_WIDTH, tr!("Layers"));
    layer_row(app, ui, Action::ToggleRelief, |brightness| &mut brightness.relief);
    layer_row(app, ui, Action::ToggleRings, |brightness| &mut brightness.rings);
    layer_row(app, ui, Action::ToggleBearings, |brightness| &mut brightness.bearings);
    layer_row(app, ui, Action::ToggleSectors, |brightness| &mut brightness.sectors);
    layer_row(app, ui, Action::TogglePoints, |brightness| &mut brightness.points);
    layer_row(app, ui, Action::ToggleRadars, |brightness| &mut brightness.radars);
    layer_row(app, ui, Action::ToggleGround, |brightness| &mut brightness.ground);
    layer_row(app, ui, Action::ToggleHistory, |brightness| &mut brightness.history);
    under_name(ui, |ui| preferences::history_dots(ui, &mut app.layers));
    layer_row(app, ui, Action::ToggleVectors, |brightness| &mut brightness.vectors);
    under_name(ui, |ui| preferences::vector_length(ui, &mut app.layers));
    if check_row(ui, LAYERS_WIDTH, Action::ToggleLevels.label(), app.is_on(Action::ToggleLevels)) {
        app.pending.push(Action::ToggleLevels);
    }
    under_name(ui, |ui| scope_cells::level_fields(ui, &mut app.layers.levels));
}

/// More about the layer above, lined up with its name.
fn under_name(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(30.0);
        add(ui);
    });
    ui.add_space(5.0);
}

fn layer_row(app: &mut App, ui: &mut Ui, action: Action, brightness_of: fn(&mut Brightness) -> &mut u8) {
    const PERCENT_WIDTH: f32 = 48.0;
    const SLIDER_WIDTH: f32 = 96.0;
    let is_on = app.is_on(action);
    ui.horizontal(|ui| {
        if check_row(ui, LAYERS_WIDTH - SLIDER_WIDTH - PERCENT_WIDTH, action.label(), is_on) {
            app.pending.push(action);
        }
        let percent = brightness_of(&mut app.layers.brightness);
        ui.spacing_mut().slider_width = SLIDER_WIDTH;
        ui.spacing_mut().slider_rail_height = 3.0;
        // the handle is as large as this allows
        ui.spacing_mut().interact_size.y = 12.0;
        let slider = egui::Slider::new(percent, BRIGHTNESS_PERCENT).step_by(5.0).show_value(false).trailing_fill(true);
        ui.add_enabled(is_on, slider).on_hover_text(tr!("Brightness"));
        let (rect, response) = ui.allocate_exact_size(Vec2::new(PERCENT_WIDTH, 24.0), Sense::click());
        let color = if is_on && *percent != 100 { theme::TEXT } else { theme::WEAK };
        draw::put(ui, egui::pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, draw::figures(ui, &tr!("{percent}%", percent = *percent), draw::small(), color));
        if *percent != 100 && response.on_hover_text(tr!("Click for the usual brightness")).clicked() {
            *percent = 100;
        }
    });
}

/// A line that switches something; returns whether it was clicked.
fn check_row(ui: &mut Ui, width: f32, text: &str, is_on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    if is_on {
        icons::paint(ui, icon!("check"), egui::pos2(rect.left() + 16.0, rect.center().y), 12.0, theme::SEL_ICON);
    }
    draw::put(ui, egui::pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, text, draw::body(), if is_on { theme::TEXT } else { theme::WEAK }, width - 38.0));
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, is_on, text));
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_are_in_degrees_and_minutes() {
        assert_eq!(coordinates_text([42.0 + 31.4 / 60.0, 41.0 + 44.9 / 60.0]), "N42 31.4 E041 44.9");
        assert_eq!(coordinates_text([-(1.0 + 59.97 / 60.0), -0.5]), "S02 00.0 W000 30.0");
    }

    #[test]
    fn the_line_of_the_time_gives_way_only_to_the_first_cells() {
        assert_eq!([700.0, 400.0].map(playback_width), [playback::LEAST_WIDTH_WITH_LINE, playback::LEAST_WIDTH]);
    }
}
