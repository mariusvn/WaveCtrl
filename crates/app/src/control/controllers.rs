//! The controllers of the same side, and what they wrote.

use super::draw;
use crate::app::App;
use egui::{Align2, Sense, Ui};
use i18n::tr;
use ui::theme;

/// Older messages have been read.
const MESSAGES_SHOWN: usize = 5;

pub fn note(app: &App) -> String {
    let count = app.session.as_ref().map_or(0, |session| session.exercise.controllers.len());
    if count > 0 { tr!("{count} on your side", count = count) } else { String::new() }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(session) = &app.session else { return ui::panels::message(ui, tr!("No recording is open")) };
    if session.exercise.controllers.is_empty() {
        return ui::panels::message(ui, tr!("You are alone"));
    }
    for controller in &session.exercise.controllers {
        let (rect, _) = draw::row(ui, 24.0, Sense::hover());
        let middle = rect.center().y;
        let person = if controller.person == "you" { tr!("you") } else { controller.person.as_str() };
        let person_rect = draw::put(ui, egui::pos2(rect.right() - 8.0, middle), Align2::RIGHT_CENTER, draw::cut(ui, person, draw::body(), theme::WEAK, 110.0));
        let frequency = draw::figures(ui, &controller.frequency, draw::body(), theme::WEAK);
        let left = rect.left() + 8.0;
        let name_room = person_rect.left() - 16.0 - frequency.size().x - left;
        let name_rect = draw::put(ui, egui::pos2(left, middle), Align2::LEFT_CENTER, draw::cut(ui, &controller.position, draw::body(), theme::TEXT, name_room));
        draw::put(ui, egui::pos2(name_rect.right() + 8.0, middle), Align2::LEFT_CENTER, frequency);
    }
    ui.add_space(5.0);
    let received = session.exercise.messages.iter().filter(|message| message.time_s <= session.time_s());
    let skipped = received.clone().count().saturating_sub(MESSAGES_SHOWN);
    for message in received.skip(skipped) {
        let (rect, response) = draw::row(ui, 24.0, Sense::hover());
        let middle = rect.center().y;
        let from_rect = draw::put(ui, egui::pos2(rect.left() + 8.0, middle), Align2::LEFT_CENTER, draw::cut(ui, &message.from, draw::body(), theme::WEAK, 90.0));
        let left = from_rect.right() + 8.0;
        let text = draw::cut(ui, &message.text, draw::body(), theme::TEXT, rect.right() - 8.0 - left);
        let is_cut = text.elided;
        draw::put(ui, egui::pos2(left, middle), Align2::LEFT_CENTER, text);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{} {}", message.from, message.text)));
        if is_cut {
            response.on_hover_text(&message.text);
        }
    }
}
