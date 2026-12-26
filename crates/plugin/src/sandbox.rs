//! The border between a plugin and the program: what it may call, and the limits of what it gives.

use crate::network::{self, Answer, Request};
use crate::runner::Message;
use crate::{Font, Host, MOST_COLUMNS, MOST_LETTERS, MOST_LOG_LINES, MOST_MEMORY_BYTES, MOST_PANELS, MOST_ROWS, MOST_SHAPES, MOST_STORED_BYTES, MOST_WIDGETS, Panel, Permission, Screen, Shape, Snapshot, TextSide, Tone, Widget};
use picture::geometry::METRES_PER_NM;
use picture::{Contact, RadarState};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use wasmtime::component::{Resource, ResourceTable};
use wasmtime::{Result, StoreLimits, StoreLimitsBuilder};

wasmtime::component::bindgen!({
    world: "plugin",
    path: "../wavectrl-plugin/wit",
    imports: { default: trappable },
    with: { "wavectrl:plugin/panels.panel": crate::Panel, "wavectrl:plugin/screens.screen": crate::sandbox::ScreenDraft },
});

use wavectrl::plugin::{chart, clock, language, log, network as net, panels, picture as seen, screens, store, types};

/// A screen that a plugin is drawing.
pub struct ScreenDraft {
    id: String,
    title: String,
    screen: Screen,
    font: Option<Font>,
    is_bold: bool,
}


/// Requests that a plugin may have under way.
const MOST_REQUESTS: usize = 4;
/// Panels it is filling: one that forgets to show them is stopped.
const MOST_DRAFTS: usize = 64;

/// What one run of a plugin holds.
pub struct State {
    pub limits: StoreLimits,
    pub snapshot: Arc<Snapshot>,
    pub panels: Vec<Panel>,
    pub log: Vec<String>,
    /// What it said when it panicked.
    pub last_words: Option<String>,
    pub stored: BTreeMap<String, String>,
    pub is_stored_changed: bool,
    pub answers: HashMap<String, Result<Answer, String>>,
    drafts: ResourceTable,
    hosts: Vec<Host>,
    under_way: HashSet<String>,
    /// Where the answers of the network come back, and the run they are for.
    messages: Sender<Message>,
    run: u32,
}

impl State {
    pub fn new(snapshot: Arc<Snapshot>, permissions: &[Permission], stored: BTreeMap<String, String>, messages: Sender<Message>, run: u32) -> State {
        let mut drafts = ResourceTable::new();
        drafts.set_max_capacity(MOST_DRAFTS);
        State {
            limits: StoreLimitsBuilder::new().memory_size(MOST_MEMORY_BYTES).trap_on_grow_failure(true).build(),
            snapshot,
            panels: Vec::new(),
            log: Vec::new(),
            last_words: None,
            stored,
            is_stored_changed: false,
            answers: HashMap::new(),
            drafts,
            hosts: permissions.iter().map(|Permission::Network(host)| host.clone()).collect(),
            under_way: HashSet::new(),
            messages,
            run,
        }
    }

    pub fn receive(&mut self, id: &str, answer: Result<Answer, String>) {
        self.under_way.remove(id);
        self.answers.insert(id.to_string(), answer);
    }

    fn contact(&self, about: &types::Subject) -> Option<&Contact> {
        let about = subject_in(about);
        self.snapshot.contacts.iter().find(|contact| contact.subject() == about)
    }

    /// In place of the one with the same id.
    fn put(&mut self, panel: Panel) {
        if let Some(shown) = self.panels.iter_mut().find(|shown| shown.id == panel.id) {
            *shown = panel;
        } else if self.panels.len() < MOST_PANELS {
            self.panels.push(panel);
        }
    }

    fn add(&mut self, draft: &Resource<Panel>, widget: Widget) -> Result<()> {
        let panel = self.drafts.get_mut(draft)?;
        if panel.widgets.len() < MOST_WIDGETS {
            panel.widgets.push(widget);
        }
        Ok(())
    }
}

/// Cut where it would fill the window.
pub fn short(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(MOST_LETTERS) {
        text.truncate(end);
    }
    text
}

fn place([east_m, north_m]: picture::Flat) -> types::Place {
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
        // farther, no flat map means anything, and the way back may never end
        let limit_m = 3000.0 * METRES_PER_NM;
        let within = |metres: f64| if metres.is_finite() { metres.clamp(-limit_m, limit_m) } else { 0.0 };
        let [latitude, longitude] = self.snapshot.chart.latitude_longitude([within(of.east_m), within(of.north_m)]);
        Ok((latitude, longitude))
    }
}

impl panels::Host for State {
    fn hide(&mut self, id: String) -> Result<()> {
        self.panels.retain(|panel| panel.id != id);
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
