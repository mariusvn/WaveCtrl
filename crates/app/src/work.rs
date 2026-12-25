//! The controller's hands: tools of the scope, menus of the labels, command line.

pub mod command_line;
mod menu;
pub mod speech;

use crate::action::Action;
use crate::app::App;
use crate::scope_area::Click;
use egui::{Align2, Pos2, Rect, Ui};
use i18n::tr;
use picture::geometry::{self, METRES_PER_NM};
use picture::{ControlState, Flat, Order, Subject};
use scope::Canvas;
use scope::canvas::text_width;
use scope::label::{ClickAction, FieldKind};
pub use command_line::command_line;
pub use menu::{Menu, MenuKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tool {
    #[default]
    Select,
    /// Range and bearing between two places or flights.
    Measure,
    /// How close two flights will pass.
    Separation,
    /// The separation minimum around a flight.
    Circle,
}

/// One end of a measure: it follows a flight, or stays on the map.
#[derive(Clone, PartialEq, Debug)]
pub enum End {
    Flight(Subject),
    Place(Flat),
}

#[derive(Default)]
pub struct WorkState {
    pub tool: Tool,
    /// The label that follows the mouse.
    pub dragged_label: Option<Subject>,
    pub menu: Option<Menu>,
    pub command: command_line::CommandLine,
    /// The last one may still be drawn by the mouse.
    pub measures: Vec<[End; 2]>,
    is_measuring: bool,
    /// Turned over a field and not yet worth a step.
    pub wheel_points: f32,
    /// The first flight of the separation tool, then both.
    pub separation: Vec<Subject>,
    pub circles: Vec<Subject>,
}

impl WorkState {
    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.menu = None;
        if tool != Tool::Separation {
            self.separation.clear();
        }
    }

    pub fn focus_command_line(&mut self) {
        self.command.asks_focus = true;
    }

    pub fn clear_measures(&mut self) {
        self.measures.clear();
        self.separation.clear();
        self.circles.clear();
    }

    pub fn has_measures(&self) -> bool {
        !(self.measures.is_empty() && self.separation.is_empty() && self.circles.is_empty())
    }
}

fn position_of(app: &App, end: &End) -> Option<Flat> {
    match end {
        End::Place(position) => Some(*position),
        End::Flight(subject) => app.session.as_ref()?.contact(subject).map(|contact| contact.track.position),
    }
}

fn end_at(app: &App, pointer: Pos2) -> End {
    match app.traffic.hit(pointer) {
        Some(hit) => End::Flight(hit.subject),
        None => End::Place(app.view.to_flat(pointer)),
    }
}

/// "1 min 24 s".
pub fn duration_text(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    if seconds < 60 {
        tr!("{seconds} s", seconds = seconds)
    } else if seconds % 60 == 0 {
        tr!("{minutes} min", minutes = seconds / 60)
    } else {
        tr!("{minutes} min {seconds} s", minutes = seconds / 60, seconds = seconds % 60)
    }
}

/// Where the text of a measure begins, and its lines.
struct MeasureText {
    ends: [Pos2; 2],
    at: Pos2,
    lines: Vec<String>,
}

impl MeasureText {
    fn rect(&self, size: f32) -> Rect {
        let width = self.lines.iter().map(|line| text_width(line, size)).fold(0.0, f32::max);
        Rect::from_min_size(self.at - egui::vec2(0.0, size), egui::vec2(width, MEASURE_LINE * self.lines.len() as f32 + 2.0))
    }
}

const MEASURE_LINE: f32 = 14.0;

fn measure_texts(app: &App) -> Vec<MeasureText> {
    let Some(session) = &app.session else { return Vec::new() };
    let of_measure = |ends: &[End; 2]| {
        let (from, to) = (position_of(app, &ends[0])?, position_of(app, &ends[1])?);
        let (from_screen, to_screen) = (app.view.to_screen(from), app.view.to_screen(to));
        // beside the middle of the line, on the side where it does not cross it
        let is_descending = (to_screen.y - from_screen.y) * (to_screen.x - from_screen.x) > 0.0;
        let at = from_screen.lerp(to_screen, 0.5) + egui::vec2(8.0, if is_descending { -6.0 } else { 14.0 });
        let mut lines = vec![geometry::bearing_and_range_text(from, to, app.chart.variation_deg)];
        // how long the first flight needs to be there
        if let (End::Flight(subject), End::Place(_)) = (&ends[0], &ends[1])
            && let Some(contact) = session.contact(subject).filter(|contact| contact.track.has_velocity && contact.track.speed_kt() > 30.0)
        {
            lines.push(duration_text(geometry::distance_nm(from, to) / contact.track.speed_kt() * 3600.0));
        }
        Some(MeasureText { ends: [from_screen, to_screen], at, lines })
    };
    app.work.measures.iter().filter_map(of_measure).collect()
}

/// Labels leave them free.
pub fn measure_rects(app: &App) -> Vec<Rect> {
    measure_texts(app).iter().map(|text| text.rect(app.theme.label_size - 0.5)).collect()
}

/// Measures and circles, above the traffic.
pub fn draw_tools(app: &App, canvas: &mut Canvas) {
    let Some(session) = &app.session else { return };
    let (theme, view) = (&app.theme, &app.view);
    let size = theme.label_size - 0.5;
    for (measure, ends) in measure_texts(app).iter().zip(&app.work.measures) {
        canvas.line(measure.ends[0], measure.ends[1], 1.2, theme.caution);
        for (end, place) in ends.iter().zip(measure.ends) {
            if matches!(end, End::Place(_)) {
                canvas.disc(place, 2.0, theme.caution);
            }
        }
        for (i, line) in measure.lines.iter().enumerate() {
            canvas.text(measure.at + egui::vec2(0.0, i as f32 * MEASURE_LINE), line, size, false, theme.caution);
        }
    }
    for subject in &app.work.circles {
        if let Some(contact) = session.contact(subject) {
            let radius = picture::conflict::MINIMUM_NM as f32 * view.points_per_nm();
            canvas.large_ring(view.to_screen(contact.track.position), radius, 1.2, theme.caution, view.rect);
        }
    }
    if let [one, other] = &app.work.separation[..]
        && let (Some(one), Some(other)) = (session.contact(one), session.contact(other))
    {
        let ([in_s, distance_nm], places) = closest_point(&one.track, &other.track);
        let [one_there, other_there] = places.map(|place| view.to_screen(place));
        canvas.dashed_line(view.to_screen(one.track.position), one_there, 1.0, theme.caution, 5.0, 4.0);
        canvas.dashed_line(view.to_screen(other.track.position), other_there, 1.0, theme.caution, 5.0, 4.0);
        canvas.line(one_there, other_there, 1.6, theme.caution);
        canvas.ring(one_there, 4.0, 1.2, theme.caution);
        canvas.ring(other_there, 4.0, 1.2, theme.caution);
        let text = if in_s > 0.0 { tr!("{distance} NM in {time}", distance = i18n::format_decimal(distance_nm, 1), time = duration_text(in_s)) } else { tr!("{distance} NM, moving apart", distance = i18n::format_decimal(distance_nm, 1)) };
        canvas.text(one_there.lerp(other_there, 0.5) + egui::vec2(9.0, -7.0), &text, size, true, theme.caution);
    }
}

/// In how many seconds two tracks are closest and how near, in NM; and where both are then.
fn closest_point(one: &picture::Track, other: &picture::Track) -> ([f64; 2], [Flat; 2]) {
    let relative = [other.position[0] - one.position[0], other.position[1] - one.position[1]];
    let closing = [other.velocity_mps[0] - one.velocity_mps[0], other.velocity_mps[1] - one.velocity_mps[1]];
    let closing_squared = closing[0] * closing[0] + closing[1] * closing[1];
    let in_s = if closing_squared < 1.0 { 0.0 } else { (-(relative[0] * closing[0] + relative[1] * closing[1]) / closing_squared).max(0.0) };
    let after = |track: &picture::Track| [track.position[0] + track.velocity_mps[0] * in_s, track.position[1] + track.velocity_mps[1] * in_s];
    let places = [after(one), after(other)];
    ([in_s, geometry::distance_m(places[0], places[1]) / METRES_PER_NM], places)
}

/// What the mouse asked on the scope, and the menu that is open. Call it after the scope is drawn.
pub fn follow(app: &mut App, ui: &mut Ui, response: &egui::Response, click: Option<Click>) {
    // a measure to a flight that the radars lost ends with it
    if app.session.is_some() {
        let mut measures = std::mem::take(&mut app.work.measures);
        measures.retain(|ends| ends.iter().all(|end| position_of(app, end).is_some()));
        app.work.measures = measures;
    }
    match app.work.tool {
        Tool::Select => {}
        Tool::Measure => measure(app, ui, response),
        Tool::Separation | Tool::Circle => {}
    }
    if let Some(click) = click {
        app.work.menu = None;
        take_click(app, click);
    }
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
        if app.work.menu.take().is_none() {
            if app.work.has_measures() {
                app.work.clear_measures();
            } else if app.work.tool != Tool::Select {
                app.work.set_tool(Tool::Select);
            } else {
                app.selected = None;
            }
        }
    }
    menu::show(app, ui.ctx());
    if app.session.is_none() {
        invitation(app, ui);
    }
}

fn measure(app: &mut App, ui: &Ui, response: &egui::Response) {
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        let start = end_at(app, origin);
        // one measure at a time, more with Shift
        if !ui.input(|input| input.modifiers.shift) {
            app.work.measures.clear();
        }
        app.work.measures.push([start.clone(), start]);
        app.work.is_measuring = true;
    }
    if app.work.is_measuring
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let end = end_at(app, pointer);
        if let Some(measure) = app.work.measures.last_mut() {
            measure[1] = end;
        }
    }
    if response.drag_stopped() {
        app.work.is_measuring = false;
    }
}

fn take_click(app: &mut App, click: Click) {
    let (subject, at, is_secondary, field_action) = match click {
        Click::Map { is_secondary } => {
            if !is_secondary && app.work.tool == Tool::Select {
                app.selected = None;
            }
            return;
        }
        Click::Symbol { subject, at, is_secondary } => (subject, at, is_secondary, None),
        Click::Label { subject, action, at } => (subject, at, false, Some(action)),
    };
    match app.work.tool {
        Tool::Circle => {
            let circles = &mut app.work.circles;
            match circles.iter().position(|circle| *circle == subject) {
                Some(there) => drop(circles.remove(there)),
                None => circles.push(subject),
            }
            return;
        }
        Tool::Separation => {
            let pair = &mut app.work.separation;
            if pair.len() == 2 {
                pair.clear();
            }
            if !pair.contains(&subject) {
                pair.push(subject);
            }
            return;
        }
        Tool::Select | Tool::Measure => {}
    }
    app.selected = Some(subject.clone());
    let has_plan = matches!(subject, Subject::Callsign(_));
    let mut open = |kind| app.work.menu = Some(Menu { subject: subject.clone(), kind, at });
    match field_action {
        // an echo has nothing to be cleared to: its menu says what it is
        None if is_secondary => open(if has_plan { MenuKind::Level } else { MenuKind::Identity }),
        None | Some(ClickAction::Nothing | ClickAction::OpenFlight) => {}
        Some(ClickAction::LevelMenu) if !has_plan => open(MenuKind::Identity),
        Some(ClickAction::LevelMenu | ClickAction::UpOrDown10) => open(MenuKind::Level),
        Some(ClickAction::HeadingMenu) => open(MenuKind::Heading),
        Some(ClickAction::SpeedMenu) => open(MenuKind::Speed),
        Some(ClickAction::DirectMenu) => open(MenuKind::Direct),
        Some(ClickAction::Assume) => app.pending.push(Action::Assume),
        Some(ClickAction::Transfer) => app.pending.push(Action::Transfer),
        Some(ClickAction::ConfirmLevel) => {
            // what the aircraft holds now becomes its clearance
            let level = app.session.as_ref().and_then(|session| session.contact(&subject)?.track.flight_level());
            if let Some(level) = level.and_then(|level| u16::try_from(level).ok()) {
                give(app, &subject, Order::Level(level / 10 * 10));
            }
        }
        Some(ClickAction::AskNextSector) => open(MenuKind::ExitLevel),
    }
}

/// Tens up or down of a cleared level, a heading or a speed, of a flight one has assumed.
pub fn turn_value(app: &mut App, subject: &Subject, field: FieldKind, steps: i32) {
    let Some(contact) = app.session.as_ref().and_then(|session| session.contact(subject)).filter(|contact| contact.work.state == ControlState::Assumed) else { return };
    let tens = |value: f64| (value / 10.0).round() as i32 * 10;
    let order = match field {
        FieldKind::AssignedHeading | FieldKind::MagneticHeading => {
            let heading = contact.work.heading.map_or_else(|| tens(contact.track.course_deg() - app.chart.variation_deg), i32::from);
            Order::Heading(Some((heading + steps * 10 - 1).rem_euclid(360) as u16 + 1))
        }
        FieldKind::AssignedSpeed | FieldKind::GroundSpeed => {
            let speed = contact.work.speed.map_or_else(|| tens(contact.track.speed_kt()), i32::from);
            Order::Speed(Some((speed + steps * 10).clamp(60, 1500) as u16))
        }
        _ => {
            let Some(level) = contact.work.cleared_level.map(i32::from).or(contact.track.altitude_ft.map(|altitude_ft| tens(altitude_ft / 100.0))) else { return };
            Order::Level((level + steps * 10).clamp(10, 600) as u16)
        }
    };
    give(app, subject, order);
}

/// Gives an order and says it in the status bar.
pub fn give(app: &mut App, subject: &Subject, order: Order) {
    let Some(session) = &mut app.session else { return };
    let name = session.contact(subject).map(picture::Contact::name).unwrap_or_else(|| match subject {
        Subject::Callsign(callsign) => callsign.clone(),
        Subject::Track(number) => format!("P{number}"),
    });
    app.status = Some((speech::describe(&name, &order), false));
    session.give(subject, order);
}

/// Over an empty scope: how to begin.
fn invitation(app: &mut App, ui: &Ui) {
    egui::Area::new(egui::Id::new("invitation")).anchor(Align2::CENTER_CENTER, egui::vec2(-160.0, 0.0)).show(ui.ctx(), |ui| {
        ui::dialog::frame().inner_margin(egui::Margin::symmetric(22, 18)).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_width(300.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add(egui::Image::new(crate::title_bar::LOGO).fit_to_exact_size(egui::vec2(48.0, 48.0)));
                ui.label(egui::RichText::new("WaveCtrl").font(ui::theme::semibold(18.0)).color(ui::dialog::TITLE));
                ui::dialog::hint(ui, tr!("Open a Tacview recording, or drop it here: it is played as a radar would see it."));
                ui.add_space(4.0);
                if ui::dialog::button(ui, i18n::translate("Open Recording…"), ui::dialog::ButtonKind::Primary, true).clicked() {
                    app.pending.push(Action::OpenRecording);
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::Track;

    #[test]
    fn the_closest_point_of_two_tracks() {
        let track = |position: Flat, velocity_mps: Flat| Track { position, velocity_mps, has_velocity: true, ..Track::default() };
        let ([in_s, distance_nm], _) = closest_point(&track([0.0, 0.0], [100.0, 0.0]), &track([20_000.0, 1852.0], [-100.0, 0.0]));
        assert!((in_s - 100.0).abs() < 1e-6 && (distance_nm - 1.0).abs() < 1e-6);
        // already moving apart: now
        assert_eq!(closest_point(&track([0.0, 0.0], [-100.0, 0.0]), &track([1000.0, 0.0], [100.0, 0.0])).0[0], 0.0);
    }

    #[test]
    fn durations_are_said_in_minutes() {
        assert_eq!((duration_text(42.4), duration_text(84.0)), ("42 s".to_string(), "1 min 24 s".to_string()));
        assert_eq!(duration_text(600.0), "10 min");
    }
}
