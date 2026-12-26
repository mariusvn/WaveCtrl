//! Joining a mission that is being flown, by Tacview's real-time telemetry: the dialog, the servers it remembers, and what the window says
//! of the link. While the mission goes on Debrief stays closed: it would show the enemy that no radar sees (rule 1).

use crate::action::Action;
use crate::app::App;
use crate::control::draw;
use crate::player::{Ending, Live, Mission};
use crate::session::{self, Files, Session};
use crate::widgets;
use egui::{Align2, Color32, Key, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2};
use feed::live::{Batch, Client, DEFAULT_PORT, End, Problem, Step};
use i18n::tr;
use picture::Chart;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::icons::{self, icon};
use ui::theme;
use world::{Recording, Side};

const WIDTH: f32 = 460.0;
const LABEL_WIDTH: f32 = 120.0;
const FIELD_HEIGHT: f32 = 24.0;
const SERVERS_KEPT: usize = 8;
/// While a server is being joined.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// A folder that no system lets exist by accident: the mission is no file.
const MISSIONS: &str = "<live>";

/// A server that was joined. Its password is not kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Server {
    address: String,
    port: u16,
    is_red: bool,
    /// The one it gives itself.
    name: String,
}

pub struct State {
    is_open: bool,
    /// The first field takes the keyboard.
    is_new: bool,
    address: String,
    port: String,
    password: String,
    is_red: bool,
    /// The last one first.
    servers: Vec<Server>,
    attempt: Option<Attempt>,
    failure: Option<Failure>,
    /// A mission was being followed at the last frame.
    was_live: bool,
    /// Of the mission that was joined last. Never written anywhere: it has the password.
    source: Option<Source>,
}

impl Default for State {
    fn default() -> State {
        State {
            is_open: false,
            is_new: false,
            address: String::new(),
            port: DEFAULT_PORT.to_string(),
            password: String::new(),
            is_red: false,
            servers: Vec::new(),
            attempt: None,
            failure: None,
            was_live: false,
            source: None,
        }
    }
}

struct Attempt {
    server: Server,
    stage: Stage,
}

enum Stage {
    Joining(Client),
    /// Its first frame came: the radars are being made ready.
    Preparing(Receiver<Result<Session, String>>),
}

struct Failure {
    server: Server,
    line: usize,
    text: String,
}

/// The lines of the dialog, in order.
const LINE_REACHING: usize = 0;
const LINE_GREETING: usize = 1;
const LINE_WAITING: usize = 2;
const LINE_PREPARING: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Done,
    Current,
    ToCome,
    Failed,
}

enum Asked {
    Join,
    Cancel,
    OpenRecording,
}

/// Stands for a mission among the paths of recordings.
pub fn path_of(address: &str) -> PathBuf {
    Path::new(MISSIONS).join(address)
}

/// What such a path stands for is no file: it cannot be opened again.
pub fn is_mission(path: &Path) -> bool {
    path.parent() == Some(Path::new(MISSIONS))
}

/// Address and port, from what was typed: the address may hold both.
fn target_of(address: &str, port: &str) -> Option<(String, u16)> {
    let address = address.trim();
    // an IPv6 address has several colons, and its port goes in the other field
    let (host, port) = match address.split_once(':') {
        Some((host, port)) if !port.contains(':') => (host, port),
        _ => (address, port),
    };
    let port = port.trim().parse().ok().filter(|&port| port != 0)?;
    (!host.is_empty() && !host.contains(char::is_whitespace)).then(|| (host.to_string(), port))
}

impl State {
    pub fn store(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("servers", ron::to_string(&self.servers).unwrap_or_default());
    }

    pub fn restore(&mut self, storage: &dyn eframe::Storage) {
        self.servers = storage.get_string("servers").and_then(|text| ron::from_str(&text).ok()).unwrap_or_default();
    }

    fn remember(&mut self, server: Server) {
        self.servers.retain(|known| (&known.address, known.port) != (&server.address, server.port));
        self.servers.insert(0, server);
        self.servers.truncate(SERVERS_KEPT);
    }

    fn choose(&mut self, server: &Server) {
        (self.address, self.port, self.is_red) = (server.address.clone(), server.port.to_string(), server.is_red);
        self.password.clear();
        self.failure = None;
    }

    fn join(&mut self) {
        let Some((address, port)) = target_of(&self.address, &self.port) else { return };
        let client = Client::connect(&address, port, &self.password);
        self.failure = None;
        self.attempt = Some(Attempt { server: Server { address, port, is_red: self.is_red, name: String::new() }, stage: Stage::Joining(client) });
    }
}

/// Opens the dialog; while a mission is followed, it tells about it and leaves it.
pub fn open(app: &mut App) {
    (app.connect.is_open, app.connect.is_new) = (true, true);
    if app.connect.address.is_empty() && let Some(last) = app.connect.servers.first().cloned() {
        app.connect.choose(&last);
    }
}

/// Joins at once, as the command line asks: "10.0.0.2" or "10.0.0.2:42674".
pub fn join(app: &mut App, address: &str) {
    app.connect.is_open = true;
    app.connect.address = address.to_string();
    app.connect.join();
}

/// A server is being joined: its picture is not there yet.
pub fn is_joining(app: &App) -> bool {
    app.connect.attempt.is_some()
}

fn side_of(server: &Server) -> Side {
    if server.is_red { Side::Red } else { Side::Blue }
}

/// Too long for the interface's thread.
fn prepare(batch: Batch, client: Client, server: &Server, chart: &Chart, repaint: impl Fn() + Send + Sync + 'static) -> Result<Session, String> {
    let mut recording = Recording::default();
    recording.add(batch.piece);
    if recording.title.is_empty() {
        recording.title = if server.name.is_empty() { server.address.clone() } else { server.name.clone() };
    }
    let files = Files {
        path: path_of(&server.address),
        // never that of a recording, whose keys have no underscore, nor of another evening on this server
        key: format!("live_{}", ui::splash::unix_now()),
        recording: feed::Loaded { recording, ..feed::Loaded::default() },
        terrain: None,
        exercise: None,
    };
    let mut opened = session::build(files, chart, side_of(server))?;
    opened.read_plans();
    opened.mission = Some(Mission { client, newest_s: batch.newest_s, settled_s: batch.settled_s });
    Ok(Session::new(opened, 0.0, repaint))
}

/// Which line of the dialog a problem belongs to, and what to say.
fn told(problem: &Problem, server: &Server) -> (usize, String) {
    let (host, port) = (&server.address, server.port);
    match problem {
        Problem::UnknownHost => (LINE_REACHING, tr!("No computer is called {host}.", host = host)),
        Problem::NothingListens => {
            (LINE_REACHING, tr!("{host} is there, but nothing listens on port {port}: is real-time telemetry on in its Tacview options?", host = host, port = port))
        }
        Problem::NoAnswer => (LINE_REACHING, tr!("{host} does not answer: another address, a computer that is off, or a firewall.", host = host)),
        Problem::NotTacview => (LINE_GREETING, tr!("What listens there is not Tacview's real-time telemetry.").to_string()),
        Problem::OtherVersion(version) => (LINE_GREETING, tr!("This host speaks version {version} of the protocol, which WaveCtrl does not know.", version = version)),
        Problem::PasswordRefused => (LINE_WAITING, tr!("The host hung up: the password is probably wrong.").to_string()),
        Problem::PasswordNeeded => (LINE_WAITING, tr!("The host hung up: it probably wants a password.").to_string()),
        Problem::Cut => (LINE_GREETING, tr!("The host hung up at once.").to_string()),
    }
}

/// Where a mission comes from, for a host to find the next one there.
#[derive(Clone)]
pub struct Source {
    server: Server,
    password: String,
}

/// Follows what the server flies now. Waits as long as it takes: only for a thread of its own. None once `is_wanted` says so.
pub fn follow_again(source: &Source, chart: &Chart, is_wanted: impl Fn() -> bool) -> Option<Session> {
    const TRY_AGAIN: Duration = Duration::from_secs(3);
    while is_wanted() {
        let client = Client::connect(&source.server.address, source.server.port, &source.password);
        loop {
            match client.try_next() {
                Ok(batch) => match prepare(batch, client, &source.server, chart, || {}) {
                    Ok(session) => return Some(session),
                    Err(_) => break,
                },
                Err(TryRecvError::Empty) if is_wanted() => std::thread::sleep(LOOK_EVERY),
                Err(_) => break,
            }
        }
        std::thread::sleep(TRY_AGAIN);
    }
    None
}

/// The server that is followed now, if one is.
pub fn source(app: &App) -> Option<Source> {
    app.connect.source.clone()
}

/// Of a server named on the command line: "10.0.0.2" or "10.0.0.2:42674".
pub fn source_at(address: &str, password: &str, is_red: bool) -> Option<Source> {
    let (address, port) = target_of(address, &DEFAULT_PORT.to_string())?;
    Some(Source { server: Server { address, port, is_red, name: String::new() }, password: password.into() })
}

/// Takes what came of the server being joined.
fn follow_attempt(app: &mut App, ctx: &egui::Context) {
    let Some(Attempt { mut server, stage }) = app.connect.attempt.take() else { return };
    ctx.request_repaint_after(LOOK_EVERY);
    let failed = |server: Server, line: usize, text: String| Some(Failure { server, line, text });
    let stage = match stage {
        Stage::Joining(client) => {
            let status = client.status();
            server.name = status.host_name;
            match client.try_next() {
                Ok(batch) => {
                    let (sender, receiver) = channel();
                    let (joined, chart, ctx) = (server.clone(), app.published_chart.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let repaint = ctx.clone();
                        // nobody may want it any more: the client then hangs up
                        let _ = sender.send(prepare(batch, client, &joined, &chart, move || repaint.request_repaint()));
                        ctx.request_repaint();
                    });
                    Stage::Preparing(receiver)
                }
                Err(TryRecvError::Empty) => Stage::Joining(client),
                Err(TryRecvError::Disconnected) => {
                    let (line, text) = match client.status().step {
                        Step::Ended(End::Failed(problem)) => told(&problem, &server),
                        _ => (LINE_WAITING, tr!("The host has just begun another mission: connect again.").to_string()),
                    };
                    app.connect.failure = failed(server, line, text);
                    return;
                }
            }
        }
        Stage::Preparing(receiver) => match receiver.try_recv() {
            Ok(Ok(session)) => {
                app.connect.source = Some(Source { server: server.clone(), password: app.connect.password.clone() });
                app.connect.remember(server);
                app.connect.password.clear();
                app.connect.is_open = false;
                app.receive_mission(session);
                return;
            }
            Ok(Err(error)) => {
                app.connect.failure = failed(server, LINE_PREPARING, error);
                return;
            }
            Err(TryRecvError::Empty) => Stage::Preparing(receiver),
            Err(TryRecvError::Disconnected) => {
                app.connect.failure = failed(server, LINE_PREPARING, tr!("The mission could not be read.").to_string());
                return;
            }
        },
    };
    app.connect.attempt = Some(Attempt { server, stage });
}

/// Says once that the mission is over, and that Debrief opens.
fn announce_end(app: &mut App) {
    let is_live = app.session.as_ref().is_some_and(Session::is_live);
    let was_live = std::mem::replace(&mut app.connect.was_live, is_live);
    let Some(ending) = app.session.as_ref().filter(|_| was_live && !is_live).and_then(|session| session.moment.ending) else { return };
    let text = match ending {
        Ending::Left => tr!("Disconnected: what was received can be played again, and Debrief is open"),
        Ending::OtherMission => tr!("The host began another mission: connect again to follow it. Debrief of this one is open"),
    };
    app.status = Some((text.to_string(), false));
}

/// Call it at each frame, whether the dialog is open or not.
pub fn show(app: &mut App, ctx: &egui::Context) {
    follow_attempt(app, ctx);
    announce_end(app);
    if !app.connect.is_open {
        return;
    }
    if app.session.as_ref().is_some_and(Session::is_live) {
        return joined_dialog(app, ctx);
    }
    // Escape then closes the list, not the dialog
    let has_list = egui::Popup::is_any_open(ctx);
    let state = &mut app.connect;
    let (asked, x_clicked) = dialog::modal(ctx, "connect", WIDTH, DialogHeader::new(tr!("Connect to a Server")), |ui| {
        let is_entered = dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let is_entered = ui.add_enabled_ui(state.attempt.is_none(), |ui| form(state, ui)).inner;
            lines(state, ui);
            is_entered
        });
        let can_join = state.attempt.is_none() && target_of(&state.address, &state.port).is_some();
        let asked = footer(ui, can_join);
        asked.or((is_entered && can_join).then_some(Asked::Join))
    });
    let has_escaped = ctx.input(|input| input.key_pressed(Key::Escape)) && !has_list;
    match asked.or((x_clicked || has_escaped).then_some(Asked::Cancel)) {
        Some(Asked::Join) => app.connect.join(),
        Some(Asked::Cancel) => (app.connect.is_open, app.connect.attempt, app.connect.failure) = (false, None, None),
        Some(Asked::OpenRecording) => {
            (app.connect.is_open, app.connect.attempt) = (false, None);
            app.pending.push(Action::OpenRecording);
        }
        None => {}
    }
}

/// Writes the name of a field; returns its place.
pub fn field(ui: &mut Ui, name: &str) -> Rect {
    let (row, _) = draw::row(ui, FIELD_HEIGHT, Sense::hover());
    draw::put(ui, row.left_center(), Align2::LEFT_CENTER, draw::cut(ui, name, draw::body(), theme::WEAK, LABEL_WIDTH));
    row.with_min_x(row.left() + LABEL_WIDTH + 10.0)
}

/// Returns whether Enter was pressed in a field.
fn form(state: &mut State, ui: &mut Ui) -> bool {
    if !state.servers.is_empty() {
        known_servers(state, ui);
    }
    let is_new = std::mem::take(&mut state.is_new);
    let texts = [(tr!("Address"), &mut state.address, "10.0.0.2", false), (tr!("Port"), &mut state.port, "", false), (tr!("Password"), &mut state.password, tr!("None"), true)];
    let typed = texts.map(|(name, text, hint, is_secret)| {
        let place = field(ui, name);
        let editor = egui::TextEdit::singleline(text).id_salt(name).password(is_secret).hint_text(hint);
        ui.put(place, editor.margin(egui::Margin::symmetric(7, 4)).desired_width(place.width()))
    });
    if is_new {
        typed[0].request_focus();
    }
    let place = field(ui, tr!("Side"));
    let mut segments = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
    dialog::segmented_switch(&mut segments, &mut state.is_red, [tr!("Blue"), tr!("Red")]);
    typed.iter().any(egui::Response::lost_focus) && ui.input(|input| input.key_pressed(Key::Enter))
}

/// The servers joined before, to fill the form with.
fn known_servers(state: &mut State, ui: &mut Ui) {
    let name_of = |server: &Server| if server.name.is_empty() { server.address.clone() } else { server.name.clone() };
    let target = target_of(&state.address, &state.port);
    let is_current = |server: &Server| target.as_ref().is_some_and(|(address, port)| (address, *port) == (&server.address, server.port));
    let place = field(ui, tr!("Server"));
    let response = ui.interact(place, ui.id().with("servers"), Sense::click());
    let border = if response.has_focus() { theme::FOCUS } else if response.hovered() { theme::DISABLED } else { draw::FIELD_LINE };
    ui.painter().rect(place, 2.0, draw::FIELD, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let (shown, color) = state.servers.iter().find(|server| is_current(server)).map_or((tr!("Another one").to_string(), theme::WEAK), |server| (name_of(server), draw::VALUE));
    draw::put(ui, place.left_center() + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, draw::cut(ui, &shown, draw::body(), color, place.width() - 32.0));
    icons::paint(ui, icon!("chevron-down"), pos2(place.right() - 13.0, place.center().y), 12.0, theme::WEAK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, tr!("Server")));
    let mut chosen = None;
    draw::popup(&response).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for server in &state.servers {
            let note = format!("{}:{}", server.address, server.port);
            if draw::menu_row(ui, place.width(), &name_of(server), &note, is_current(server)) {
                chosen = Some(server.clone());
            }
        }
    });
    if let Some(server) = chosen {
        state.choose(&server);
    }
}

/// How far the connection is, or where it stopped.
fn lines(state: &State, ui: &mut Ui) {
    let (server, reached, failure) = match (&state.attempt, &state.failure) {
        (Some(Attempt { server, stage: Stage::Preparing(_) }), _) => (server, LINE_PREPARING, None),
        (Some(Attempt { server, stage: Stage::Joining(client) }), _) => {
            let reached = match client.status().step {
                Step::Reaching => LINE_REACHING,
                Step::Greeting => LINE_GREETING,
                _ => LINE_WAITING,
            };
            (server, reached, None)
        }
        (None, Some(failure)) => (&failure.server, failure.line, Some(&failure.text)),
        (None, None) => {
            dialog::hint(ui, tr!("The computer that flies the mission, or its server, with Tacview installed and its real-time telemetry on."));
            return;
        }
    };
    let address = format!("{}:{}", server.address, server.port);
    let names = [tr!("Reaching the computer"), tr!("Greeting Tacview"), tr!("First frame of the mission"), tr!("Radars of your side")];
    let notes = [address.as_str(), server.name.as_str(), "", ""];
    egui::Frame::new().fill(ROWS_FILL).stroke(Stroke::new(1.0_f32, theme::BORDER)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (line, (name, note)) in names.into_iter().zip(notes).enumerate() {
            let mark = match line.cmp(&reached) {
                std::cmp::Ordering::Less => Mark::Done,
                std::cmp::Ordering::Equal if failure.is_some() => Mark::Failed,
                std::cmp::Ordering::Equal => Mark::Current,
                std::cmp::Ordering::Greater => Mark::ToCome,
            };
            step_line(ui, mark, name, note);
        }
    });
    if let Some(text) = failure {
        ui.label(RichText::new(text).color(dialog::ICON_RED));
    }
}

const ROWS_FILL: Color32 = Color32::from_rgb(0x1a, 0x1c, 0x20);

fn step_line(ui: &mut Ui, mark: Mark, name: &str, note: &str) {
    let (row, _) = draw::row(ui, FIELD_HEIGHT, Sense::hover());
    let sign = pos2(row.left() + 15.0, row.center().y);
    match mark {
        Mark::Done => icons::paint(ui, icon!("check"), sign, 13.0, widgets::GOOD),
        Mark::Current => egui::Spinner::new().color(theme::ACCENT).paint_at(ui, Rect::from_center_size(sign, Vec2::splat(14.0))),
        Mark::ToCome => {
            ui.painter().circle_filled(sign, 2.0, theme::DISABLED);
        }
        Mark::Failed => icons::paint(ui, icon!("error"), sign, 14.0, dialog::ICON_RED),
    }
    let color = if mark == Mark::ToCome { theme::DISABLED } else { theme::TEXT };
    let note = draw::put(ui, pos2(row.right() - 8.0, row.center().y), Align2::RIGHT_CENTER, draw::cut(ui, note, draw::body(), theme::WEAK, row.width() / 2.0));
    let left = row.left() + 30.0;
    draw::put(ui, pos2(left, row.center().y), Align2::LEFT_CENTER, draw::cut(ui, name, draw::body(), color, note.left() - left - 8.0));
}

fn footer(ui: &mut Ui, can_join: bool) -> Option<Asked> {
    dialog::footer(ui, |ui| {
        let mut asked = None;
        if dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked() {
            asked = Some(Asked::Cancel);
        }
        if dialog::button(ui, tr!("Connect"), ButtonKind::Primary, can_join).clicked() {
            asked = Some(Asked::Join);
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if dialog::button(ui, tr!("Open a Recording…"), ButtonKind::Plain, true).clicked() {
                asked = Some(Asked::OpenRecording);
            }
        });
        asked
    })
}

/// The same dialog once a mission is followed: what of, and the way out.
fn joined_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(session) = &app.session else { return };
    let host = host_text(session);
    let (link, is_problem) = live_text(session).unwrap_or_default();
    let ((is_closed, is_left), x_clicked) = dialog::modal(ctx, "connected", WIDTH, DialogHeader::new(tr!("Connected to a Server")), |ui| {
        dialog::body(ui, |ui| {
            let side = if session.player.side == Side::Red { tr!("Red") } else { tr!("Blue") };
            let link_color = if is_problem { theme::WARN } else { theme::TEXT };
            for (name, value, color) in [(tr!("Server"), host.as_str(), theme::TEXT), (tr!("Side"), side, theme::TEXT), (tr!("Link"), link.as_str(), link_color)] {
                widgets::pair(ui, 92.0, name, value, color);
            }
            dialog::hint(ui, tr!("Once disconnected, what was received can be played again, and Debrief shows it all, the other side included."));
        });
        dialog::footer(ui, |ui| {
            let is_closed = dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked();
            (is_closed, dialog::button(ui, tr!("Disconnect"), ButtonKind::Danger, true).clicked())
        })
    });
    if is_left {
        session.player.leave();
    }
    if is_closed || is_left || x_clicked || ctx.input(|input| input.key_pressed(Key::Escape)) {
        app.connect.is_open = false;
    }
}

/// "Caucasus training (10.0.0.2)".
fn host_text(session: &Session) -> String {
    let address = session.path.file_name().unwrap_or_default().to_string_lossy();
    match session.moment.live.as_ref().map(|live| live.status.host_name.as_str()) {
        Some(name) if !name.is_empty() && name != address => format!("{name} ({address})"),
        _ => address.into_owned(),
    }
}

/// For the status bar: how late the picture is and what it follows, and whether it is a problem. None for a recording.
pub fn live_text(session: &Session) -> Option<(String, bool)> {
    let live = session.moment.live.as_ref()?;
    if let Some(shared) = &session.shared {
        return Some(crate::shared::link_text(shared, live));
    }
    let host = session.path.file_name().unwrap_or_default().to_string_lossy();
    Some(match (&live.status.step, live.silence_s) {
        (Step::Lost { attempt, .. }, _) => (tr!("Connection to {host} lost, trying again ({attempt})", host = host, attempt = attempt), true),
        (_, Some(silence_s)) => (tr!("No news of {host} for {time}", host = host, time = crate::work::duration_text(silence_s as f64)), true),
        _ if live.is_following => (tr!("Live, {seconds} s behind, host {host}", seconds = i18n::format_decimal(live.behind_s, 1), host = host), false),
        _ => (tr!("{time} before the present, host {host}", time = crate::work::duration_text(live.behind_s), host = host), false),
    })
}

/// "● Live", with its right end at `right`: lit while the present is followed; a click comes back to it. Returns its place, and whether it
/// was clicked.
pub fn live_button(ui: &mut Ui, right: Pos2, live: &Live) -> (Rect, bool) {
    let color = match &live.status.step {
        Step::Lost { .. } => theme::WARN,
        _ if live.silence_s.is_some() => theme::WARN,
        _ if live.is_following => widgets::GOOD,
        _ => theme::WEAK,
    };
    let name = draw::cut(ui, tr!("Live"), theme::semibold(11.0), color, 60.0);
    let size = Vec2::new((name.size().x + 24.0).ceil(), 20.0);
    let rect = Rect::from_min_size(pos2((right.x - size.x).round(), (right.y - size.y / 2.0).round()), size);
    let response = ui.interact(rect, ui.id().with("live"), Sense::click());
    if response.hovered() && !live.is_following {
        ui.painter().rect_filled(rect, 3.0, theme::HOVER);
    }
    let border = if response.has_focus() { theme::FOCUS } else { theme::HOVER_BORDER };
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(rect.left() + 9.0, rect.center().y), 3.0, color);
    draw::put(ui, pos2(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, name);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, live.is_following, tr!("Live")));
    let is_clicked = response.clicked();
    if !live.is_following {
        response.on_hover_text(tr!("Back to the present"));
    }
    (rect, is_clicked)
}

/// In place of Debrief while a mission goes on.
pub fn closed_debrief(app: &App, ui: &mut Ui) {
    const TEXT_WIDTH: f32 = 420.0;
    let room = ui.available_rect_before_wrap();
    let place = Rect::from_center_size(room.center(), Vec2::new(TEXT_WIDTH.min(room.width()), 130.0));
    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::top_down(egui::Align::Center)));
    content.spacing_mut().item_spacing.y = 8.0;
    content.label(RichText::new(tr!("Debrief opens when the mission is over")).font(theme::semibold(15.0)).color(dialog::TITLE));
    dialog::hint(&mut content, tr!("It shows everything, the aircraft that no radar sees included. As long as others fly, a controller sees what the radars see."));
    content.add_space(4.0);
    let is_shared = crate::shared::view(app).is_some();
    if !is_shared
        && dialog::button(&mut content, tr!("Disconnect and Debrief"), ButtonKind::Plain, true).clicked()
        && let Some(session) = &app.session
    {
        session.player.leave();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(address: &str, port: u16) -> Server {
        Server { address: address.into(), port, is_red: false, name: String::new() }
    }

    #[test]
    fn an_address_may_hold_its_port() {
        let target = |address: &str, port: &str| target_of(address, port);
        assert_eq!(target(" 10.0.0.2 ", "42674"), Some(("10.0.0.2".into(), 42674)));
        assert_eq!(target("dcs.example.org:5200", "42674"), Some(("dcs.example.org".into(), 5200)));
        assert_eq!(target("::1", "42674"), Some(("::1".into(), 42674)));
        for (address, port) in [("", "42674"), ("10.0.0.2", ""), ("10.0.0.2", "0"), ("10.0.0.2", "70000"), ("10.0.0.2:x", "42674"), ("my server", "42674")] {
            assert_eq!(target(address, port), None, "{address} {port}");
        }
    }

    #[test]
    fn servers_are_remembered_once_without_their_password() {
        let mut state = State { password: "secret".into(), ..State::default() };
        for index in 0..10 {
            state.remember(server(&format!("10.0.0.{index}"), 42674));
        }
        state.remember(Server { is_red: true, ..server("10.0.0.7", 42674) });
        assert_eq!((state.servers.len(), state.servers[0].address.as_str(), state.servers[0].is_red), (SERVERS_KEPT, "10.0.0.7", true));
        assert_eq!(state.servers.iter().filter(|known| known.address == "10.0.0.7").count(), 1);
        assert!(!ron::to_string(&state.servers).unwrap().contains("secret"));
        let last = state.servers[0].clone();
        state.choose(&last);
        assert!(state.password.is_empty() && state.is_red);
    }

    #[test]
    fn a_mission_is_no_file() {
        assert!(is_mission(&path_of("10.0.0.2")) && !is_mission(Path::new("samples/senaki.acmi")) && !is_mission(&crate::practice::path()));
    }

    /// From the client to the session, as the dialog does it: what the window receives, and what it does not.
    #[test]
    fn a_mission_is_joined_as_a_session() {
        use crate::player::tests::{host_at, until};
        let host = host_at(30.0);
        let client = Client::connect("127.0.0.1", host.address.port(), "");
        let batch = until("the first batch", || client.try_next().ok());
        let chart = ron::from_str::<Chart>(include_str!("../data/georgia.ron")).unwrap().from_nautical();
        let joined = Server { is_red: true, ..server("127.0.0.1", host.address.port()) };
        let mut session = prepare(batch, client, &joined, &chart, || {}).unwrap();
        assert!(session.is_live() && session.title == "Senaki, morning traffic" && is_mission(&session.path));
        assert_eq!(session.player.side, Side::Red);
        assert!(session.player.world.recording.objects.is_empty() && session.player.world.stations.is_empty());
        host.play_until(60.0);
        until("the session goes on", || {
            session.update();
            (session.duration_s > 25.0).then_some(())
        });
        let (text, is_problem) = live_text(&session).unwrap();
        assert!(text.contains("127.0.0.1") && !is_problem, "{text}");
        session.player.leave();
        until("the mission is left", || {
            session.update();
            (!session.is_live()).then_some(())
        });
        assert!(!session.player.world.recording.objects.is_empty() && live_text(&session).is_none());
    }
}
