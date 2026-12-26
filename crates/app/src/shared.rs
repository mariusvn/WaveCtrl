//! Several controllers on one map (docs/TOGETHER.md): opening a session, joining one, the position one holds, and what the window shows of
//! the others. What a controller may do is decided in the crate `together`; here one asks, and shows the answer.

pub mod areas;
pub mod check_in;
pub mod coordination;
mod dialogs;
pub mod fields;
pub mod hosting;
pub mod messages;
pub mod on_map;
pub mod people;
pub mod positions;
pub mod several;
pub mod voice;

use crate::app::App;
use crate::session::{self, Session, Shared};
use hosting::Hosting;
use i18n::tr;
use picture::{Contact, Order, Subject};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use together::{Ask, Code, Guest, Introduction, Link, Problem, Refusal};
use ui::theme;

/// Kept from one evening to the next.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// As the others read it.
    name: String,
    /// The positions held last on each map, by the name of the map.
    positions: Vec<(String, Vec<String>)>,
    /// Says who one is after a cut, and after the program stopped badly. 0: not drawn yet.
    token: u64,
}

/// An order that a neighbour's flight did not get.
pub struct Held {
    pub subject: Subject,
    pub orders: Vec<Order>,
    /// Who has it.
    pub by: String,
    since: Instant,
}

/// The box that offers to ask, or to do it anyway, goes away by itself.
const HELD_SHOWN: Duration = Duration::from_secs(15);
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// Without the host for this long, there is no picture any more: one that is guessed looks alive.
pub const LOST_AFTER: Duration = Duration::from_secs(20);

struct Joining {
    guest: Arc<Guest>,
    mission_number: u64,
    /// Its chart and its mountains are being made ready.
    preparing: Option<Receiver<Session>>,
}

#[derive(Default)]
pub struct State {
    settings: Settings,
    dialog: Option<dialogs::Dialog>,
    hosting: Option<Hosting>,
    joining: Option<Joining>,
    /// The one that the window shows: what comes next in it.
    joined: Option<Joining>,
    failure: Option<Problem>,
    /// Of the command line.
    first_positions: Option<Vec<String>>,
    /// What was asked last, for when it is refused.
    asked: Option<(Subject, Vec<Order>)>,
    pub held: Option<Held>,
    pub messages: messages::State,
    pub areas: areas::State,
    pub check_in: Option<check_in::CheckInForm>,
    pub fields: fields::State,
    pub on_map: on_map::State,
    pub voice: voice::Voice,
    /// Positions one gave flights to, the last one first.
    given_to: Vec<String>,
    /// The scope was placed for this position.
    placed_for: Option<String>,
    /// The radio works on the frequencies of these positions.
    tuned_for: Vec<String>,
    /// Whether it does: the user may want their own choice.
    pub leaves_radio: bool,
    /// On which of one's positions a pilot was last heard.
    heard_on: Vec<(Subject, String)>,
    /// Refusals and answers that were read, by their second.
    read: Vec<(Subject, u64)>,
}

impl State {
    pub fn store(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("together", ron::to_string(&self.settings).unwrap_or_default());
    }

    pub fn restore(&mut self, storage: &dyn eframe::Storage) {
        self.settings = storage.get_string("together").and_then(|text| ron::from_str(&text).ok()).unwrap_or_default();
    }

    pub fn is_hosting(&self) -> bool {
        self.hosting.is_some()
    }

    /// A session is being joined or opened: its picture is not there yet.
    pub fn is_joining(&self) -> bool {
        self.joining.as_ref().is_some_and(|joining| joining.preparing.is_some() || joining.mission_number == 0) && self.failure.is_none()
    }

    /// The window closes: a session that one hosts is over for everybody, and one says goodbye to that of another.
    pub fn stop(&mut self) {
        const TOLD_WITHIN: Duration = Duration::from_millis(200);
        self.voice.stop();
        self.joining = None;
        let joined = self.joined.take();
        if let Some(joined) = &joined {
            joined.guest.say_goodbye();
        }
        let is_known = joined.is_some() || self.hosting.is_some();
        if let Some(hosting) = self.hosting.take() {
            let _ = hosting.close();
        }
        // the program ends at once after this, and its threads with it
        if is_known {
            std::thread::sleep(TOLD_WITHIN);
        }
    }

    fn token(&mut self) -> u64 {
        if self.settings.token == 0 {
            self.settings.token = together::random();
        }
        self.settings.token
    }
}

pub fn view(app: &App) -> Option<&Shared> {
    app.session.as_ref()?.shared.as_ref()
}

/// The host answers, or says why not: `follow` tells it.
pub fn ask(app: &App, ask: Ask) {
    if let Some(shared) = view(app) {
        shared.guest.ask(ask);
    }
}

/// What one works with here: which of one's positions a gesture is for.
pub fn desk(app: &App) -> Option<several::Desk<'_>> {
    let shared = view(app)?;
    (!shared.mine.is_empty()).then_some(several::Desk { room: &shared.room, airfields: &app.chart.airfields, mine: &shared.mine })
}

/// On which of one's positions the pilot of this flight was last heard.
fn heard_on<'a>(app: &'a App, subject: &Subject) -> Option<&'a str> {
    app.shared.heard_on.iter().find(|(known, _)| known == subject).map(|(_, code)| code.as_str())
}

/// The position that a free flight goes to if one assumes it now.
pub fn taker<'a>(app: &'a App, contact: &Contact) -> Option<&'a str> {
    desk(app)?.taker(contact, heard_on(app, &contact.subject()))
}

/// Orders of one gesture, in place of `Session::give_together`: what is refused can then be done anyway.
pub fn give(app: &mut App, subject: &Subject, mut orders: Vec<Order>) {
    let contact = app.session.as_ref().and_then(|session| session.contact(subject));
    if let Some(by) = contact.zip(desk(app)).and_then(|(contact, desk)| desk.taker_for(contact, &orders, heard_on(app, subject)).map(str::to_string)) {
        match orders.iter().position(|order| *order == Order::Assume) {
            Some(place) => orders[place] = Order::Hold { by },
            None => orders.insert(0, Order::Hold { by }),
        }
    }
    for order in &orders {
        if let Order::Offer { to } | Order::Transfer(to) = order {
            app.shared.given_to.retain(|known| known != to);
            app.shared.given_to.insert(0, to.clone());
        }
    }
    app.shared.asked = Some((subject.clone(), orders.clone()));
    if let Some(session) = &mut app.session {
        session.give_together(subject, orders);
    }
}

/// One would rather have the flight of a neighbour: they are told, and decide.
pub fn want(app: &mut App, subject: &Subject, holder: String) {
    let Some(session) = &app.session else { return };
    let name = crate::work::name_of(session, subject);
    app.status = Some((tr!("{position} is asked for {name}", position = view(app).map(|shared| shared.room.position_name(&holder).to_string()).unwrap_or_default(), name = name), false));
    ask(app, Ask::Say { to: together::To::Position(holder), about: Some((subject.clone(), name)), text: tr!("Send it to me").to_string() });
}

/// Although a neighbour has the flight.
pub fn give_anyway(app: &mut App, subject: Subject, orders: Vec<Order>) {
    app.shared.held = None;
    ask(app, Ask::Orders { subject, orders, anyway: true });
}

pub fn problem_text(problem: Problem) -> String {
    match problem {
        Problem::NoAnswer => tr!("Nobody answers there: the session is closed, or the port of its host is.").to_string(),
        Problem::NotWaveCtrl => tr!("Something else than WaveCtrl answers there.").to_string(),
        Problem::OtherVersion(version) if version > together::VERSION => tr!("The host has a newer WaveCtrl: update yours.").to_string(),
        Problem::OtherVersion(_) => tr!("The host has an older WaveCtrl: it must be updated.").to_string(),
        Problem::WrongKey => tr!("This code is that of a former session: ask for the new one.").to_string(),
        Problem::Removed => tr!("The host removed you from the session.").to_string(),
        Problem::Closed => tr!("The host closed the session.").to_string(),
    }
}

fn refusal_text(shared: &Shared, refusal: &Refusal) -> String {
    let name = |code: &str| shared.room.position_name(code).to_string();
    match refusal {
        Refusal::HeldBy(code) => tr!("It is with {position}", position = name(code)),
        Refusal::PositionTaken(person) => tr!("{person} holds this position already", person = person),
        Refusal::NobodyAnswers(code) => tr!("Nobody answers for {position}", position = name(code)),
        Refusal::NoPosition => tr!("You only watch: choose a position first").to_string(),
        Refusal::NotThereAnyMore => tr!("Too late: it changed meanwhile").to_string(),
        Refusal::NothingToUndo => tr!("You have nothing to take back").to_string(),
        Refusal::ChangedSince => tr!("Somebody went on from there: it cannot be taken back").to_string(),
        Refusal::HostOnly => tr!("Only the host can do that").to_string(),
    }
}

/// To whom a flight goes next, the best guess first: the next one of its plan, who keeps the area or the field where it flies, whom one gave
/// one's last flights to, then the others by name. Only those that somebody answers for, and never oneself.
pub fn next_positions(app: &App, contact: Option<&Contact>) -> Vec<String> {
    let Some(shared) = view(app) else { return Vec::new() };
    let room = &shared.room;
    let planned = contact.and_then(|contact| contact.plan.as_ref()).map(|plan| plan.next_sector.as_str()).filter(|code| !code.is_empty());
    let is_checked_out = contact.is_some_and(|contact| contact.work.handover.check_in.is_none());
    let came_from = contact.and_then(|contact| contact.work.handover.former_holder.as_deref()).filter(|_| is_checked_out);
    let there = contact.map(|contact| (contact.track.position, contact.track.altitude_ft));
    let of_area = there.and_then(|(place, altitude_ft)| room.areas.iter().find(|area| area.contains(place, altitude_ft))).map(|area| area.holder.as_str());
    let codes = planned.into_iter().chain(of_area).chain(came_from).chain(app.shared.given_to.iter().map(String::as_str)).chain(room.positions.iter().map(|position| position.code.as_str()));
    let mut next: Vec<String> = Vec::new();
    for code in codes {
        let answers = room.holder(code).is_some_and(|member| member.id != shared.you);
        let is_new = !next.iter().any(|known| known == code) && (room.holder(code).is_some() || planned == Some(code));
        if answers && is_new && !shared.is_mine(code) {
            next.push(code.to_string());
        }
    }
    next
}

/// One's own other positions, the likely one first: a flight goes there without asking anybody.
pub fn own_others(app: &App, contact: &Contact) -> Vec<String> {
    let Some(shared) = view(app) else { return Vec::new() };
    let is_held = contact.work.state == picture::ControlState::Assumed;
    let handover = &contact.work.handover;
    let mut others: Vec<String> = shared.mine.iter().filter(|code| is_held && Some(*code) != handover.holder.as_ref()).cloned().collect();
    let next = next_own(app, contact);
    others.sort_by_key(|code| (Some(code) != next.as_ref(), Some(code) != handover.former_holder.as_ref()));
    others
}

/// The one of them where it goes now, before any neighbour.
pub fn next_own(app: &App, contact: &Contact) -> Option<String> {
    desk(app)?.next_own(contact).map(str::to_string)
}

/// "Blackjack, marius".
pub fn who_text(shared: &Shared, code: &str) -> String {
    let name = shared.room.position_name(code);
    match shared.room.holder(code) {
        Some(member) if member.id == shared.you => tr!("{position}, you", position = name),
        Some(member) => format!("{name}, {}", member.name),
        None => name.to_string(),
    }
}

// ---------------- opening and joining ----------------

pub fn open_dialog(app: &mut App) {
    app.shared.failure = None;
    app.shared.dialog = Some(if app.shared.is_hosting() { dialogs::Dialog::Codes } else { dialogs::Dialog::Open(dialogs::OpenForm::new(app)) });
}

pub fn join_dialog(app: &mut App) {
    app.shared.failure = None;
    app.shared.dialog = Some(dialogs::Dialog::Join(dialogs::JoinForm::new(app)));
}

pub fn positions_dialog(app: &mut App) {
    if let Some(form) = dialogs::PositionForm::new(app) {
        app.shared.dialog = Some(dialogs::Dialog::Positions(form));
    }
}

/// The same dialog, with one position less: its flights are still to be dealt with.
fn close_dialog(app: &mut App, code: &str) {
    if let Some(form) = dialogs::PositionForm::new(app) {
        app.shared.dialog = Some(dialogs::Dialog::Positions(form.without(code)));
    }
}

/// Holds these positions and no other, the main one first, and finds them again the next time on this map.
fn work_as(app: &mut App, positions: Vec<String>, then: together::Then) {
    ask(app, Ask::Work { positions: positions.clone(), then });
    let map = app.chart.name.clone();
    app.shared.settings.positions.retain(|(known, _)| *known != map);
    app.shared.settings.positions.insert(0, (map, positions));
}

pub fn leave_dialog(app: &mut App) {
    if view(app).is_some() {
        app.shared.dialog = Some(dialogs::Dialog::Leave(dialogs::LeaveForm::default()));
    }
}

/// Shares what is open: the mission that was followed goes to the host, and this window joins it like the others.
pub fn host(app: &mut App, ctx: &egui::Context, name: &str, asks_router: bool) {
    let Some(session) = app.session.take() else { return };
    let folder = eframe::storage_dir(osm::program().name).filter(|_| !app.is_automated()).map(|folder| folder.join("shared"));
    let wishes = hosting::Wishes { name: name.to_string(), port: 0, keys: None, folder, asks_router };
    // a recording is only shared by the command line: it plays for everybody
    session.player.play(true);
    session.player.follow();
    let side = usize::from(session.side_is_red());
    let (repaint, source) = (ctx.clone(), crate::connect::source(app).filter(|_| session.is_live()));
    match Hosting::open(session, wishes, app.published_chart.clone(), app.procedures.clone(), source, move || repaint.request_repaint()) {
        Ok(hosting) => {
            let introduction = Introduction { addresses: vec![std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, hosting.host.port())], key: hosting.host.key(side), token: hosting.host.token, name: app.shared.settings.name.clone() };
            app.shared.hosting = Some(hosting);
            enter(app, ctx, introduction);
        }
        Err((session, error)) => {
            app.status = Some((tr!("The session could not be opened: {error}", error = error), true));
            app.session = Some(*session);
        }
    }
}

/// As the command line asks: `positions` are held at once, and nothing is asked.
pub fn join_as(app: &mut App, ctx: &egui::Context, code: Code, name: &str, positions: Vec<String>) {
    app.shared.settings.name = name.to_string();
    app.shared.first_positions = Some(positions);
    join(app, ctx, code);
}

/// "Shared, hosted by jules, 41 ms".
pub fn link_text(shared: &Shared, live: &crate::player::Live) -> (String, bool) {
    if let Some(LinkTrouble::Late(silence) | LinkTrouble::Lost(silence)) = trouble(shared) {
        return (tr!("No news of the host for {time}", time = crate::work::duration_text(silence.as_secs_f64())), true);
    }
    if let Some(silence_s) = live.silence_s {
        return (tr!("The simulator says nothing for {time}", time = crate::work::duration_text(silence_s as f64)), true);
    }
    let is_own = shared.room.member(shared.you).is_some_and(|member| member.is_host);
    let host = shared.room.members.iter().find(|member| member.is_host).map(|member| member.name.as_str());
    let delay_ms = shared.guest.delay().map_or(0, |delay| delay.as_millis());
    let text = match host {
        _ if is_own => tr!("Shared, you are the host").to_string(),
        Some(host) => tr!("Shared, hosted by {host}, {delay} ms", host = host, delay = delay_ms),
        None => tr!("Shared by a server, {delay} ms", delay = delay_ms),
    };
    (text, false)
}

pub fn join(app: &mut App, ctx: &egui::Context, code: Code) {
    let introduction = Introduction { addresses: code.addresses(), key: code.key, token: app.shared.token(), name: app.shared.settings.name.clone() };
    enter(app, ctx, introduction);
}

fn enter(app: &mut App, ctx: &egui::Context, introduction: Introduction) {
    let repaint = ctx.clone();
    app.shared.failure = None;
    app.shared.joining = Some(Joining { guest: Arc::new(Guest::join(introduction, move || repaint.request_repaint())), mission_number: 0, preparing: None });
}

/// One leaves: the host closes the session for everybody and goes on alone, a guest has nothing left.
pub fn leave(app: &mut App) {
    app.shared.voice.stop();
    (app.shared.joining, app.shared.joined) = (None, None);
    (app.shared.check_in, app.shared.held, app.shared.dialog) = (None, None, None);
    // the guest first: it says goodbye
    app.close_session();
    match app.shared.hosting.take().and_then(Hosting::close) {
        Some(session) => app.receive_mission(session),
        None => app.welcome.open(),
    }
}

// ---------------- at each frame ----------------

/// Takes what came since the last frame. Call it before the window is drawn.
pub fn follow(app: &mut App, ctx: &egui::Context) {
    // to close the window of the host takes the picture from everybody: one is asked first
    let has_guests = app.shared.hosting.as_ref().is_some_and(|hosting| hosting.host.guest_count() > 1);
    if has_guests && !app.is_automated() && ctx.input(|input| input.viewport().close_requested()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        leave_dialog(app);
    }
    follow_joining(app, ctx);
    let Some(shared) = view(app) else { return };
    let refusals = shared.guest.take_refusals();
    if let Some(refusal) = refusals.last() {
        let text = refusal_text(shared, refusal);
        let asked = app.shared.asked.take();
        if let (Refusal::HeldBy(by), Some((subject, orders))) = (refusal, asked) {
            app.shared.held = Some(Held { subject, orders, by: by.clone(), since: Instant::now() });
        }
        app.status = Some((text, true));
    }
    if app.shared.held.as_ref().is_some_and(|held| held.since.elapsed() > HELD_SHOWN) {
        app.shared.held = None;
    }
    // the seconds of what waits go on, and so does a voice
    ctx.request_repaint_after(Duration::from_millis(500));
    place_view(app);
    messages::follow(app);
    tune(app);
    voice::follow(app, ctx);
    hear_pilots(app);
}

/// What a guest brings to the window.
enum News {
    Ended(Problem),
    Mission(Session),
}

impl Joining {
    fn news(&mut self, ctx: &egui::Context) -> Option<News> {
        if let Link::Ended(problem) = self.guest.link() {
            return Some(News::Ended(problem));
        }
        if let Some(preparing) = &self.preparing {
            let session = preparing.try_recv().ok();
            match session {
                Some(_) => self.preparing = None,
                None => ctx.request_repaint_after(LOOK_EVERY),
            }
            return session.map(News::Mission);
        }
        let (number, mission) = self.guest.mission();
        if number != self.mission_number
            && let Some(mission) = mission
        {
            self.mission_number = number;
            let (sender, receiver) = channel();
            let (guest, ctx) = (self.guest.clone(), ctx.clone());
            std::thread::spawn(move || {
                let repaint = ctx.clone();
                // nobody may want it any more
                let _ = sender.send(session::of_guest(&mission, guest, move || repaint.request_repaint()));
                ctx.request_repaint();
            });
            self.preparing = Some(receiver);
        }
        if self.mission_number == 0 {
            ctx.request_repaint_after(LOOK_EVERY);
        }
        None
    }
}

fn follow_joining(app: &mut App, ctx: &egui::Context) {
    // the session one is in goes on until another one opened
    match app.shared.joining.as_mut().and_then(|joining| joining.news(ctx)) {
        Some(News::Ended(problem)) => {
            app.shared.joining = None;
            app.shared.failure = Some(problem);
        }
        Some(News::Mission(session)) => {
            app.shared.joined = app.shared.joining.take();
            app.receive_mission(session);
            opened(app, true);
        }
        None => {}
    }
    match app.shared.joined.as_mut().and_then(|joined| joined.news(ctx)) {
        Some(News::Ended(problem)) => {
            app.shared.joined = None;
            // whoever is in the session is told, and what was on the scope is not the sky any more
            app.status = Some((problem_text(problem), true));
            app.shared.voice.stop();
            app.close_session();
            app.shared.dialog = Some(dialogs::Dialog::Ended(problem));
        }
        Some(News::Mission(session)) => {
            app.receive_mission(session);
            opened(app, false);
        }
        None => {}
    }
}

/// The window changes for a session of several: the panels of the others open, those one needs less fold.
fn opened(app: &mut App, is_first: bool) {
    use crate::mode::{Mode, Panel};
    if !is_first {
        app.shared.placed_for = None;
        if view(app).is_some_and(|shared| shared.own().is_none()) {
            app.status = Some((tr!("The host began another mission: choose a position there").to_string(), false));
            positions_dialog(app);
        } else {
            app.status = Some((tr!("The host began another mission: you keep your position").to_string(), false));
        }
        return;
    }
    app.mode = Mode::Control;
    app.shared.placed_for = None;
    (app.shared.check_in, app.shared.held, app.shared.failure) = (None, None, None);
    app.shared.heard_on.clear();
    let panels = &mut app.arrangements[Mode::Control as usize];
    for panel in [Panel::Coordination, Panel::Controllers, Panel::Messages, Panel::Areas] {
        panels.show(panel as usize);
    }
    for panel in [Panel::Radars, Panel::Sectors] {
        panels.state_mut(panel as usize).collapsed = true;
    }
    app.shared.messages.begin(view(app).map(|shared| shared.room.next_number).unwrap_or_default());
    app.shared.voice.start(view(app).map(|shared| shared.guest.clone()));
    if let Some(positions) = app.shared.first_positions.take() {
        if !positions.is_empty() {
            ask(app, Ask::Work { positions, then: together::Then::KeepThem });
        }
        return;
    }
    // the codes stay in front for who opened it: they are what one needs first
    if app.shared.is_hosting() {
        app.shared.dialog = Some(dialogs::Dialog::Codes);
    } else {
        positions_dialog(app);
    }
}

/// The scope goes where the position one just took works: its field, its areas, else where the side is.
fn place_view(app: &mut App) {
    let Some(shared) = view(app) else { return };
    let Some(own) = shared.own().map(str::to_string) else { return };
    // to hold one more, or to put another one first, moves nothing under who works
    if app.shared.placed_for.as_ref().is_some_and(|code| shared.is_mine(code)) || app.view.rect.width() < 1.0 {
        return;
    }
    let room = &shared.room;
    let position = room.position(&own);
    let is_range = position.is_some_and(|position| position.kind == picture::PositionKind::Range);
    let corners: Vec<picture::Flat> = room.areas.iter().filter(|area| is_range && area.owner == own).flat_map(|area| area.limits.iter().copied()).collect();
    let field = position.and_then(|position| app.chart.airfields.iter().find(|airfield| airfield.name == position.airfield)).map(|airfield| airfield.position);
    let size = app.view.rect.size();
    if !corners.is_empty() {
        let low = corners.iter().fold([f64::MAX; 2], |low, corner| [low[0].min(corner[0]), low[1].min(corner[1])]);
        let high = corners.iter().fold([f64::MIN; 2], |high, corner| [high[0].max(corner[0]), high[1].max(corner[1])]);
        app.view.centre = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
        app.view.metres_per_point = ((high[0] - low[0]) / f64::from(size.x)).max((high[1] - low[1]) / f64::from(size.y)) * 1.05;
        app.is_view_placed = true;
    } else if let Some(field) = field {
        app.view.centre = field;
        app.is_view_placed = true;
    }
    app.shared.placed_for = Some(own);
}

/// The radio works on the frequencies of all the positions one holds, whichever comes first, the radio or the position.
fn tune(app: &mut App) {
    if !app.control.srs.is_connected() {
        app.shared.tuned_for.clear();
        return;
    }
    let Some(shared) = view(app) else { return };
    let frequencies: Vec<(String, String)> = shared.mine.iter().filter_map(|code| shared.room.position(code)).flat_map(|position| position.frequencies().map(|frequency| (frequency.to_string(), position.name.clone()))).collect();
    let wanted: Vec<String> = frequencies.iter().map(|(frequency, _)| frequency.clone()).collect();
    if app.shared.tuned_for == wanted {
        return;
    }
    if !app.shared.leaves_radio && !(frequencies.is_empty() && app.shared.tuned_for.is_empty()) {
        app.control.srs.work_on(&frequencies, &app.shared.tuned_for);
    }
    app.shared.tuned_for = wanted;
}

/// The pilot of a flight one holds spoke on the frequency of its position: everybody sees that they came.
fn hear_pilots(app: &mut App) {
    let Some(session) = &app.session else { return };
    let Some(shared) = &session.shared else { return };
    let mine = shared.mine.iter().filter_map(|code| shared.room.position(code));
    let speaking = mine.flat_map(|position| position.frequencies().map(move |frequency| (position, frequency)));
    let speaking: Vec<(Subject, String)> = speaking.filter_map(|(position, frequency)| Some((app.control.srs.speaking_on(frequency)?.clone(), position.code.clone()))).collect();
    for (subject, code) in speaking {
        let came = session.contact(&subject).is_some_and(|contact| contact.work.handover.holder.as_ref() == Some(&code) && !contact.work.handover.is_on_frequency);
        // once: until the host answers, it is asked at each word otherwise
        if came && app.shared.on_map.heard.as_ref() != Some(&subject) {
            shared.guest.ask(Ask::Orders { subject: subject.clone(), orders: vec![Order::HeardOnFrequency], anyway: false });
            app.shared.on_map.heard = Some(subject.clone());
        }
        app.shared.heard_on.retain(|(known, _)| *known != subject);
        app.shared.heard_on.push((subject, code));
    }
}

/// The dialogs, and what is laid over the scope. Call it after the panels.
pub fn show(app: &mut App, ctx: &egui::Context) {
    dialogs::show(app, ctx);
    check_in::show(app, ctx);
    fields::show(app, ctx);
}

/// What the window says of the link with the host, when there is something to say: no news for a while, then no picture at all.
pub enum LinkTrouble {
    Late(Duration),
    Lost(Duration),
}

pub fn trouble(shared: &Shared) -> Option<LinkTrouble> {
    const LATE: Duration = Duration::from_secs(4);
    let silence = shared.guest.silence();
    match silence {
        _ if silence > LOST_AFTER => Some(LinkTrouble::Lost(silence)),
        _ if silence > LATE => Some(LinkTrouble::Late(silence)),
        _ => None,
    }
}

/// What is laid over the top of the scope: the host is not heard, a neighbour has the flight. The labels stay clear of it.
pub fn notices(app: &mut App, ctx: &egui::Context, scope: egui::Rect) {
    use crate::control::draw::{self, ButtonKind};
    use egui::{Align2, Color32, Rect, Sense, Vec2, pos2};
    let Some(shared) = view(app) else { return };
    let strip = |width: f32, row: usize| Rect::from_min_size(pos2((scope.center().x - width / 2.0).round(), scope.top() + 10.0 + 40.0 * row as f32), Vec2::new(width, 32.0));
    let mut obstacles = Vec::new();
    let mut row = 0;
    let mut is_left = false;
    let show = |ctx: &egui::Context, id: &str, rect: Rect, fill: Color32, line: Color32, add: &mut dyn FnMut(&mut egui::Ui)| {
        egui::Area::new(egui::Id::new(id)).order(egui::Order::Foreground).fixed_pos(rect.min).fade_in(false).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::hover());
            ui.painter().rect(rect, 3.0, fill, egui::Stroke::new(1.0_f32, line), egui::StrokeKind::Inside);
            let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(12.0, 5.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            content.spacing_mut().item_spacing.x = 10.0;
            add(&mut content);
        });
    };
    if let Some(trouble) = trouble(shared) {
        let (title, text, silence, fill, line, color) = match trouble {
            LinkTrouble::Late(silence) => (tr!("No news of the host"), tr!("The traffic goes on by prediction. What you do now waits."), silence, Color32::from_rgb(0x3a, 0x30, 0x15), Color32::from_rgb(0x6a, 0x56, 0x20), Color32::from_rgb(0xff, 0xd8, 0x4a)),
            LinkTrouble::Lost(silence) => (tr!("No radar picture"), tr!("Trying again. Your position is kept for three minutes."), silence, Color32::from_rgb(0x4a, 0x15, 0x18), Color32::from_rgb(0x8a, 0x2a, 0x2e), Color32::WHITE),
        };
        let rect = strip(640.0_f32.min(scope.width() - 20.0), row);
        row += 1;
        let since = crate::work::duration_text(silence.as_secs_f64());
        show(ctx, "link-notice", rect, fill, line, &mut |ui| {
            let left = draw::put(ui, pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &format!("{title}, {since}"), theme::semibold(12.0), color, 240.0)).right() + 10.0;
            let button = Rect::from_min_max(pos2(rect.right() - 92.0, rect.top() + 5.0), pos2(rect.right() - 8.0, rect.bottom() - 5.0));
            draw::put(ui, pos2(left, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, text, draw::body(), color.gamma_multiply(0.8), button.left() - 8.0 - left));
            let mut end = ui.new_child(egui::UiBuilder::new().max_rect(button).layout(egui::Layout::right_to_left(egui::Align::Center)));
            is_left |= draw::button(&mut end, tr!("Leave"), ButtonKind::Plain, 84.0).clicked();
        });
        obstacles.push(rect);
    }
    let mut answer = None;
    if let Some(held) = &app.shared.held {
        let name = app.session.as_ref().map(|session| crate::work::name_of(session, &held.subject)).unwrap_or_default();
        let is_host = shared.room.member(shared.you).is_some_and(|member| member.is_host);
        let text = tr!("{flight} is with {who}", flight = name, who = who_text(shared, &held.by));
        // the order itself can be asked, and given all the same; taking the flight can only be asked, but by the host
        let request = held.orders.iter().find(|order| matches!(order, Order::Level(_) | Order::Heading(_) | Order::Speed(_) | Order::Direct(_))).cloned();
        let can_force = request.is_some() || is_host;
        let rect = strip(560.0_f32.min(scope.width() - 20.0), row);
        show(ctx, "held-notice", rect, Color32::from_rgb(0x1b, 0x1d, 0x21), draw::OUTLINE, &mut |ui| {
            let mut end = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 5.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
            end.spacing_mut().item_spacing.x = 4.0;
            if draw::button(&mut end, "×", ButtonKind::Plain, 26.0).clicked() {
                answer = Some(HeldAnswer::Close);
            }
            if can_force && draw::button(&mut end, tr!("Do It Anyway"), ButtonKind::Danger, 170.0).clicked() {
                answer = Some(HeldAnswer::Anyway);
            }
            if draw::button(&mut end, tr!("Ask"), ButtonKind::Primary, 90.0).clicked() {
                answer = Some(HeldAnswer::Ask(request.clone()));
            }
            let right = end.min_rect().left() - 10.0;
            draw::put(ui, pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &text, theme::semibold(12.0), theme::TEXT, right - rect.left() - 12.0));
        });
        obstacles.push(rect);
    }
    app.obstacles.extend(obstacles);
    if is_left {
        leave_dialog(app);
    }
    let Some(answer) = answer else { return };
    let Some(held) = app.shared.held.take() else { return };
    match answer {
        HeldAnswer::Close => {}
        HeldAnswer::Anyway => give_anyway(app, held.subject, held.orders),
        HeldAnswer::Ask(Some(order)) => give(app, &held.subject, vec![Order::RequestOf { by: String::new(), to: held.by, order: Box::new(order) }]),
        HeldAnswer::Ask(None) => want(app, &held.subject, held.by),
    }
    ctx.request_repaint();
}

enum HeldAnswer {
    Close,
    Anyway,
    /// For this order, or for the flight itself.
    Ask(Option<Order>),
}
