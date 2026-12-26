//! Playing the recording from the information bar: play, speed, and a thin line to jump along.

use super::draw::{self, own_icon};
use crate::action::Action;
use crate::app::App;
use egui::{Align2, Color32, Rect, Sense, Ui, Vec2};
use i18n::tr;
use ui::theme;

/// The button, the time and the speed, without the line.
pub const LEAST_WIDTH: f32 = 130.0;
const MOST_WIDTH: f32 = 350.0;
/// Under this width the line would be too short to aim at.
pub const LEAST_WIDTH_WITH_LINE: f32 = 230.0;
const SPEED_WIDTH: f32 = 34.0;

/// "05:00", "1:05:00".
fn elapsed_text(time_s: f64) -> String {
    let second = time_s.max(0.0) as u64;
    match second / 3600 {
        0 => format!("{:02}:{:02}", second / 60, second % 60),
        hours => format!("{hours}:{:02}:{:02}", second / 60 % 60, second % 60),
    }
}

/// In the middle of `room`.
pub fn show(app: &mut App, ui: &mut Ui, room: Rect) {
    let Some(session) = &app.session else { return };
    let width = room.width().min(MOST_WIDTH);
    if width < LEAST_WIDTH {
        return;
    }
    let strip = Rect::from_center_size(room.center(), Vec2::new(width, 24.0));
    let middle = strip.center().y.round();
    let button = Rect::from_min_size(egui::pos2(strip.left().round(), middle - 12.0), Vec2::splat(24.0));
    let (icon, name) = if session.moment.is_playing { (own_icon!("pause"), tr!("Pause")) } else { (own_icon!("play"), tr!("Play")) };
    if ui::icons::button_at(ui, button, ui.id().with("play"), icon, name, true, false).clicked() {
        app.pending.push(Action::PlayPause);
    }
    // the speed, at the right end
    let speed_rect = Rect::from_min_max(egui::pos2(strip.right() - SPEED_WIDTH, middle - 11.0), egui::pos2(strip.right(), middle + 11.0));
    let speed = ui.interact(speed_rect, ui.id().with("speed"), Sense::click());
    if speed.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&speed)) {
        ui.painter().rect_filled(speed_rect, 3.0, theme::HOVER);
    }
    let is_faster = session.moment.speed != 1;
    draw::put(ui, speed_rect.center(), Align2::CENTER_CENTER, draw::figures(ui, &speed_text(session.moment.speed), draw::body(), if is_faster { theme::SEL_ICON } else { theme::MENU_TEXT }));
    speed.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr!("Playing speed")));
    draw::popup(&speed).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        draw::menu_title(ui, 120.0, tr!("Playing speed"));
        for choice in world::clock::SPEEDS {
            if draw::menu_row(ui, 120.0, &speed_text(choice), "", choice == session.moment.speed) {
                session.player.set_speed(choice);
            }
        }
    });
    // room for the longest time of this recording, so that the line does not move
    let total = elapsed_text(session.duration_s);
    let total_galley = draw::figures(ui, &total, draw::small(), theme::WEAK);
    let time_left = button.right() + 6.0;
    let time_width = draw::figures(ui, &total, draw::body(), theme::TEXT).size().x;
    let mut shown_s = session.time_s();
    if width >= LEAST_WIDTH_WITH_LINE {
        let total_right = egui::pos2(speed_rect.left() - 6.0, middle);
        // the end of a mission that goes on is the present
        let total_rect = match &session.moment.live {
            Some(live) => {
                let (rect, is_clicked) = crate::connect::live_button(ui, total_right, live);
                if is_clicked {
                    session.player.follow();
                }
                rect
            }
            None => draw::put(ui, total_right, Align2::RIGHT_CENTER, total_galley),
        };
        let line = Rect::from_min_max(egui::pos2(time_left + time_width + 12.0, middle - 11.0), egui::pos2(total_rect.left() - 12.0, middle + 11.0));
        let response = ui.interact(line.expand2(Vec2::new(5.0, 0.0)), ui.id().with("time-line"), Sense::click_and_drag());
        let duration_s = session.duration_s.max(1e-3);
        let time_at = |x: f32| ((x - line.left()) / line.width()).clamp(0.0, 1.0) as f64 * duration_s;
        let is_held = response.is_pointer_button_down_on();
        if is_held && let Some(pointer) = response.interact_pointer_pos() {
            shown_s = time_at(pointer.x);
            if ui.input(|input| input.pointer.primary_pressed() || input.pointer.delta() != Vec2::ZERO) {
                session.player.jump(shown_s);
            }
        }
        let is_hot = is_held || response.hovered();
        let head_x = line.left() + line.width() * (shown_s / duration_s) as f32;
        let bar = |right: f32| Rect::from_min_max(egui::pos2(line.left(), middle - 1.5), egui::pos2(right, middle + 1.5));
        ui.painter().rect_filled(bar(line.right()), 1.5, Color32::from_rgb(0x34, 0x38, 0x3f));
        ui.painter().rect_filled(bar(head_x), 1.5, if is_hot { theme::LINK } else { theme::ACCENT });
        ui.painter().circle_filled(egui::pos2(head_x, middle), if is_hot { 5.0 } else { 3.5 }, if is_hot { Color32::WHITE } else { theme::SEL_TEXT });
        response.widget_info(|| egui::WidgetInfo::slider(true, shown_s, tr!("Time of the recording")));
        if let Some(pointer) = response.hover_pos() {
            response.on_hover_text_at_pointer(session.clock(time_at(pointer.x)));
        }
    }
    draw::put(ui, egui::pos2(time_left, middle), Align2::LEFT_CENTER, draw::figures(ui, &elapsed_text(shown_s), draw::body(), theme::TEXT));
}

/// "4×".
fn speed_text(speed: u32) -> String {
    format!("{speed}×")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_written_when_there_are_some() {
        assert_eq!([elapsed_text(300.9), elapsed_text(3900.0)], ["05:00", "1:05:00"]);
    }
}
