//! Precision approach: the glide path from the side and from above, and what to say to the pilot.

mod band;
mod panels;
mod radar;
mod talkdown;

use crate::app::App;
use crate::mode::Panel;
use egui::{Sense, Ui};
use i18n::tr;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM};
use picture::{Contact, Subject};
use talkdown::{Inbound, Path, Talkdown, Wind};
use ui::panels::Dock;

/// After a longer step the recording was jumped in: what was followed until then says nothing any more.
const LONGEST_STEP_S: f64 = 40.0;
const TRAIL_STEP_S: f64 = 4.8;
const TRAIL_LENGTH: usize = 9;
const LOG_LENGTH: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Follows {
    /// The first to land when the selected flight does not come here.
    #[default]
    Selected,
    First,
}

/// What the controller chose; none: as published, or as the traffic comes.
#[derive(Clone, Debug)]
struct Settings {
    /// Index in `Chart::airfields`.
    airfield: Option<usize>,
    glide_path_deg: Option<f64>,
    decision_altitude_ft: Option<f64>,
    glide_limit_deg: f64,
    course_limit_deg: f64,
    spacing_nm: f64,
    follows: Follows,
    range_nm: f64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { airfield: None, glide_path_deg: None, decision_altitude_ft: None, glide_limit_deg: 0.5, course_limit_deg: 2.5, spacing_nm: 5.0, follows: Follows::Selected, range_nm: radar::FIRST_RANGE_NM }
    }
}

/// Where a flight on final was.
#[derive(Clone, Copy, Debug)]
struct TrailPoint {
    to_go_nm: f64,
    right_ft: f64,
    altitude_ft: Option<f64>,
}

struct Trail {
    subject: Subject,
    /// The newest first.
    points: Vec<TrailPoint>,
    last_time_s: f64,
}

struct Said {
    time_s: f64,
    text: String,
}

#[derive(Default)]
pub struct State {
    settings: Settings,
    /// Index in `Chart::airfields` of the runway that is shown.
    airfield: usize,
    sequence: Vec<Inbound>,
    /// Index in `sequence`.
    followed: Option<usize>,
    trails: Vec<Trail>,
    /// What the trails were measured against: airfield and glide path.
    measured_against: (usize, f64),
    talkdown: Talkdown,
    talked_down: Option<Subject>,
    is_said: bool,
    /// Which of the phrases for quiet moments is shown instead of the talkdown.
    other_phrase: Option<usize>,
    /// The newest first.
    log: Vec<Said>,
    time_s: f64,
}

impl State {
    fn followed(&self) -> Option<&Inbound> {
        self.sequence.get(self.followed?)
    }

    /// The final that is shown, as published and as set.
    fn path<'a>(&self, app: &'a App) -> Option<Path<'a>> {
        let airfield = app.chart.airfields.get(self.airfield)?;
        let weather = app.session.as_ref().and_then(|session| session.exercise.weather.iter().find(|weather| weather.airfield == airfield.name));
        let published = Path::new(airfield, app.chart.variation_deg);
        Some(Path {
            glide_path_deg: self.settings.glide_path_deg.unwrap_or(published.glide_path_deg),
            decision_altitude_ft: self.settings.decision_altitude_ft.unwrap_or(published.decision_altitude_ft),
            glide_limit_deg: self.settings.glide_limit_deg,
            course_limit_deg: self.settings.course_limit_deg,
            missed_approach_ft: talkdown::missed_approach_ft(&app.chart, airfield),
            wind: weather.map(|weather| Wind { from_deg: weather.wind_from_deg as f64, speed_kt: weather.wind_kt as f64 }),
            ..published
        })
    }

    fn follow(&mut self, app: &App) {
        let Some(session) = &app.session else {
            *self = State { settings: std::mem::take(&mut self.settings), ..State::default() };
            return;
        };
        let time_s = session.time_s();
        if !(0.0..=LONGEST_STEP_S).contains(&(time_s - self.time_s)) {
            self.trails.clear();
            self.talked_down = None;
            self.log.retain(|said| said.time_s <= time_s);
        }
        self.time_s = time_s;
        let selected = app.selected.as_ref();
        let airfield = match self.settings.airfield {
            Some(airfield) => airfield,
            None => talkdown::airfield_in_use(&app.chart, &session.contacts, selected.and_then(|subject| session.contact(subject)), self.airfield),
        };
        if airfield != self.airfield {
            self.airfield = airfield;
            // those typed were for the other runway
            self.settings.glide_path_deg = None;
            self.settings.decision_altitude_ft = None;
        }
        let Some(path) = self.path(app) else { return };
        if self.measured_against != (self.airfield, path.glide_path_deg) {
            self.measured_against = (self.airfield, path.glide_path_deg);
            self.trails.clear();
            self.talked_down = None;
        }
        self.sequence = talkdown::sequence(&path, &session.contacts);
        self.lengthen_trails(&path, &session.contacts);
        let chosen = selected.filter(|_| self.settings.follows == Follows::Selected).and_then(|subject| self.sequence.iter().position(|inbound| inbound.subject == *subject));
        self.followed = chosen.or_else(|| self.sequence.iter().position(|inbound| inbound.fix.is_some()));
        self.talk(&path);
    }

    fn talk(&mut self, path: &Path) {
        let followed = self.followed.and_then(|index| self.sequence.get(index));
        let Some((inbound, fix)) = followed.and_then(|inbound| Some((inbound, inbound.fix.as_ref()?))) else {
            self.talked_down = None;
            return;
        };
        if self.talked_down.as_ref() != Some(&inbound.subject) {
            self.talked_down = Some(inbound.subject.clone());
            self.talkdown = Talkdown::default();
        }
        if self.talkdown.follow(path, fix, &inbound.spoken, self.time_s) {
            self.is_said = false;
            self.other_phrase = None;
        }
    }

    fn lengthen_trails(&mut self, path: &Path, contacts: &[Contact]) {
        self.trails.retain(|trail| self.sequence.iter().any(|inbound| inbound.fix.is_some() && inbound.subject == trail.subject));
        for inbound in &self.sequence {
            let Some(fix) = inbound.fix else { continue };
            let point = TrailPoint { to_go_nm: fix.to_go_nm, right_ft: fix.right_ft, altitude_ft: fix.altitude_ft };
            if let Some(index) = self.trails.iter().position(|trail| trail.subject == inbound.subject) {
                let trail = &mut self.trails[index];
                if self.time_s - trail.last_time_s >= TRAIL_STEP_S {
                    trail.points.insert(0, point);
                    trail.points.truncate(TRAIL_LENGTH);
                    trail.last_time_s = self.time_s;
                }
                continue;
            }
            // the tracker remembers where it was, without its altitude
            let history = contacts.iter().find(|contact| contact.subject() == inbound.subject).map(|contact| &contact.track.history);
            let before = history.into_iter().flatten().map(|&position| {
                let [before_threshold_m, right_m] = path.airfield.along_and_right_of_final(position);
                TrailPoint { to_go_nm: before_threshold_m / METRES_PER_NM + path.threshold_nm(), right_ft: right_m / METRES_PER_FOOT, altitude_ft: None }
            });
            let points = std::iter::once(point).chain(before).collect();
            self.trails.push(Trail { subject: inbound.subject.clone(), points, last_time_s: self.time_s });
        }
    }

    /// The phrase on show: the talkdown's, or one for quiet moments.
    fn phrase(&self, path: &Path) -> Option<talkdown::Phrase> {
        self.talked_down.as_ref()?;
        match self.other_phrase {
            Some(index) => Some(talkdown::other_phrase(index, &self.followed()?.spoken, path)),
            None => self.talkdown.phrase().cloned(),
        }
    }

    fn say(&mut self, text: String) {
        self.log.insert(0, Said { time_s: self.time_s, text });
        self.log.truncate(LOG_LENGTH);
        self.is_said = self.other_phrase.take().is_none() || self.is_said;
    }
}

/// Takes the last picture. Nothing changes when it is called again on the same one.
fn update(app: &mut App) {
    let mut state = std::mem::take(&mut app.approach);
    state.follow(app);
    app.approach = state;
}

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    update(app);
    crate::bars::tool_palette(app, ui);
    if !app.panels_hidden {
        docks_where(app, ui, |dock| dock != Dock::Bottom);
    }
    crate::work::command_line(app, ui);
    if !app.panels_hidden {
        docks_where(app, ui, |dock| dock == Dock::Bottom);
    }
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click());
    radar::show(app, ui, &response);
}

/// Casing draws the columns and the bottom band at once. Here the columns go down to the status bar and the band stops above the
/// command line: each part is drawn while the panels of the other one count as closed.
fn docks_where(app: &mut App, ui: &mut Ui, is_drawn: impl Fn(Dock) -> bool) {
    let panels = app.panels();
    let set_aside: Vec<usize> = (0..Panel::ALL.len()).filter(|&panel| panels.state(panel).open && !is_drawn(panels.state(panel).dock)).collect();
    for &panel in &set_aside {
        panels.state_mut(panel).open = false;
    }
    ui::panels::docks(app, ui, "Approach");
    let panels = app.panels();
    for panel in set_aside {
        panels.state_mut(panel).open = true;
    }
}

pub fn panel(app: &mut App, ui: &mut Ui, panel: Panel) {
    // another view may show them too
    if app.mode != crate::mode::Mode::Approach {
        update(app);
    }
    if app.session.is_none() {
        ui::panels::message(ui, tr!("No recording is open"));
        return;
    }
    match panel {
        Panel::SayNow => panels::say_now(app, ui),
        Panel::Sequence => panels::sequence(app, ui),
        Panel::ApproachSettings => panels::settings(app, ui),
        Panel::BrokenOff => panels::broken_off(app, ui),
        Panel::Spacing => band::show(app, ui),
        _ => {}
    }
}

pub fn panel_note(app: &App, panel: Panel) -> String {
    let state = &app.approach;
    if app.session.is_none() {
        return String::new();
    }
    match panel {
        Panel::SayNow => state.followed().map(|inbound| inbound.name.clone()).unwrap_or_default(),
        Panel::Sequence => runway_name(app, state.airfield),
        Panel::Spacing => tr!("{runway}, {distance} NM between aircraft", runway = runway_name(app, state.airfield), distance = short_decimal(state.settings.spacing_nm)),
        _ => String::new(),
    }
}

/// "Kobuleti 07".
fn runway_name(app: &App, airfield: usize) -> String {
    app.chart.airfields.get(airfield).map(|airfield| format!("{} {}", airfield.name, airfield.runway.name)).unwrap_or_default()
}

/// "5" or "2.5".
fn short_decimal(value: f64) -> String {
    i18n::format_decimal(value, if (value - value.round()).abs() < 0.05 { 0 } else { 1 })
}

/// The flight that was clicked is the one that is talked down.
fn select(app: &mut App, subject: Subject) {
    app.selected = Some(subject);
    update(app);
}
