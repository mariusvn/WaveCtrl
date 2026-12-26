//! What the neighbours ask and nobody answered yet.

use super::draw::{self, ButtonKind};
use crate::app::App;
use crate::session::Session;
use egui::{Align2, Sense, Ui, Vec2};
use i18n::tr;
use picture::flight::Ask;
use picture::{Order, Subject};
use ui::theme;

const HEIGHT: f32 = 88.0;

/// The oldest first.
fn open_asks(session: &Session) -> Vec<(&Subject, &Ask)> {
    let mut asks: Vec<(&Subject, &Ask)> = session.works.iter().filter_map(|(subject, work)| Some((subject, work.ask.as_ref()?))).collect();
    asks.sort_by(|a, b| a.1.since_s.total_cmp(&b.1.since_s));
    asks
}

pub fn note(app: &App) -> String {
    let count = if crate::shared::view(app).is_some() { crate::shared::coordination::count(app) } else { asked_count(app) };
    if count > 0 { tr!("{count} to answer", count = count) } else { String::new() }
}

fn asked_count(app: &App) -> usize {
    app.session.as_ref().map_or(0, |session| session.works.values().filter(|work| work.ask.is_some()).count())
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(session) = &app.session else { return ui::panels::message(ui, tr!("No recording is open")) };
    let asks = open_asks(session);
    if asks.is_empty() {
        return ui::panels::message(ui, tr!("Nothing to answer"));
    }
    let mut answer = None;
    let mut selected = None;
    let mut hovered = None;
    for (subject, ask) in asks {
        let (rect, _) = draw::row(ui, HEIGHT, Sense::hover());
        if ui.rect_contains_pointer(rect) {
            hovered = Some(subject.clone());
        }
        if app.hovered.as_ref() == Some(subject) {
            ui.painter().rect_filled(rect, 0.0, theme::HOVER);
        }
        draw::underline(ui, rect);
        let plan = session.plans.iter().find(|plan| matches!(subject, Subject::Callsign(callsign) if *callsign == plan.callsign));
        let contact = super::find_contact(&session.contacts, subject);
        let work = &session.works[subject];
        // who asks, about whom, since when
        let middle = rect.top() + 16.0;
        let since = tr!("{time} ago", time = crate::work::duration_text(session.time_s() - ask.since_s));
        let since_rect = draw::put(ui, egui::pos2(rect.right() - 8.0, middle), Align2::RIGHT_CENTER, draw::figures(ui, &since, draw::body(), theme::WEAK));
        let name = match subject {
            Subject::Callsign(callsign) => callsign.clone(),
            Subject::Track(_) => contact.map(picture::Contact::name).unwrap_or_default(),
        };
        let name_rect = draw::put(ui, egui::pos2(rect.left() + 8.0, middle), Align2::LEFT_CENTER, draw::figures(ui, &name, theme::semibold(12.0), theme::TEXT));
        let on_name = ui.interact(name_rect.expand2(Vec2::new(2.0, 3.0)), ui.id().with(("asked", &name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if on_name.clicked() {
            selected = Some(subject.clone());
        }
        let who = tr!("{sector} asks", sector = super::sector_name(&app.chart, &ask.sector));
        let who_left = name_rect.right() + 8.0;
        draw::put(ui, egui::pos2(who_left, middle), Align2::LEFT_CENTER, draw::cut(ui, &who, draw::body(), theme::TEXT, since_rect.left() - 8.0 - who_left));
        // where to, at which level, instead of which one
        let middle = rect.top() + 39.0;
        let point = work.direct.as_deref().or(plan.map(|plan| plan.exit_point.as_str())).unwrap_or_default();
        let level_before = work.exit_level.or_else(|| plan.and_then(|plan| plan.exit_level));
        let mut left = rect.left() + 8.0;
        let mut word = |text: &str, color| {
            if !text.is_empty() {
                left = draw::put(ui, egui::pos2(left, middle), Align2::LEFT_CENTER, draw::figures(ui, text, draw::body(), color)).right() + 14.0;
            }
        };
        word(point, theme::TEXT);
        word(&tr!("FL{level}", level = format!("{:03}", ask.level)), app.theme.negotiation);
        if let Some(level) = level_before {
            word(&tr!("was FL{level}", level = format!("{level:03}")), theme::WEAK);
        }
        // the answers
        let line = egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.top() + 55.0), Vec2::new(rect.width() - 16.0, 22.0));
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(line).id_salt(&name).layout(egui::Layout::left_to_right(egui::Align::Center)));
        line.spacing_mut().item_spacing.x = 4.0;
        if draw::button(&mut line, tr!("Accept"), ButtonKind::Primary, 110.0).clicked() {
            answer = Some((subject.clone(), vec![Order::AcceptAsk]));
        }
        let counter = draw::button(&mut line, tr!("Counter…"), ButtonKind::Plain, 120.0);
        if let Some(level) = draw::popup(&counter).show(|ui| levels(ui, ask.level, level_before)).and_then(|menu| menu.inner) {
            // the neighbour is not a person yet: what is proposed is agreed
            answer = Some((subject.clone(), vec![Order::RefuseAsk, Order::ExitLevel(level)]));
        }
        if draw::button(&mut line, tr!("Refuse"), ButtonKind::Danger, 110.0).clicked() {
            answer = Some((subject.clone(), vec![Order::RefuseAsk]));
        }
    }
    if let Some((subject, orders)) = answer {
        crate::work::give_together(app, &subject, orders);
    }
    if hovered.is_some() {
        app.control.hovered_in_list = hovered;
    }
    if selected.is_some() {
        app.selected = selected;
    }
}

/// Levels around the one asked, to propose another.
fn levels(ui: &mut Ui, asked: u16, before: Option<u16>) -> Option<u16> {
    const WIDTH: f32 = 170.0;
    draw::menu_title(ui, WIDTH, tr!("Propose another level"));
    let mut chosen = None;
    for level in proposals(asked) {
        let note = if level == asked { tr!("Asked") } else if Some(level) == before { tr!("Agreed before") } else { "" };
        if draw::menu_row(ui, WIDTH, &format!("{level:03}"), note, level == asked) && level != asked {
            chosen = Some(level);
        }
    }
    chosen
}

/// The highest first.
fn proposals(asked: u16) -> impl Iterator<Item = u16> {
    let tens = asked / 10;
    (tens.saturating_sub(5).max(1)..=tens + 5).rev().map(|tens| tens * 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposals_stay_above_the_ground() {
        assert_eq!(proposals(30).last(), Some(10));
        assert_eq!(proposals(110).next(), Some(160));
    }
}
