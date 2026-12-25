//! The radars of the controller's side: which ones work, and how much each one sees.

use super::draw;
use crate::app::App;
use crate::widgets::GOOD;
use egui::{Align2, Sense, Ui};
use i18n::tr;
use picture::{RadarState, RadarStatus};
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
    for radar in &session.picture().radars {
        let (rect, _) = draw::row(ui, 24.0, Sense::hover());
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
    }
}

fn contacts_text(count: u32) -> String {
    if count == 1 { tr!("1 contact").to_string() } else { tr!("{count} contacts", count = count) }
}

/// Types are names, the same in every language, but for the radars of airfields.
pub fn kind_text(radar: &RadarStatus) -> &str {
    if radar.kind == "approach radar" { tr!("approach radar") } else { &radar.kind }
}
