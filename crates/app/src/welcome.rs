//! The welcome card, over the empty window: how to start, and the last recordings. Casing's own card has another height, a still picture
//! and no place for a title; this one draws its header with the scope itself.

use crate::action::Action;
use crate::app::App;
use crate::control::draw::{self, own_icon};
use crate::session::Session;
use crate::{practice, title_bar};
use egui::{Align2, Color32, Id, ImageSource, Order, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::geometry::{self, METRES_PER_NM, MPS_PER_KNOT};
use picture::{Chart, Contact, ControlState, Flat, FlightPlan, HISTORY_LENGTH, HISTORY_STEP_S, Source, Track, Work};
use scope::label::LabelProfile;
use scope::map::{Layers, MapShapes};
use scope::traffic::{Scene, Traffic};
use scope::{Canvas, Relief, Theme, View};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;
use ui::icons::{self, icon};
use ui::theme;

const SIZE: Vec2 = vec2(720.0, 440.0);
const HEADER_HEIGHT: f32 = 197.0;
const FOOTER_HEIGHT: f32 = 41.0;
const ROW_HEIGHT: f32 = 28.0;
const BACKDROP: Color32 = Color32::from_rgb(0x0b, 0x11, 0x15);
const DESCRIPTION: Color32 = Color32::from_rgb(0xae, 0xb3, 0xba);
const RECENTS_KEPT: usize = 8;

/// A recording that was opened, as it named itself then: its file is not read again to list it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Known {
    path: PathBuf,
    title: String,
    /// "Senaki Approach"; empty when none was held.
    position: String,
    /// Seconds since 1970.
    opened_unix_s: u64,
}

#[derive(Default)]
pub struct State {
    is_open: bool,
    /// Made at its first frame, dropped with its relief when it closes.
    card: Option<Card>,
    known: Vec<Known>,
}

impl State {
    pub fn open(&mut self) {
        self.is_open = true;
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn close(&mut self) {
        (self.is_open, self.card) = (false, None);
    }

    /// Call it when a recording was opened.
    pub fn remember(&mut self, session: &Session, chart: &Chart) {
        let position = chart.sector(&session.exercise.position).map(|sector| sector.name.clone()).unwrap_or_default();
        self.known.retain(|known| known.path != session.path);
        self.known.insert(0, Known { path: session.path.clone(), title: session.title.clone(), position, opened_unix_s: ui::splash::unix_now() });
        self.known.truncate(RECENTS_KEPT);
    }

    pub fn store(&self, storage: &mut dyn eframe::Storage) {
        // a path that is not Unicode cannot be written: the card then falls back on names of files
        if let Ok(text) = ron::to_string(&self.known) {
            storage.set_string("known_recordings", text);
        }
    }

    pub fn restore(&mut self, storage: &dyn eframe::Storage) {
        self.known = storage.get_string("known_recordings").and_then(|text| ron::from_str(&text).ok()).unwrap_or_default();
    }
}

enum Choice {
    Open,
    Connect,
    Join,
    Practise,
    Recent(PathBuf),
    Close,
}

/// `is_escape_taken`: something over the card closes on this Escape. Call it after the panels.
pub fn show(app: &mut App, ctx: &egui::Context, is_escape_taken: bool) {
    if !app.welcome.is_open {
        return;
    }
    let mut card = app.welcome.card.take().unwrap_or_else(|| Card::new(app, ctx));
    let open_keys = app.keymap.text(ctx, Action::OpenRecording);
    let escapes = !is_escape_taken && ctx.input(|input| input.key_pressed(egui::Key::Escape));
    match card.show(ctx, &open_keys).or(escapes.then_some(Choice::Close)) {
        // the card stays if the user changes their mind in the dialog
        Some(Choice::Open) => app.pending.push(Action::OpenRecording),
        Some(Choice::Connect) => crate::connect::open(app),
        Some(Choice::Join) => crate::shared::join_dialog(app),
        Some(Choice::Practise) => app.practise(ctx),
        Some(Choice::Recent(path)) => app.open_file(ctx, &path),
        Some(Choice::Close) => app.welcome.close(),
        None => {}
    }
    if app.welcome.is_open {
        app.welcome.card = Some(card);
    }
}

/// A line of "Recent".
struct Recent {
    path: PathBuf,
    title: String,
    position: String,
    day: String,
}

struct Card {
    backdrop: Backdrop,
    recents: Vec<Recent>,
}

impl Card {
    fn new(app: &App, ctx: &egui::Context) -> Card {
        let now_unix_s = ui::splash::unix_now();
        let recent = |path: &PathBuf| match app.welcome.known.iter().find(|known| known.path == *path) {
            Some(known) => Recent { path: path.clone(), title: known.title.clone(), position: known.position.clone(), day: day_text(known.opened_unix_s, now_unix_s) },
            None => Recent { path: path.clone(), title: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), position: String::new(), day: String::new() },
        };
        Card { backdrop: Backdrop::new(&app.published_chart, ctx, app.is_automated()), recents: app.recent_recordings.iter().map(recent).collect() }
    }

    fn show(&mut self, ctx: &egui::Context, open_keys: &str) -> Option<Choice> {
        let window = ctx.content_rect();
        // the menus and the buttons of the window stay in reach
        let around = Rect::from_min_max(window.min + vec2(0.0, title_bar::HEIGHT), window.max);
        let area = |name: &str, rect: Rect| egui::Area::new(Id::new(name)).order(Order::Middle).fixed_pos(rect.min).constrain_to(window).fade_in(false);
        let outside = area("welcome-outside", around).show(ctx, |ui| {
            let response = ui.allocate_rect(around, Sense::click_and_drag());
            ui.painter().rect_filled(around, 0.0, Color32::from_black_alpha(90));
            response
        });
        let rect = Rect::from_min_size((around.center() - SIZE / 2.0).round(), SIZE);
        let inside = area("welcome", rect).show(ctx, |ui| {
            ui.set_min_size(SIZE);
            self.contents(ui, rect, open_keys)
        });
        // over the floating windows, which may have come to the front
        for layer in [outside.response.layer_id, inside.response.layer_id] {
            ctx.move_to_top(layer);
        }
        let is_left = outside.inner.clicked() || outside.inner.secondary_clicked();
        inside.inner.or(is_left.then_some(Choice::Close))
    }

    fn contents(&mut self, ui: &mut Ui, card: Rect, open_keys: &str) -> Option<Choice> {
        ui.painter().rect_filled(card, 0.0, theme::PANEL);
        let inside = card.shrink(1.0);
        self.header(ui, Rect::from_min_size(inside.min, vec2(inside.width(), HEADER_HEIGHT)));
        let top = inside.top() + HEADER_HEIGHT + 18.0;
        let mut choice = start_column(ui, Rect::from_min_size(pos2(inside.left() + 24.0, top), vec2(250.0, 0.0)), open_keys);
        let footer = Rect::from_min_max(pos2(inside.left(), inside.bottom() - FOOTER_HEIGHT), inside.max);
        let recents = Rect::from_min_max(pos2(inside.left() + 298.0, top), pos2(inside.right() - 24.0, footer.top()));
        choice = self.recent_column(ui, recents).or(choice);
        links(ui, footer);
        ui.painter().rect_stroke(card, 0.0, Stroke::new(1.0_f32, draw::OUTLINE), StrokeKind::Inside);
        choice
    }

    fn header(&mut self, ui: &Ui, header: Rect) {
        const LOGO: f32 = 56.0;
        let title = draw::cut(ui, "WaveCtrl", theme::semibold(26.0), draw::BRIGHT, 400.0);
        let description = draw::cut(ui, tr!("Air traffic control for DCS and other simulators"), draw::body(), DESCRIPTION, 400.0);
        let width = 10.0 + LOGO + 16.0 + title.size().x.max(description.size().x) + 18.0;
        let name = Rect::from_min_size(pos2(header.left() + 14.0, header.center().y - LOGO / 2.0 - 10.0), vec2(width.round(), LOGO + 20.0));
        // the scope begins where the name ends
        let scope = Rect::from_min_max(pos2(name.right() + 6.0, header.top()), header.max - vec2(0.0, 1.0));
        self.backdrop.draw(ui, scope);
        ui.painter().vline(scope.left() - 0.5, scope.y_range(), Stroke::new(1.0_f32, theme::BORDER));
        ui.painter().hline(header.x_range(), header.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
        ui.painter().rect_filled(Rect::from_min_max(header.min, scope.left_bottom() - vec2(1.0, 0.0)), 0.0, BACKDROP);
        egui::Image::new(title_bar::LOGO).paint_at(ui, Rect::from_min_size(name.min + Vec2::splat(10.0), Vec2::splat(LOGO)));
        let text_left = name.left() + 10.0 + LOGO + 16.0;
        draw::put(ui, pos2(text_left, name.top() + 28.0), Align2::LEFT_CENTER, title);
        draw::put(ui, pos2(text_left, name.top() + 54.0), Align2::LEFT_CENTER, description);
    }

    fn recent_column(&self, ui: &Ui, column: Rect) -> Option<Choice> {
        heading(ui, column, tr!("Recent"));
        if self.recents.is_empty() {
            let place = row_rect(column, 0);
            draw::put(ui, pos2(place.left() + 8.0, place.center().y), Align2::LEFT_CENTER, draw::cut(ui, tr!("The recordings you open will be here"), draw::body(), theme::DISABLED, place.width() - 16.0));
        }
        let mut choice = None;
        for (i, recent) in self.recents.iter().enumerate() {
            let place = row_rect(column, i);
            if place.bottom() > column.bottom() {
                break;
            }
            let response = row(ui, place, ("recent", i), &Row { icon: None, text: &recent.title, detail: &recent.position, note: &recent.day, is_available: true });
            if response.clicked() {
                choice = Some(Choice::Recent(recent.path.clone()));
            }
            if !practice::is_practice(&recent.path) {
                response.on_hover_ui(|ui| {
                    ui.label(recent.path.display().to_string());
                });
            }
        }
        choice
    }
}

fn start_column(ui: &Ui, column: Rect, open_keys: &str) -> Option<Choice> {
    heading(ui, column, tr!("Start"));
    let starts: [(ImageSource<'static>, &str, &str, Option<Choice>); 4] = [
        (own_icon!("plug"), tr!("Connect to a Server…"), "", Some(Choice::Connect)),
        (icon!("open"), tr!("Open a Recording…"), open_keys, Some(Choice::Open)),
        (own_icon!("radar"), tr!("Practise Without DCS"), "", Some(Choice::Practise)),
        (icon!("members"), tr!("Join a Session…"), "", Some(Choice::Join)),
    ];
    let mut chosen = None;
    for (i, (icon, text, keys, choice)) in starts.into_iter().enumerate() {
        let response = row(ui, row_rect(column, i), ("start", i), &Row { icon: Some(icon), text, detail: "", note: keys, is_available: choice.is_some() });
        if choice.is_none() {
            continue;
        }
        if response.clicked() {
            chosen = choice;
        }
    }
    chosen
}

fn heading(ui: &Ui, column: Rect, text: &str) {
    draw::put(ui, column.min + vec2(8.0, 8.0), Align2::LEFT_CENTER, draw::cut(ui, text, draw::body(), theme::WEAK, column.width() - 16.0));
}

fn row_rect(column: Rect, index: usize) -> Rect {
    Rect::from_min_size(column.min + vec2(0.0, 22.0 + ROW_HEIGHT * index as f32), vec2(column.width(), ROW_HEIGHT))
}

struct Row<'a> {
    icon: Option<ImageSource<'static>>,
    text: &'a str,
    /// Weaker, after the text.
    detail: &'a str,
    /// At the right end.
    note: &'a str,
    is_available: bool,
}

fn row(ui: &Ui, rect: Rect, id: (&str, usize), row: &Row) -> Response {
    let response = ui.interact(rect, ui.id().with(id), if row.is_available { Sense::click() } else { Sense::hover() });
    let has_focus = row.is_available && response.has_focus();
    if row.is_available && (response.hovered() || has_focus) {
        let border = if has_focus { theme::FOCUS } else { Color32::TRANSPARENT };
        ui.painter().rect(rect, 2.0, theme::HOVER, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    }
    let color = |usual: Color32| if row.is_available { usual } else { theme::DISABLED };
    let (mut left, mut right) = (rect.left() + 8.0, rect.right() - 8.0);
    if let Some(icon) = &row.icon {
        icons::paint(ui, icon.clone(), pos2(left + 7.5, rect.center().y), 15.0, color(theme::TEXT));
        left += 25.0;
    }
    if !row.note.is_empty() {
        right = draw::put(ui, pos2(right, rect.center().y), Align2::RIGHT_CENTER, draw::cut(ui, row.note, draw::body(), color(theme::WEAK), 120.0)).left() - 10.0;
    }
    left = draw::put(ui, pos2(left, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, row.text, draw::body(), color(theme::TEXT), right - left)).right() + 10.0;
    // less than that reads as nothing
    if !row.detail.is_empty() && right - left > 30.0 {
        draw::put(ui, pos2(left, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, row.detail, draw::body(), color(theme::WEAK), right - left));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, row.is_available, row.text));
    if row.is_available { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

fn links(ui: &Ui, footer: Rect) {
    ui.painter().hline(footer.x_range(), footer.top() + 0.5, Stroke::new(1.0_f32, theme::BORDER));
    let middle = footer.center().y;
    let guide = match i18n::language() {
        i18n::Language::French => "https://github.com/mariusvn/WaveCtrl/blob/main/docs/GUIDE.fr.md",
        i18n::Language::English => "https://github.com/mariusvn/WaveCtrl/blob/main/docs/GUIDE.md",
    };
    let mut left = footer.left() + 24.0;
    for (text, address) in [
        (tr!("What's new"), "https://github.com/mariusvn/WaveCtrl/releases"),
        (tr!("Guide"), guide),
        (tr!("Report a problem"), "https://github.com/mariusvn/WaveCtrl/issues"),
    ] {
        let rect = draw::put(ui, pos2(left, middle), Align2::LEFT_CENTER, draw::cut(ui, text, draw::body(), theme::LINK, 200.0));
        let response = ui.interact(rect.expand2(vec2(4.0, 6.0)), ui.id().with(address), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() || response.has_focus() {
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, theme::LINK));
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, text));
        if response.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(address));
        }
        left = rect.right() + 18.0;
    }
    draw::put(ui, pos2(footer.right() - 24.0, middle), Align2::RIGHT_CENTER, draw::cut(ui, tr!("Free and open source"), draw::body(), theme::WEAK, 200.0));
}

// ---------------- the scope behind the name ----------------

const POINTS_PER_NM: f64 = 4.6;
/// Of Senaki, from the corner of this scope.
const SENAKI: [f64; 2] = [178.0, 212.0];
/// The flights move as long as this, then stay: they would leave the picture.
const FLOWN_S: f64 = 60.0;

struct Invented {
    callsign: &'static str,
    next_sector: &'static str,
    state: ControlState,
    level: f64,
    from_senaki_nm: Flat,
    course_deg: f64,
    speed_kt: f64,
}

const FLIGHTS: [Invented; 3] = [
    Invented { callsign: "PONTC21", next_sector: "KS", state: ControlState::Announced, level: 220.0, from_senaki_nm: [6.0, 26.0], course_deg: 210.0, speed_kt: 380.0 },
    Invented { callsign: "ENFLD11", next_sector: "KC", state: ControlState::Assumed, level: 180.0, from_senaki_nm: [-30.0, 14.0], course_deg: 100.0, speed_kt: 420.0 },
    Invented { callsign: "HERKY51", next_sector: "SU", state: ControlState::Assumed, level: 140.0, from_senaki_nm: [24.0, 12.0], course_deg: 300.0, speed_kt: 270.0 },
];

impl Invented {
    fn contact(&self, number: u32) -> Contact {
        let track = Track {
            number,
            velocity_mps: geometry::offset([0.0, 0.0], self.course_deg, self.speed_kt * MPS_PER_KNOT),
            has_velocity: true,
            altitude_ft: Some(self.level * 100.0),
            source: Source::Both,
            history: vec![[0.0, 0.0]; HISTORY_LENGTH],
            ..Track::default()
        };
        let plan = FlightPlan { callsign: self.callsign.into(), next_sector: self.next_sector.into(), ..FlightPlan::default() };
        let mut contact = Contact { track, plan: Some(Arc::new(plan)), work: Work { state: self.state, ..Work::default() } };
        self.fly(&mut contact.track, 0.0);
        contact
    }

    fn fly(&self, track: &mut Track, flown_s: f64) {
        let [east_mps, north_mps] = track.velocity_mps;
        let at = |time_s: f64| [self.from_senaki_nm[0] * METRES_PER_NM + east_mps * time_s, self.from_senaki_nm[1] * METRES_PER_NM + north_mps * time_s];
        track.position = at(flown_s);
        for (step, former) in (1_u32..).zip(&mut track.history) {
            *former = at(flown_s - HISTORY_STEP_S * f64::from(step));
        }
    }
}

struct Backdrop {
    /// Without what would crowd so small a picture.
    chart: Chart,
    shapes: MapShapes,
    layers: Layers,
    theme: Theme,
    profile: LabelProfile,
    contacts: Vec<Contact>,
    traffic: Traffic,
    quiet_areas: Vec<Rect>,
    relief: Option<Relief>,
    relief_to_come: Option<Receiver<Option<Relief>>>,
    /// `egui::InputState::time` of its first frame.
    shown_since_s: Option<f64>,
    is_automated: bool,
}

impl Backdrop {
    fn new(chart: &Chart, ctx: &egui::Context, is_automated: bool) -> Backdrop {
        let mut chart = chart.clone();
        chart.sectors.truncate(1);
        chart.airways.clear();
        chart.minimum_areas.clear();
        let (relief, relief_to_come) = if is_automated {
            // a check takes its picture after a few frames
            (practice::relief(), None)
        } else {
            let (sender, receiver) = channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // the card may be closed already
                let _ = sender.send(practice::relief());
                ctx.request_repaint();
            });
            (None, Some(receiver))
        };
        Backdrop {
            shapes: MapShapes::new(&chart),
            chart,
            layers: Layers::default(),
            theme: Theme::night(),
            profile: LabelProfile::night(),
            contacts: (1..).zip(&FLIGHTS).map(|(number, flight)| flight.contact(number)).collect(),
            traffic: Traffic::default(),
            quiet_areas: Vec::new(),
            relief,
            relief_to_come,
            shown_since_s: None,
            is_automated,
        }
    }

    fn draw(&mut self, ui: &Ui, scope: Rect) {
        match self.relief_to_come.as_ref().map(Receiver::try_recv) {
            Some(Ok(relief)) => (self.relief, self.relief_to_come) = (relief, None),
            Some(Err(TryRecvError::Disconnected)) => self.relief_to_come = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        let (now_s, delta_s) = ui.input(|input| (input.time, input.stable_dt.min(0.1)));
        let is_first = self.shown_since_s.is_none();
        let shown_s = now_s - *self.shown_since_s.get_or_insert(now_s);
        // a step a second, as on the radar
        let flown_s = if self.is_automated { 0.0 } else { shown_s.floor().min(FLOWN_S) };
        for (contact, flight) in self.contacts.iter_mut().zip(&FLIGHTS) {
            flight.fly(&mut contact.track, flown_s);
        }
        if flown_s < FLOWN_S && !self.is_automated {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(1.0 - shown_s.fract()));
        }

        let half = scope.size() / 2.0;
        let centre = [(half.x as f64 - SENAKI[0]) / POINTS_PER_NM * METRES_PER_NM, (SENAKI[1] - half.y as f64) / POINTS_PER_NM * METRES_PER_NM];
        let view = View { centre, metres_per_point: METRES_PER_NM / POINTS_PER_NM, up_deg: 0.0, rect: scope };
        let own_sector = self.chart.sectors.first().map_or("", |sector| sector.code.as_str());
        let mut canvas = Canvas::new();
        scope::map::draw(&mut canvas, &view, &self.theme, &self.chart, &self.shapes, &self.layers, &[own_sector]);
        scope::map::quiet_areas(&mut self.quiet_areas, &view, &self.chart, &self.shapes, &self.layers, &[own_sector]);
        if is_first || self.is_automated {
            self.traffic.settle();
        }
        let scene = Scene {
            view: &view,
            theme: &self.theme,
            layers: &self.layers,
            profile: &self.profile,
            contacts: &self.contacts,
            time_s: flown_s,
            conflicts: &[],
            selected: None,
            hovered: None,
            speaking: None,
            obstacles: &[],
            quiet_areas: &self.quiet_areas,
            variation_deg: self.chart.variation_deg,
            day_start_s: 0.0,
            bullseye: self.chart.bullseye,
            chart: &self.chart,
            delta_s,
        };
        self.traffic.draw(&mut canvas, &scene);
        if self.traffic.is_moving() {
            ui.ctx().request_repaint();
        }
        scope::render::paint(ui.painter(), &view, self.relief.as_ref(), &self.theme, canvas);
    }
}

// ---------------- days ----------------

/// "Today", "Yesterday", "24 December", "24 December 2025".
// shortcut: days change at midnight UTC (no time zone crate), hence the few hours that are always today
fn day_text(then_unix_s: u64, now_unix_s: u64) -> String {
    const DAY_S: u64 = 86_400;
    const STILL_TODAY_S: u64 = 6 * 3600;
    let (day, today) = (then_unix_s / DAY_S, now_unix_s / DAY_S);
    if day >= today || now_unix_s - then_unix_s < STILL_TODAY_S {
        return tr!("Today").to_string();
    }
    if day + 1 == today {
        return tr!("Yesterday").to_string();
    }
    let ((year, month, day), (this_year, ..)) = (date_of(day), date_of(today));
    let month = month_name(month);
    if year == this_year { tr!("{day} {month}", day = day, month = month) } else { tr!("{day} {month} {year}", day = day, month = month, year = year) }
}

/// Year, month from 1 and day of the month of a day counted from 1 January 1970.
fn date_of(day: u64) -> (u64, u64, u64) {
    // years that begin in March, in eras of 400 years: leap days then come last
    let day = day + 719_468;
    let (era, day_of_era) = (day / 146_097, day % 146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = (month_from_march + 2) % 12 + 1;
    (era * 400 + year_of_era + u64::from(month <= 2), month, day_of_month)
}

fn month_name(month: u64) -> &'static str {
    match month {
        1 => tr!("January"),
        2 => tr!("February"),
        3 => tr!("March"),
        4 => tr!("April"),
        5 => tr!("May"),
        6 => tr!("June"),
        7 => tr!("July"),
        8 => tr!("August"),
        9 => tr!("September"),
        10 => tr!("October"),
        11 => tr!("November"),
        _ => tr!("December"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_said_as_people_do() {
        // 25 December 2026, 15:00
        let now = 1_798_210_800;
        let ago = |hours: u64| day_text(now - hours * 3600, now);
        assert_eq!([ago(0), ago(14), ago(16), ago(38), ago(40)], ["Today", "Today", "Yesterday", "Yesterday", "23 December"]);
        assert_eq!(ago(365 * 24), "25 December 2025");
        // opened late in the evening, seen past midnight; and a clock that was set back
        assert_eq!((day_text(now + 8 * 3600, now + 10 * 3600), day_text(now + 90_000, now)), ("Today".to_string(), "Today".to_string()));
    }

    #[test]
    fn dates_follow_the_calendar() {
        assert_eq!([0, 58, 59, 11_016, 11_017].map(date_of), [(1970, 1, 1), (1970, 2, 28), (1970, 3, 1), (2000, 2, 29), (2000, 3, 1)]);
    }
}
