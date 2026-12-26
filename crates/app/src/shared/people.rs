//! Who is there: positions, people, their link, who speaks. Holding the microphone of a row speaks to them at once.

use super::voice::{Line, Speaker};
use super::{Shared, ask};
use crate::action::Action;
use crate::app::App;
use crate::control::draw::{self, ButtonKind, own_icon};
use egui::{Align2, Color32, Rect, Sense, Ui, Vec2, pos2};
use i18n::tr;
use together::{Ask, Member, Then, To};
use ui::keymap::Action as _;
use ui::theme;

const ROW: f32 = 24.0;

pub fn note(app: &App) -> String {
    let Some(shared) = super::view(app) else { return String::new() };
    let there = shared.room.members.iter().filter(|member| member.lost_unix_s.is_none()).count();
    if there == 1 { tr!("you are alone").to_string() } else { tr!("{count} on your side", count = there) }
}

enum Asked {
    Speak(Line),
    Write(To),
    Remove(u32),
    Tune(String, String),
    /// Of one's own positions: these and no other, the main one first.
    Work(Vec<String>),
    /// The dialog, without this one: it has flights, and one says what becomes of them.
    Close(String),
    /// Speaks to the pilots on these frequencies alone.
    SpeakOn(Vec<String>),
}

fn state_of(shared: &Shared, member: &Member) -> (String, Color32) {
    if let Some(lost_s) = member.lost_unix_s {
        let since_s = ui::splash::unix_now().saturating_sub(lost_s);
        return (tr!("{name}, link lost for {time}", name = member.name, time = crate::work::duration_text(since_s as f64)), theme::WARN);
    }
    if member.id == shared.you { (tr!("you").to_string(), theme::WEAK) } else { (member.name.clone(), theme::WEAK) }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let mut asked = None;
    let mut held = None;
    {
        let Some(shared) = super::view(app) else { return };
        let room = &shared.room;
        let is_host = room.member(shared.you).is_some_and(|member| member.is_host);
        let has_radio = app.control.srs.is_connected();
        // one's own first, the main one before the others
        let place_of = |code: &String| shared.mine.iter().position(|mine| mine == code).unwrap_or(usize::MAX);
        let mut held_positions: Vec<_> = room.positions.iter().filter_map(|position| Some((position, room.holder(&position.code)?))).collect();
        held_positions.sort_by_key(|(position, _)| place_of(&position.code));
        let has_several = shared.mine.len() > 1;
        let flights_of = |code: &str| app.session.as_ref().map_or(0, |session| session.contacts.iter().filter(|contact| contact.work.handover.holder.as_deref() == Some(code)).count());
        let frequencies_of = |codes: &[String]| -> Vec<String> { codes.iter().filter_map(|code| room.position(code)).flat_map(|position| position.frequencies()).map(str::to_string).collect() };
        for (position, member) in held_positions {
            let is_you = member.id == shared.you;
            let speaker = app.shared.voice.speaker(member.id);
            let is_ours = member.positions.first().is_some_and(|first| *first == position.code);
            // a voice is shown once, on the main position of who speaks
            let speaker = speaker.filter(|_| is_ours);
            let (rect, response) = draw::row(ui, ROW, Sense::click());
            let is_menu_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
            if speaker.is_some() {
                ui.painter().rect_filled(rect, 0.0, draw::VOICE_ROW);
            } else if response.hovered() || is_menu_open {
                ui.painter().rect_filled(rect, 0.0, theme::HOVER);
            }
            let middle = rect.center().y;
            let mut right = rect.right() - 8.0;
            if !is_you && member.lost_unix_s.is_none() {
                let place = Rect::from_center_size(pos2(right - 9.0, middle), Vec2::splat(20.0));
                if microphone(ui, place, &position.code, app.shared.voice.is_speaking_to(&Line::Position(position.code.clone())), &position.name) {
                    held = Some(Line::Position(position.code.clone()));
                }
            }
            right -= 26.0;
            let (mut state, color) = state_of(shared, member);
            let flights = if is_you && has_several { flights_of(&position.code) } else { 0 };
            if flights > 0 {
                state = tr!("you, {flights}", flights = crate::control::aircraft_text(flights));
            }
            let person = draw::put(ui, pos2(right, middle), Align2::RIGHT_CENTER, draw::cut(ui, &state, draw::body(), color, if member.lost_unix_s.is_some() { 170.0 } else { 100.0 }));
            right = person.left() - 8.0;
            if speaker.is_some() {
                let wave = Rect::from_min_size(pos2(right - 34.0, middle - 8.0), Vec2::new(34.0, 16.0));
                crate::control::radio::draw_wave(ui, wave, !app.is_automated());
                right = wave.left() - 8.0;
            }
            let person_left = right;
            let all = draw::figures(ui, &position.frequency, draw::body(), theme::WEAK);
            let name_width = draw::figures(ui, &position.name, draw::body(), theme::TEXT).size().x;
            // the first one alone when there is no room for all
            let has_room = rect.left() + 8.0 + name_width + 8.0 + all.size().x < person_left;
            let frequency = if has_room { all } else { draw::figures(ui, position.frequencies().next().unwrap_or_default(), draw::body(), theme::WEAK) };
            let name_room = right - 8.0 - frequency.size().x - rect.left() - 8.0;
            let name_color = match speaker {
                Some(Speaker { is_for_all: false }) => draw::VOICE,
                _ if is_you => draw::BRIGHT,
                _ => theme::TEXT,
            };
            let name = draw::put(ui, pos2(rect.left() + 8.0, middle), Align2::LEFT_CENTER, draw::cut(ui, &position.name, draw::body(), name_color, name_room.max(60.0)));
            if name.right() + 8.0 + frequency.size().x < right {
                draw::put(ui, pos2(name.right() + 8.0, middle), Align2::LEFT_CENTER, frequency);
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} {} {state}", position.name, position.frequency)));
            draw::popup(&response).show(|ui| {
                const MENU: f32 = 210.0;
                draw::menu_title(ui, MENU, &position.name);
                if !is_you && draw::menu_row(ui, MENU, tr!("Write a Message"), "", false) {
                    asked = Some(Asked::Write(To::Position(position.code.clone())));
                }
                for frequency in position.frequencies().filter(|_| has_radio && !is_you) {
                    if draw::menu_row(ui, MENU, tr!("Listen to Their Frequency"), frequency, false) {
                        asked = Some(Asked::Tune(frequency.to_string(), position.name.clone()));
                    }
                }
                if is_host && !is_you && draw::menu_row(ui, MENU, tr!("Remove from the Session"), "", false) {
                    asked = Some(Asked::Remove(member.id));
                }
                if is_you && has_several {
                    if has_radio {
                        if draw::menu_row(ui, MENU, tr!("Speak Here Only"), "", false) {
                            asked = Some(Asked::SpeakOn(frequencies_of(std::slice::from_ref(&position.code))));
                        }
                        if draw::menu_row(ui, MENU, tr!("Speak on All of Yours"), "", false) {
                            asked = Some(Asked::SpeakOn(frequencies_of(&shared.mine)));
                        }
                    }
                    let others: Vec<String> = shared.mine.iter().filter(|code| **code != position.code).cloned().collect();
                    if !is_ours && draw::menu_row(ui, MENU, tr!("Make It the Main One"), "", false) {
                        asked = Some(Asked::Work([position.code.clone()].into_iter().chain(others.iter().cloned()).collect()));
                    }
                    if draw::menu_row(ui, MENU, tr!("Close This Position"), "", false) {
                        asked = Some(if flights > 0 { Asked::Close(position.code.clone()) } else { Asked::Work(others) });
                    }
                }
                if is_you && draw::menu_row(ui, MENU, Action::ChoosePosition.label(), "", false) {
                    app.shared.voice.asks_position.set(true);
                }
            });
        }
        for member in room.members.iter().filter(|member| member.positions.is_empty()) {
            let (rect, _) = draw::row(ui, ROW, Sense::hover());
            let (state, color) = state_of(shared, member);
            if app.shared.voice.speaker(member.id).is_some() {
                ui.painter().rect_filled(rect, 0.0, draw::VOICE_ROW);
            }
            draw::put(ui, pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, tr!("Watching"), draw::body(), theme::WEAK, 120.0));
            draw::put(ui, pos2(rect.right() - 34.0, rect.center().y), Align2::RIGHT_CENTER, draw::cut(ui, &state, draw::body(), color, 180.0));
        }
        if shared.own().is_none() {
            let (rect, _) = draw::row(ui, 34.0, Sense::hover());
            let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 6.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            if draw::button(&mut line, Action::ChoosePosition.label(), ButtonKind::Primary, 200.0).clicked() {
                app.shared.voice.asks_position.set(true);
            }
        }
        // the line that the key speaks to
        let line = app.shared.voice.line_of_key();
        let (rect, response) = draw::row(ui, 30.0, Sense::click_and_drag());
        let is_held = response.is_pointer_button_down_on();
        if is_held {
            held = Some(line.clone());
        }
        let is_speaking = app.shared.voice.is_speaking_to(&line);
        if is_speaking || response.hovered() {
            ui.painter().rect_filled(rect, 0.0, if is_speaking { draw::VOICE_ROW } else { theme::HOVER });
        }
        let answers = app.shared.voice.answers();
        let color = if is_speaking || answers { draw::VOICE } else { theme::WEAK };
        let text = match (&line, is_speaking) {
            _ if app.shared.voice.trouble().is_some() => app.shared.voice.trouble().unwrap_or_default(),
            (Line::Everybody, true) => tr!("You speak to everybody").to_string(),
            (Line::Position(code), true) => tr!("You speak to {position}", position = room.position_name(code)),
            (Line::Everybody, false) => tr!("Hold T to speak to everybody").to_string(),
            (Line::Position(code), false) => tr!("Hold T to answer {position}", position = room.position_name(code)),
        };
        let color = if app.shared.voice.trouble().is_some() { theme::WARN } else { color };
        ui::icons::paint(ui, own_icon!("microphone"), pos2(rect.left() + 15.0, rect.center().y), 14.0, color);
        draw::put(ui, pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &text, draw::body(), color, rect.width() - 36.0));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text));
        response.on_hover_text(tr!("Your own line between controllers: pilots do not hear it"));
    }
    if let Some(line) = held {
        asked = Some(Asked::Speak(line));
    }
    match asked {
        Some(Asked::Speak(line)) => app.shared.voice.hold(line),
        Some(Asked::Write(to)) => {
            app.panels().show(crate::mode::Panel::Messages as usize);
            app.shared.messages.write_to(to);
        }
        Some(Asked::Remove(id)) => ask(app, Ask::Remove(id)),
        Some(Asked::SpeakOn(frequencies)) => app.control.srs.speak_on(&frequencies),
        Some(Asked::Work(positions)) => super::work_as(app, positions, Then::KeepThem),
        Some(Asked::Close(code)) => super::close_dialog(app, &code),
        Some(Asked::Tune(frequency, name)) => app.control.srs.listen_to(&frequency, &name),
        None => {}
    }
    if app.shared.voice.asks_position.take() {
        super::positions_dialog(app);
    }
}

/// Returns whether it is held.
fn microphone(ui: &mut Ui, place: Rect, code: &str, is_speaking: bool, name: &str) -> bool {
    let response = ui.interact(place, ui.id().with(("microphone", code)), Sense::click_and_drag());
    let is_held = response.is_pointer_button_down_on();
    if is_held || is_speaking || response.hovered() {
        ui.painter().rect_filled(place, 3.0, if is_held || is_speaking { draw::PRIMARY } else { theme::HOVER });
    }
    ui::icons::paint(ui, own_icon!("microphone"), place.center(), 13.0, if is_held || is_speaking { Color32::WHITE } else { theme::ICON });
    let hint = tr!("Hold to speak to {position}", position = name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &hint));
    response.on_hover_text(hint);
    is_held
}
