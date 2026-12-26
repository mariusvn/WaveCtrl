//! The radio panel, and the seam where a real radio plugs in. Recordings have none: a practice radio lets their pilots answer.

use super::draw::{self, own_icon};
use crate::action::Action;
use crate::app::App;
use crate::session::Session;
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, Ui, Vec2};
use i18n::tr;
use picture::exercise::Channel;
use picture::{Chart, Command, Exercise, Order, Subject};
use std::time::Duration;
use ui::theme;

/// Somebody on a channel.
#[derive(Clone, PartialEq, Debug)]
pub struct Voice {
    pub name: String,
    /// The flight it comes from, when it is known: it lights up on the scope.
    pub subject: Option<Subject>,
}

#[derive(PartialEq, Debug)]
pub enum Heard<'a> {
    Voice(&'a Voice),
    /// And for how long, when somebody spoke before.
    Quiet { for_s: Option<f64> },
}

/// What the panel needs of a radio: that of the practice below, or SRS (`srs_radio`). Times are those of the session.
pub trait Radio {
    /// Which radio it is, after the title of the panel.
    fn note(&self) -> &'static str;
    fn channels(&self) -> &[Channel];
    fn set_listening(&mut self, channel: usize, is_listening: bool);
    /// Whether the controller's voice goes there when they speak.
    fn set_transmitting(&mut self, channel: usize, is_transmitting: bool);
    /// Push to talk. Returns whether that is new.
    fn hold_to_talk(&mut self, is_held: bool) -> bool;
    /// The key that does the same.
    fn talk_key(&self) -> Option<&'static str> {
        None
    }
    fn is_talking(&self) -> bool;
    /// What is on a channel, listened to or not.
    fn heard(&self, channel: usize, time_s: f64) -> Heard<'_>;

    /// The orders given so far or in the recording, in time order. Real pilots answer by themselves.
    fn follow(&mut self, _commands: &[Command]) {}

    /// What does not work, to be told in the panel.
    fn trouble(&self) -> Option<&str> {
        None
    }

    /// Start and end of every call known, for Debrief.
    fn calls(&self) -> Vec<(f64, f64)> {
        Vec::new()
    }

    /// The flight that speaks on a channel that is listened to.
    fn speaking(&self, time_s: f64) -> Option<&Subject> {
        let listened = (0..self.channels().len()).filter(|&channel| self.channels()[channel].is_listening);
        listened.map(|channel| self.heard(channel, time_s)).find_map(|heard| match heard {
            Heard::Voice(voice) => voice.subject.as_ref(),
            Heard::Quiet { .. } => None,
        })
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Call {
    channel: usize,
    start_s: f64,
    end_s: f64,
    voice: Voice,
}

/// The time a controller takes to say an order, a pilot to read it back, and the silence between two calls.
const ORDER_S: f64 = 4.0;
const ANSWER_S: f64 = 5.0;
const GAP_S: f64 = 1.0;
/// Flights that stay with another position report to it now and then.
const REPORT_EVERY_S: f64 = 90.0;
const FIRST_REPORT_S: f64 = 75.0;
const BETWEEN_FLIGHTS_S: f64 = 23.0;

/// Pilots read back the orders of the exercise and those of the user; nothing is sent anywhere. The same moment always sounds the same.
pub struct PractiseRadio {
    channels: Vec<Channel>,
    /// The channel of the position held.
    own_channel: Option<usize>,
    reports: Vec<Call>,
    /// `reports` and the answers to the orders, in time order.
    calls: Vec<Call>,
    /// How many orders `calls` answers to: they are only ever added.
    followed: usize,
    is_talking: bool,
}

impl PractiseRadio {
    pub fn new(exercise: &Exercise, chart: &Chart, duration_s: f64) -> PractiseRadio {
        let channel_of = |sector: &str| chart.sector(sector).and_then(|sector| exercise.channels.iter().position(|channel| channel.frequency == sector.frequency));
        let staying = exercise.plans.iter().filter(|plan| plan.previous_sector == plan.next_sector);
        let mut reports = Vec::new();
        for (i, (plan, channel)) in staying.filter_map(|plan| Some((plan, channel_of(&plan.next_sector)?))).enumerate() {
            let starts = (0..).map(|turn| FIRST_REPORT_S + BETWEEN_FLIGHTS_S * i as f64 + REPORT_EVERY_S * turn as f64);
            reports.extend(starts.take_while(|&start_s| start_s < duration_s).map(|start_s| Call { channel, start_s, end_s: start_s + ANSWER_S, voice: voice_of(&plan.callsign) }));
        }
        PractiseRadio { channels: exercise.channels.clone(), own_channel: channel_of(&exercise.position), calls: reports.clone(), reports, followed: 0, is_talking: false }
    }
}

fn voice_of(callsign: &str) -> Voice {
    Voice { name: callsign.to_string(), subject: Some(Subject::Callsign(callsign.to_string())) }
}

/// What the pilots read back, one after the other. Orders of the first second were given before the recording.
fn answers(commands: &[Command], channel: usize) -> Vec<Call> {
    let mut calls: Vec<Call> = Vec::new();
    for command in commands.iter().filter(|command| command.time_s > 0.0) {
        let Subject::Callsign(callsign) = &command.subject else { continue };
        if !matches!(command.order, Order::Assume | Order::Transfer(_) | Order::Level(_) | Order::Heading(_) | Order::Speed(_) | Order::Direct(_)) {
            continue;
        }
        let free_from_s = calls.last().map_or(0.0, |call| call.end_s + GAP_S);
        let start_s = free_from_s.max(command.time_s + ORDER_S);
        calls.push(Call { channel, start_s, end_s: start_s + ANSWER_S, voice: voice_of(callsign) });
    }
    calls
}

impl Radio for PractiseRadio {
    fn note(&self) -> &'static str {
        tr!("practice")
    }

    fn channels(&self) -> &[Channel] {
        &self.channels
    }

    fn set_listening(&mut self, channel: usize, is_listening: bool) {
        self.channels[channel].is_listening = is_listening;
    }

    fn set_transmitting(&mut self, channel: usize, is_transmitting: bool) {
        self.channels[channel].is_speaking = is_transmitting;
    }

    fn hold_to_talk(&mut self, is_held: bool) -> bool {
        std::mem::replace(&mut self.is_talking, is_held) != is_held
    }

    fn is_talking(&self) -> bool {
        self.is_talking
    }

    fn heard(&self, channel: usize, time_s: f64) -> Heard<'_> {
        let begun = &self.calls[..self.calls.partition_point(|call| call.start_s <= time_s)];
        match begun.iter().rev().find(|call| call.channel == channel) {
            Some(call) if time_s < call.end_s => Heard::Voice(&call.voice),
            last => Heard::Quiet { for_s: last.map(|call| time_s - call.end_s) },
        }
    }

    fn follow(&mut self, commands: &[Command]) {
        if commands.len() == self.followed {
            return;
        }
        self.followed = commands.len();
        self.calls.clone_from(&self.reports);
        if let Some(channel) = self.own_channel {
            self.calls.extend(answers(commands, channel));
        }
        self.calls.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    }

    fn calls(&self) -> Vec<(f64, f64)> {
        self.calls.iter().map(|call| (call.start_s, call.end_s)).collect()
    }
}

// ---------------- panel ----------------

const ROW_HEIGHT: f32 = 40.0;
/// After that, how long a channel has been quiet says nothing any more.
const QUIET_TOLD_S: f64 = 120.0;

pub fn note(app: &App) -> String {
    let is_offered = !app.control.srs.is_connected() && app.session.as_ref().is_some_and(Session::is_live);
    app.control.radio().filter(|_| !is_offered).map(|radio| radio.note().to_string()).unwrap_or_default()
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let is_automated = app.is_automated();
    let is_connected = app.control.srs.is_connected();
    if !is_connected && app.session.as_ref().is_some_and(Session::is_live) {
        return offer(app, ui, tr!("Speak with the pilots through SRS."));
    }
    let (Some(session), Some(radio)) = (&app.session, app.control.radio_mut()) else { return ui::panels::message(ui, tr!("No recording is open")) };
    if radio.channels().is_empty() && !is_connected {
        return ui::panels::message(ui, tr!("No radio channel goes with this recording"));
    }
    if let Some(trouble) = radio.trouble().map(str::to_string) {
        let (rect, _) = draw::row(ui, 26.0, Sense::hover());
        draw::put(ui, egui::pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &trouble, draw::body(), theme::WARN, rect.width() - 16.0));
    }
    let is_moving = session.moment.is_playing && !is_automated;
    let mut is_anyone_heard = false;
    for channel in 0..radio.channels().len() {
        is_anyone_heard |= channel_row(ui, radio, channel, session.time_s(), is_moving);
    }
    talk_row(ui, radio);
    if is_connected && settings_row(ui) {
        app.pending.push(Action::ConnectRadio);
    }
    let is_changing = is_moving || radio.is_talking();
    app.control.is_talk_row_shown = true;
    if is_anyone_heard && is_changing {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// A line of text, and the way to the real radio.
fn offer(app: &mut App, ui: &mut Ui, text: &str) {
    ui::panels::message(ui, text);
    let (rect, response) = draw::row(ui, 30.0, Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    ui::icons::paint(ui, own_icon!("microphone"), egui::pos2(rect.left() + 15.0, rect.center().y), 14.0, theme::ICON);
    let label = tr!("Connect the Radio…");
    draw::put(ui, egui::pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, label, draw::body(), theme::TEXT, rect.width() - 36.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if response.clicked() {
        app.pending.push(Action::ConnectRadio);
    }
}

/// Returns whether something is heard there.
fn channel_row(ui: &mut Ui, radio: &mut dyn Radio, index: usize, time_s: f64, is_moving: bool) -> bool {
    let (rect, _) = draw::row(ui, ROW_HEIGHT, Sense::hover());
    let channel = &radio.channels()[index];
    let is_talking = radio.is_talking() && channel.is_speaking;
    let (activity, is_voice) = match radio.heard(index, time_s) {
        _ if is_talking => (tr!("You are speaking").to_string(), true),
        _ if !channel.is_listening => (tr!("Muted").to_string(), false),
        Heard::Voice(voice) => (tr!("{name} is speaking", name = voice.name), true),
        Heard::Quiet { for_s: Some(for_s) } if for_s < QUIET_TOLD_S => (tr!("Quiet for {seconds} s", seconds = for_s as u32), false),
        Heard::Quiet { .. } => (tr!("Quiet").to_string(), false),
    };
    if is_voice {
        ui.painter().rect_filled(rect, 0.0, draw::VOICE_ROW);
    }
    draw::underline(ui, rect);
    let frequency_color = if channel.is_listening { draw::BRIGHT } else { theme::WEAK };
    let frequency_rect = draw::put(ui, egui::pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::figures(ui, &channel.frequency, theme::semibold(14.0), frequency_color));
    // Cmd on macOS
    let tooltip = tr!("Speak on this channel; with {key}, on several at once", key = ui.ctx().format_modifiers(egui::Modifiers::COMMAND));
    let switches = [
        draw::Segment { text: tr!("RX"), is_on: channel.is_listening, fill_on: theme::SEL_BG, tooltip: tr!("Listen to this channel") },
        draw::Segment { text: tr!("TX"), is_on: channel.is_speaking, fill_on: draw::PRIMARY, tooltip: &tooltip },
    ];
    let (switches_rect, clicked) = draw::segments(ui, egui::pos2(rect.right() - 8.0, rect.center().y), ui.id().with(("radio", index)), &switches);
    let mut text_right = switches_rect.left() - 8.0;
    if is_voice {
        let wave = Rect::from_min_size(egui::pos2(text_right - 34.0, rect.center().y - 8.0), Vec2::new(34.0, 16.0));
        draw_wave(ui, wave, is_moving || is_talking);
        text_right = wave.left() - 8.0;
    }
    let text_left = (rect.left() + 78.0).max(frequency_rect.right() + 8.0);
    let line = |text: &str, color: Color32, y: f32| draw::put(ui, egui::pos2(text_left, rect.top() + y), Align2::LEFT_CENTER, draw::cut(ui, text, draw::body(), color, text_right - text_left));
    line(&channel.name, theme::TEXT, 12.5);
    line(&activity, if is_voice { draw::VOICE } else { theme::WEAK }, 27.5);
    let is_listening = channel.is_listening;
    match clicked {
        Some(0) => radio.set_listening(index, !is_listening),
        Some(_) => {
            let before: Vec<bool> = radio.channels().iter().map(|channel| channel.is_speaking).collect();
            let after = speaking_after(&before, index, ui.input(|input| input.modifiers.command));
            for (channel, (is_speaking, was_speaking)) in after.into_iter().zip(before).enumerate().filter(|(_, (is, was))| is != was) {
                radio.set_transmitting(channel, is_speaking);
                // nobody speaks on a channel they do not hear
                if is_speaking && !was_speaking {
                    radio.set_listening(channel, true);
                }
            }
        }
        None => {}
    }
    is_voice
}

/// On which channels one speaks once this one is clicked: on it alone, even when one spoke on several, and on none if it was the only one.
/// `is_added`: it is added to the others, or taken out of them.
fn speaking_after(before: &[bool], clicked: usize, is_added: bool) -> Vec<bool> {
    let is_alone = before.iter().filter(|&&is_speaking| is_speaking).count() == 1 && before[clicked];
    let of = |(index, &was_speaking): (usize, &bool)| match index == clicked {
        true if is_added => !was_speaking,
        true => !is_alone,
        false => is_added && was_speaking,
    };
    before.iter().enumerate().map(of).collect()
}

/// The bars of a voice, those of the mock-up when nothing moves.
pub fn draw_wave(ui: &Ui, rect: Rect, is_moving: bool) {
    const HEIGHTS: [f32; 8] = [4.0, 9.0, 14.0, 7.0, 12.0, 15.0, 8.0, 5.0];
    let time_s = ui.input(|input| input.time) as f32;
    for (i, height) in HEIGHTS.into_iter().enumerate() {
        let swing = if is_moving { 0.65 + 0.35 * (time_s * (7.0 + i as f32 * 1.3) + i as f32 * 2.1).sin() } else { 1.0 };
        let half = height * swing / 2.0;
        ui.painter().vline(rect.left() + 2.0 + 4.0 * i as f32, rect.center().y - half..=rect.center().y + half, Stroke::new(2.0_f32, draw::VOICE));
    }
}

/// Opens the frequencies and the sound. Returns whether it was clicked.
fn settings_row(ui: &mut Ui) -> bool {
    let (rect, response) = draw::row(ui, 28.0, Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    let label = tr!("Frequencies and Sound…");
    ui::icons::paint(ui, own_icon!("settings"), egui::pos2(rect.left() + 15.0, rect.center().y), 13.0, theme::ICON);
    draw::put(ui, egui::pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, label, draw::body(), theme::TEXT, rect.width() - 36.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.clicked()
}

/// Speaks while it is held.
fn talk_row(ui: &mut Ui, radio: &mut dyn Radio) {
    let (rect, response) = draw::row(ui, 30.0, Sense::click_and_drag());
    let mut frequencies = radio.channels().iter().filter(|channel| channel.is_speaking).map(|channel| channel.frequency.as_str());
    let text = match (frequencies.next(), frequencies.next()) {
        (Some(only), None) => match radio.talk_key() {
            Some(key) => tr!("Hold here or {key} to speak on {frequency}", key = key, frequency = only),
            None => tr!("Hold here to speak on {frequency}", frequency = only),
        },
        (Some(_), Some(_)) => tr!("Hold here to speak on several channels").to_string(),
        (None, _) => tr!("Choose TX on a channel to speak").to_string(),
    };
    let can_talk = radio.channels().iter().any(|channel| channel.is_speaking);
    let is_held = can_talk && response.is_pointer_button_down_on();
    if radio.hold_to_talk(is_held) {
        // the channel's row is above: it is drawn already
        ui.ctx().request_repaint();
    }
    if can_talk && (is_held || response.hovered()) {
        ui.painter().rect_filled(rect, 0.0, if is_held { draw::VOICE_ROW } else { theme::HOVER });
    }
    let color = if is_held { draw::VOICE } else { theme::ICON };
    ui::icons::paint(ui, own_icon!("microphone"), egui::pos2(rect.left() + 15.0, rect.center().y), 14.0, color);
    draw::put(ui, egui::pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &text, FontId::proportional(12.0), if is_held { draw::VOICE } else { theme::WEAK }, rect.width() - 36.0));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, can_talk, &text));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(time_s: f64, callsign: &str, order: Order) -> Command {
        Command { time_s, subject: Subject::Callsign(callsign.into()), order }
    }

    fn radio(commands: &[Command]) -> PractiseRadio {
        let channel = |frequency: &str| Channel { frequency: frequency.into(), name: String::new(), is_listening: true, is_speaking: false };
        let sector = picture::chart::Sector { name: "Senaki Approach".into(), code: "SA".into(), frequency: "132.000".into(), limits: Vec::new(), name_position: [0.0, 0.0] };
        let exercise = Exercise { position: "SA".into(), channels: vec![channel("124.000"), channel("132.000")], ..Exercise::default() };
        let mut radio = PractiseRadio::new(&exercise, &Chart { sectors: vec![sector], ..Chart::default() }, 600.0);
        radio.follow(commands);
        radio
    }

    #[test]
    fn who_speaks_on_several_channels_chooses_one_with_a_click() {
        let all = [true, true, true];
        assert_eq!((speaking_after(&all, 1, false), speaking_after(&all, 1, true)), (vec![false, true, false], vec![true, false, true]));
        // the only one is turned off, another one takes its place
        let first = [true, false, false];
        assert_eq!((speaking_after(&first, 0, false), speaking_after(&first, 2, false), speaking_after(&first, 2, true)), (vec![false; 3], vec![false, false, true], vec![true, false, true]));
    }

    #[test]
    fn pilots_read_back_one_after_the_other() {
        let mut radio = radio(&[command(0.0, "OLD1", Order::Assume), command(10.0, "UZI31", Order::Level(30)), command(11.0, "COLT21", Order::Speed(None)), command(11.0, "COLT21", Order::Note("late".into()))]);
        assert_eq!(radio.calls(), [(14.0, 19.0), (20.0, 25.0)]);
        assert_eq!(radio.speaking(15.0), Some(&Subject::Callsign("UZI31".into())));
        assert_eq!((radio.heard(1, 19.5), radio.heard(1, 5.0), radio.heard(0, 15.0)), (Heard::Quiet { for_s: Some(0.5) }, Heard::Quiet { for_s: None }, Heard::Quiet { for_s: None }));
        radio.set_listening(1, false);
        assert_eq!(radio.speaking(15.0), None);
    }

    #[test]
    fn an_order_of_the_user_is_answered() {
        let mut radio = radio(&[]);
        assert!(radio.calls().is_empty());
        radio.follow(&[command(40.0, "UZI31", Order::Heading(Some(90)))]);
        assert_eq!(radio.calls(), [(44.0, 49.0)]);
    }
}
