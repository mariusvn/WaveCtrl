//! Precision approach: the glide path from the side and from above, the overhead pattern, and what to say to the pilot.

mod band;
mod circuit;
mod overhead;
mod panels;
mod radar;
mod talkdown;

use crate::app::App;
use crate::mode::Panel;
use egui::{Sense, Ui};
use i18n::tr;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM};
use overhead::OverheadTalk;
use picture::pattern::{self, Leg, Shape};
use picture::{Contact, Subject};
use scope::Canvas;
use talkdown::{Inbound, Path, Phraseology, Talkdown, Wind};
use ui::panels::Dock;

/// After a longer step the recording was jumped in: what was followed until then says nothing any more.
const LONGEST_STEP_S: f64 = 40.0;
const TRAIL_STEP_S: f64 = 4.8;
const TRAIL_LENGTH: usize = 9;
const LOG_LENGTH: usize = 40;
/// The overhead pattern comes on the scope with the first flight that is this near.
const PATTERN_SHOWN_WITHIN_NM: f64 = 25.0;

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
    phraseology: Phraseology,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { airfield: None, glide_path_deg: None, decision_altitude_ft: None, glide_limit_deg: 0.5, course_limit_deg: 2.5, spacing_nm: 5.0, follows: Follows::Selected, range_nm: radar::FIRST_RANGE_NM, phraseology: Phraseology::American }
    }
}

/// Where a flight on final or in the pattern was.
#[derive(Clone, Copy, Debug)]
struct TrailPoint {
    /// Along the final, whichever way it flew.
    to_go_nm: f64,
    /// Along the pattern, for those who fly it.
    to_fly_nm: Option<f64>,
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
    /// What the trails were measured against: airfield, heading of its runway, and glide path.
    measured_against: (usize, f64, f64),
    talkdown: Talkdown,
    /// Instead of the talkdown, for a flight that comes by the overhead.
    overhead: OverheadTalk,
    /// Whom `talkdown` or `overhead` is about.
    talked_down: Option<Subject>,
    is_said: bool,
    /// Which of the phrases for quiet moments is shown instead of the talkdown.
    other_phrase: Option<usize>,
    /// The newest first.
    log: Vec<Said>,
    time_s: f64,
}

impl State {
    /// Another recording: what was typed for its runways, said and followed goes; how one works stays.
    pub fn forget(&mut self) {
        let former = std::mem::take(self).settings;
        let Settings { glide_limit_deg, course_limit_deg, spacing_nm, follows, range_nm, phraseology, .. } = former;
        self.settings = Settings { glide_limit_deg, course_limit_deg, spacing_nm, follows, range_nm, phraseology, ..Settings::default() };
    }

    /// Everything that is attached to a flight, for when its name changes (`work::names`).
    pub fn subjects_mut(&mut self) -> impl Iterator<Item = &mut Subject> {
        self.sequence.iter_mut().map(|inbound| &mut inbound.subject).chain(self.trails.iter_mut().map(|trail| &mut trail.subject)).chain(&mut self.talked_down)
    }

    fn followed(&self) -> Option<&Inbound> {
        self.sequence.get(self.followed?)
    }

    /// Miles of final wanted between that flight of the sequence and the one before it.
    fn wanted_nm(&self, index: usize) -> f64 {
        if talkdown::is_led(&self.sequence, index) {
            return 0.0;
        }
        let is_by_overhead = |index: Option<usize>| index.and_then(|index| self.sequence.get(index)).is_some_and(|inbound| inbound.place.is_some());
        if is_by_overhead(Some(index)) || is_by_overhead(index.checked_sub(1)) { self.settings.spacing_nm.min(overhead::SPACING_NM) } else { self.settings.spacing_nm }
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
            phraseology: self.settings.phraseology,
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
            self.sequence.clear();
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
        let measured_against = (self.airfield, path.airfield.runway.true_heading_deg, path.glide_path_deg);
        if self.measured_against != measured_against {
            self.measured_against = measured_against;
            self.sequence.clear();
            self.trails.clear();
            self.talked_down = None;
        }
        self.sequence = talkdown::sequence(&path, &session.contacts, &self.sequence);
        self.lengthen_trails(&path, &session.contacts);
        let chosen = selected.filter(|_| self.settings.follows == Follows::Selected).and_then(|subject| self.sequence.iter().position(|inbound| inbound.subject == *subject));
        // the pilot that was being talked to is not left when the radars lose him
        let lost = || self.sequence.iter().position(|inbound| inbound.is_lost() && self.talked_down.as_ref() == Some(&inbound.subject));
        let first = || self.sequence.iter().position(|inbound| inbound.fix.is_some() || inbound.leg_in_pattern().is_some());
        // one talks to the leader of a flight
        let leader_of = |index: usize| match &self.sequence[index].companion {
            Some(companion) if talkdown::is_led(&self.sequence, index) => self.sequence.iter().position(|inbound| inbound.subject == companion.leader).unwrap_or(index),
            _ => index,
        };
        self.followed = chosen.or_else(lost).or_else(first).map(leader_of);
        self.talk(&path);
    }

    fn talk(&mut self, path: &Path) {
        let Some(index) = self.followed else {
            self.talked_down = None;
            return;
        };
        let inbound = &self.sequence[index];
        let is_known = self.talked_down.as_ref() == Some(&inbound.subject);
        if !is_known {
            self.talkdown = Talkdown::default();
            self.overhead = OverheadTalk::default();
        }
        let is_new = match (&inbound.fix, &inbound.place) {
            (_, Some(place)) if inbound.is_lost() => is_known && self.overhead.lose(path, &inbound.spoken, place.leg),
            _ if inbound.is_lost() => is_known && self.talkdown.lose(path, &inbound.spoken),
            (_, Some(_)) => self.overhead.follow(path, &self.sequence, index, self.time_s),
            (Some(fix), None) => self.talkdown.follow(path, fix, &inbound.spoken, self.time_s),
            // it is still coming, and nothing is said to it yet
            (None, None) => {
                self.talked_down = None;
                return;
            }
        };
        self.talked_down = Some(inbound.subject.clone());
        if is_new {
            self.is_said = false;
            self.other_phrase = None;
        }
    }

    fn lengthen_trails(&mut self, path: &Path, contacts: &[Contact]) {
        // that of a lost flight stays as it was: it is all that is known
        let has_trail = |inbound: &Inbound| inbound.fix.is_some() || inbound.place.is_some() || inbound.is_lost();
        self.trails.retain(|trail| self.sequence.iter().any(|inbound| has_trail(inbound) && inbound.subject == trail.subject));
        for inbound in self.sequence.iter().filter(|inbound| has_trail(inbound) && !inbound.is_lost()) {
            let seen = inbound.seen;
            let point = TrailPoint { to_go_nm: seen.to_go_nm, to_fly_nm: inbound.place.map(|place| place.to_go_nm), right_ft: seen.right_ft, altitude_ft: seen.altitude_ft };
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
            let history = contacts.iter().find(|contact| inbound.is_of(contact)).map(|contact| &contact.track.history);
            let before = history.into_iter().flatten().map(|&position| {
                let [before_threshold_m, right_m] = path.airfield.along_and_right_of_final(position);
                TrailPoint { to_go_nm: before_threshold_m / METRES_PER_NM + path.threshold_nm(), to_fly_nm: None, right_ft: right_m / METRES_PER_FOOT, altitude_ft: None }
            });
            let points = std::iter::once(point).chain(before).collect();
            self.trails.push(Trail { subject: inbound.subject.clone(), points, last_time_s: self.time_s });
        }
    }

    /// The phrase on show: the talkdown's, or one for quiet moments.
    fn phrase(&self, path: &Path) -> Option<talkdown::Phrase> {
        self.talked_down.as_ref()?;
        match self.other_phrase {
            Some(index) => {
                let inbound = self.followed()?;
                Some(talkdown::other_phrase(index, &inbound.spoken, path, inbound.place.is_some()))
            }
            None if self.followed()?.place.is_some() => self.overhead.phrase().cloned(),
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
        // the columns go down to the status bar, and the band stops above the command line
        crate::panels::docks_where(app, ui, "Approach", |dock| dock != Dock::Bottom);
    }
    crate::work::command_line(app, ui);
    if !app.panels_hidden {
        crate::panels::docks_where(app, ui, "Approach", |dock| dock == Dock::Bottom);
    }
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click());
    if app.chart.airfields.is_empty() {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, radar::GROUND);
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, tr!("This map has no airfield: there is no approach to guide"), radar::text(13.0), radar::AXIS_TEXT);
        return;
    }
    // the pattern and the final are not the same picture: that of the flight that is talked to
    if app.approach.followed().is_some_and(|inbound| inbound.place.is_some()) {
        circuit::show(app, ui, &response);
    } else {
        radar::show(app, ui, &response);
    }
}

/// On the scope of Control: the overhead pattern of the airfields where a flight comes by it, with its initial point and its break.
pub fn draw_pattern(app: &App, canvas: &mut Canvas) {
    let Some(session) = &app.session else { return };
    let color = app.theme.map_text.gamma_multiply(0.7);
    for airfield in &app.chart.airfields {
        let is_near = |contact: &&Contact| picture::geometry::distance_nm(contact.track.position, airfield.position) < PATTERN_SHOWN_WITHIN_NM;
        let coming = |contact: &Contact| pattern::cleared_side(airfield, contact).or_else(|| pattern::place(airfield, &contact.track, None, None).map(|place| place.side));
        let Some(side) = session.contacts.iter().filter(is_near).find_map(coming) else { continue };
        let shape = Shape::new(airfield, side);
        let on_screen = |past_nm: f64, aside_nm: f64| app.view.to_screen(shape.point(past_nm, aside_nm));
        let oval: Vec<egui::Pos2> = shape.oval().into_iter().map(|position| app.view.to_screen(position)).collect();
        // too small to be read
        if app.view.points_per_nm() < 4.0 || !oval.iter().any(|&place| app.view.is_visible(place, 100.0)) {
            continue;
        }
        canvas.dashed_polyline(&oval, 1.0, color, 4.0, 4.0);
        canvas.dashed_line(on_screen(shape.initial_nm(), 0.0), on_screen(shape.break_nm(), 0.0), 1.0, color, 4.0, 4.0);
        for (past_nm, half_nm) in [(shape.initial_nm(), 0.35), (shape.break_nm(), 0.2)] {
            canvas.line(on_screen(past_nm, -half_nm), on_screen(past_nm, half_nm), 1.4, color);
        }
    }
}

/// "COLT21, second aircraft": that one has no name of its own.
fn name_text(inbound: &Inbound) -> String {
    let Some(companion) = &inbound.companion else { return inbound.name.clone() };
    match companion.number {
        2 => tr!("{callsign}, second aircraft", callsign = companion.callsign),
        3 => tr!("{callsign}, third aircraft", callsign = companion.callsign),
        number => tr!("{callsign}, aircraft {number}", callsign = companion.callsign, number = number),
    }
}

/// In the interface; the words said to pilots are in `overhead`.
fn leg_text(leg: Leg) -> &'static str {
    match leg {
        Leg::Inbound => tr!("Overhead"),
        Leg::Initial => tr!("Initial"),
        Leg::Break => tr!("Break"),
        Leg::Downwind => tr!("Downwind"),
        Leg::Base => tr!("Base"),
        Leg::Final | Leg::Landed => tr!("On final"),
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
        Panel::SayNow => state.followed().map(name_text).unwrap_or_default(),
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
