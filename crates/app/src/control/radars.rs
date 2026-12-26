//! The radars of the controller's side: which ones work, and how much each one sees.

use super::draw::{self, own_icon};
use crate::app::App;
use crate::widgets::GOOD;
use egui::{Align2, Rect, Sense, Ui, Vec2};
use i18n::tr;
use picture::{RadarState, RadarStatus};
use ui::icons;
use ui::theme;

pub fn note(app: &App) -> String {
    let Some(session) = &app.session else { return String::new() };
    let radars = &session.picture().radars;
    let working = radars.iter().filter(|radar| radar.state == RadarState::Working).count();
    if radars.is_empty() { String::new() } else { tr!("{working} of {all} working", working = working, all = radars.len()) }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(session) = &app.session else { return ui::panels::message(ui, tr!("No recording is open")) };
    if session.picture().radars.is_empty() {
        return ui::panels::message(ui, tr!("No radar on your side"));
    }
    let mut inspected = None;
    for (index, radar) in session.picture().radars.iter().enumerate() {
        let (rect, response) = draw::row(ui, 24.0, Sense::click());
        let is_working = radar.state == RadarState::Working;
        let middle = rect.center().y;
        let (state, state_color, dot_color) = match radar.state {
            RadarState::Working => (contacts_text(radar.contacts), theme::TEXT, GOOD),
            RadarState::Lost { since_s } => (tr!("Lost at {time}", time = session.short_clock(since_s)), theme::ERROR, theme::ERROR),
        };
        ui.painter().circle_filled(egui::pos2(rect.left() + 12.0, middle), 3.5, dot_color);
        let state_rect = draw::put(ui, egui::pos2(rect.right() - 8.0, middle), Align2::RIGHT_CENTER, draw::figures(ui, &state, draw::body(), state_color));
        let left = rect.left() + 24.0;
        let name_rect = draw::put(ui, egui::pos2(left, middle), Align2::LEFT_CENTER, draw::cut(ui, &radar.name, draw::body(), theme::TEXT, state_rect.left() - 8.0 - left));
        let kind_left = name_rect.right() + 8.0;
        let room = state_rect.left() - 8.0 - kind_left;
        if room > 16.0 {
            draw::put(ui, egui::pos2(kind_left, middle), Align2::LEFT_CENTER, draw::cut(ui, kind_text(radar), draw::body(), theme::WEAK, room));
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{}, {state}", radar.name)));
        if !is_working {
            continue;
        }
        // beside the mouse only: the panel is read more often than it is used
        if ui.rect_contains_pointer(rect) {
            let button = Rect::from_center_size(egui::pos2(state_rect.left() - 14.0, middle), Vec2::splat(20.0));
            ui.painter().rect_filled(button.expand2(Vec2::new(4.0, 2.0)), 0.0, theme::PANEL);
            if icons::button_at(ui, button, ui.id().with(("inspect", index)), own_icon!("radar"), tr!("Inspect this radar"), true, false).clicked() {
                inspected = Some(index);
            }
        }
        response.context_menu(|ui| {
            if ui.button(tr!("Inspect this radar")).clicked() {
                inspected = Some(index);
                ui.close();
            }
        });
    }
    if let Some(index) = inspected {
        crate::inspector::open(app, Some(index), None);
        ui.ctx().request_repaint();
    }
}

fn contacts_text(count: u32) -> String {
    if count == 1 { tr!("1 contact").to_string() } else { tr!("{count} contacts", count = count) }
}

/// Types are names, the same in every language, but for the radars of airfields.
pub fn kind_text(radar: &RadarStatus) -> &str {
    if radar.kind == "approach radar" { tr!("approach radar") } else { &radar.kind }
}
