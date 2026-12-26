//! Alerts: conflicts, occupied runways, emergency codes, codes used twice. Those of now and those that ended, as they were seen while it was played.

use super::draw;
use super::floating::{Pointed, shadow};
use crate::session::Session;
use crate::widgets::Cell;
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use i18n::tr;
use picture::surface::Occupied;
use picture::{Conflict, Contact, Subject};
use scope::Theme;
use std::collections::HashMap;
use ui::theme;

/// An alert that comes back within this time is the same one.
const SAME_WITHIN_S: f64 = 10.0;
const MOST_KEPT: usize = 300;
const ROWS_SHOWN: usize = 10;
/// Codes that many aircraft use at once: 0000, visual flight in America and in Europe.
const SHARED_CODES: [u16; 4] = [0, 1200, 2000, 7000];

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Key {
    Conflict([Subject; 2]),
    /// Somebody lands on it.
    Occupied { track: u32, airfield: String, runway: String },
    Emergency { track: u32, code: u16 },
    SameCode(u16),
    /// Its area, and whether it only stays too long there.
    InArea { track: u32, area: String, is_late: bool },
    /// Its plugin, and how the plugin calls it.
    OfPlugin(String, String),
}

/// An alert as one picture shows it.
#[derive(Clone, PartialEq, Debug)]
struct Seen {
    key: Key,
    aircraft: Vec<(Subject, String)>,
    /// Of a conflict.
    closest_nm: f64,
    /// Its title and its text, when a plugin wrote them.
    said: [String; 2],
}

#[derive(Clone, PartialEq, Debug)]
struct Alert {
    /// As it was last seen, with the shortest distance of all.
    seen: Seen,
    start_s: f64,
    last_s: f64,
    is_on: bool,
    is_acknowledged: bool,
}

impl Alert {
    fn is_waiting(&self) -> bool {
        self.is_on && !self.is_acknowledged && matches!(self.seen.key, Key::Occupied { .. } | Key::Emergency { .. } | Key::OfPlugin(..) | Key::InArea { is_late: false, .. })
    }
}

/// What 7500, 7600 and 7700 say.
fn emergency_text(code: u16) -> Option<&'static str> {
    match code {
        7500 => Some(tr!("7500, hijack")),
        7600 => Some(tr!("7600, radio failure")),
        7700 => Some(tr!("7700, emergency")),
        _ => None,
    }
}

/// What a box says of an alert that waits to be acknowledged; the conflicts have one of their own.
fn waiting_title(seen: &Seen) -> Option<String> {
    match &seen.key {
        Key::OfPlugin(..) | Key::InArea { is_late: false, .. } => Some(seen.said[0].clone()),
        Key::Emergency { code, .. } => emergency_text(*code).map(str::to_string),
        Key::Occupied { runway, .. } => Some(tr!("Runway {runway} occupied", runway = runway)),
        Key::Conflict(_) | Key::SameCode(_) | Key::InArea { .. } => None,
    }
}

fn find(contacts: &[Contact], conflicts: &[Conflict], occupied: &[Occupied]) -> Vec<Seen> {
    // before the codes, which leave more time
    let landing = |occupied: &Occupied| Seen {
        key: Key::Occupied { track: occupied.track, airfield: occupied.airfield.clone(), runway: occupied.runway.clone() },
        aircraft: vec![(occupied.subject.clone(), occupied.name.clone())],
        closest_nm: 0.0,
        said: Default::default(),
    };
    let mut found: Vec<Seen> = occupied.iter().map(landing).collect();
    if !conflicts.is_empty() {
        let of_track: HashMap<u32, &Contact> = contacts.iter().map(|contact| (contact.track.number, contact)).collect();
        let name = |subject: &Subject| match subject {
            Subject::Callsign(callsign) => callsign.clone(),
            Subject::Track(number) => of_track.get(number).map(|contact| contact.name()).unwrap_or_default(),
        };
        let conflict = |conflict: &Conflict| Seen {
            key: Key::Conflict(conflict.between.clone()),
            aircraft: conflict.between.iter().map(|subject| (subject.clone(), name(subject))).collect(),
            closest_nm: conflict.closest_nm,
            said: Default::default(),
        };
        found.extend(conflicts.iter().map(conflict));
    }
    let mut with_code: HashMap<u16, Vec<&Contact>> = HashMap::new();
    for contact in contacts {
        let Some(code) = contact.track.code else { continue };
        if emergency_text(code).is_some() {
            found.push(Seen { key: Key::Emergency { track: contact.track.number, code }, aircraft: vec![(contact.subject(), contact.name())], closest_nm: 0.0, said: Default::default() });
        } else if contact.track.coasting_s.is_none() && !SHARED_CODES.contains(&code) {
            // a track that nobody hears any more may be the same aircraft
            with_code.entry(code).or_default().push(contact);
        }
    }
    for (code, contacts) in with_code.into_iter().filter(|(_, contacts)| contacts.len() > 1) {
        found.push(Seen { key: Key::SameCode(code), aircraft: contacts.iter().map(|contact| (contact.subject(), contact.name())).collect(), closest_nm: 0.0, said: Default::default() });
    }
    found
}

#[derive(Default)]
struct History {
    /// In the order they began.
    alerts: Vec<Alert>,
    now_s: f64,
}

impl History {
    fn follow(&mut self, now_s: f64, found: Vec<Seen>) {
        if now_s < self.now_s {
            // back in time: what begins later has not happened yet
            self.alerts.retain(|alert| alert.start_s <= now_s);
        }
        self.now_s = now_s;
        for alert in &mut self.alerts {
            alert.is_on = false;
            alert.last_s = alert.last_s.min(now_s);
        }
        let recent: HashMap<Key, usize> = self.alerts.iter().enumerate().filter(|(_, alert)| now_s - alert.last_s <= SAME_WITHIN_S).map(|(index, alert)| (alert.seen.key.clone(), index)).collect();
        for seen in found {
            match recent.get(&seen.key) {
                Some(&index) => {
                    let alert = &mut self.alerts[index];
                    let closest_nm = alert.seen.closest_nm.min(seen.closest_nm);
                    (alert.seen, alert.last_s, alert.is_on) = (Seen { closest_nm, ..seen }, now_s, true);
                }
                None => self.alerts.push(Alert { seen, start_s: now_s, last_s: now_s, is_on: true, is_acknowledged: false }),
            }
        }
        // the oldest that ended go first
        let mut excess = self.alerts.len().saturating_sub(MOST_KEPT);
        self.alerts.retain(|alert| {
            let is_kept = alert.is_on || excess == 0;
            excess -= usize::from(!is_kept);
            is_kept
        });
    }

    /// Those that go on, then those that ended; the newest first.
    fn newest_first(&self) -> impl Iterator<Item = usize> + '_ {
        let of = move |is_on: bool| (0..self.alerts.len()).rev().filter(move |&index| self.alerts[index].is_on == is_on);
        of(true).chain(of(false))
    }

    /// The occupied runway or the emergency code that nobody acknowledged: runways first, then the oldest.
    fn emergency(&self) -> Option<usize> {
        let waiting = self.alerts.iter().enumerate().filter(|(_, alert)| alert.is_waiting());
        waiting.min_by_key(|(_, alert)| !matches!(alert.seen.key, Key::Occupied { .. })).map(|(index, _)| index)
    }
}

/// What the pictures brought before the interface: the picture's number, that of the orders given, that of the conflicts acknowledged, that of
/// the alerts of plugins.
type PictureKey = (u64, u64, usize, u64);

/// Those that plugins raise now, with the names of their plugins.
#[derive(Default)]
pub struct OfPlugins {
    /// Another number each time they change.
    pub revision: u64,
    pub raised: Vec<(String, plugin::Alert)>,
}

impl OfPlugins {
    /// Those about somebody that the radars see.
    fn seen<'a>(&'a self, contacts: &'a [Contact]) -> impl Iterator<Item = Seen> + 'a {
        self.raised.iter().filter_map(|(plugin, alert)| {
            let name = |subject: &Subject| super::find_contact(contacts, subject).map(|contact| (subject.clone(), contact.name()));
            let aircraft: Vec<(Subject, String)> = alert.about.iter().filter_map(name).collect();
            (!aircraft.is_empty()).then(|| Seen { key: Key::OfPlugin(plugin.clone(), alert.id.clone()), aircraft, closest_nm: 0.0, said: [alert.title.clone(), alert.text.clone()] })
        })
    }
}

/// What nobody acknowledged yet, in a few words: for the views that do not show the boxes.
#[derive(Clone, PartialEq, Debug)]
pub struct Urgent {
    pub text: String,
    /// Whom it is about, the first one.
    pub subject: Subject,
}

#[derive(Default)]
pub struct Alerts {
    history: History,
    key: Option<PictureKey>,
    /// Of each track that ever had one, and since when: a track may lose its code, and its name with it.
    callsigns: HashMap<u32, (String, f64)>,
    /// The first alerts of the list, in words already: it is drawn many times.
    shown: Vec<usize>,
    rows: Vec<Vec<Cell>>,
}

impl Alerts {
    pub fn has_emergency(&self) -> bool {
        self.history.emergency().is_some()
    }

    /// Reads the traffic again if the picture or the work changed. Call it at each frame, whatever is shown.
    pub fn follow(&mut self, session: &Session, of_plugins: &OfPlugins) {
        let key = (session.moment.number, session.change_number, session.acknowledged.len(), of_plugins.revision);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let now_s = session.time_s();
        // back in time, a name that comes later is not known yet
        self.callsigns.retain(|_, (_, since_s)| *since_s <= now_s);
        for contact in &session.contacts {
            if let Some(plan) = &contact.plan
                && self.callsigns.get(&contact.track.number).is_none_or(|(callsign, _)| *callsign != plan.callsign)
            {
                self.callsigns.insert(contact.track.number, (plan.callsign.clone(), now_s));
            }
        }
        let mut found = find(&session.contacts, &session.conflicts, &session.occupied);
        found.extend(of_plugins.seen(&session.contacts));
        found.extend(crate::shared::areas::warnings(session).into_iter().map(|warning| {
            let contact = &session.contacts[warning.contact];
            Seen {
                key: Key::InArea { track: contact.track.number, area: warning.area, is_late: warning.is_late },
                aircraft: vec![(contact.subject(), contact.name())],
                closest_nm: 0.0,
                said: [warning.text, warning.keeper],
            }
        }));
        self.history.follow(session.time_s(), found);
        for alert in &mut self.history.alerts {
            if let Key::Conflict(between) = &alert.seen.key {
                alert.is_acknowledged = session.acknowledged.contains(between);
            }
        }
        self.shown = self.history.newest_first().take(ROWS_SHOWN).collect();
        self.rows = self.shown.iter().map(|&index| cells(&self.history.alerts[index], |time_s| session.clock(time_s))).collect();
    }

    pub fn rows(&self) -> &[Vec<Cell>] {
        &self.rows
    }

    pub fn current_count(&self) -> usize {
        self.history.alerts.iter().filter(|alert| alert.is_on).count()
    }

    /// The soonest conflict, else the first emergency code, and how many there are with it.
    pub fn urgent(&self, session: &Session) -> Option<Urgent> {
        let conflicts = session.conflicts.iter().filter(|conflict| !session.acknowledged.contains(&conflict.between)).count();
        let emergencies = self.history.alerts.iter().filter(|alert| alert.is_waiting()).count();
        let (first, subject) = match (session.alert(), self.history.emergency()) {
            (Some(conflict), _) => (conflict_title(conflict), conflict.between[0].clone()),
            (None, Some(index)) => {
                let seen = &self.history.alerts[index].seen;
                (waiting_title(seen)?, seen.aircraft.first()?.0.clone())
            }
            (None, None) => return None,
        };
        let others = conflicts + emergencies - 1;
        let text = if others > 0 { tr!("{alert}, and {count} more", alert = first, count = others) } else { first };
        Some(Urgent { text, subject })
    }

    /// The first line that names this aircraft.
    pub fn row_of(&self, subject: &Subject) -> Option<usize> {
        self.shown.iter().position(|&index| self.history.alerts[index].seen.aircraft.iter().any(|(one, _)| one == subject))
    }

    /// The aircraft that a click on this line selects: the first one, the next one when it is selected already.
    pub fn next_subject(&self, row: usize, selected: Option<&Subject>) -> Option<Subject> {
        let aircraft = &self.history.alerts[*self.shown.get(row)?].seen.aircraft;
        let after = aircraft.iter().position(|(subject, _)| Some(subject) == selected).map_or(0, |place| place + 1);
        aircraft.get(after % aircraft.len().max(1)).map(|(subject, _)| subject.clone())
    }

    /// The box of the emergency code that is shown closes.
    pub fn acknowledge(&mut self) {
        if let Some(index) = self.history.emergency() {
            self.history.alerts[index].is_acknowledged = true;
            self.key = None;
        }
    }

    pub fn forget_ended(&mut self) {
        self.history.alerts.retain(|alert| alert.is_on);
        self.key = None;
        // they hold places in the list that was just cut
        self.shown.clear();
        self.rows.clear();
    }

    /// The last callsign that the radars gave to this track, or a controller.
    pub fn former_callsign(&self, track: u32) -> Option<&str> {
        self.callsigns.get(&track).map(|(callsign, _)| callsign.as_str())
    }
}

fn cells(alert: &Alert, clock: impl Fn(f64) -> String) -> Vec<Cell> {
    let what = match &alert.seen.key {
        Key::Occupied { airfield, runway, .. } => tr!("{airfield}: runway {runway} occupied", airfield = airfield, runway = runway),
        Key::Conflict(_) => tr!("Conflict, {distance} NM", distance = i18n::format_decimal(alert.seen.closest_nm, 1)),
        Key::Emergency { code, .. } => emergency_text(*code).unwrap_or_default().to_string(),
        Key::SameCode(code) => tr!("Code {code} used twice", code = format!("{code:04}")),
        Key::OfPlugin(..) | Key::InArea { .. } => alert.seen.said[0].clone(),
    };
    let names: Vec<&str> = alert.seen.aircraft.iter().map(|(_, name)| name.as_str()).collect();
    let color = match (alert.is_on, &alert.seen.key) {
        (false, _) => theme::WEAK,
        (true, Key::SameCode(_) | Key::InArea { is_late: true, .. }) => theme::WARN,
        (true, _) if alert.is_acknowledged => theme::WARN,
        (true, _) => theme::ERROR,
    };
    let state = if alert.is_on { tr!("now").to_string() } else { tr!("until {time}", time = &clock(alert.last_s)[..5]) };
    let names = names.join(" / ");
    vec![
        Cell::weak(clock(alert.start_s)),
        Cell::colored(what, color),
        if alert.is_on { Cell::new(names).strong() } else { Cell::weak(names) },
        Cell::colored(state, color),
    ]
}

// ---------------- boxes ----------------

/// What a box of the corner says.
struct Message<'a> {
    id: &'static str,
    title: &'a str,
    aircraft: &'a [(Subject, String)],
    text: &'a str,
}

pub struct Answer {
    pub rect: Rect,
    pub pointed: Pointed,
    pub is_acknowledged: bool,
    /// The title was clicked: the list of the alerts is opened.
    pub asks_history: bool,
}

fn conflict_title(conflict: &Conflict) -> String {
    if conflict.is_now { tr!("Conflict now").to_string() } else { tr!("Conflict in {time}", time = crate::work::duration_text(conflict.in_s)) }
}

/// The first conflict nobody acknowledged. `corner`: the top right one of the box.
pub fn conflict_box(ctx: &egui::Context, scope: Rect, corner: Pos2, session: &Session, theme: &Theme) -> Option<Answer> {
    let conflict = session.alert()?;
    let title = conflict_title(conflict);
    let name = |subject: &Subject| super::find_contact(&session.contacts, subject).map(Contact::name).unwrap_or_default();
    let aircraft = conflict.between.each_ref().map(|subject| (subject.clone(), name(subject)));
    let distance = i18n::format_decimal(conflict.closest_nm, 1);
    let text = if conflict.vertical_ft < 200.0 {
        tr!("{distance} NM, same level", distance = distance)
    } else {
        tr!("{distance} NM, {height} ft apart", distance = distance, height = i18n::group_digits((conflict.vertical_ft / 100.0).round() as i64 * 100))
    };
    Some(message_box(ctx, scope, corner, theme, &Message { id: "conflict-alert", title: &title, aircraft: &aircraft, text: &text }))
}

/// The first occupied runway or emergency code nobody acknowledged.
pub fn emergency_box(ctx: &egui::Context, scope: Rect, corner: Pos2, alerts: &Alerts, theme: &Theme) -> Option<Answer> {
    let alert = &alerts.history.alerts[alerts.history.emergency()?];
    let title = waiting_title(&alert.seen)?;
    if let Key::OfPlugin(plugin, _) = &alert.seen.key {
        // who says it: it is not the program
        let text = if alert.seen.said[1].is_empty() { plugin.clone() } else { format!("{} ({plugin})", alert.seen.said[1]) };
        return Some(message_box(ctx, scope, corner, theme, &Message { id: "emergency-alert", title: &title, aircraft: &alert.seen.aircraft, text: &text }));
    }
    if let Key::InArea { .. } = &alert.seen.key {
        return Some(message_box(ctx, scope, corner, theme, &Message { id: "emergency-alert", title: &title, aircraft: &alert.seen.aircraft, text: &alert.seen.said[1] }));
    }
    if let Key::Occupied { airfield, .. } = &alert.seen.key {
        let text = tr!("About to land at {airfield}: send it around", airfield = airfield);
        return Some(message_box(ctx, scope, corner, theme, &Message { id: "emergency-alert", title: &title, aircraft: &alert.seen.aircraft, text: &text }));
    }
    let Key::Emergency { track, code } = alert.seen.key else { return None };
    // it lost its name with its code: only what the radars knew before is recalled
    let has_name = matches!(alert.seen.aircraft.first(), Some((Subject::Callsign(_), _)));
    let text = match alerts.former_callsign(track).filter(|_| !has_name) {
        Some(callsign) => tr!("Was {callsign} before it changed code", callsign = callsign),
        None => match code {
            7500 => tr!("Do not mention it openly on the radio").to_string(),
            7600 => tr!("It cannot speak or cannot hear").to_string(),
            _ => tr!("It has priority over everything").to_string(),
        },
    };
    Some(message_box(ctx, scope, corner, theme, &Message { id: "emergency-alert", title: &title, aircraft: &alert.seen.aircraft, text: &text }))
}

fn message_box(ctx: &egui::Context, scope: Rect, corner: Pos2, theme: &Theme, message: &Message) -> Answer {
    const SIZE: Vec2 = Vec2::new(264.0, 80.0);
    const OUTLINE: Color32 = Color32::from_rgb(0xe0, 0x54, 0x5c);
    const BUTTON: Color32 = Color32::from_rgb(0x8e, 0x0c, 0x14);
    const BUTTON_HOVERED: Color32 = Color32::from_rgb(0x70, 0x08, 0x10);
    let rect = Rect::from_min_size(corner - Vec2::new(SIZE.x, 0.0), SIZE);
    // above the other windows, wherever they were put
    let area = egui::Area::new(egui::Id::new(message.id)).order(egui::Order::Foreground).constrain(false).fade_in(false).sense(Sense::click_and_drag()).fixed_pos(rect.min);
    let shown = area.show(ctx, |ui| {
        ui.set_clip_rect(scope);
        ui.allocate_rect(rect, Sense::hover());
        ui.painter().add(shadow().as_shape(rect, 3));
        ui.painter().rect_filled(rect, 3.0, theme::PANEL);
        let strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 27.0));
        ui.painter().rect_filled(strip, egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, theme.conflict_label);
        // the button first: the title takes what is left
        let text = ui.painter().layout_no_wrap(tr!("Acknowledge").to_string(), draw::body(), Color32::WHITE);
        let button = Rect::from_min_max(egui::pos2(strip.right() - 9.0 - text.size().x - 16.0, strip.top() + 4.0), egui::pos2(strip.right() - 9.0, strip.top() + 24.0));
        let acknowledge = ui.interact(button, ui.id().with("acknowledge"), Sense::click());
        ui.painter().rect(button, 3.0, if acknowledge.hovered() { BUTTON_HOVERED } else { BUTTON }, Stroke::new(1.0_f32, OUTLINE), StrokeKind::Inside);
        draw::put(ui, button.center(), Align2::CENTER_CENTER, text);
        acknowledge.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr!("Acknowledge")));
        let left = rect.left() + 9.0;
        let title = draw::put(ui, egui::pos2(left, strip.center().y + 0.5), Align2::LEFT_CENTER, draw::cut(ui, message.title, theme::semibold(12.0), theme.conflict_text, button.left() - 8.0 - left));
        let on_title = ui.interact(title.expand2(Vec2::new(4.0, 5.0)), ui.id().with("title"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        on_title.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, message.title));
        let asks_history = on_title.on_hover_text(tr!("Show every alert")).clicked();
        // who
        let mut pointed = Pointed::default();
        let mut next_left = left;
        for (i, (subject, name)) in message.aircraft.iter().enumerate() {
            let middle = rect.top() + 41.0;
            if i > 0 {
                next_left = draw::put(ui, egui::pos2(next_left + 8.0, middle), Align2::LEFT_CENTER, draw::figures(ui, "/", draw::body(), theme::WEAK)).right() + 8.0;
            }
            let name_rect = draw::put(ui, egui::pos2(next_left, middle), Align2::LEFT_CENTER, draw::cut(ui, name, theme::semibold(12.0), theme::TEXT, 112.0));
            next_left = name_rect.right();
            let response = ui.interact(name_rect.expand2(Vec2::new(3.0, 4.0)), ui.id().with(("aircraft", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            if response.hovered() {
                pointed.hovered = Some(subject.clone());
            }
            if response.clicked() {
                pointed.clicked = Some(subject.clone());
            }
        }
        draw::put(ui, egui::pos2(left, rect.top() + 64.0), Align2::LEFT_CENTER, draw::cut(ui, message.text, draw::body(), theme::TEXT, rect.width() - 18.0));
        ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0_f32, OUTLINE), StrokeKind::Inside);
        Answer { rect, pointed, is_acknowledged: acknowledge.clicked(), asks_history }
    });
    shown.inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::Track;

    fn emergency(track: u32) -> Seen {
        Seen { key: Key::Emergency { track, code: 7700 }, aircraft: vec![(Subject::Track(track), format!("P{track}"))], closest_nm: 0.0, said: Default::default() }
    }

    fn times(history: &History) -> Vec<(f64, f64, bool)> {
        history.alerts.iter().map(|alert| (alert.start_s, alert.last_s, alert.is_on)).collect()
    }

    #[test]
    fn an_alert_is_kept_with_its_times() {
        let mut history = History::default();
        history.follow(10.0, vec![emergency(1)]);
        history.follow(20.0, vec![emergency(1), emergency(2)]);
        assert_eq!(times(&history), [(10.0, 20.0, true), (20.0, 20.0, true)]);
        // one that blinks is one alert, one that comes back later is another
        history.follow(25.0, vec![emergency(2)]);
        history.follow(29.0, vec![emergency(1)]);
        assert_eq!(times(&history), [(10.0, 29.0, true), (20.0, 25.0, false)]);
        history.follow(60.0, vec![emergency(2)]);
        assert_eq!(times(&history), [(10.0, 29.0, false), (20.0, 25.0, false), (60.0, 60.0, true)]);
        assert_eq!(history.newest_first().collect::<Vec<_>>(), [2, 1, 0]);
        // back in time, the future is forgotten and what was going on goes on
        history.follow(22.0, vec![emergency(1), emergency(2)]);
        assert_eq!(times(&history), [(10.0, 22.0, true), (20.0, 22.0, true)]);
    }

    #[test]
    fn an_emergency_waits_to_be_acknowledged() {
        let mut alerts = Alerts::default();
        alerts.history.follow(10.0, vec![emergency(1), emergency(2)]);
        assert_eq!(alerts.history.emergency(), Some(0));
        alerts.acknowledge();
        assert_eq!(alerts.history.emergency(), Some(1));
        alerts.acknowledge();
        alerts.history.follow(12.0, vec![emergency(1), emergency(2)]);
        assert_eq!(alerts.history.emergency(), None);
    }

    #[test]
    fn an_occupied_runway_comes_before_an_older_code() {
        let occupied = Occupied { airfield: "Home".into(), runway: "09".into(), threshold: [0.0, 0.0], subject: Subject::Track(3), track: 3, name: "P3".into() };
        let mut alerts = Alerts::default();
        alerts.history.follow(10.0, vec![emergency(1)]);
        alerts.history.follow(11.0, [vec![emergency(1)], find(&[], &[], &[occupied])].concat());
        assert_eq!(alerts.history.emergency(), Some(1));
        alerts.acknowledge();
        assert_eq!(alerts.history.emergency(), Some(0));
    }

    #[test]
    fn an_alert_of_a_plugin_is_about_somebody_on_the_radar() {
        let contacts = [Contact { track: Track { number: 3, ..Track::default() }, ..Contact::default() }];
        let raise = |id: &str, track| ("Watch".to_string(), plugin::Alert { id: id.into(), title: "Level bust".into(), text: String::new(), about: vec![Subject::Track(track)] });
        let of_plugins = OfPlugins { revision: 1, raised: vec![raise("a", 3), raise("b", 9)] };
        let mut alerts = Alerts::default();
        alerts.history.follow(10.0, of_plugins.seen(&contacts).collect());
        assert_eq!((alerts.history.alerts.len(), alerts.history.emergency()), (1, Some(0)));
        assert_eq!(waiting_title(&alerts.history.alerts[0].seen).as_deref(), Some("Level bust"));
        alerts.acknowledge();
        alerts.history.follow(11.0, of_plugins.seen(&contacts).collect());
        assert_eq!(alerts.history.emergency(), None);
    }

    #[test]
    fn codes_say_what_they_mean() {
        let contact = |number, code, coasting_s| Contact { track: Track { number, code: Some(code), coasting_s, ..Track::default() }, ..Contact::default() };
        let contacts = [contact(1, 4201, None), contact(2, 4201, None), contact(3, 7600, None), contact(4, 7000, None), contact(5, 7000, None), contact(6, 4212, None), contact(7, 4212, Some(40.0))];
        let found = find(&contacts, &[], &[]);
        assert_eq!(found.iter().map(|seen| seen.key.clone()).collect::<Vec<_>>(), [Key::Emergency { track: 3, code: 7600 }, Key::SameCode(4201)]);
        assert_eq!(found[1].aircraft.len(), 2);
    }
}
