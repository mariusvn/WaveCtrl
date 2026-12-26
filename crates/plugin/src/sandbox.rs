//! The border between a plugin and the program: what it may call, and the limits of what it gives.

use crate::network::{self, Answer, Request};
use crate::runner::Message;
use crate::{
    Alert, CommandWord, Drawing, Font, Gesture, Host, LabelField, MOST_ALERTS, MOST_COLUMNS, MOST_COMMANDS, MOST_DRAWINGS, MOST_GESTURES_A_SECOND, MOST_LABEL_FIELDS, MOST_LABEL_LETTERS, MOST_LABEL_TEXTS, MOST_LETTERS, MOST_LOG_LINES, MOST_MEMORY_BYTES, MOST_MESSAGE_BYTES, MOST_MESSAGES_A_SECOND, MOST_TOPICS, Letter, MOST_PANELS, MOST_ROWS, MOST_SHAPES, MOST_STORED_BYTES, MOST_TOOLS, MOST_WIDGETS, Mark, Panel, Permission, Screen, Shape, Shown,
    Snapshot, Spot, TextSide, Tone, Tool, Widget,
};
use picture::geometry::METRES_PER_NM;
use picture::{Contact, Order, RadarState};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use wasmtime::component::{Resource, ResourceTable};
use wasmtime::{Result, StoreLimits, StoreLimitsBuilder};

wasmtime::component::bindgen!({
    world: "plugin",
    path: "../wavectrl-plugin/wit",
    imports: { default: trappable },
    with: { "wavectrl:plugin/panels.panel": crate::Panel, "wavectrl:plugin/screens.screen": crate::sandbox::ScreenDraft, "wavectrl:plugin/scope.drawing": crate::Drawing, "wavectrl:plugin/orders.gesture": crate::sandbox::GestureDraft },
});

use wavectrl::plugin::{alerts, chart, clock, commands, labels, language, log, messages, network as net, orders, panels, picture as seen, scope, screens, store, tools, types};

/// A screen that a plugin is drawing.
pub struct ScreenDraft {
    id: String,
    title: String,
    screen: Screen,
    font: Option<Font>,
    is_bold: bool,
}


/// How many times it did something in the second that began then.
#[derive(Default)]
struct Recent {
    since: Option<Instant>,
    count: u32,
}

impl Recent {
    /// Counts one more, unless there were as many already.
    fn has_room(&mut self, most: u32) -> bool {
        if self.since.is_none_or(|since| since.elapsed() >= Duration::from_secs(1)) {
            (self.since, self.count) = (Some(Instant::now()), 0);
        }
        let has_room = self.count < most;
        self.count += u32::from(has_room);
        has_room
    }
}

/// Orders that a plugin is about to give.
pub struct GestureDraft {
    gesture: Gesture,
    /// Why they cannot be given.
    problem: Option<String>,
}

/// Requests that a plugin may have under way.
const MOST_REQUESTS: usize = 4;
/// Panels it is filling: one that forgets to show them is stopped.
const MOST_DRAFTS: usize = 64;

/// What one run of a plugin holds.
pub struct State {
    pub limits: StoreLimits,
    pub snapshot: Arc<Snapshot>,
    pub shown: Shown,
    pub log: Vec<String>,
    /// What it said when it panicked.
    pub last_words: Option<String>,
    pub stored: BTreeMap<String, String>,
    pub is_stored_changed: bool,
    /// Given since the start of this event.
    pub gestures: Vec<Gesture>,
    /// Sent since the start of this event.
    pub letters: Vec<Letter>,
    recent_gestures: Recent,
    recent_letters: Recent,
    id: String,
    permissions: Vec<Permission>,
    pub answers: HashMap<String, Result<Answer, String>>,
    drafts: ResourceTable,
    hosts: Vec<Host>,
    under_way: HashSet<String>,
    /// Where the answers of the network come back, and the run they are for.
    messages: Sender<Message>,
    run: u32,
}

impl State {
    pub fn new(snapshot: Arc<Snapshot>, id: &str, permissions: &[Permission], stored: BTreeMap<String, String>, messages: Sender<Message>, run: u32) -> State {
        let mut drafts = ResourceTable::new();
        drafts.set_max_capacity(MOST_DRAFTS);
        State {
            limits: StoreLimitsBuilder::new().memory_size(MOST_MEMORY_BYTES).trap_on_grow_failure(true).build(),
            snapshot,
            shown: Shown::default(),
            log: Vec::new(),
            last_words: None,
            stored,
            is_stored_changed: false,
            gestures: Vec::new(),
            letters: Vec::new(),
            recent_gestures: Recent::default(),
            recent_letters: Recent::default(),
            id: id.to_string(),
            permissions: permissions.to_vec(),
            answers: HashMap::new(),
            drafts,
            hosts: permissions.iter().filter_map(|permission| if let Permission::Network(host) = permission { Some(host.clone()) } else { None }).collect(),
            under_way: HashSet::new(),
            messages,
            run,
        }
    }

    pub fn receive(&mut self, id: &str, answer: Result<Answer, String>) {
        self.under_way.remove(id);
        self.answers.insert(id.to_string(), answer);
    }

    fn asks_for(&self, permission: &Permission) -> Result<(), String> {
        if self.permissions.contains(permission) { Ok(()) } else { Err(format!("the permission {} is missing", permission.word())) }
    }

    fn contact(&self, about: &types::Subject) -> Option<&Contact> {
        let about = subject_in(about);
        self.snapshot.contacts.iter().find(|contact| contact.subject() == about)
    }

    /// In place of the one with the same id.
    fn put(&mut self, panel: Panel) {
        put(&mut self.shown.panels, panel, MOST_PANELS, |panel| &panel.id);
    }

    fn add(&mut self, draft: &Resource<Panel>, widget: Widget) -> Result<()> {
        let panel = self.drafts.get_mut(draft)?;
        if panel.widgets.len() < MOST_WIDGETS {
            panel.widgets.push(widget);
        }
        Ok(())
    }
}

/// In place of the one with the same id, or after the others while there is room.
fn put<T>(all: &mut Vec<T>, one: T, most: usize, id: impl Fn(&T) -> &str) {
    match all.iter().position(|other| id(other) == id(&one)) {
        Some(index) => all[index] = one,
        None if all.len() < most => all.push(one),
        None => {}
    }
}

/// Cut where it would fill the window.
pub fn short(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(MOST_LETTERS) {
        text.truncate(end);
    }
    text
}

pub fn place([east_m, north_m]: picture::Flat) -> types::Place {
    types::Place { east_m, north_m }
}

pub fn subject_out(subject: &picture::Subject) -> types::Subject {
    match subject {
        picture::Subject::Callsign(callsign) => types::Subject::Callsign(callsign.clone()),
        picture::Subject::Track(number) => types::Subject::Track(*number),
    }
}

fn subject_in(subject: &types::Subject) -> picture::Subject {
    match subject {
        types::Subject::Callsign(callsign) => picture::Subject::Callsign(callsign.clone()),
        types::Subject::Track(number) => picture::Subject::Track(*number),
    }
}

/// Farther, no flat map means anything.
const FARTHEST_M: f64 = 3000.0 * METRES_PER_NM;

fn flat(place: types::Place) -> picture::Flat {
    [place.east_m, place.north_m].map(|metres| if metres.is_finite() { metres.clamp(-FARTHEST_M, FARTHEST_M) } else { 0.0 })
}

fn tone(tone: types::Tone) -> Tone {
    match tone {
        types::Tone::Normal => Tone::Normal,
        types::Tone::Weak => Tone::Weak,
        types::Tone::Accent => Tone::Accent,
        types::Tone::Good => Tone::Good,
        types::Tone::Caution => Tone::Caution,
        types::Tone::Alert => Tone::Alert,
    }
}

fn contact_out(contact: &Contact) -> types::Contact {
    let track = &contact.track;
    types::Contact {
        subject: subject_out(&contact.subject()),
        name: contact.name(),
        position: place(track.position),
        speed_kt: track.has_velocity.then(|| track.speed_kt()),
        course_deg: track.has_velocity.then(|| track.course_deg()),
        altitude_ft: track.altitude_ft,
        climb_fpm: track.climb_fpm,
        code: track.code,
        coasting_s: track.coasting_s,
        state: match contact.work.state {
            picture::ControlState::NotConcerned => types::ControlState::NotConcerned,
            picture::ControlState::Announced => types::ControlState::Announced,
            picture::ControlState::Assumed => types::ControlState::Assumed,
            picture::ControlState::Concerned => types::ControlState::Concerned,
        },
        identity: match picture::identity::of(contact) {
            picture::Identity::Pending => types::Identity::Pending,
            picture::Identity::Unknown => types::Identity::Unknown,
            picture::Identity::AssumedFriend => types::Identity::AssumedFriend,
            picture::Identity::Friend => types::Identity::Friend,
            picture::Identity::Neutral => types::Identity::Neutral,
            picture::Identity::Suspect => types::Identity::Suspect,
            picture::Identity::Hostile => types::Identity::Hostile,
        },
    }
}

impl types::Host for State {}

impl seen::Host for State {
    fn time_s(&mut self) -> Result<f64> {
        Ok(self.snapshot.time_s)
    }
    fn is_live(&mut self) -> Result<bool> {
        Ok(self.snapshot.is_live)
    }
    fn contacts(&mut self) -> Result<Vec<types::Contact>> {
        Ok(self.snapshot.contacts.iter().map(contact_out).collect())
    }
    fn selected(&mut self) -> Result<Option<types::Subject>> {
        Ok(self.snapshot.selected.as_ref().map(subject_out))
    }
    fn history(&mut self, about: types::Subject) -> Result<Vec<types::Place>> {
        Ok(self.contact(&about).map(|contact| contact.track.history.iter().copied().map(place).collect()).unwrap_or_default())
    }
    fn plan(&mut self, about: types::Subject) -> Result<Option<seen::FlightPlan>> {
        // a flight that is announced has a plan before any radar sees it
        let of_contact = self.contact(&about).and_then(|contact| contact.plan.as_ref());
        let announced = || self.snapshot.plans.iter().find(|plan| matches!(&about, types::Subject::Callsign(callsign) if *callsign == plan.callsign));
        Ok(of_contact.or_else(announced).map(|plan| seen::FlightPlan {
            callsign: plan.callsign.clone(),
            spoken: plan.spoken.clone(),
            aircraft_type: plan.aircraft_type.clone(),
            aircraft_count: plan.aircraft_count,
            code: plan.code,
            origin: plan.from.clone(),
            destination: plan.to.clone(),
            entry_point: plan.entry_point.clone(),
            entry_level: plan.entry_level,
            exit_point: plan.exit_point.clone(),
            exit_level: plan.exit_level,
        }))
    }
    fn clearance(&mut self, about: types::Subject) -> Result<Option<seen::FlightClearance>> {
        Ok(self.contact(&about).map(|contact| seen::FlightClearance {
            level: contact.work.cleared_level,
            heading: contact.work.heading,
            speed: contact.work.speed,
            direct: contact.work.direct.clone(),
            exit_level: contact.work.exit_level,
            note: contact.work.note.clone(),
        }))
    }
    fn radars(&mut self) -> Result<Vec<seen::Radar>> {
        let radar = |radar: &picture::RadarStatus| seen::Radar {
            name: radar.name.clone(),
            kind: radar.kind.clone(),
            position: place(radar.position),
            is_working: radar.state == RadarState::Working,
            contacts: radar.contacts,
            range_m: radar.echo_range_m,
        };
        Ok(self.snapshot.radars.iter().map(radar).collect())
    }
    fn conflicts(&mut self) -> Result<Vec<seen::Conflict>> {
        let conflict = |conflict: &picture::Conflict| seen::Conflict {
            one: subject_out(&conflict.between[0]),
            other: subject_out(&conflict.between[1]),
            in_s: conflict.in_s,
            closest_nm: conflict.closest_nm,
            vertical_ft: conflict.vertical_ft,
        };
        Ok(self.snapshot.conflicts.iter().map(conflict).collect())
    }
}

impl chart::Host for State {
    fn name(&mut self) -> Result<String> {
        Ok(self.snapshot.chart.name.clone())
    }
    fn airfields(&mut self) -> Result<Vec<chart::Airfield>> {
        let airfield = |airfield: &picture::chart::Airfield| chart::Airfield {
            code: airfield.code.clone(),
            name: airfield.name.clone(),
            position: place(airfield.position),
            elevation_ft: airfield.elevation_ft,
            runway: airfield.runway.name.clone(),
            runway_heading_deg: airfield.runway.true_heading_deg,
        };
        Ok(self.snapshot.chart.airfields.iter().map(airfield).collect())
    }
    fn points(&mut self) -> Result<Vec<chart::Point>> {
        Ok(self.snapshot.chart.points.iter().map(|point| chart::Point { name: point.name.clone(), position: place(point.position) }).collect())
    }
    fn sectors(&mut self) -> Result<Vec<chart::Sector>> {
        let sector = |sector: &picture::chart::Sector| chart::Sector {
            code: sector.code.clone(),
            name: sector.name.clone(),
            frequency: sector.frequency.clone(),
            limits: sector.limits.iter().copied().map(place).collect(),
        };
        Ok(self.snapshot.chart.sectors.iter().map(sector).collect())
    }
    fn own_sector(&mut self) -> Result<String> {
        Ok(self.snapshot.own_sector.clone())
    }
    fn bullseye(&mut self) -> Result<Option<types::Place>> {
        Ok(self.snapshot.chart.bullseye.map(place))
    }
    fn magnetic_variation_deg(&mut self) -> Result<f64> {
        Ok(self.snapshot.chart.variation_deg)
    }
    fn latitude_longitude(&mut self, of: types::Place) -> Result<(f64, f64)> {
        // farther, the way back may never end
        let [latitude, longitude] = self.snapshot.chart.latitude_longitude(flat(of));
        Ok((latitude, longitude))
    }
}

impl panels::Host for State {
    fn hide(&mut self, id: String) -> Result<()> {
        self.shown.panels.retain(|panel| panel.id != id);
        Ok(())
    }
}

impl panels::HostPanel for State {
    fn new(&mut self, id: String, title: String) -> Result<Resource<Panel>> {
        Ok(self.drafts.push(Panel { id: short(id), title: short(title), widgets: Vec::new() })?)
    }
    fn heading(&mut self, draft: Resource<Panel>, text: String) -> Result<()> {
        self.add(&draft, Widget::Heading(short(text)))
    }
    fn text(&mut self, draft: Resource<Panel>, text: String, its: types::Tone) -> Result<()> {
        self.add(&draft, Widget::Text(short(text), tone(its)))
    }
    fn pair(&mut self, draft: Resource<Panel>, label: String, value: String, its: types::Tone) -> Result<()> {
        self.add(&draft, Widget::Pair(short(label), short(value), tone(its)))
    }
    fn button(&mut self, draft: Resource<Panel>, id: String, label: String) -> Result<()> {
        self.add(&draft, Widget::Button { id: short(id), label: short(label) })
    }
    fn toggle(&mut self, draft: Resource<Panel>, id: String, label: String, is_on: bool) -> Result<()> {
        self.add(&draft, Widget::Toggle { id: short(id), label: short(label), is_on })
    }
    fn slider(&mut self, draft: Resource<Panel>, id: String, label: String, value: f64, minimum: f64, maximum: f64) -> Result<()> {
        // the window would not know what to do of the others
        if !(minimum.is_finite() && maximum.is_finite() && minimum < maximum) {
            return Ok(());
        }
        let value = if value.is_finite() { value.clamp(minimum, maximum) } else { minimum };
        self.add(&draft, Widget::Slider { id: short(id), label: short(label), value, minimum, maximum })
    }
    fn field(&mut self, draft: Resource<Panel>, id: String, label: String, value: String) -> Result<()> {
        self.add(&draft, Widget::Field { id: short(id), label: short(label), value: short(value) })
    }
    fn table(&mut self, draft: Resource<Panel>, columns: Vec<String>, rows: Vec<(Option<types::Subject>, Vec<String>)>) -> Result<()> {
        let columns: Vec<String> = columns.into_iter().take(MOST_COLUMNS).map(short).collect();
        let row = |(about, mut cells): (Option<types::Subject>, Vec<String>)| {
            // each row as long as the title
            cells.resize(columns.len(), String::new());
            (about.as_ref().map(subject_in), cells.into_iter().map(short).collect())
        };
        let rows = rows.into_iter().take(MOST_ROWS).map(row).collect();
        self.add(&draft, Widget::Table { columns, rows })
    }
    fn show(&mut self, draft: Resource<Panel>) -> Result<()> {
        let panel = self.drafts.get(&draft)?.clone();
        self.put(panel);
        Ok(())
    }
    fn drop(&mut self, draft: Resource<Panel>) -> Result<()> {
        self.drafts.delete(draft)?;
        Ok(())
    }
}

impl screens::Host for State {}

fn color(color: screens::Color) -> [u8; 3] {
    [color.red, color.green, color.blue]
}

fn side_of(side: screens::Side) -> TextSide {
    match side {
        screens::Side::Left => TextSide::Left,
        screens::Side::Middle => TextSide::Middle,
        screens::Side::Right => TextSide::Right,
    }
}

impl State {
    /// `numbers`: those that place it; a shape that is nowhere is left out.
    fn draw(&mut self, draft: &Resource<ScreenDraft>, numbers: &[f32], shape: impl FnOnce(&ScreenDraft) -> Shape) -> Result<()> {
        let draft = self.drafts.get_mut(draft)?;
        if numbers.iter().all(|number| number.is_finite()) && draft.screen.shapes.len() < MOST_SHAPES {
            let shape = shape(draft);
            draft.screen.shapes.push(shape);
        }
        Ok(())
    }
}

impl screens::HostScreen for State {
    fn new(&mut self, id: String, title: String, width: f32, height: f32) -> Result<Resource<ScreenDraft>> {
        let length = |length: f32| if length.is_finite() { length.clamp(1.0, 10_000.0) } else { 100.0 };
        let screen = Screen { width: length(width), height: length(height), ..Screen::default() };
        Ok(self.drafts.push(ScreenDraft { id: short(id), title: short(title), screen, font: None, is_bold: false })?)
    }
    fn rectangle(&mut self, draft: Resource<ScreenDraft>, x: f32, y: f32, width: f32, height: f32, radius: f32, fill: screens::Color) -> Result<()> {
        let fill = color(fill);
        self.draw(&draft, &[x, y, width, height, radius], |_| Shape::Rectangle { place: [x, y, width, height], radius, top: fill, bottom: fill })
    }
    fn gradient(&mut self, draft: Resource<ScreenDraft>, x: f32, y: f32, width: f32, height: f32, top: screens::Color, bottom: screens::Color) -> Result<()> {
        self.draw(&draft, &[x, y, width, height], |_| Shape::Rectangle { place: [x, y, width, height], radius: 0.0, top: color(top), bottom: color(bottom) })
    }
    fn line(&mut self, draft: Resource<ScreenDraft>, from_x: f32, from_y: f32, to_x: f32, to_y: f32, width: f32, its: screens::Color) -> Result<()> {
        self.draw(&draft, &[from_x, from_y, to_x, to_y, width], |_| Shape::Line { from: [from_x, from_y], to: [to_x, to_y], width, color: color(its) })
    }
    fn font(&mut self, draft: Resource<ScreenDraft>, name: String, is_bold: bool) -> Result<()> {
        let draft = self.drafts.get_mut(&draft)?;
        (draft.font, draft.is_bold) = (Font::read(&name), is_bold);
        Ok(())
    }
    fn text(&mut self, draft: Resource<ScreenDraft>, x: f32, y: f32, text: String, size: f32, side: screens::Side, its: screens::Color) -> Result<()> {
        let (side, text) = (side_of(side), short(text));
        self.draw(&draft, &[x, y, size], |draft| Shape::Text { place: [x, y], text, size: size.clamp(0.1, 1000.0), side, font: draft.font, is_bold: draft.is_bold, color: color(its) })
    }
    fn button(&mut self, draft: Resource<ScreenDraft>, id: String, x: f32, y: f32, width: f32, height: f32) -> Result<()> {
        let id = short(id);
        self.draw(&draft, &[x, y, width, height], |_| Shape::Button { id, place: [x, y, width, height] })
    }
    fn field(&mut self, draft: Resource<ScreenDraft>, id: String, x: f32, y: f32, width: f32, height: f32, value: String, size: f32, side: screens::Side) -> Result<()> {
        let (id, side, value) = (short(id), side_of(side), short(value));
        let place = [x, y, width, height];
        self.draw(&draft, &[x, y, width, height, size], |draft| Shape::Field { id, place, value, size: size.clamp(0.1, 1000.0), side, font: draft.font, is_bold: draft.is_bold })
    }
    fn show(&mut self, draft: Resource<ScreenDraft>) -> Result<()> {
        let draft = self.drafts.get(&draft)?;
        let panel = Panel { id: draft.id.clone(), title: draft.title.clone(), widgets: vec![Widget::Screen(Arc::new(draft.screen.clone()))] };
        self.put(panel);
        Ok(())
    }
    fn drop(&mut self, draft: Resource<ScreenDraft>) -> Result<()> {
        self.drafts.delete(draft)?;
        Ok(())
    }
}

fn spot(spot: scope::Spot) -> Spot {
    match spot {
        scope::Spot::Place(place) => Spot::Place(flat(place)),
        scope::Spot::Contact(subject) => Spot::Contact(subject_in(&subject)),
    }
}

impl State {
    fn mark(&mut self, draft: &Resource<Drawing>, mark: Mark) -> Result<()> {
        let drawing = self.drafts.get_mut(draft)?;
        if drawing.marks.len() < MOST_SHAPES {
            drawing.marks.push(mark);
        }
        Ok(())
    }
}

impl scope::Host for State {
    fn hide(&mut self, id: String) -> Result<()> {
        self.shown.drawings.retain(|drawing| drawing.id != id);
        Ok(())
    }
}

impl scope::HostDrawing for State {
    fn new(&mut self, id: String) -> Result<Resource<Drawing>> {
        Ok(self.drafts.push(Drawing { id: short(id), marks: Vec::new() })?)
    }
    fn line(&mut self, draft: Resource<Drawing>, start: scope::Spot, end: scope::Spot, its: types::Tone) -> Result<()> {
        self.mark(&draft, Mark::Line { ends: [spot(start), spot(end)], is_dashed: false, tone: tone(its) })
    }
    fn dashed_line(&mut self, draft: Resource<Drawing>, start: scope::Spot, end: scope::Spot, its: types::Tone) -> Result<()> {
        self.mark(&draft, Mark::Line { ends: [spot(start), spot(end)], is_dashed: true, tone: tone(its) })
    }
    fn circle(&mut self, draft: Resource<Drawing>, centre: scope::Spot, radius_m: f64, its: types::Tone) -> Result<()> {
        if !(radius_m > 0.0 && radius_m <= FARTHEST_M) {
            return Ok(());
        }
        self.mark(&draft, Mark::Circle { centre: spot(centre), radius_m, tone: tone(its) })
    }
    fn area(&mut self, draft: Resource<Drawing>, limits: Vec<types::Place>, its: types::Tone) -> Result<()> {
        self.mark(&draft, Mark::Area { limits: limits.into_iter().take(MOST_SHAPES).map(flat).collect(), tone: tone(its) })
    }
    fn text(&mut self, draft: Resource<Drawing>, at: scope::Spot, text: String, its: types::Tone) -> Result<()> {
        self.mark(&draft, Mark::Text { at: spot(at), text: short(text), tone: tone(its) })
    }
    fn show(&mut self, draft: Resource<Drawing>) -> Result<()> {
        let drawing = self.drafts.get(&draft)?.clone();
        put(&mut self.shown.drawings, drawing, MOST_DRAWINGS, |drawing| &drawing.id);
        Ok(())
    }
    fn drop(&mut self, draft: Resource<Drawing>) -> Result<()> {
        self.drafts.delete(draft)?;
        Ok(())
    }
}

impl tools::Host for State {
    fn add(&mut self, id: String, name: String, icon: String, hint: String) -> Result<()> {
        let [id, name, icon, hint] = [id, name, icon, hint].map(short);
        put(&mut self.shown.tools, Tool { id, name, icon, hint }, MOST_TOOLS, |tool| &tool.id);
        Ok(())
    }
}

impl State {
    /// `order`: none when it has no meaning here.
    fn order(&mut self, draft: &Resource<GestureDraft>, order: Option<Order>, problem: impl FnOnce() -> String) -> Result<()> {
        let draft = self.drafts.get_mut(draft)?;
        match order {
            Some(order) if draft.gesture.orders.len() < MOST_ORDERS => draft.gesture.orders.push(order),
            Some(_) => {}
            None => drop(draft.problem.get_or_insert_with(problem)),
        }
        Ok(())
    }
}

/// Of one gesture: there are fewer kinds of them.
const MOST_ORDERS: usize = 20;
/// Hundreds of feet.
const HIGHEST_LEVEL: u16 = 600;

fn level_of(level: u16) -> Option<u16> {
    (1..=HIGHEST_LEVEL).contains(&level).then_some(level)
}

impl orders::Host for State {}

impl orders::HostGesture for State {
    fn new(&mut self, about: types::Subject) -> Result<Resource<GestureDraft>> {
        Ok(self.drafts.push(GestureDraft { gesture: Gesture { about: subject_in(&about), orders: Vec::new() }, problem: None })?)
    }
    fn assume(&mut self, draft: Resource<GestureDraft>) -> Result<()> {
        self.order(&draft, Some(Order::Assume), String::new)
    }
    fn release(&mut self, draft: Resource<GestureDraft>) -> Result<()> {
        self.order(&draft, Some(Order::Release), String::new)
    }
    fn transfer(&mut self, draft: Resource<GestureDraft>, sector: String) -> Result<()> {
        let order = self.snapshot.chart.sector(&sector).map(|sector| Order::Transfer(sector.code.clone()));
        self.order(&draft, order, || format!("no sector {}", short(sector)))
    }
    fn level(&mut self, draft: Resource<GestureDraft>, level: u16) -> Result<()> {
        self.order(&draft, level_of(level).map(Order::Level), || format!("no level {level}"))
    }
    fn heading(&mut self, draft: Resource<GestureDraft>, heading: Option<u16>) -> Result<()> {
        let is_known = heading.is_none_or(|heading| (1..=360).contains(&heading));
        self.order(&draft, is_known.then_some(Order::Heading(heading)), || "a heading goes from 1 to 360".into())
    }
    fn speed(&mut self, draft: Resource<GestureDraft>, speed: Option<u16>) -> Result<()> {
        let is_known = speed.is_none_or(|speed| (60..=1500).contains(&speed));
        self.order(&draft, is_known.then_some(Order::Speed(speed)), || "a speed goes from 60 to 1500 knots".into())
    }
    fn direct(&mut self, draft: Resource<GestureDraft>, point: String) -> Result<()> {
        let is_known = self.snapshot.chart.point(&point).is_some();
        self.order(&draft, is_known.then(|| Order::Direct(point.clone())), || format!("no point {}", short(point)))
    }
    fn exit_level(&mut self, draft: Resource<GestureDraft>, level: u16) -> Result<()> {
        self.order(&draft, level_of(level).map(Order::ExitLevel), || format!("no level {level}"))
    }
    fn note(&mut self, draft: Resource<GestureDraft>, text: String) -> Result<()> {
        self.order(&draft, Some(Order::Note(one_line(&text, MOST_LETTERS))), String::new)
    }
    fn give(&mut self, draft: Resource<GestureDraft>) -> Result<Result<(), String>> {
        if let Err(refusal) = self.asks_for(&Permission::Orders) {
            return Ok(Err(refusal));
        }
        let GestureDraft { gesture, problem } = self.drafts.get(&draft)?;
        if let Some(problem) = problem {
            return Ok(Err(problem.clone()));
        }
        if gesture.orders.is_empty() {
            return Ok(Err("it holds no order".into()));
        }
        if !self.snapshot.contacts.iter().any(|contact| contact.subject() == gesture.about) {
            return Ok(Err("no radar sees this flight".into()));
        }
        let gesture = gesture.clone();
        if !self.recent_gestures.has_room(MOST_GESTURES_A_SECOND) {
            return Ok(Err(format!("more than {MOST_GESTURES_A_SECOND} gestures in a second")));
        }
        self.gestures.push(gesture);
        Ok(Ok(()))
    }
    fn drop(&mut self, draft: Resource<GestureDraft>) -> Result<()> {
        self.drafts.delete(draft)?;
        Ok(())
    }
}

/// Without what would break the line, and cut.
fn one_line(text: &str, most_letters: usize) -> String {
    text.chars().map(|letter| if letter.is_control() { ' ' } else { letter }).take(most_letters).collect()
}

impl labels::Host for State {
    fn add_field(&mut self, id: String, name: String) -> Result<()> {
        let (id, name) = (short(id), one_line(&name, MOST_LABEL_LETTERS));
        match self.shown.label_fields.iter_mut().find(|field| field.id == id) {
            Some(field) => field.name = name,
            None => put(&mut self.shown.label_fields, LabelField { id, name, ..LabelField::default() }, MOST_LABEL_FIELDS, |field| &field.id),
        }
        Ok(())
    }
    fn set(&mut self, id: String, about: types::Subject, text: String, its: types::Tone) -> Result<()> {
        let Some(field) = self.shown.label_fields.iter_mut().find(|field| field.id == id) else { return Ok(()) };
        let about = subject_in(&about);
        if text.is_empty() {
            field.texts.remove(&about);
        } else if field.texts.len() < MOST_LABEL_TEXTS || field.texts.contains_key(&about) {
            field.texts.insert(about, (one_line(&text, MOST_LABEL_LETTERS), tone(its)));
        }
        Ok(())
    }
}

impl alerts::Host for State {
    fn raise(&mut self, id: String, title: String, text: String, about: Vec<types::Subject>) -> Result<Result<(), String>> {
        if let Err(refusal) = self.asks_for(&Permission::Alerts) {
            return Ok(Err(refusal));
        }
        if about.is_empty() {
            return Ok(Err("an alert is about somebody".into()));
        }
        let alert = Alert { id: short(id), title: one_line(&title, MOST_LETTERS), text: one_line(&text, MOST_LETTERS), about: about.iter().take(2).map(subject_in).collect() };
        put(&mut self.shown.alerts, alert, MOST_ALERTS, |alert| &alert.id);
        Ok(Ok(()))
    }
    fn clear(&mut self, id: String) -> Result<()> {
        self.shown.alerts.retain(|alert| alert.id != id);
        Ok(())
    }
    fn conflict_minima(&mut self, distance_nm: f64, height_ft: f64) -> Result<Result<(), String>> {
        if let Err(refusal) = self.asks_for(&Permission::Alerts) {
            return Ok(Err(refusal));
        }
        if !(distance_nm.is_finite() && height_ft.is_finite()) {
            return Ok(Err("these are no numbers".into()));
        }
        self.shown.conflict_minima = Some([distance_nm, height_ft]);
        Ok(Ok(()))
    }
}

impl commands::Host for State {
    fn add(&mut self, word: String, help: String) -> Result<Result<(), String>> {
        // the short ones are those of the program, and digits are values
        if !(3..=12).contains(&word.len()) || !word.bytes().all(|letter| letter.is_ascii_alphabetic()) {
            return Ok(Err("a word has 3 to 12 letters".into()));
        }
        put(&mut self.shown.commands, CommandWord { word: word.to_ascii_uppercase(), help: one_line(&help, MOST_LETTERS) }, MOST_COMMANDS, |command| &command.word);
        Ok(Ok(()))
    }
}

impl messages::Host for State {
    fn send(&mut self, topic: String, text: String) -> Result<Result<(), String>> {
        if text.len() > MOST_MESSAGE_BYTES {
            return Ok(Err("more than 64 KB".into()));
        }
        if !self.recent_letters.has_room(MOST_MESSAGES_A_SECOND) {
            return Ok(Err(format!("more than {MOST_MESSAGES_A_SECOND} messages in a second")));
        }
        self.letters.push(Letter { topic: format!("{}/{}", self.id, short(topic)), text });
        Ok(Ok(()))
    }
    fn listen(&mut self, topic: String) -> Result<()> {
        put(&mut self.shown.topics, short(topic), MOST_TOPICS, |topic| topic);
        Ok(())
    }
}

impl clock::Host for State {
    fn unix_s(&mut self) -> Result<f64> {
        Ok(std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs_f64())
    }
}

impl log::Host for State {
    fn write(&mut self, text: String) -> Result<()> {
        if self.log.len() == MOST_LOG_LINES {
            self.log.remove(0);
        }
        self.log.push(short(text));
        Ok(())
    }
    fn failed(&mut self, text: String) -> Result<()> {
        self.last_words = Some(short(text));
        Ok(())
    }
}

impl store::Host for State {
    fn get(&mut self, key: String) -> Result<Option<String>> {
        Ok(self.stored.get(&key).cloned())
    }
    fn set(&mut self, key: String, value: String) -> Result<Result<(), String>> {
        let others: usize = self.stored.iter().filter(|(other, _)| **other != key).map(|(key, value)| key.len() + value.len()).sum();
        if others + key.len() + value.len() > MOST_STORED_BYTES {
            return Ok(Err("more than 1 MB is stored".into()));
        }
        self.is_stored_changed |= self.stored.get(&key) != Some(&value);
        self.stored.insert(key, value);
        Ok(Ok(()))
    }
}

impl language::Host for State {
    fn current(&mut self) -> Result<String> {
        Ok(self.snapshot.language.clone())
    }
}

impl net::Host for State {
    fn send(&mut self, id: String, request: net::Request) -> Result<Result<(), String>> {
        let request = Request { method: request.method, url: request.url, headers: request.headers, body: request.body };
        if let Some(refusal) = network::refusal(&request, &self.hosts) {
            return Ok(Err(refusal));
        }
        if self.under_way.contains(&id) || self.answers.contains_key(&id) {
            return Ok(Err(format!("the answer to {id} is not taken yet")));
        }
        // answers that nobody takes hold as much memory as those that come
        if self.under_way.len() + self.answers.len() >= MOST_REQUESTS {
            return Ok(Err("too many requests at once".into()));
        }
        self.under_way.insert(id.clone());
        let (messages, run, hosts) = (self.messages.clone(), self.run, self.hosts.clone());
        std::thread::spawn(move || {
            let answer = network::send(request, &hosts);
            // the plugin may be gone
            let _ = messages.send(Message::Answer { run, id, answer });
        });
        Ok(Ok(()))
    }
    fn take_answer(&mut self, id: String) -> Result<Option<Result<net::Answer, String>>> {
        Ok(self.answers.remove(&id).map(|answer| answer.map(|answer| net::Answer { status: answer.status, body: answer.body })))
    }
}
