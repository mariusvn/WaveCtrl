//! The inspector: how one radar works, for one beam and one aircraft. It is no view among the others: one opens it, looks, and goes back.
//!
//! Of a recording it shows what the simulator knows of the aircraft. Of a mission that goes on, only what the radar itself has: the wave,
//! what comes back, the signal along the bearing, and tracks (rule 1; `player` gives nothing else).

mod around;
mod panels;
mod signal;
mod speeds;
mod wave;

pub use panels::{draw_pass, note as panel_note, panel, pass_text};

use crate::action::Action;
use crate::app::App;
use crate::charts;
use crate::control::draw;
use crate::latest::Sketch;
use crate::mode::Mode;
use crate::player::Wishes;
use egui::{CursorIcon, Key, Rect, Sense, Stroke, Ui, Vec2, pos2};
use i18n::tr;
use picture::geometry::{self, distance_m};
use picture::{Contact, Flat, RadarState, RadarStatus, Subject};
use radar::inspection::Aim;
use scope::canvas::Instance;
use scope::{Canvas, View};
use std::sync::{Arc, Weak};
use ui::icons::{self, icon};
use ui::theme;

const HEADER_HEIGHT: f32 = 24.0;
/// Between two charts, to change their sizes.
const HANDLE: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Chart {
    Wave,
    Around,
    Speeds,
    Signal,
}

/// Lines that change only with what they show: thousands of them, kept from one frame to the next.
struct Drawn<K> {
    key: Option<K>,
    lines: Vec<Instance>,
}

impl<K> Default for Drawn<K> {
    fn default() -> Drawn<K> {
        Drawn { key: None, lines: Vec::new() }
    }
}

impl<K: PartialEq> Drawn<K> {
    fn draw(&mut self, canvas: &mut Canvas, key: K, draw: impl FnOnce(&mut Canvas)) {
        if self.key.as_ref() != Some(&key) {
            let mut lines = Canvas::default();
            draw(&mut lines);
            *self = Drawn { key: Some(key), lines: lines.instances };
        }
        canvas.instances.extend_from_slice(&self.lines);
    }
}

pub struct State {
    /// Index in `Picture::radars`.
    radar: usize,
    /// None until something is chosen: the first picture chooses.
    aim: Option<Aim>,
    is_filtered: bool,
    /// The chart that fills the window, if one does.
    enlarged: Option<Chart>,
    /// Parts of the height: of the wave, then of the speeds beside the signal.
    wave_share: f32,
    speeds_share: f32,
    /// Where one goes back to.
    came_from: Mode,
    wave: Sketch<wave::Key, wave::Picture>,
    speeds: Drawn<speeds::Key>,
    signal: Drawn<signal::Key>,
    /// The round picture, for the status bar.
    around: View,
    /// Of the recording that all this was chosen for.
    world: Weak<world::World>,
}

impl Default for State {
    fn default() -> State {
        State { radar: 0, aim: None, is_filtered: false, enlarged: None, wave_share: 0.434, speeds_share: 0.6, came_from: Mode::Control, wave: Sketch::default(), speeds: Drawn::default(), signal: Drawn::default(), around: View::default(), world: Weak::new() }
    }
}

impl State {
    /// What it needs of the radars' thread.
    pub fn wishes(&self) -> Wishes {
        Wishes { watched: Some(self.radar), inspected: self.aim.clone().map(|aim| (self.radar, aim)), explained: None }
    }

    /// One looks at an aircraft, and not only along a bearing.
    fn has_aircraft(&self) -> bool {
        matches!(self.aim, Some(Aim::Track(_) | Aim::Unseen { .. }))
    }

    /// Of the round picture.
    pub fn view(&self) -> &View {
        &self.around
    }

    /// A picture is still being worked out.
    pub fn is_late(&self) -> bool {
        self.wave.is_late()
    }
}

/// `radar`: none, the last one. `aim`: none, the selected flight, else the last one.
pub fn open(app: &mut App, radar: Option<usize>, aim: Option<Aim>) {
    if !app.is_available(Action::InspectRadar) {
        return;
    }
    follow_recording(app);
    if app.mode != Mode::Inspector {
        app.inspector.came_from = app.mode;
    }
    app.mode = Mode::Inspector;
    if let Some(radar) = radar {
        app.inspector.radar = radar;
    }
    let selected = || app.selected.as_ref().and_then(|subject| app.session.as_ref()?.contact(subject)).map(|contact| Aim::Track(contact.track.number));
    if let Some(aim) = aim.or_else(selected) {
        app.inspector.aim = Some(aim);
    }
}

pub fn close(app: &mut App) {
    app.mode = app.inspector.came_from;
}

/// Radars and aircraft are those of one recording.
fn follow_recording(app: &mut App) {
    let Some(session) = &app.session else { return };
    // once a mission is over its world is another one, with the same radars
    if app.inspector.world.upgrade().is_none_or(|world| !Arc::ptr_eq(&world, &session.player.world) && world.recording.start_unix_s != session.player.world.recording.start_unix_s) {
        let State { is_filtered, wave_share, speeds_share, came_from, .. } = std::mem::take(&mut app.inspector);
        app.inspector = State { is_filtered, wave_share, speeds_share, came_from, ..State::default() };
    }
    app.inspector.world = Arc::downgrade(&session.player.world);
}

/// The radar that is inspected works, and one looks at an aircraft with it.
pub fn studies_aircraft(app: &App) -> bool {
    app.inspector.has_aircraft() && working_radar(app).is_some()
}

/// Along a bearing, one asks who is there; while a mission goes on there is room for it at all times.
pub fn lists_aircraft(app: &App) -> bool {
    let is_live = app.session.as_ref().is_some_and(|session| session.is_live());
    (is_live || !app.inspector.has_aircraft()) && working_radar(app).is_some()
}

fn radars(app: &App) -> &[RadarStatus] {
    app.session.as_ref().map_or(&[], |session| &session.picture().radars)
}

/// The one that is inspected, while it works.
fn working_radar(app: &App) -> Option<&RadarStatus> {
    radars(app).get(app.inspector.radar).filter(|radar| radar.state == RadarState::Working)
}

fn contact_of(app: &App, number: u32) -> Option<&Contact> {
    app.session.as_ref()?.contacts.iter().find(|contact| contact.track.number == number)
}

/// "P4018", "COLT21", or the type of an aircraft that no radar has. None along a bearing.
fn target_name(app: &App) -> Option<String> {
    match app.inspector.aim.as_ref()? {
        Aim::Bearing(_) => None,
        Aim::Track(number) => Some(contact_of(app, *number).map_or_else(|| format!("P{number}"), Contact::name)),
        Aim::Unseen { kind, .. } => Some(kind.clone()),
    }
}

/// Along which one looks, from true north.
fn bearing_deg(app: &App) -> Option<f64> {
    if let Some(beam) = app.session.as_ref().and_then(|session| session.moment.beam.as_ref()).filter(|beam| beam.radar == app.inspector.radar && !matches!(app.inspector.aim, Some(Aim::Bearing(_)))) {
        return Some(beam.bearing_deg);
    }
    let radar = working_radar(app)?;
    match app.inspector.aim.as_ref()? {
        Aim::Bearing(bearing_deg) => Some(*bearing_deg),
        Aim::Track(number) => Some(geometry::bearing_deg(radar.position, contact_of(app, *number)?.track.position)),
        Aim::Unseen { position, .. } => Some(geometry::bearing_deg(radar.position, *position)),
    }
}

/// "355°", magnetic as everywhere else.
fn bearing_text(app: &App, bearing_deg: f64) -> String {
    let bearing = (bearing_deg - app.chart.variation_deg).rem_euclid(360.0).round() as u32;
    // north is said 360, never 000
    format!("{:03}°", if bearing == 0 { 360 } else { bearing })
}

/// Where the aircraft that one looks at was when the beam last passed it: by the truth of a recording, else by its track.
fn target_place(app: &App) -> Option<Flat> {
    let session = app.session.as_ref()?;
    if let Some(study) = &session.moment.study {
        return Some(study.position);
    }
    match app.inspector.aim.as_ref()? {
        Aim::Track(number) => contact_of(app, *number).map(|contact| contact.track.position),
        _ => None,
    }
}

/// Without a choice, an aircraft that the radar sees, neither the nearest nor the farthest.
fn choose_first(app: &mut App) {
    if app.inspector.aim.is_some() {
        return;
    }
    let Some(radar) = working_radar(app) else { return };
    let seen = app.session.iter().flat_map(|session| &session.picture().tracks).filter(|track| track.seen_by.contains(&app.inspector.radar));
    let from_middle_m = |position: Flat| (distance_m(radar.position, position) - radar.echo_range_m * 0.55).abs();
    let nearest = seen.min_by(|a, b| from_middle_m(a.position).total_cmp(&from_middle_m(b.position)));
    app.inspector.aim = Some(nearest.map_or(Aim::Bearing(0.0), |track| Aim::Track(track.number)));
}

/// What was chosen here is what the other views select.
fn look_at(app: &mut App, aim: Aim) {
    if let Aim::Track(number) = aim {
        app.selected = contact_of(app, number).map(Contact::subject).or(Some(Subject::Track(number)));
    }
    app.inspector.aim = Some(aim);
}

/// A track that ended, or another moment: what was last known of it would pass for what is. One looks along its bearing instead.
fn leave_ended_track(app: &mut App) {
    let (Some(Aim::Track(number)), Some(session)) = (&app.inspector.aim, &app.session) else { return };
    let number = *number;
    if session.moment.computed_part.is_some() || session.contacts.iter().any(|contact| contact.track.number == number) {
        return;
    }
    let heir = session.contacts.iter().find(|contact| contact.track.former_numbers.contains(&number)).map(|contact| Aim::Track(contact.track.number));
    let bearing_deg = session.moment.beam.as_ref().filter(|beam| beam.radar == app.inspector.radar).map_or(0.0, |beam| beam.bearing_deg);
    app.inspector.aim = Some(heir.unwrap_or(Aim::Bearing(bearing_deg)));
}

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    if crate::shared::view(app).is_some() {
        return close(app);
    }
    follow_recording(app);
    leave_ended_track(app);
    choose_first(app);
    crate::bars::tool_palette(app, ui);
    if !app.panels_hidden {
        crate::panels::docks(app, ui, "Inspector");
    }
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, 0.0, charts::SCOPE_GROUND);
    if !app.is_escape_taken && ui.input(|input| input.key_pressed(Key::Escape)) {
        match app.inspector.enlarged.take() {
            Some(_) => {}
            None => close(app),
        }
        return ui.ctx().request_repaint();
    }
    if app.session.is_none() {
        return charts::message(ui, rect, tr!("No recording is open"));
    }
    if radars(app).is_empty() {
        return charts::message(ui, rect, tr!("No radar on your side"));
    }
    match radars(app).get(app.inspector.radar).map(|radar| (radar.state, radar.position)) {
        Some((RadarState::Working, _)) => lay_out(app, ui, rect),
        Some((RadarState::Lost { since_s }, position)) => lost(app, ui, rect, since_s, position),
        None => charts::message(ui, rect, tr!("This radar is lost")),
    }
}

/// Since when, and the way to the nearest radar that works.
fn lost(app: &mut App, ui: &mut Ui, rect: Rect, since_s: f64, position: Flat) {
    let time = app.session.as_ref().map(|session| session.clock(since_s)).unwrap_or_default();
    charts::message(ui, rect, &tr!("This radar was lost at {time}: choose another one on the right", time = time));
    let Some(nearest) = nearest_working(radars(app), position) else { return };
    let text = tr!("Inspect {radar}, the nearest that works", radar = radars(app)[nearest].name);
    let under = Rect::from_center_size(rect.center() + Vec2::new(0.0, 32.0), Vec2::new(rect.width() - 40.0, 22.0));
    let mut under_ui = ui.new_child(egui::UiBuilder::new().max_rect(under).id_salt("nearest-radar").layout(egui::Layout::top_down(egui::Align::Center)));
    if draw::button(&mut under_ui, &text, draw::ButtonKind::Plain, under.width()).clicked() {
        app.inspector.radar = nearest;
        ui.ctx().request_repaint();
    }
}

fn nearest_working(radars: &[RadarStatus], from: Flat) -> Option<usize> {
    let from_there_m = |index: &usize| distance_m(radars[*index].position, from);
    (0..radars.len()).filter(|&index| radars[index].state == RadarState::Working).min_by(|a, b| from_there_m(a).total_cmp(&from_there_m(b)))
}

/// Speeds are read around one aircraft, whose truth a mission that goes on does not tell. Along a bearing the chart keeps its place: the
/// others would jump under the mouse that drags it.
fn has_speeds(app: &App) -> bool {
    app.session.as_ref().is_some_and(|session| !session.is_live())
}

fn lay_out(app: &mut App, ui: &mut Ui, rect: Rect) {
    if let Some(enlarged) = app.inspector.enlarged.filter(|&chart| chart != Chart::Speeds || has_speeds(app)) {
        return section(app, ui, rect, enlarged);
    }
    let split = rect.top() + (rect.height() * app.inspector.wave_share).round();
    section(app, ui, Rect::from_min_max(rect.min, pos2(rect.right(), split)), Chart::Wave);
    let under = Rect::from_min_max(pos2(rect.left(), split), rect.max);
    // round, and as high as it can be
    let around_width = (under.height() - HEADER_HEIGHT + 1.0).min(under.width() * 0.45).max(200.0).round();
    let (around, others) = under.split_left_right_at_x(under.left() + around_width);
    section(app, ui, around, Chart::Around);
    ui.painter().vline(others.left() + 0.5, under.y_range(), Stroke::new(1.0_f32, theme::BORDER));
    let others = others.with_min_x(others.left() + 1.0);
    let speeds_bottom = if has_speeds(app) { others.top() + (others.height() * app.inspector.speeds_share).round() } else { others.top() };
    if has_speeds(app) {
        section(app, ui, others.with_max_y(speeds_bottom), Chart::Speeds);
    }
    section(app, ui, others.with_min_y(speeds_bottom), Chart::Signal);
    if let Some(moved) = handle(ui, "wave", Rect::from_x_y_ranges(rect.x_range(), split - HANDLE..=split)) {
        app.inspector.wave_share = ((moved - rect.top()) / rect.height()).clamp(0.2, 0.7);
    }
    if has_speeds(app) && let Some(moved) = handle(ui, "speeds", Rect::from_x_y_ranges(others.x_range(), speeds_bottom - HANDLE..=speeds_bottom)) {
        app.inspector.speeds_share = ((moved - others.top()) / others.height()).clamp(0.25, 0.75);
    }
}

/// The lower edge of a chart: where the mouse takes it.
fn handle(ui: &Ui, name: &str, rect: Rect) -> Option<f32> {
    let response = ui.interact(rect, ui.id().with(("chart-edge", name)), Sense::drag());
    let is_hot = response.hovered() || response.dragged();
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, if is_hot { theme::SEL_BORDER } else { theme::BORDER }));
    if is_hot {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    response.dragged().then(|| response.interact_pointer_pos()).flatten().map(|pointer| pointer.y)
}

/// One chart under its title.
fn section(app: &mut App, ui: &mut Ui, rect: Rect, chart: Chart) {
    let strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), HEADER_HEIGHT));
    let body = Rect::from_min_max(strip.left_bottom(), rect.max - Vec2::new(0.0, 1.0));
    let title = match chart {
        Chart::Wave => tr!("The wave along the beam"),
        Chart::Around => tr!("What comes back"),
        Chart::Speeds => tr!("Speed and distance"),
        Chart::Signal => tr!("Signal and threshold"),
    };
    let note = match chart {
        Chart::Wave => wave::note(app),
        Chart::Around => around::note(app),
        Chart::Speeds => speeds::note(app),
        Chart::Signal => tr!("along the beam, dB over the noise").to_string(),
    };
    let response = ui.interact(strip, ui.id().with(("chart", chart as usize)), Sense::click());
    let response = if chart == Chart::Around { response.on_hover_text(tr!("Click an aircraft, or drag to aim")) } else { response };
    ui.painter().rect_filled(strip, 0.0, theme::HEADER);
    draw::underline(ui, strip);
    let is_enlarged = app.inspector.enlarged == Some(chart);
    let button = Rect::from_min_size(pos2(strip.right() - 26.0, strip.top() + 2.0), Vec2::splat(20.0));
    let tooltip = if is_enlarged { tr!("Back to the four charts") } else { tr!("Enlarge this chart") };
    let is_clicked = icons::button_at(ui, button, ui.id().with(("enlarge", chart as usize)), icon!("fullscreen"), tooltip, true, is_enlarged).clicked();
    if is_clicked || response.double_clicked() {
        app.inspector.enlarged = if is_enlarged { None } else { Some(chart) };
        ui.ctx().request_repaint();
    }
    let right = if chart == Chart::Around { around::stage_switch(app, ui, button.left() - 4.0, strip.center().y) - 8.0 } else { button.left() - 8.0 };
    let title_rect = draw::put(ui, pos2(strip.left() + 10.0, strip.center().y), egui::Align2::LEFT_CENTER, draw::cut(ui, title, theme::semibold(12.0), theme::MENU_TEXT, right - strip.left() - 10.0));
    let note_left = title_rect.right() + 7.0;
    if right - note_left > 24.0 {
        draw::put(ui, pos2(note_left, strip.center().y), egui::Align2::LEFT_CENTER, draw::cut(ui, &note, draw::body(), theme::WEAK, right - note_left));
    }
    let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("chart-body", chart as usize)));
    body_ui.set_clip_rect(body.intersect(ui.clip_rect()));
    match chart {
        Chart::Wave => wave::show(app, &mut body_ui, body),
        Chart::Around => around::show(app, &mut body_ui, body),
        Chart::Speeds => speeds::show(app, &mut body_ui, body),
        Chart::Signal => signal::show(app, &mut body_ui, body),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_radar_leads_to_the_nearest_that_works() {
        let radar = |east_m: f64, state: RadarState| RadarStatus { position: [east_m, 0.0], state, ..RadarStatus::default() };
        let lost = RadarState::Lost { since_s: 1.0 };
        let radars = [radar(0.0, lost), radar(500.0, lost), radar(9000.0, RadarState::Working), radar(-2000.0, RadarState::Working)];
        assert_eq!(nearest_working(&radars, [0.0, 0.0]), Some(3));
        assert_eq!(nearest_working(&radars[..2], [0.0, 0.0]), None);
    }
}
