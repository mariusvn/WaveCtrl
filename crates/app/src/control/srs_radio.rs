//! The real radio, SimpleRadio Standalone: the dialog that connects it and sets it, and what the panel and the scope show of it.
//!
//! The server names everybody to everybody. A voice of the other side is heard, as on a real frequency, but nobody says whose it is (rule 1).

use super::dcs_towers::{self, Tower};
use super::radio::{Heard, Radio, Voice};
use crate::app::App;
use crate::connect::field;
use crate::player::Aboard;
use crate::preferences::{choice, section};
use crate::session::Session;
use crate::widgets;
use egui::{Key, Rect, Sense, Ui, vec2};
use i18n::tr;
use picture::exercise::Channel;
use serde::{Deserialize, Serialize};
use srs::{Coalition, Device, Devices, Hand, Pilot, Problem, Sound, SoundProblem, Step, Talker, Tuning};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::theme;
use world::Side;

const WIDTH: f32 = 540.0;
/// SRS gives ten radios to each client.
const MOST_POSITIONS: usize = 10;
/// While somebody speaks: nothing says when they stop.
const LOOK_EVERY: Duration = Duration::from_millis(100);
const LOUDEST_PERCENT: u16 = 200;

/// A frequency that one holds, as a tower or an approach.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Position {
    /// As typed: "251.000", "30.5 FM".
    frequency: String,
    name: String,
    volume_percent: u16,
}

impl Position {
    fn new(frequency: &str, name: &str) -> Position {
        Position { frequency: frequency.into(), name: name.into(), volume_percent: 100 }
    }

    fn tuning(&self) -> Option<Tuning> {
        Tuning::parse(&self.frequency)
    }
}

/// What one holds to speak, besides the line of the panel. Windows alone tells of a key whatever window has the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
enum TalkKey {
    None,
    #[default]
    RightCtrl,
    RightShift,
    MouseBack,
    MouseForward,
}

impl TalkKey {
    const ALL: [TalkKey; 5] = [TalkKey::RightCtrl, TalkKey::RightShift, TalkKey::MouseBack, TalkKey::MouseForward, TalkKey::None];

    fn name(self) -> &'static str {
        match self {
            TalkKey::None => tr!("No key"),
            TalkKey::RightCtrl => tr!("Right Ctrl"),
            TalkKey::RightShift => tr!("Right Shift"),
            TalkKey::MouseBack => tr!("Mouse button 4"),
            TalkKey::MouseForward => tr!("Mouse button 5"),
        }
    }

    #[cfg(windows)]
    fn is_down(self) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_RCONTROL, VK_RSHIFT, VK_XBUTTON1, VK_XBUTTON2};
        let key = match self {
            TalkKey::None => return false,
            TalkKey::RightCtrl => VK_RCONTROL,
            TalkKey::RightShift => VK_RSHIFT,
            TalkKey::MouseBack => VK_XBUTTON1,
            TalkKey::MouseForward => VK_XBUTTON2,
        };
        // SAFETY: plain Win32 call without pointers; the sign says that it is down
        unsafe { GetAsyncKeyState(key.into()) < 0 }
    }

    #[cfg(not(windows))]
    fn is_down(self) -> bool {
        false
    }
}

/// What is kept from one evening to the next.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    address: String,
    port: String,
    name: String,
    positions: Vec<Position>,
    /// Identifiers of the devices; none: those the system uses.
    microphone: Option<String>,
    loudspeakers: Option<String>,
    microphone_percent: u16,
    voices_percent: u16,
    talk_key: TalkKey,
    /// The key also works while DCS, or any other window, is in front.
    talks_from_anywhere: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            address: String::new(),
            port: srs::DEFAULT_PORT.to_string(),
            name: "WaveCtrl".into(),
            // the two guard frequencies of military aircraft, after one that nobody owns
            positions: vec![Position::new("251.000", ""), Position::new("243.000", tr!("Guard")), Position::new("121.500", tr!("Guard"))],
            microphone: None,
            loudspeakers: None,
            microphone_percent: 100,
            voices_percent: 100,
            talk_key: TalkKey::default(),
            talks_from_anywhere: false,
        }
    }
}

impl Settings {
    fn port(&self) -> Option<u16> {
        self.port.trim().parse().ok().filter(|&port| port != 0)
    }

    fn sound(&self) -> Sound {
        Sound {
            microphone: self.microphone.clone(),
            loudspeakers: self.loudspeakers.clone(),
            microphone_volume: gain(self.microphone_percent),
            voices_volume: gain(self.voices_percent),
        }
    }

    /// Those whose frequency can be read, each once.
    fn tuned(&self) -> Vec<(Tuning, Position)> {
        let mut tuned: Vec<(Tuning, Position)> = Vec::new();
        for position in &self.positions {
            if let Some(tuning) = position.tuning().filter(|tuning| !tuned.iter().any(|(known, _)| known == tuning)) {
                tuned.push((tuning, position.clone()));
            }
        }
        tuned.truncate(MOST_POSITIONS);
        tuned
    }
}

/// Twice as loud to the ear is much more than twice as strong.
fn gain(percent: u16) -> f32 {
    (percent.min(LOUDEST_PERCENT) as f32 / 100.0).powi(2)
}

#[derive(Default)]
pub struct State {
    is_open: bool,
    /// The first field takes the keyboard.
    is_new: bool,
    settings: Settings,
    /// Not kept.
    password: String,
    link: Option<Link>,
    failure: Option<String>,
    devices: Devices,
    /// The airfields of the map, the main one first; empty without DCS on this computer.
    towers: Vec<Tower>,
    /// The one whose frequencies are proposed.
    chosen_tower: usize,
    /// Letters that the names of the list must have.
    tower_filter: String,
    /// Both are being looked for.
    coming: Option<Receiver<(Devices, Vec<Tower>)>>,
    /// The line of the frequencies that the mouse moves.
    dragged: Option<usize>,
}

/// A connection, and what was last read of it: the panel only borrows.
struct Link {
    radio: srs::Radio,
    step: Step,
    /// What the radio was last told.
    told: Settings,
    tuned: Vec<Tuning>,
    /// As the panel shows them, one for each of `tuned`.
    channels: Vec<Channel>,
    voices: Vec<Option<Voice>>,
    /// In seconds, for each channel.
    quiet_for_s: Vec<Option<f64>>,
    aboard: Vec<Aboard>,
    is_held: bool,
    is_talking: bool,
    is_trying: bool,
    level: f32,
    trouble: Option<String>,
    key: KeyWatch,
}

/// Watches the key on a thread of its own: the window may not be drawn while another one is in front.
struct KeyWatch {
    is_over: Arc<AtomicBool>,
    has_keyboard: Arc<AtomicBool>,
}

impl KeyWatch {
    fn start(key: TalkKey, works_anywhere: bool, talker: Talker) -> KeyWatch {
        let watch = KeyWatch { is_over: Arc::default(), has_keyboard: Arc::default() };
        if cfg!(windows) && key != TalkKey::None {
            let (is_over, has_keyboard) = (watch.is_over.clone(), watch.has_keyboard.clone());
            std::thread::spawn(move || {
                let mut was_down = false;
                loop {
                    let is_over = is_over.load(Ordering::Relaxed);
                    let is_down = !is_over && (works_anywhere || has_keyboard.load(Ordering::Relaxed)) && key.is_down();
                    if is_down != was_down && !talker.talk(Hand::Key, is_down) || is_over {
                        return;
                    }
                    was_down = is_down;
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
        }
        watch
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

/// Those that were there keep their switches; at first one speaks on the first one.
fn channels_of(tuned: &[(Tuning, Position)], former: &[(Tuning, Channel)]) -> Vec<Channel> {
    let channel = |(index, (tuning, position)): (usize, &(Tuning, Position))| {
        let known = former.iter().find(|(former, _)| former == tuning).map(|(_, channel)| channel);
        let modulation = if tuning.is_fm { "FM" } else { "AM" };
        Channel {
            frequency: format!("{:.3}", tuning.frequency_hz / 1e6),
            name: if position.name.trim().is_empty() { modulation.into() } else { position.name.trim().into() },
            is_listening: known.is_none_or(|channel| channel.is_listening),
            is_speaking: known.map_or(former.is_empty() && index == 0, |channel| channel.is_speaking),
        }
    };
    tuned.iter().enumerate().map(channel).collect()
}

/// Whose voice the controller may be told: their own side's, when the server lets it be known.
fn name_of(pilot: &Pilot, shows_names: bool, side: Option<Side>) -> String {
    let is_ours = match pilot.coalition {
        Coalition::None => true,
        Coalition::Red => side == Some(Side::Red),
        Coalition::Blue => side == Some(Side::Blue),
    };
    if shows_names && is_ours && !pilot.name.is_empty() { pilot.name.clone() } else { tr!("Somebody").to_string() }
}

fn told(problem: Problem, address: &str) -> String {
    match problem {
        Problem::UnknownHost => tr!("No computer is called {host}.", host = address),
        Problem::NoAnswer => tr!("{host} does not answer: another address, a server that is off, or a firewall.", host = address),
        Problem::NotSrs => tr!("What listens there is not an SRS server.").to_string(),
        Problem::Refused => tr!("The server refuses this password, or lets nobody in without DCS (External AWACS Mode).").to_string(),
        Problem::Cut => tr!("The connection to the radio was lost.").to_string(),
    }
}

fn sound_told(problem: SoundProblem) -> String {
    match problem {
        SoundProblem::NoMicrophone => tr!("The microphone is not there: choose another one.").to_string(),
        SoundProblem::NoLoudspeakers => tr!("The loudspeakers are not there: choose others.").to_string(),
        SoundProblem::System(problem) => tr!("No sound: {problem}", problem = problem),
    }
}

impl State {
    pub fn is_connected(&self) -> bool {
        self.link.is_some()
    }

    pub fn radio(&self) -> Option<&dyn Radio> {
        self.link.as_ref().map(|link| link as &dyn Radio)
    }

    pub fn radio_mut(&mut self) -> Option<&mut dyn Radio> {
        self.link.as_mut().map(|link| link as &mut dyn Radio)
    }

    pub fn store(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("radio", ron::to_string(&self.settings).unwrap_or_default());
    }

    pub fn restore(&mut self, storage: &dyn eframe::Storage) {
        if let Some(settings) = storage.get_string("radio").and_then(|text| ron::from_str(&text).ok()) {
            self.settings = settings;
        }
    }

    /// The flight that speaks on this frequency, in MHz.
    pub fn speaking_on(&self, frequency: &str) -> Option<&picture::Subject> {
        let (link, tuning) = (self.link.as_ref()?, Tuning::parse(frequency)?);
        link.tuned.iter().zip(&link.voices).find(|(tuned, _)| **tuned == tuning)?.1.as_ref()?.subject.as_ref()
    }

    /// A pilot is heard now, on a channel that is listened to.
    pub fn is_somebody_heard(&self) -> bool {
        self.link.as_ref().is_some_and(|link| link.channels.iter().zip(&link.voices).any(|(channel, voice)| channel.is_listening && voice.is_some()))
    }

    /// Adds a frequency, or finds it: one listens to it from now on. Nothing happens while the radio is not connected.
    pub fn listen_to(&mut self, frequency: &str, name: &str) {
        let Some(tuning) = Tuning::parse(frequency) else { return };
        if self.link.is_none() {
            return;
        }
        if !self.settings.positions.iter().any(|position| position.tuning() == Some(tuning)) {
            // the last one makes room: SRS has no more radios
            self.settings.positions.truncate(MOST_POSITIONS - 1);
            self.settings.positions.insert(0, Position::new(frequency, name));
        }
        let settings = self.settings.clone();
        if let Some(link) = &mut self.link {
            link.take(&settings);
            if let Some(index) = link.tuned.iter().position(|tuned| *tuned == tuning) {
                link.set_listening(index, true);
            }
        }
    }

    /// Same for all of these, frequency and name, the main one first: one speaks on them together. `former`: those that were asked for
    /// before; the ones that stay keep their switches, and those of a position that one left are not heard any more.
    pub fn work_on(&mut self, frequencies: &[(String, String)], former: &[String]) {
        let tunings = |names: &mut dyn Iterator<Item = &String>| -> Vec<Tuning> { names.filter_map(|frequency| Tuning::parse(frequency)).collect() };
        let (wanted, former) = (tunings(&mut frequencies.iter().map(|(frequency, _)| frequency)), tunings(&mut former.iter()));
        let is_new = |frequency: &str| Tuning::parse(frequency).is_some_and(|tuning| !former.contains(&tuning));
        for (frequency, name) in frequencies.iter().rev().filter(|(frequency, _)| is_new(frequency)) {
            self.listen_to(frequency, name);
        }
        let Some(link) = &mut self.link else { return };
        let was_speaking = link.channels.iter().any(|channel| channel.is_speaking);
        for index in 0..link.tuned.len() {
            let tuning = link.tuned[index];
            if let Some((is_listening, is_speaking)) = switches_after(wanted.contains(&tuning), former.contains(&tuning), former.is_empty()) {
                if !is_listening {
                    link.set_listening(index, false);
                }
                link.set_transmitting(index, is_speaking);
            }
        }
        // one only spoke on the position that one left: nobody would hear a word any more
        if was_speaking && !link.channels.iter().any(|channel| channel.is_speaking) {
            let all: Vec<String> = frequencies.iter().map(|(frequency, _)| frequency.clone()).collect();
            self.speak_on(&all);
        }
    }

    /// Speaks on these frequencies alone, of those that are tuned; all are still heard.
    pub fn speak_on(&mut self, frequencies: &[String]) {
        let Some(link) = &mut self.link else { return };
        let wanted: Vec<Tuning> = frequencies.iter().filter_map(|frequency| Tuning::parse(frequency)).collect();
        for index in 0..link.tuned.len() {
            let is_speaking = wanted.contains(&link.tuned[index]);
            if is_speaking {
                link.set_listening(index, true);
            }
            link.set_transmitting(index, is_speaking);
        }
    }

    /// Its radars have not been told who is on the radio.
    pub fn session_opened(&mut self) {
        if let Some(link) = &mut self.link {
            link.aboard.clear();
        }
    }

    fn can_connect(&self) -> bool {
        let settings = &self.settings;
        !settings.address.trim().is_empty() && settings.port().is_some() && !settings.name.trim().is_empty() && !settings.tuned().is_empty()
    }

    fn connect(&mut self, ctx: &egui::Context) {
        let settings = &self.settings;
        let Some(port) = settings.port() else { return };
        let options = srs::Options {
            address: settings.address.trim().into(),
            port,
            password: self.password.clone(),
            name: settings.name.trim().into(),
            sound: settings.sound(),
        };
        let ctx = ctx.clone();
        let radio = srs::Radio::connect(options, Vec::new(), move || ctx.request_repaint());
        let key = KeyWatch::start(settings.talk_key, settings.talks_from_anywhere, radio.talker());
        let mut link = Link {
            radio,
            step: Step::Reaching,
            told: settings.clone(),
            tuned: Vec::new(),
            channels: Vec::new(),
            voices: Vec::new(),
            quiet_for_s: Vec::new(),
            aboard: Vec::new(),
            is_held: false,
            is_talking: false,
            is_trying: false,
            level: 0.0,
            trouble: None,
            key,
        };
        link.tune(settings);
        self.failure = None;
        self.link = Some(link);
    }

    /// The system may take a while to list its devices, and a disc to give files.
    fn look_around(&mut self, ctx: &egui::Context, chart: Arc<picture::Chart>, procedures: Option<&picture::Procedures>) {
        // the channels of the user's group come before what DCS says
        let channels = procedures.filter(|procedures| procedures.is_for(&chart)).map(|procedures| procedures.channels.clone()).unwrap_or_default();
        let of_group: Vec<Tower> = channels.into_iter().map(|channel| Tower { name: format!("{} {}", channel.number, channel.name), frequencies: channel.frequencies }).collect();
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // the dialog may be closed already
            let _ = sender.send((srs::devices(), of_group.into_iter().chain(dcs_towers::of_chart(&chart)).collect()));
            ctx.request_repaint();
        });
        self.coming = Some(receiver);
    }
}

impl Link {
    /// Reads what is new, and tells the radars who is there.
    fn follow(&mut self, session: Option<&Session>, has_keyboard: bool) {
        self.key.has_keyboard.store(has_keyboard, Ordering::Relaxed);
        let status = self.radio.status();
        (self.step, self.is_talking, self.is_trying, self.level) = (status.step, status.is_talking, status.is_trying, status.level);
        self.trouble = match status.step {
            Step::Reaching => Some(tr!("Reaching the radio server…").to_string()),
            _ => status.sound_problem.map(sound_told),
        };
        let side = session.map(|session| session.player.side);
        for (index, tuning) in self.tuned.iter().enumerate() {
            (self.voices[index], self.quiet_for_s[index]) = match self.radio.heard(tuning) {
                srs::Heard::Voice(pilot) => {
                    let track = session.and_then(|session| session.moment.speaking.iter().find(|(unit_id, _)| *unit_id == pilot.unit_id));
                    let contact = session.zip(track).and_then(|(session, (_, number))| session.contacts.iter().find(|contact| contact.track.number == *number));
                    (Some(Voice { name: name_of(&pilot, status.shows_names, side), subject: contact.map(|contact| contact.subject()) }), None)
                }
                srs::Heard::Quiet(silence) => (None, silence.map(|silence| silence.as_secs_f64())),
            };
        }
        let aboard: Vec<Aboard> = self.radio.pilots().into_iter().map(aboard_of).collect();
        if aboard != self.aboard {
            if let Some(session) = session {
                session.player.tell_aboard(aboard.clone());
            }
            self.aboard = aboard;
        }
    }

    /// Takes what changed in the settings.
    fn take(&mut self, settings: &Settings) {
        if *settings == self.told {
            return;
        }
        if settings.positions != self.told.positions {
            self.tune(settings);
        }
        if settings.sound() != self.told.sound() {
            self.radio.set_sound(settings.sound());
        }
        if (settings.talk_key, settings.talks_from_anywhere) != (self.told.talk_key, self.told.talks_from_anywhere) {
            self.radio.talk(Hand::Key, false);
            self.key = KeyWatch::start(settings.talk_key, settings.talks_from_anywhere, self.radio.talker());
        }
        self.told = settings.clone();
    }

    fn tune(&mut self, settings: &Settings) {
        let tuned = settings.tuned();
        let former: Vec<(Tuning, Channel)> = self.tuned.iter().copied().zip(self.channels.drain(..)).collect();
        self.channels = channels_of(&tuned, &former);
        self.tuned = tuned.iter().map(|(tuning, _)| *tuning).collect();
        (self.voices, self.quiet_for_s) = (vec![None; tuned.len()], vec![None; tuned.len()]);
        self.told.positions.clone_from(&settings.positions);
        self.tell_channels();
    }

    fn tell_channels(&self) {
        let volume_of = |tuning: &Tuning| self.told.positions.iter().find(|position| position.tuning() == Some(*tuning)).map_or(1.0, |position| gain(position.volume_percent));
        let channel = |(tuning, channel): (&Tuning, &Channel)| srs::Channel { tuning: *tuning, is_listening: channel.is_listening, is_transmitting: channel.is_speaking, volume: volume_of(tuning) };
        self.radio.tune(self.tuned.iter().zip(&self.channels).map(channel).collect());
    }
}

/// Whether a frequency is heard and spoken on, once one's positions changed; none: it stays as the user left it.
fn switches_after(is_wanted: bool, was_wanted: bool, is_first: bool) -> Option<(bool, bool)> {
    match (is_wanted, was_wanted) {
        (true, false) => Some((true, true)),
        (true, true) => None,
        (false, true) => Some((false, false)),
        // the first position one takes: what was tuned before is still heard, but one speaks to its pilots
        (false, false) => is_first.then_some((true, false)),
    }
}

fn aboard_of(pilot: Pilot) -> Aboard {
    Aboard { name: pilot.name, unit_id: pilot.unit_id, kind: pilot.unit, transponder: pilot.transponder, is_speaking: pilot.is_speaking }
}

impl Radio for Link {
    fn note(&self) -> &'static str {
        "SRS"
    }

    fn channels(&self) -> &[Channel] {
        &self.channels
    }

    fn set_listening(&mut self, channel: usize, is_listening: bool) {
        self.channels[channel].is_listening = is_listening;
        self.tell_channels();
    }

    fn set_transmitting(&mut self, channel: usize, is_transmitting: bool) {
        self.channels[channel].is_speaking = is_transmitting;
        self.tell_channels();
    }

    fn hold_to_talk(&mut self, is_held: bool) -> bool {
        let is_new = is_held != self.is_held;
        if is_new {
            self.is_held = is_held;
            self.radio.talk(Hand::Mouse, is_held);
        }
        is_new
    }

    fn talk_key(&self) -> Option<&'static str> {
        (cfg!(windows) && self.told.talk_key != TalkKey::None).then(|| self.told.talk_key.name())
    }

    fn is_talking(&self) -> bool {
        self.is_talking
    }

    fn heard(&self, channel: usize, _time_s: f64) -> Heard<'_> {
        match &self.voices[channel] {
            Some(voice) => Heard::Voice(voice),
            None => Heard::Quiet { for_s: self.quiet_for_s[channel] },
        }
    }

    fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}

pub fn open(app: &mut App, ctx: &egui::Context) {
    let state = &mut app.control.srs;
    (state.is_open, state.is_new, state.failure) = (true, true, None);
    if state.settings.address.is_empty() {
        // usually the same computer
        let host = app.session.as_ref().filter(|session| session.is_live() && session.shared.is_none()).and_then(|session| session.path.file_name());
        state.settings.address = host.map(|host| host.to_string_lossy().into_owned()).unwrap_or_else(|| "127.0.0.1".into());
    }
    (state.chosen_tower, state.dragged) = (0, None);
    state.tower_filter.clear();
    state.look_around(ctx, app.chart.clone(), app.procedures.as_ref());
}

enum Asked {
    Connect,
    Disconnect,
    Close,
}

/// Call it at each frame, whether the dialog is open or not.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let has_keyboard = ctx.input(|input| input.focused);
    let state = &mut app.control.srs;
    if let Some(link) = &mut state.link {
        let was_reaching = link.step == Step::Reaching;
        link.follow(app.session.as_ref(), has_keyboard);
        match link.step {
            Step::Ended(problem) => {
                let text = told(problem, state.settings.address.trim());
                // whoever is not in the dialog is told in the status bar
                if !state.is_open {
                    app.status = Some((text.clone(), true));
                }
                (state.failure, state.link) = (Some(text), None);
            }
            Step::Joined(_) if was_reaching => {
                state.is_open = false;
                state.password.clear();
                app.status = Some((tr!("The radio is connected").to_string(), false));
            }
            _ => {}
        }
    }
    if state.link.as_ref().is_some_and(|link| link.is_talking || link.is_trying || link.voices.iter().any(Option::is_some)) {
        ctx.request_repaint_after(LOOK_EVERY);
    }
    if !state.is_open {
        return;
    }
    if let Some((devices, towers)) = state.coming.as_ref().and_then(|coming| coming.try_recv().ok()) {
        (state.devices, state.towers, state.coming) = (devices, towers, None);
    }
    // Escape then closes the list, not the dialog
    let has_list = egui::Popup::is_any_open(ctx);
    let is_connected = state.link.is_some();
    let (asked, x_clicked) = dialog::modal(ctx, "radio", WIDTH, DialogHeader::new(tr!("Radio")), |ui| {
        // with a large interface on a small screen, the buttons stay within reach
        let room = (ctx.content_rect().height() - 110.0).max(80.0);
        let is_entered = egui::ScrollArea::vertical().max_height(room).show(ui, |ui| dialog::body(ui, |ui| form(state, ui, is_connected))).inner;
        dialog::footer(ui, |ui| {
            let mut asked = None;
            if dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked() {
                asked = Some(Asked::Close);
            }
            if is_connected {
                if dialog::button(ui, tr!("Disconnect"), ButtonKind::Danger, true).clicked() {
                    asked = Some(Asked::Disconnect);
                }
            } else {
                let can_connect = state.can_connect();
                if dialog::button(ui, tr!("Connect"), ButtonKind::Primary, can_connect).clicked() || is_entered && can_connect {
                    asked = Some(Asked::Connect);
                }
            }
            asked
        })
    });
    let has_escaped = ctx.input(|input| input.key_pressed(Key::Escape)) && !has_list;
    let asked = asked.or((x_clicked || has_escaped).then_some(Asked::Close));
    // a frequency that is being typed is not one yet
    if let Some(link) = state.link.as_mut().filter(|_| asked.is_some() || !ctx.egui_wants_keyboard_input()) {
        link.take(&state.settings);
    }
    match asked {
        Some(Asked::Connect) => state.connect(ctx),
        Some(Asked::Disconnect) => {
            (state.link, state.is_open) = (None, false);
            // their aircraft are silent on the scope from now on
            if let Some(session) = &app.session {
                session.player.tell_aboard(Vec::new());
            }
        }
        Some(Asked::Close) => {
            state.is_open = false;
            if let Some(link) = &state.link {
                link.radio.try_microphone(false);
            }
        }
        None => {}
    }
}

/// Returns whether Enter was pressed in a field of the server.
fn form(state: &mut State, ui: &mut Ui, is_connected: bool) -> bool {
    ui.spacing_mut().item_spacing.y = 8.0;
    let is_new = std::mem::take(&mut state.is_new);
    let settings = &mut state.settings;
    let mut is_entered = false;
    if !is_connected {
        section(ui, tr!("Server"));
        let texts = [
            (tr!("Address"), &mut settings.address, "127.0.0.1", false),
            (tr!("Port"), &mut settings.port, "", false),
            (tr!("Password"), &mut state.password, tr!("None"), true),
            (tr!("Your name"), &mut settings.name, "", false),
        ];
        let typed = texts.map(|(name, text, hint, is_secret)| {
            let place = field(ui, name);
            ui.put(place, text_field(text, hint).id_salt(name).password(is_secret).desired_width(place.width()))
        });
        if is_new {
            typed[0].request_focus();
        }
        is_entered = typed.iter().any(egui::Response::lost_focus) && ui.input(|input| input.key_pressed(Key::Enter));
        dialog::hint(ui, tr!("The password is that of the server's External AWACS Mode; without one you are on nobody's side."));
        if let Some(failure) = &state.failure {
            ui.label(egui::RichText::new(failure).color(dialog::ICON_RED));
        }
    }
    section(ui, tr!("Frequencies"));
    positions(&mut settings.positions, &mut state.dragged, ui);
    proposals(&state.towers, &mut state.chosen_tower, &mut state.tower_filter, &mut settings.positions, ui);
    section(ui, tr!("Sound"));
    choice(ui, tr!("Microphone"), |ui| {
        device_list(ui, "microphone", &mut settings.microphone, &state.devices.microphones);
        volume(ui, &mut settings.microphone_percent);
    });
    if let Some(link) = &state.link {
        choice(ui, "", |ui| trial(link, ui));
    }
    choice(ui, tr!("Loudspeakers"), |ui| {
        device_list(ui, "loudspeakers", &mut settings.loudspeakers, &state.devices.loudspeakers);
        volume(ui, &mut settings.voices_percent);
    });
    if cfg!(windows) {
        choice(ui, tr!("Key to speak"), |ui| {
            egui::ComboBox::from_id_salt("talk-key").width(220.0).selected_text(settings.talk_key.name()).show_ui(ui, |ui| {
                for key in TalkKey::ALL {
                    ui.selectable_value(&mut settings.talk_key, key, key.name());
                }
            });
            ui.add_enabled_ui(settings.talk_key != TalkKey::None, |ui| ui.checkbox(&mut settings.talks_from_anywhere, tr!("Also while DCS or another window is in front")));
        });
    }
    is_entered
}

fn text_field<'a>(text: &'a mut String, hint: &'a str) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text).hint_text(hint).margin(egui::Margin::symmetric(7, 4))
}

/// One line for each: a grip to move it, frequency, name, volume, and a button to take it away.
fn positions(positions: &mut Vec<Position>, dragged: &mut Option<usize>, ui: &mut Ui) {
    let mut removed = None;
    // from a line to another
    let mut moved = None;
    let mut lines: Vec<Rect> = Vec::new();
    let count = positions.len();
    for (index, position) in positions.iter_mut().enumerate() {
        let line = ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, 24.0), Sense::hover());
            let (is_taken, step) = widgets::grip(ui, rect, grip_id(index), tr!("Move this line"), *dragged == Some(index));
            if is_taken {
                *dragged = Some(index);
            }
            if let Some(to) = index.checked_add_signed(step).filter(|&to| step != 0 && to < count) {
                moved = Some((index, to));
                ui.memory_mut(|memory| memory.request_focus(grip_id(to)));
            }
            let is_right = position.tuning().is_some();
            let response = ui.add_sized(vec2(92.0, 24.0), text_field(&mut position.frequency, "251.000").id_salt(("frequency", index)));
            if !is_right && !response.has_focus() {
                dialog::mark_invalid(ui, &response);
            }
            ui.add_sized(vec2(180.0, 24.0), text_field(&mut position.name, tr!("Name of the position")).id_salt(("position", index)));
            volume(ui, &mut position.volume_percent);
            if dialog::button(ui, "×", ButtonKind::Plain, true).on_hover_text(tr!("Remove this frequency")).clicked() {
                removed = Some(index);
            }
        });
        lines.push(line.response.rect);
    }
    moved = widgets::dragged_line(ui, dragged, &lines).or(moved);
    if let Some((from, to)) = moved {
        widgets::move_line(positions, from, to);
    }
    if let Some(index) = removed {
        positions.remove(index);
    }
    ui.horizontal(|ui| {
        if dialog::button(ui, tr!("Add a Frequency"), ButtonKind::Plain, positions.len() < MOST_POSITIONS).clicked() {
            positions.push(Position::new("", ""));
        }
        dialog::hint(ui, tr!("In MHz, with FM where it is needed: 30.500 FM"));
    });
}

fn grip_id(index: usize) -> egui::Id {
    egui::Id::new(("radio-grip", index))
}

/// The frequencies that DCS gives an airfield, each one click away.
fn proposals(towers: &[Tower], chosen: &mut usize, filter: &mut String, positions: &mut Vec<Position>, ui: &mut Ui) {
    let Some(tower) = towers.get(*chosen).or(towers.first()) else { return };
    ui.horizontal(|ui| {
        let list = egui::ComboBox::from_id_salt("towers").width(196.0).truncate().selected_text(tower.name.as_str());
        list.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
            ui.add(text_field(filter, tr!("Search…")).id_salt("tower-filter").desired_width(180.0)).request_focus();
            let wanted = filter.to_lowercase();
            for (index, tower) in towers.iter().enumerate().filter(|(_, tower)| tower.name.to_lowercase().contains(&wanted)) {
                if ui.selectable_label(index == *chosen, &tower.name).clicked() {
                    *chosen = index;
                    ui.close();
                }
            }
        });
        for frequency in &tower.frequencies {
            let proposed = Position::new(frequency, &tower.name);
            let is_new = positions.len() < MOST_POSITIONS && !positions.iter().any(|position| position.tuning() == proposed.tuning());
            if dialog::button(ui, &format!("+ {frequency}"), ButtonKind::Plain, is_new).clicked() {
                positions.push(proposed);
            }
        }
    });
}

fn volume(ui: &mut Ui, percent: &mut u16) {
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = 100.0;
        ui.add(egui::Slider::new(percent, 0..=LOUDEST_PERCENT).step_by(5.0).show_value(false).trailing_fill(true)).on_hover_text(tr!("Volume"));
        ui.label(egui::RichText::new(tr!("{percent}%", percent = *percent)).color(theme::WEAK));
    });
}

fn device_list(ui: &mut Ui, id: &str, chosen: &mut Option<String>, devices: &[Device]) {
    let usual = tr!("The one Windows or the system uses");
    let name = match chosen {
        None => usual,
        Some(id) => devices.iter().find(|device| device.id == *id).map_or(tr!("One that is not there"), |device| device.name.as_str()),
    };
    egui::ComboBox::from_id_salt(id).width(340.0).truncate().selected_text(name).show_ui(ui, |ui| {
        ui.selectable_value(chosen, None, usual);
        for device in devices {
            ui.selectable_value(chosen, Some(device.id.clone()), &device.name);
        }
    });
}

/// Hears oneself while the button is held, and shows how loud the microphone is.
fn trial(link: &Link, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let response = dialog::button(ui, tr!("Hold to Hear Yourself"), ButtonKind::Plain, !link.is_talking);
        let is_held = response.is_pointer_button_down_on();
        if is_held != link.is_trying {
            link.radio.try_microphone(is_held);
            ui.ctx().request_repaint_after(LOOK_EVERY);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(150.0, 8.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, theme::BORDER);
        let is_too_loud = link.level > 0.98;
        let lit = rect.with_max_x(rect.left() + rect.width() * link.level.sqrt());
        ui.painter().rect_filled(lit, 2.0, if is_too_loud { theme::ERROR } else { crate::widgets::GOOD });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(frequencies: &[&str]) -> Settings {
        Settings { positions: frequencies.iter().map(|frequency| Position::new(frequency, "")).collect(), ..Settings::default() }
    }

    #[test]
    fn frequencies_are_read_and_keep_their_switches() {
        let mut first = settings(&["251", "30.5 fm", "guard", "251.000"]);
        first.positions[0].name = "Incirlik Tower".into();
        let tuned = first.tuned();
        let mut channels = channels_of(&tuned, &[]);
        assert_eq!(channels.iter().map(|channel| (channel.frequency.as_str(), channel.name.as_str(), channel.is_speaking)).collect::<Vec<_>>(), [("251.000", "Incirlik Tower", true), ("30.500", "FM", false)]);
        channels[0].is_listening = false;
        let former: Vec<_> = tuned.into_iter().map(|(tuning, _)| tuning).zip(channels).collect();
        // renamed and put after another one: still the same frequency
        let then = channels_of(&settings(&["124.8", "251"]).tuned(), &former);
        assert_eq!(then.iter().map(|channel| (channel.name.as_str(), channel.is_listening, channel.is_speaking)).collect::<Vec<_>>(), [("AM", true, false), ("AM", false, true)]);
        let many: Vec<String> = (1..40).map(|mhz| mhz.to_string()).collect();
        assert_eq!(settings(&many.iter().map(String::as_str).collect::<Vec<_>>()).tuned().len(), MOST_POSITIONS);
    }

    #[test]
    fn one_more_position_leaves_the_switches_of_the_others() {
        // taken, kept, left, and a frequency that is of no position
        assert_eq!([switches_after(true, false, false), switches_after(true, true, false), switches_after(false, true, false), switches_after(false, false, false)], [Some((true, true)), None, Some((false, false)), None]);
        assert_eq!(switches_after(false, false, true), Some((true, false)));
    }

    #[test]
    fn settings_come_back_even_from_an_older_file() {
        let mut chosen = settings(&["360.100", "122.100"]);
        (chosen.microphone, chosen.voices_percent, chosen.talk_key) = (Some("wasapi:1".into()), 60, TalkKey::MouseBack);
        assert_eq!(ron::from_str::<Settings>(&ron::to_string(&chosen).unwrap()).unwrap(), chosen);
        assert_eq!(ron::from_str::<Settings>("(address: \"10.0.0.2\")").unwrap(), Settings { address: "10.0.0.2".into(), ..Settings::default() });
        assert_eq!([gain(0), gain(100), gain(200), gain(9000)], [0.0, 1.0, 4.0, 4.0]);
    }

    /// Rule 1.
    #[test]
    fn an_enemy_is_never_named() {
        let pilot = |coalition| Pilot { name: "Ivan".into(), coalition, ..Pilot::default() };
        let named = |coalition, shows_names| name_of(&pilot(coalition), shows_names, Some(Side::Blue)) == "Ivan";
        assert!(named(Coalition::Blue, true) && named(Coalition::None, true));
        assert!(!named(Coalition::Red, true) && !named(Coalition::Blue, false));
    }
}
