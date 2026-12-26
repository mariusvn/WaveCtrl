//! The plugins of the user in the window: which ones there are, what they are told, and what they show. They run in the crate `plugin`,
//! each on a thread of its own: nothing here waits for them.

mod draw_panel;
pub mod on_scope;

use crate::app::App;
use crate::control::alerts::OfPlugins;
use crate::preferences::section;
use egui::{Align, Layout, RichText, Ui};
use i18n::tr;
use picture::conflict::Minima;
use picture::{Order, Subject};
use plugin::{CommandWord, Event, Fault, Panel, Permission, Plugin, Pointer, Post, Refusal, Snapshot, Status, Tone};
use scope::label::{FieldColor, FieldKind, PluginField, PluginTexts};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::icons::icon;
use ui::theme;

/// Panels that plugins may dock at once: `mode::Panel` is a fixed list.
pub const SLOTS: usize = 4;
/// Plugins hear of the picture this often, whatever the speed of the recording.
const BETWEEN_PICTURES: Duration = Duration::from_secs(1);
/// A longer step of the recording is a jump.
const JUMP_S: f64 = 60.0;

/// What `Preferences` keeps of a plugin that is on: another file of that name, or one that asks for more, is off until the user accepts it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PluginChoice {
    /// "closest_pairs.wasm".
    pub file: String,
    pub permissions: Vec<String>,
}

struct Installed {
    file: String,
    plugin: Plugin,
    /// Of the command line: its author is writing it. It is on, whatever it asks, and read again each time its file changes.
    is_being_written: bool,
    modified: Option<SystemTime>,
    /// It was turned on, or is about to be.
    is_on: bool,
    /// It was turned on by itself, or the user decided: from then on, only the user turns it on or off.
    is_settled: bool,
}

impl Installed {
    fn name(&self) -> String {
        self.plugin.read(|published| published.about.as_ref().map(|about| about.name.clone())).unwrap_or_else(|| self.file.clone())
    }
}

#[derive(Default)]
pub struct State {
    pub is_open: bool,
    installed: Vec<Installed>,
    /// None: nothing of the user's may be read or written.
    folder: Option<PathBuf>,
    /// Why the last file was not added.
    problem: Option<String>,
    /// What they were told last.
    told_session: Option<String>,
    told_selection: Option<Subject>,
    told_time_s: f64,
    /// Orders given or taken back until then: `Session::change_number`.
    told_change: u64,
    told_at: Option<Instant>,
    looked_at: Option<Instant>,
    /// The one in the hand of the user, by the index of its plugin, and where the mouse was.
    told_tool: Option<(usize, String)>,
    told_pointer: Option<Pointer>,
    /// What the rest of the window takes from them together, gathered again when one of these numbers changes: of what each shows, of the
    /// picture, of the orders.
    gathered: Vec<u64>,
    pub alerts: OfPlugins,
    /// Of the command line; `words_of`: the plugin of each.
    pub words: Vec<CommandWord>,
    words_of: Vec<usize>,
    /// Those that the label editor offers.
    pub label_fields: Vec<FieldKind>,
    label_texts: Arc<PluginTexts>,
    minima: Minima,
    post: Post,
    /// Those that plugins may dock now, in the order of the slots.
    slots: Vec<Slot>,
    pub(self) drawing: draw_panel::State,
}

struct Slot {
    installed: usize,
    panel: Arc<Panel>,
    title: &'static str,
}

/// Casing wants titles that live as long as the program. A plugin that changes its own without end gets a plain one.
fn title_for_ever(title: &str) -> &'static str {
    static KNOWN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = known.get(title) {
        return known;
    }
    if known.len() > 200 {
        return tr!("Plugin");
    }
    let kept: &'static str = Box::leak(title.to_string().into_boxed_str());
    known.insert(kept);
    kept
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok()
}

/// Those of the folder of the user, then those of the command line.
pub fn load(app: &mut App, ctx: &egui::Context, folder: Option<PathBuf>, being_written: Vec<PathBuf>) {
    app.plugins.folder = folder;
    let mut files: Vec<PathBuf> = app.plugins.folder.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten().map(|file| file.path()).collect();
    files.retain(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("wasm")));
    files.sort();
    files.into_iter().for_each(|path| open(app, ctx, path, false));
    being_written.into_iter().for_each(|path| open(app, ctx, path, true));
}

fn open(app: &mut App, ctx: &egui::Context, path: PathBuf, is_being_written: bool) {
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // its settings go beside it, under its name: two plugins cannot read each other's
    let store = app.plugins.folder.as_ref().map(|folder| folder.join("settings").join(&file).with_extension("json"));
    let ctx = ctx.clone();
    let plugin = Plugin::open(&path, store, move || ctx.request_repaint());
    app.plugins.installed.retain(|installed| installed.file != file);
    // tools are known by the index of their plugin
    if matches!(app.work.tool, crate::work::Tool::OfPlugin(..)) {
        app.work.set_tool(crate::work::Tool::Select);
    }
    app.plugins.told_tool = None;
    app.plugins.gathered.clear();
    app.plugins.post.forget_listeners();
    app.plugins.installed.push(Installed { file, modified: modified(&path), plugin, is_being_written, is_on: false, is_settled: false });
}

fn permission_words(permissions: &[Permission]) -> Vec<String> {
    permissions.iter().map(Permission::word).collect()
}

impl State {
    pub fn title(&self, slot: usize) -> &'static str {
        self.slots.get(slot).map_or(tr!("Plugin"), |slot| slot.title)
    }

    pub fn name(&self, plugin: usize) -> String {
        self.installed.get(plugin).map_or_else(String::new, Installed::name)
    }

    pub fn has(&self, slot: usize) -> bool {
        slot < self.slots.len()
    }
}

/// Once a frame: turns on those that the user chose, tells them what changed, takes the panels they show.
pub fn follow(app: &mut App) {
    if app.plugins.installed.is_empty() {
        return;
    }
    let now = Instant::now();
    let is_time_to_look = app.plugins.looked_at.is_none_or(|looked_at| now - looked_at > BETWEEN_PICTURES);
    if is_time_to_look {
        app.plugins.looked_at = Some(now);
    }
    for installed in &mut app.plugins.installed {
        if installed.is_being_written && is_time_to_look {
            let modified = modified(&installed.plugin.path);
            if modified.is_some() && modified != installed.modified {
                installed.modified = modified;
                installed.plugin.reload();
            }
        }
        if !installed.is_settled {
            let accepted = app.preferences.plugins.iter().find(|choice| choice.file == installed.file);
            let is_chosen = installed.plugin.read(|published| {
                let is_accepted = |choice: &crate::plugins::PluginChoice| published.about.as_ref().is_some_and(|about| permission_words(&about.permissions).iter().all(|word| choice.permissions.contains(word)));
                published.status == Status::Off && (installed.is_being_written || accepted.is_some_and(is_accepted))
            });
            if is_chosen {
                (installed.is_on, installed.is_settled) = (true, true);
                installed.plugin.turn(true);
                // whoever comes late hears of what is open
                app.plugins.told_session = None;
                app.plugins.told_at = None;
            }
        }
    }
    tell(app, now);
    on_scope::follow_tool(app);
    take_panels(app);
    give_orders(app);
    gather(app);
    let State { post, installed, .. } = &mut app.plugins;
    post.carry(&installed.iter().map(|installed| &installed.plugin).collect::<Vec<_>>());
}

/// Those that plugins gave since the last frame, as if by the hand of the user.
fn give_orders(app: &mut App) {
    for index in 0..app.plugins.installed.len() {
        for gesture in app.plugins.installed[index].plugin.take_gestures() {
            // it may be lost since the plugin saw it
            if app.session.as_ref().is_some_and(|session| session.contact(&gesture.about).is_some()) {
                crate::work::give_as(app, &gesture.about, gesture.orders, Some(index));
            }
        }
    }
}

/// Their alerts, their words, their fields of labels and the minima they want.
fn gather(app: &mut App) {
    let App { plugins: state, session, traffic, .. } = app;
    let of_session = session.as_ref().map_or([0, 0], |session| [session.moment.number, session.change_number]);
    let numbers = || state.installed.iter().map(|installed| installed.plugin.read(|published| published.revision)).chain(of_session);
    if !numbers().eq(state.gathered.iter().copied()) {
        let numbers: Vec<u64> = numbers().collect();
        (state.words, state.words_of, state.label_fields, state.minima) = Default::default();
        state.alerts.raised.clear();
        let mut texts = PluginTexts::new();
        for (index, installed) in state.installed.iter().enumerate() {
            installed.plugin.read(|published| {
                let (Some(about), shown) = (&published.about, &published.shown) else { return };
                state.alerts.raised.extend(shown.alerts.iter().map(|alert| (about.name.clone(), alert.clone())));
                // the first to take a word keeps it
                for command in shown.commands.iter().filter(|command| !state.words.iter().any(|other| other.word == command.word)).cloned().collect::<Vec<_>>() {
                    state.words.push(command);
                    state.words_of.push(index);
                }
                if let Some([distance_nm, height_ft]) = shown.conflict_minima {
                    state.minima = state.minima.tightened(distance_nm, height_ft);
                }
                for field in &shown.label_fields {
                    let its = PluginField::new(&format!("{}/{}", about.id, field.id), Some(&field.name));
                    state.label_fields.push(FieldKind::OfPlugin(its));
                    let by_track = |(subject, (text, tone)): (&Subject, &(String, Tone))| Some((session.as_ref()?.contact(subject)?.track.number, (text.clone(), field_color(*tone))));
                    texts.insert(its, field.texts.iter().filter_map(by_track).collect());
                }
            });
        }
        state.alerts.revision += 1;
        state.label_texts = Arc::new(texts);
        state.gathered = numbers;
    }
    // another recording may have come meanwhile
    traffic.plugin_texts = state.label_texts.clone();
    if let Some(session) = session {
        session.use_minima(state.minima);
    }
}

/// Labels have no other: the colour of the state says who works on the flight.
fn field_color(tone: Tone) -> FieldColor {
    match tone {
        Tone::Caution => FieldColor::Yellow,
        Tone::Alert => FieldColor::Red,
        Tone::Accent => FieldColor::Pink,
        Tone::Normal | Tone::Weak | Tone::Good => FieldColor::OfState,
    }
}

/// To those that run, but for the one that gave them.
pub fn tell_orders(app: &App, about: &Subject, orders: Vec<Order>, author: Option<usize>) {
    let listeners: Vec<&Installed> = app.plugins.installed.iter().enumerate().filter(|(index, installed)| installed.is_on && Some(*index) != author).map(|(_, installed)| installed).collect();
    if listeners.is_empty() {
        return;
    }
    let snapshot = Arc::new(snapshot(app));
    for order in orders {
        listeners.iter().for_each(|installed| installed.plugin.tell(Event::OrderGiven { about: about.clone(), order: order.clone() }, snapshot.clone()));
    }
}

/// One of `State::words` was typed.
pub fn command(app: &App, index: usize, about: Option<Subject>, rest: String) {
    let state = &app.plugins;
    if let (Some(command), Some(&plugin)) = (state.words.get(index), state.words_of.get(index)) {
        state.installed[plugin].plugin.tell(Event::Command { word: command.word.clone(), about, rest }, Arc::new(snapshot(app)));
    }
}

/// Changes since the last time, for those that run.
fn tell(app: &mut App, now: Instant) {
    let session = app.session.as_ref().map(|session| session.key.clone());
    let time_s = app.session.as_ref().map_or(0.0, |session| session.time_s());
    let state = &app.plugins;
    let mut events = Vec::new();
    if session != state.told_session {
        if state.told_session.is_some() {
            events.push(Event::SessionClosed);
        }
        if session.is_some() {
            events.push(Event::SessionOpened);
        }
    } else if session.is_some() && !(state.told_time_s..=state.told_time_s + JUMP_S).contains(&time_s) {
        events.push(Event::Jumped);
    }
    if app.selected != state.told_selection {
        events.push(Event::Selected(app.selected.clone()));
    }
    let is_time = state.told_at.is_none_or(|told_at| now - told_at >= BETWEEN_PICTURES);
    // an order changes what one sees, even while the time stands still
    let change = app.session.as_ref().map_or(0, |session| session.change_number);
    let has_moved = session.is_some() && (change != state.told_change || is_time && (time_s != state.told_time_s || state.told_at.is_none()));
    if events.is_empty() && !has_moved {
        return;
    }
    let snapshot = Arc::new(snapshot(app));
    let state = &mut app.plugins;
    for installed in state.installed.iter().filter(|installed| installed.is_on) {
        events.iter().for_each(|event| installed.plugin.tell(event.clone(), snapshot.clone()));
        if has_moved || !events.is_empty() && session.is_some() {
            installed.plugin.see(snapshot.clone());
        }
    }
    (state.told_session, state.told_selection, state.told_time_s, state.told_change) = (session, app.selected.clone(), time_s, change);
    if has_moved {
        state.told_at = Some(now);
    }
}

/// What the scope shows, and nothing of the truth.
fn snapshot(app: &App) -> Snapshot {
    let session = app.session.as_ref();
    Snapshot {
        time_s: session.map_or(0.0, |session| session.time_s()),
        is_live: session.is_some_and(crate::session::Session::is_live),
        contacts: session.map(|session| session.contacts.clone()).unwrap_or_default(),
        plans: session.map(|session| session.plans.clone()).unwrap_or_default(),
        radars: session.map(|session| session.picture().radars.clone()).unwrap_or_default(),
        conflicts: session.map(|session| session.conflicts.clone()).unwrap_or_default(),
        selected: app.selected.clone(),
        chart: app.chart.clone(),
        own_sector: app.own_sector().to_string(),
        language: i18n::language().code().to_string(),
    }
}

fn take_panels(app: &mut App) {
    let state = &mut app.plugins;
    let mut slots = Vec::with_capacity(SLOTS);
    for (index, installed) in state.installed.iter().enumerate() {
        installed.plugin.read(|published| {
            for panel in published.shown.panels.iter().take(SLOTS - slots.len()) {
                // most frames change nothing
                let former = state.slots.iter().find(|slot| slot.installed == index && *slot.panel == *panel);
                slots.push(former.map_or_else(|| Slot { installed: index, title: title_for_ever(&panel.title), panel: Arc::new(panel.clone()) }, |former| Slot { installed: index, title: former.title, panel: former.panel.clone() }));
            }
        });
    }
    state.slots = slots;
}

/// The body of the panel in this slot.
pub fn panel(app: &mut App, ui: &mut Ui, slot: usize) {
    let Some(shown) = app.plugins.slots.get(slot) else { return };
    let (installed, panel) = (shown.installed, shown.panel.clone());
    let file = app.plugins.installed[installed].file.clone();
    let done = draw_panel::show(&mut app.plugins.drawing, ui, &file, &panel, app.selected.as_ref());
    if let Some(subject) = done.selected {
        app.selected = Some(subject);
    }
    if !done.events.is_empty() {
        let snapshot = Arc::new(snapshot(app));
        done.events.into_iter().for_each(|event| app.plugins.installed[installed].plugin.tell(event, snapshot.clone()));
    }
}

// ---------------- the list ----------------

fn permission_text(permission: &Permission) -> String {
    match permission {
        Permission::Network(host) if host.is_anywhere() => tr!("Talks to any site on the Internet, and could send it all that it sees").to_string(),
        Permission::Network(host) => tr!("Talks to {host}, and could send it all that it sees", host = host),
        Permission::Orders => tr!("Gives orders to flights in your name; Undo takes them back").to_string(),
        Permission::Alerts => tr!("Raises alerts, and may make the conflict alert ring earlier").to_string(),
    }
}

fn status_text(status: &Status) -> (String, egui::Color32) {
    match status {
        Status::Loading => (tr!("Being read…").into(), theme::WEAK),
        Status::Off => (tr!("Off").into(), theme::WEAK),
        Status::Running => (tr!("On").into(), crate::widgets::GOOD),
        Status::Stopped(Fault::TooSlow) => (tr!("Stopped: it took more than a second to answer").into(), theme::WARN),
        Status::Stopped(Fault::TooMuchMemory) => (tr!("Stopped: it took more than 64 MB of memory").into(), theme::WARN),
        Status::Stopped(Fault::Failed(words)) => (tr!("Stopped by a mistake of its own: {words}", words = words), theme::WARN),
        Status::Refused(Refusal::Unreadable(error)) => (tr!("The file cannot be read: {error}", error = error), theme::ERROR),
        Status::Refused(Refusal::NotAPlugin(error)) => (tr!("This is no plugin of WaveCtrl: {error}", error = error), theme::ERROR),
        Status::Refused(Refusal::NeedsNewer(what)) => (tr!("It needs a newer WaveCtrl: {what}", what = what), theme::ERROR),
    }
}

const WIDTH: f32 = 520.0;
const LOG_LINES_SHOWN: usize = 4;

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.plugins.is_open {
        return;
    }
    let mut turned = None;
    let ((wants_file, wants_folder, is_closed), x_clicked) = dialog::modal(ctx, "plugins", WIDTH, DialogHeader::new(tr!("Plugins")), |ui| {
        let room = (ctx.content_rect().height() - 140.0).max(80.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
            dialog::body(ui, |ui| {
                if app.plugins.installed.is_empty() {
                    dialog::label(ui, tr!("There are none yet. A plugin is one file that ends in .wasm."));
                }
                for (index, installed) in app.plugins.installed.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        if let Some(is_on) = one(ui, installed) {
                            turned = Some((index, is_on));
                        }
                    });
                }
                dialog::hint(ui, tr!("A plugin sees what you see, and never what your radars do not. It cannot touch your files. If it fails, it is stopped and the radar goes on."));
                if let Some(problem) = &app.plugins.problem {
                    dialog::error_line(ui, problem);
                }
            });
        });
        dialog::footer(ui, |ui| {
            let is_closed = dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked();
            let has_folder = app.plugins.folder.is_some();
            let wants_file = dialog::button(ui, tr!("Add a Plugin…"), ButtonKind::Primary, has_folder).clicked();
            let wants_folder = dialog::button(ui, tr!("Open the Folder"), ButtonKind::Plain, has_folder).clicked();
            (wants_file, wants_folder, is_closed)
        })
    });
    if let Some((index, is_on)) = turned {
        turn(app, index, is_on);
    }
    if wants_file && let Some(path) = rfd::FileDialog::new().add_filter(tr!("Plugins"), &["wasm"]).pick_file() {
        add(app, ctx, &path);
    }
    if wants_folder && let Some(folder) = app.plugins.folder.clone() {
        app.plugins.problem = std::fs::create_dir_all(&folder).and_then(|()| show_folder(&folder)).err().map(|e| e.to_string());
    }
    if is_closed || x_clicked || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        (app.plugins.is_open, app.plugins.problem) = (false, None);
    }
}

/// What to do with it, if a button was clicked: on or off.
fn one(ui: &mut Ui, installed: &Installed) -> Option<bool> {
    let published = installed.plugin.published();
    let name = published.about.as_ref().map_or(installed.file.as_str(), |about| about.name.as_str());
    section(ui, name);
    let mut turned = None;
    ui.horizontal(|ui| {
        let (status, color) = status_text(&published.status);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = match published.status {
                Status::Off => Some((tr!("Turn On"), ButtonKind::Primary, true)),
                Status::Running => Some((tr!("Turn Off"), ButtonKind::Plain, false)),
                Status::Stopped(_) => Some((tr!("Start Again"), ButtonKind::Primary, true)),
                Status::Loading | Status::Refused(_) => None,
            };
            if let Some((text, kind, is_on)) = button
                && dialog::button(ui, text, kind, true).clicked()
            {
                turned = Some(is_on);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(status).color(color)).wrap()));
        });
    });
    if let Some(about) = &published.about {
        if !about.summary.is_empty() {
            dialog::label(ui, about.summary.as_str());
        }
        for permission in &about.permissions {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
                ui::icons::paint(ui, if matches!(permission, Permission::Network(_)) { icon!("cloud-sync") } else { icon!("warning") }, rect.center(), 14.0, theme::WARN);
                ui.add(egui::Label::new(RichText::new(permission_text(permission)).color(theme::WARN)).wrap());
            });
        }
        let author = if about.author.is_empty() { String::new() } else { tr!(", by {author}", author = about.author) };
        let time = if published.status == Status::Running { tr!(", {time} ms at most lately", time = i18n::format_decimal(f64::from(published.longest_ms), 1)) } else { String::new() };
        dialog::hint(ui, format!("{} {}{author}{time}", installed.file, about.version));
    }
    for line in published.log.iter().rev().take(LOG_LINES_SHOWN).rev() {
        ui.label(RichText::new(line).font(egui::FontId::monospace(11.0)).color(dialog::HINT));
    }
    ui.add_space(4.0);
    turned
}

/// Turning one on accepts what it asks: it was written above the button.
fn turn(app: &mut App, index: usize, is_on: bool) {
    let installed = &mut app.plugins.installed[index];
    (installed.is_on, installed.is_settled) = (is_on, true);
    installed.plugin.turn(is_on);
    let (file, permissions) = (installed.file.clone(), installed.plugin.read(|published| published.about.as_ref().map(|about| permission_words(&about.permissions))));
    if is_on {
        (app.plugins.told_session, app.plugins.told_at) = (None, None);
    }
    if app.plugins.installed[index].is_being_written {
        return;
    }
    app.preferences.plugins.retain(|choice| choice.file != file);
    if is_on {
        app.preferences.plugins.push(PluginChoice { file, permissions: permissions.unwrap_or_default() });
    }
}

/// Copies the file into the folder. It is off, even if another one had its name.
fn add(app: &mut App, ctx: &egui::Context, path: &Path) {
    let (Some(folder), Some(name)) = (app.plugins.folder.clone(), path.file_name()) else { return };
    let copy = folder.join(name);
    if copy != path {
        if let Err(e) = std::fs::create_dir_all(&folder).and_then(|()| std::fs::copy(path, &copy)) {
            app.plugins.problem = Some(e.to_string());
            return;
        }
    }
    let file = name.to_string_lossy().into_owned();
    app.preferences.plugins.retain(|choice| choice.file != file);
    open(app, ctx, copy, false);
}

fn show_folder(folder: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(folder).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_do_not_fill_the_memory() {
        assert!(std::ptr::eq(title_for_ever("Pairs"), title_for_ever("Pairs")));
        let titles: BTreeSet<*const u8> = (0..1000).map(|index| title_for_ever(&format!("Title {index}")).as_ptr()).collect();
        assert!(titles.len() <= 203, "{}", titles.len());
    }

    #[test]
    fn the_user_reads_what_a_permission_means() {
        let text = |word: &str| permission_text(&Permission::read(word).unwrap());
        assert!(text("network:docs.google.com").contains("docs.google.com") && text("network:*").contains("any site"));
    }
}
