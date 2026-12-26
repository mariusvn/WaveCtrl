//! What controllers write to each other: to everybody of the side, to a position, or about a flight.

use super::ask;
use crate::app::App;
use crate::control::draw::{self, ButtonKind};
use egui::{Align2, Key, Margin, Rect, Sense, Ui, Vec2, pos2};
use i18n::tr;
use picture::Subject;
use together::{Ask, MemberId, Message, To};
use ui::theme;

const ROW: f32 = 22.0;
const SHOWN: usize = 60;
pub const FOOTER_HEIGHT: f32 = 32.0;

#[derive(Default)]
pub struct State {
    text: String,
    to: To,
    /// The number of the first message that one has not read.
    first_unread: u32,
    /// The last one that was told in the status bar.
    told: u32,
    /// The field takes the keyboard.
    pub asks_focus: bool,
    was_drawn: bool,
}

impl State {
    /// What was written before one came in is no news.
    pub fn begin(&mut self, next_number: u32) {
        (self.first_unread, self.told, self.text) = (next_number, next_number, String::new());
        self.to = To::Everybody;
    }

    /// To write to this position.
    pub fn write_to(&mut self, to: To) {
        (self.to, self.asks_focus) = (to, true);
    }
}

fn unread<'a>(app: &'a App) -> impl Iterator<Item = &'a Message> {
    let shared = super::view(app);
    let you = shared.map(|shared| shared.you);
    shared.into_iter().flat_map(|shared| &shared.room.messages).filter(move |message| message.number >= app.shared.messages.first_unread && Some(message.by) != you)
}

pub fn unread_count(app: &App) -> usize {
    unread(app).count()
}

/// Says a new message in the status bar, for who has closed the panel. Call it at each frame.
pub fn follow(app: &mut App) {
    let Some(shared) = super::view(app) else { return };
    let Some(last) = shared.room.messages.iter().rfind(|message| message.number >= app.shared.messages.told && message.by != shared.you) else { return };
    let (number, text) = (last.number, format!("{}: {}", last.from, last.text));
    app.shared.messages.told = number + 1;
    app.status = Some((text, false));
}

fn to_text(app: &App, to: &To) -> String {
    match to {
        To::Everybody => tr!("Everybody").to_string(),
        To::Position(code) => super::view(app).map_or_else(|| code.clone(), |shared| shared.room.position_name(code).to_string()),
    }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(shared) = super::view(app) else { return };
    if shared.room.messages.is_empty() {
        ui::panels::message(ui, tr!("Nobody wrote yet"));
    }
    let (you, first_unread) = (shared.you, app.shared.messages.first_unread);
    let mut selected = None;
    let mut answer_to: Option<(MemberId, String)> = None;
    let skipped = shared.room.messages.len().saturating_sub(SHOWN);
    for message in &shared.room.messages[skipped..] {
        let is_own = message.by == you;
        let is_new = !is_own && message.number >= first_unread;
        // who holds several positions says as which one they write
        let is_one_of_several = shared.room.member(message.by).is_some_and(|member| member.positions.len() > 1) && !message.position.is_empty();
        let from = if is_own { tr!("you") } else { message.from.as_str() };
        let from = if is_one_of_several { format!("{from} {}", message.position) } else { from.to_string() };
        let from_galley = draw::cut(ui, &from, draw::body(), if is_new { draw::VOICE } else { theme::WEAK }, 90.0);
        // who it is for is only said when it is not for all
        let to = if let To::Position(code) = &message.to { format!("» {}", if shared.is_mine(code) && shared.mine.len() == 1 && !is_own { tr!("you").to_string() } else { shared.room.position_name(code).to_string() }) } else { String::new() };
        let clock = app.session.as_ref().map(|session| session.short_clock(message.time_s)).unwrap_or_default();
        let clock = draw::figures(ui, &clock, draw::body(), theme::WEAK);
        let to_galley = draw::cut(ui, &to, draw::body(), theme::WEAK, 110.0);
        let about = message.about.as_ref().map(|(_, name)| draw::figures(ui, name, theme::semibold(12.0), theme::LINK));
        let left_of_text = 8.0 + from_galley.size().x + 8.0 + if to.is_empty() { 0.0 } else { to_galley.size().x + 8.0 } + about.as_ref().map_or(0.0, |about| about.size().x + 8.0);
        let width = (ui.available_width() - left_of_text - clock.size().x - 16.0).max(60.0);
        let text = ui.painter().layout(message.text.clone(), draw::body(), if is_new { draw::BRIGHT } else { theme::TEXT }, width);
        let (rect, response) = draw::row(ui, (text.size().y + 8.0).max(ROW), Sense::click());
        if is_new {
            ui.painter().rect_filled(rect, 0.0, draw::VOICE_ROW);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, theme::HOVER);
        }
        let first_line = rect.top() + ROW / 2.0;
        let mut left = draw::put(ui, pos2(rect.left() + 8.0, first_line), Align2::LEFT_CENTER, from_galley).right() + 8.0;
        if !to.is_empty() {
            left = draw::put(ui, pos2(left, first_line), Align2::LEFT_CENTER, to_galley).right() + 8.0;
        }
        if let Some(about) = about {
            left = draw::put(ui, pos2(left, first_line), Align2::LEFT_CENTER, about).right() + 8.0;
        }
        ui.painter().galley(pos2(left, rect.top() + 4.0), text, theme::TEXT);
        draw::put(ui, pos2(rect.right() - 8.0, first_line), Align2::RIGHT_CENTER, clock);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{from}: {}", message.text)));
        if response.clicked() {
            match &message.about {
                Some((subject, _)) => selected = Some(subject.clone()),
                None if !is_own => answer_to = Some((message.by, message.position.clone())),
                None => {}
            }
        }
        if !is_own {
            let hint = if message.about.is_some() { tr!("Click to select the flight") } else { tr!("Click to answer") };
            response.on_hover_text(hint);
        }
    }
    // the last one stays in sight
    if unread_count(app) > 0 || !app.shared.messages.was_drawn {
        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
    }
    app.shared.messages.was_drawn = true;
    if let Some((_, position)) = answer_to.filter(|(_, position)| !position.is_empty()) {
        app.shared.messages.write_to(To::Position(position));
    }
    if let Some(subject) = selected {
        select(app, subject);
    }
}

/// The flight that a message is about, under the name it has now.
fn select(app: &mut App, subject: Subject) {
    let found = app.session.as_ref().and_then(|session| match &subject {
        Subject::Track(number) => session.contacts.iter().find(|contact| contact.track.number == *number || contact.track.former_numbers.contains(number)),
        Subject::Callsign(_) => session.contact(&subject),
    });
    let Some((subject, position)) = found.map(|contact| (contact.subject(), contact.track.position)) else {
        app.status = Some((tr!("No radar sees it any more").to_string(), true));
        return;
    };
    app.selected = Some(subject);
    if !app.view.is_visible(app.view.to_screen(position), -40.0) {
        crate::work::centre_on(app, position);
    }
}

/// To whom, what, and a few sentences ready.
pub fn footer(app: &mut App, ui: &mut Ui) {
    let Some(shared) = super::view(app) else { return };
    // one reads what is in sight, once one comes to it
    let (row, _) = draw::row(ui, FOOTER_HEIGHT, Sense::hover());
    let others: Vec<String> = shared.room.positions.iter().map(|position| position.code.clone()).filter(|code| !shared.is_mine(code) && shared.room.holder(code).is_some()).collect();
    if let To::Position(code) = &app.shared.messages.to
        && !others.contains(code)
    {
        app.shared.messages.to = To::Everybody;
    }
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(row.shrink2(Vec2::new(8.0, 5.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    line.spacing_mut().item_spacing.x = 4.0;
    let name = to_text(app, &app.shared.messages.to);
    let to_button = draw::button(&mut line, &name, ButtonKind::Plain, 118.0).on_hover_text(tr!("To whom you write"));
    let mut chosen = None;
    draw::popup(&to_button).show(|ui| {
        draw::menu_title(ui, 220.0, tr!("Write to"));
        if draw::menu_row(ui, 220.0, tr!("Everybody"), "", app.shared.messages.to == To::Everybody) {
            chosen = Some(To::Everybody);
        }
        for code in &others {
            let shared = super::view(app).expect("it is drawn for one");
            let who = shared.room.holder(code).map(|member| member.name.clone()).unwrap_or_default();
            let to = To::Position(code.clone());
            if draw::menu_row(ui, 220.0, shared.room.position_name(code), &who, app.shared.messages.to == to) {
                chosen = Some(to);
            }
        }
    });
    let quick = draw::button(&mut line, "…", ButtonKind::Plain, 30.0).on_hover_text(tr!("Ready sentences"));
    let sentences = [tr!("Approved"), tr!("Unable"), tr!("Stand by"), tr!("Send them to me"), tr!("Too busy, hold them"), tr!("Back in five minutes")];
    let mut said = None;
    draw::popup(&quick).show(|ui| {
        draw::menu_title(ui, 200.0, tr!("Ready sentences"));
        for sentence in sentences {
            if draw::menu_row(ui, 200.0, sentence, "", false) {
                said = Some(sentence.to_string());
            }
        }
    });
    let room = line.available_rect_before_wrap();
    let selected_name = app.selected.as_ref().and_then(|subject| app.session.as_ref()?.contact(subject)).map(picture::Contact::name);
    let hint = selected_name.as_ref().map_or_else(|| tr!("Write a message").to_string(), |name| tr!("About {name}", name = name));
    let field = Rect::from_min_max(pos2(room.left(), row.top() + 5.0), pos2(row.right() - 8.0, row.bottom() - 5.0));
    let editor = egui::TextEdit::singleline(&mut app.shared.messages.text).id_salt("message").hint_text(hint).margin(Margin::symmetric(7, 3)).desired_width(field.width());
    let response = ui.put(field, editor);
    if std::mem::take(&mut app.shared.messages.asks_focus) || chosen.is_some() {
        response.request_focus();
    }
    if let Some(chosen) = chosen {
        app.shared.messages.to = chosen;
    }
    if response.gained_focus() || said.is_some() {
        app.shared.messages.first_unread = super::view(app).map_or(0, |shared| shared.room.next_number);
    }
    if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) && !app.shared.messages.text.trim().is_empty() {
        said = Some(std::mem::take(&mut app.shared.messages.text));
        // a conversation goes on
        response.request_focus();
    }
    if let Some(text) = said {
        let about = app.selected.clone().zip(selected_name);
        let to = app.shared.messages.to.clone();
        app.shared.messages.first_unread = super::view(app).map_or(0, |shared| shared.room.next_number);
        ask(app, Ask::Say { to, about, text });
    }
}
