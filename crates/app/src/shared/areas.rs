//! The ranges and the other areas that controllers keep: who has them, whether they are hot, who is in them. An area is lent as a flight is
//! given, and only its holder changes it.

use super::{Shared, ask};
use crate::app::App;
use crate::control::draw::{self, ButtonKind};
use crate::session::Session;
use egui::{Align2, Color32, Key, Margin, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2};
use i18n::tr;
use picture::{Area, AreaState, Contact, ControlState};
use together::Ask;
use ui::theme;

pub const HOT: Color32 = Color32::from_rgb(0xff, 0xd8, 0x4a);
pub const CLOSED: Color32 = Color32::from_rgb(0xee, 0x7a, 0x72);
pub const ASKED: Color32 = Color32::from_rgb(0xff, 0x9a, 0xb8);
const CHIP: f32 = 52.0;
const ROW: f32 = 24.0;
/// Those that a search finds, beside those that matter now.
const MOST_FOUND: usize = 8;

#[derive(Default)]
pub struct State {
    search: String,
    /// The one whose card is open, as it is being changed.
    pub open: Option<Card>,
}

/// An area being looked at or changed; what is typed is only sent once it is whole.
pub struct Card {
    pub name: String,
    until: String,
    frequency: String,
    note: String,
    at: egui::Pos2,
    is_new: bool,
}

impl Card {
    pub fn of(area: &Area, at: egui::Pos2) -> Card {
        Card { name: area.name.clone(), until: area.until_s.map(clock_text).unwrap_or_default(), frequency: area.frequency.clone(), note: area.note.clone(), at, is_new: true }
    }
}

/// "10:30".
pub fn clock_text(second: u32) -> String {
    format!("{:02}:{:02}", second / 3600 % 24, second / 60 % 60)
}

/// "10:30", "1030", "+45" minutes from now; none for anything else.
pub fn read_clock(typed: &str, now_s: u32) -> Option<u32> {
    let typed = typed.trim();
    if let Some(minutes) = typed.strip_prefix('+') {
        return minutes.trim().parse::<u32>().ok().filter(|&minutes| minutes < 24 * 60).map(|minutes| (now_s / 60 + minutes) * 60 % 86_400);
    }
    let digits: String = typed.chars().filter(char::is_ascii_digit).collect();
    if !typed.chars().all(|letter| letter.is_ascii_digit() || matches!(letter, ':' | 'h' | 'H' | '.')) || !(3..=4).contains(&digits.len()) {
        return None;
    }
    let (hours, minutes) = digits.split_at(digits.len() - 2);
    let (hours, minutes) = (hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 3600 + minutes * 60)
}

pub fn state_text(area: &Area) -> (&'static str, Color32) {
    match area.state {
        AreaState::Closed => (tr!("Closed"), CLOSED),
        AreaState::Hot => (tr!("Hot"), HOT),
        AreaState::Cold if area.asked_by.is_some() => (tr!("Asked"), ASKED),
        AreaState::Cold => (tr!("Cold"), theme::WEAK),
    }
}

/// Those who are cleared in it, wherever they are now.
pub fn users<'a>(session: &'a Session, area: &'a str) -> impl Iterator<Item = &'a Contact> {
    session.contacts.iter().filter(move |contact| contact.work.handover.is_cleared_on(area))
}

/// Whether its time is over, by the clock of the mission.
pub fn is_over_time(session: &Session, area: &Area) -> bool {
    let now_s = session.second_of_day(session.time_s());
    // half a day away is the other side of midnight
    area.state == AreaState::Hot && area.until_s.is_some_and(|until_s| (now_s + 86_400 - until_s) % 86_400 < 43_200)
}

pub fn note(app: &App) -> String {
    let Some(shared) = super::view(app) else { return String::new() };
    let hot = shared.room.areas.iter().filter(|area| area.state == AreaState::Hot).count();
    tr!("{hot} hot of {all}", hot = hot, all = shared.room.areas.len())
}

fn chip(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0_f32, color.gamma_multiply(0.55)), StrokeKind::Inside);
    draw::put(ui, rect.center(), Align2::CENTER_CENTER, draw::cut(ui, text, draw::small(), color, rect.width() - 6.0));
}

fn row(ui: &mut Ui, session: &Session, shared: &Shared, area: &Area, is_open: bool) -> egui::Response {
    let (rect, response) = draw::row(ui, ROW, Sense::click());
    if is_open || response.hovered() {
        ui.painter().rect_filled(rect, 0.0, if is_open { theme::SEL_BG } else { theme::HOVER });
    }
    let middle = rect.center().y;
    let (state, color) = state_text(area);
    chip(ui, Rect::from_min_size(pos2(rect.left() + 8.0, middle - 8.5), Vec2::new(CHIP, 17.0)), state, color);
    let is_over = is_over_time(session, area);
    let until = area.until_s.filter(|_| area.state != AreaState::Cold).map(|until_s| tr!("until {time}", time = clock_text(until_s))).unwrap_or_default();
    let until = draw::put(ui, pos2(rect.right() - 8.0, middle), Align2::RIGHT_CENTER, draw::figures(ui, &until, draw::body(), if is_over { theme::WARN } else { theme::WEAK }));
    let name = draw::put(ui, pos2(rect.left() + 8.0 + CHIP + 8.0, middle), Align2::LEFT_CENTER, draw::figures(ui, &area.name, theme::semibold(12.0), theme::TEXT));
    let names: Vec<String> = users(session, &area.name).map(Contact::name).collect();
    let (detail, detail_color) = if !names.is_empty() {
        (names.join(", "), theme::TEXT)
    } else if !area.note.is_empty() {
        (area.note.clone(), theme::WEAK)
    } else if shared.is_mine(&area.holder) {
        (String::new(), theme::WEAK)
    } else {
        (shared.room.position_name(&area.holder).to_string(), theme::WEAK)
    };
    let left = name.right() + 8.0;
    if until.left() - left > 24.0 {
        draw::put(ui, pos2(left, middle), Align2::LEFT_CENTER, draw::cut(ui, &detail, draw::body(), detail_color, until.left() - 8.0 - left));
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, is_open, format!("{} {state} {detail}", area.name)));
    response
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let mut search = std::mem::take(&mut app.shared.areas.search);
    let (Some(session), Some(shared)) = (&app.session, super::view(app)) else { return };
    let open_name = app.shared.areas.open.as_ref().map(|card| card.name.as_str());
    let wanted = search.trim().to_uppercase().replace(' ', "");
    let is_wanted = |area: &&Area| !wanted.is_empty() && area.name.replace([' ', '-'], "").contains(&wanted.replace('-', ""));
    let matters = |area: &&Area| area.state != AreaState::Cold || area.asked_by.is_some() || open_name == Some(area.name.as_str()) || shared.is_mine(&area.holder) && area.holder != area.owner;
    let rank = |area: &Area| match (area.asked_by.is_some(), area.state) {
        (true, _) => 0,
        (_, AreaState::Hot) => 1,
        (_, AreaState::Closed) => 2,
        (_, AreaState::Cold) => 3,
    };
    let mut shown: Vec<&Area> = shared.room.areas.iter().filter(|area| if wanted.is_empty() { matters(area) } else { is_wanted(area) }).collect();
    shown.sort_by_key(|area| (rank(area), area.name.clone()));
    if !wanted.is_empty() {
        shown.truncate(MOST_FOUND);
    }
    let mut opened = None;
    for area in &shown {
        let response = row(ui, session, shared, area, open_name == Some(area.name.as_str()));
        if response.clicked() {
            opened = Some(Card::of(area, response.rect.left_top()));
        }
    }
    if shown.is_empty() {
        ui::panels::message(ui, if shared.room.areas.is_empty() { tr!("No area yet: draw a zone on the map, then make it one") } else if wanted.is_empty() { tr!("All are cold") } else { tr!("No area of this name") });
    }
    if !shared.room.areas.is_empty() {
        let (rect, _) = draw::row(ui, 32.0, Sense::hover());
        let field = rect.shrink2(Vec2::new(8.0, 4.0));
        let hint = tr!("Find one of the {count}", count = shared.room.areas.len());
        let response = ui.put(field, egui::TextEdit::singleline(&mut search).id_salt("find-area").hint_text(hint).margin(Margin::symmetric(7, 4)).desired_width(field.width()));
        if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) && let [only, ..] = shown[..] {
            opened = Some(Card::of(only, field.left_top()));
        }
    }
    app.shared.areas.search = search;
    if let Some(card) = opened {
        let is_same = app.shared.areas.open.as_ref().is_some_and(|open| open.name == card.name);
        app.shared.areas.open = (!is_same).then_some(card);
    }
    show_card(app, ui.ctx());
}

/// The card of the area that is open, left of the column. Also opened from the map.
pub fn show_card(app: &mut App, ctx: &egui::Context) {
    const WIDTH: f32 = 300.0;
    let Some(mut card) = app.shared.areas.open.take() else { return };
    let (Some(session), Some(shared)) = (&app.session, super::view(app)) else { return };
    let Some(area) = shared.room.areas.iter().find(|area| area.name == card.name) else { return };
    let is_mine = shared.is_mine(&area.holder) || shared.room.holder(&area.holder).is_none() && shared.own().is_some();
    let now_s = session.second_of_day(session.time_s());
    let window = ctx.content_rect();
    let left = if card.at.x - WIDTH - 8.0 > window.left() + 40.0 { card.at.x - WIDTH - 8.0 } else { card.at.x + 12.0 };
    let place = pos2(left, card.at.y.min(window.bottom() - 330.0).max(window.top() + 80.0));
    let (mut changed, mut is_closed) = (None, false);
    let users: Vec<(picture::Subject, String)> = users(session, &area.name).map(|contact| (contact.subject(), contact.name())).collect();
    let mut selected = None;
    let shown = egui::Area::new(egui::Id::new("area-card")).order(egui::Order::Foreground).fixed_pos(place).constrain(true).show(ctx, |ui| {
        let frame = egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, draw::OUTLINE)).corner_radius(3).shadow(ctx.global_style().visuals.window_shadow);
        frame.show(ui, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            draw::menu_title(ui, WIDTH, &area.name);
            let holder = if area.holder == area.owner || area.owner.is_empty() { super::who_text(shared, &area.holder) } else { tr!("{holder}, lent by {owner}", holder = super::who_text(shared, &area.holder), owner = shared.room.position_name(&area.owner)) };
            crate::widgets::pair(ui, 82.0, tr!("Kept by"), &holder, theme::TEXT);
            if !users.is_empty() {
                let names: Vec<&str> = users.iter().map(|(_, name)| name.as_str()).collect();
                crate::widgets::pair(ui, 82.0, tr!("There"), &names.join(", "), theme::TEXT);
            }
            if let (Some(floor), Some(ceiling)) = (area.floor_ft, area.ceiling_ft) {
                crate::widgets::pair(ui, 82.0, tr!("Levels"), &format!("{} – {}", crate::widgets::feet(floor.into()), crate::widgets::feet(ceiling.into())), theme::TEXT);
            }
            ui.add_space(4.0);
            if is_mine {
                let (rect, _) = draw::row(ui, 30.0, Sense::hover());
                let choice = |text, state, fill_on| draw::Segment { text, is_on: area.state == state, fill_on, tooltip: "" };
                let states = [AreaState::Cold, AreaState::Hot, AreaState::Closed];
                let segments = [choice(tr!("Cold"), states[0], theme::SEL_BG), choice(tr!("Hot"), states[1], Color32::from_rgb(0x5c, 0x4c, 0x14)), choice(tr!("Closed"), states[2], Color32::from_rgb(0x5a, 0x24, 0x22))];
                let (_, clicked) = draw::segments(ui, pos2(rect.right() - 8.0, rect.center().y), ui.id().with("area-state"), &segments);
                draw::put(ui, pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, tr!("It is"), draw::body(), theme::WEAK, 80.0));
                if let Some(index) = clicked {
                    let until_s = if states[index] == AreaState::Cold { None } else { area.until_s };
                    changed = Some(Area { state: states[index], until_s, ..area.clone() });
                }
                let texts = [(tr!("Until"), &mut card.until, "10:30, +45"), (tr!("Frequency"), &mut card.frequency, "228.000"), (tr!("Note"), &mut card.note, tr!("People on the ground…"))];
                for (index, (name, text, hint)) in texts.into_iter().enumerate() {
                    let (rect, _) = draw::row(ui, 28.0, Sense::hover());
                    draw::put(ui, pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, name, draw::body(), theme::WEAK, 80.0));
                    let field = Rect::from_min_max(pos2(rect.left() + 98.0, rect.top() + 2.0), pos2(rect.right() - 8.0, rect.bottom() - 2.0));
                    let response = ui.put(field, egui::TextEdit::singleline(text).id_salt(("area", index)).hint_text(hint).margin(Margin::symmetric(7, 4)).desired_width(field.width()));
                    let is_wrong = index == 0 && !text.trim().is_empty() && read_clock(text, now_s).is_none();
                    if is_wrong && !response.has_focus() {
                        ui::dialog::mark_invalid(ui, &response);
                    }
                    if response.lost_focus() && !is_wrong {
                        let mut new = changed.take().unwrap_or_else(|| area.clone());
                        match index {
                            0 => {
                                new.until_s = read_clock(text, now_s);
                                *text = new.until_s.map(clock_text).unwrap_or_default();
                            }
                            1 => new.frequency = text.trim().to_string(),
                            _ => new.note = text.trim().to_string(),
                        }
                        changed = Some(new).filter(|new| new != area);
                    }
                }
            } else {
                let (state, color) = state_text(area);
                crate::widgets::pair(ui, 82.0, tr!("It is"), state, color);
                if !area.frequency.is_empty() {
                    crate::widgets::pair(ui, 82.0, tr!("Frequency"), &area.frequency, theme::TEXT);
                }
                if !area.note.is_empty() {
                    crate::widgets::pair(ui, 82.0, tr!("Note"), &area.note, theme::TEXT);
                }
            }
            let (rect, _) = draw::row(ui, 34.0, Sense::hover());
            let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 6.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            line.spacing_mut().item_spacing.x = 4.0;
            if is_mine {
                if area.holder != area.owner && !area.owner.is_empty() && draw::button(&mut line, &tr!("Give Back to {position}", position = shared.room.position_name(&area.owner)), ButtonKind::Primary, 180.0).clicked() {
                    changed = Some(Area { holder: area.owner.clone(), state: AreaState::Cold, until_s: None, ..area.clone() });
                }
                let lend = draw::button(&mut line, tr!("Lend…"), ButtonKind::Plain, 90.0);
                draw::popup(&lend).show(|ui| {
                    draw::menu_title(ui, 230.0, tr!("Lend to"));
                    let others: Vec<_> = shared.room.positions.iter().filter(|position| position.code != area.holder && shared.room.holder(&position.code).is_some()).collect();
                    if others.is_empty() {
                        draw::menu_row(ui, 230.0, tr!("Nobody else is there"), "", false);
                    }
                    for position in others {
                        if draw::menu_row(ui, 230.0, &position.name, &position.frequency, false) {
                            changed = Some(Area { holder: position.code.clone(), ..area.clone() });
                        }
                    }
                });
            } else if let Some(own) = super::desk(app).and_then(|desk| desk.for_areas().map(str::to_string)) {
                let has_asked = area.asked_by.as_deref().is_some_and(|code| shared.is_mine(code));
                if has_asked {
                    if draw::button(&mut line, tr!("Do Not Ask Any More"), ButtonKind::Plain, 170.0).clicked() {
                        changed = Some(Area { asked_by: None, ..area.clone() });
                    }
                } else {
                    let text = if shared.is_mine(&area.owner) { tr!("Ask It Back") } else { tr!("Ask for It") };
                    if draw::button(&mut line, text, ButtonKind::Primary, 170.0).clicked() {
                        // the one that lent it is the one that gets it back
                        let asked_by = if shared.is_mine(&area.owner) { area.owner.clone() } else { own };
                        changed = Some(Area { asked_by: Some(asked_by), ..area.clone() });
                    }
                }
            }
            if let Some((subject, name)) = users.first()
                && draw::button(&mut line, &tr!("Select {name}", name = name), ButtonKind::Plain, 130.0).clicked()
            {
                selected = Some(subject.clone());
            }
        });
    });
    let pointer_is_away = shown.response.clicked_elsewhere() && ctx.input(|input| input.pointer.any_click());
    // a list of its own is open over it, or it was just opened by this click
    is_closed |= pointer_is_away && !std::mem::take(&mut card.is_new) && !egui::Popup::is_any_open(ctx) || ctx.input(|input| input.key_pressed(Key::Escape));
    card.is_new = false;
    if let Some(area) = changed {
        ask(app, Ask::Area(area));
        ctx.request_repaint();
    }
    if selected.is_some() {
        app.selected = selected;
    }
    if !is_closed && app.shared.areas.open.is_none() {
        app.shared.areas.open = Some(card);
    }
}

/// A flight and an area that do not go together: what the alerts say.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub contact: usize,
    pub area: String,
    pub text: String,
    /// Who decides of the area, and whether it is hot or closed.
    pub keeper: String,
    /// It was cleared there, and its time is over.
    pub is_late: bool,
}

/// Seconds ahead that one looks for who is about to enter.
const AHEAD_S: f64 = 90.0;

/// Who goes into an area that is hot or closed without being cleared in it, who is out of theirs, who should be gone. Only of flights that one
/// holds, or of areas that one keeps.
pub fn warnings(session: &Session) -> Vec<Warning> {
    let Some(shared) = &session.shared else { return Vec::new() };
    let mut warnings = Vec::new();
    for area in shared.room.areas.iter().filter(|area| area.state != AreaState::Cold && area.limits.len() > 2) {
        let is_kept = shared.is_mine(&area.holder);
        for (index, contact) in session.contacts.iter().enumerate() {
            let track = &contact.track;
            if track.coasting_s.is_some() || !(is_kept || contact.work.state == ControlState::Assumed) {
                continue;
            }
            let is_cleared = contact.work.handover.is_cleared_on(&area.name);
            let is_in = area.contains(track.position, track.altitude_ft);
            let ahead = [track.position[0] + track.velocity_mps[0] * AHEAD_S, track.position[1] + track.velocity_mps[1] * AHEAD_S];
            let text = match (is_cleared, is_in) {
                (false, true) => tr!("In {area}, not cleared", area = area.name),
                (false, false) if track.has_velocity && area.contains(ahead, track.altitude_ft) => tr!("About to enter {area}", area = area.name),
                (true, true) if is_over_time(session, area) => tr!("Still in {area} after its time", area = area.name),
                _ => continue,
            };
            let keeper = format!("{}, {}", state_text(area).0, super::who_text(shared, &area.holder));
            warnings.push(Warning { contact: index, area: area.name.clone(), text, keeper, is_late: is_cleared });
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_read_as_people_write_them() {
        let now_s = 9 * 3600 + 42 * 60 + 18;
        let read = |typed| read_clock(typed, now_s).map(clock_text);
        assert_eq!([read("10:30"), read("1030"), read("930"), read("9h30"), read("+45"), read("+900")].map(Option::unwrap), ["10:30", "10:30", "09:30", "09:30", "10:27", "00:42"]);
        assert!(["", "ten", "25:00", "10:75", "+", "12", "12345", "-5"].iter().all(|typed| read(typed).is_none()));
    }
}
