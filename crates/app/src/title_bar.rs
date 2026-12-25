//! The title bar of the mock-ups: logo, menus, title and window buttons on one 30 px line, in place of the system's.

use crate::control::draw;
use egui::{Color32, CursorIcon, Rect, ResizeDirection, Sense, Stroke, Ui, ViewportCommand};
use i18n::tr;
use ui::theme;

pub const HEIGHT: f32 = 30.0;
/// macOS keeps its own title bar: its buttons, full screen and window tiling belong to the system.
pub const IS_OURS: bool = !cfg!(target_os = "macos");

pub const LOGO: egui::ImageSource<'static> =
    egui::ImageSource::Bytes { uri: std::borrow::Cow::Borrowed("bytes://wavectrl.svg"), bytes: egui::load::Bytes::Static(include_bytes!("../../../assets/wavectrl.svg")) };

const LINE: Color32 = Color32::from_rgb(0x24, 0x27, 0x2b);
const TITLE: Color32 = Color32::from_rgb(0xae, 0xb3, 0xba);
const BUTTON_WIDTH: f32 = 46.0;

#[derive(Clone, Copy, PartialEq)]
enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

/// `menus` draws them after the logo and says where they end.
pub fn show(ui: &mut Ui, title: &str, menus: impl FnOnce(&mut Ui) -> f32) {
    let bar = ui.max_rect();
    ui.painter().rect_filled(bar, 0.0, theme::STATUS);
    ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
    if IS_OURS {
        // under the menus and the buttons, which come after it
        let handle = ui.interact(bar, ui.id().with("title-bar"), Sense::click_and_drag());
        if handle.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if handle.double_clicked() {
            toggle_maximized(ui.ctx());
        }
    }
    egui::Image::new(LOGO).paint_at(ui, Rect::from_center_size(egui::pos2(bar.left() + 18.0, bar.center().y), egui::Vec2::splat(16.0)));
    let menu_rect = Rect::from_min_max(egui::pos2(bar.left() + 34.0, bar.top() + 4.0), egui::pos2(bar.right() - 3.0 * BUTTON_WIDTH, bar.bottom() - 4.0));
    let mut menu_ui = ui.new_child(egui::UiBuilder::new().max_rect(menu_rect));
    let menus_right = menus(&mut menu_ui);
    let buttons_width = if IS_OURS { 3.0 * BUTTON_WIDTH } else { 0.0 };
    let title_room = Rect::from_x_y_ranges(menus_right + 12.0..=bar.right() - buttons_width - 12.0, bar.y_range());
    // shorter, it would say nothing
    if title_room.width() > 60.0 {
        let title = draw::cut(ui, title, egui::FontId::proportional(12.0), TITLE, title_room.width());
        draw::put(ui, title_room.center(), egui::Align2::CENTER_CENTER, title);
    }
    if IS_OURS {
        window_buttons(ui, bar);
    }
}

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().maximized.unwrap_or(false))
}

fn toggle_maximized(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ctx)));
}

fn window_buttons(ui: &mut Ui, bar: Rect) {
    let buttons = [(WindowButton::Close, tr!("Close")), (WindowButton::Maximize, tr!("Maximize")), (WindowButton::Minimize, tr!("Minimize"))];
    for (i, (button, name)) in buttons.into_iter().enumerate() {
        let right = bar.right() - BUTTON_WIDTH * i as f32;
        let rect = Rect::from_min_max(egui::pos2(right - BUTTON_WIDTH, bar.top()), egui::pos2(right, bar.bottom() - 1.0));
        let response = ui.interact(rect, ui.id().with(name), Sense::click());
        let is_close = button == WindowButton::Close;
        if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, if is_close { Color32::from_rgb(0xc4, 0x2b, 0x1c) } else { theme::HOVER });
        }
        let stroke = Stroke::new(1.0_f32, if is_close && response.hovered() { Color32::WHITE } else { TITLE });
        let glyph = Rect::from_center_size(rect.center().round(), egui::Vec2::splat(10.0));
        let painter = ui.painter();
        match button {
            WindowButton::Minimize => {
                painter.hline(glyph.x_range(), glyph.center().y + 0.5, stroke);
            }
            WindowButton::Maximize if is_maximized(ui.ctx()) => {
                let front = Rect::from_min_max(glyph.min + egui::vec2(0.0, 2.0), glyph.max - egui::vec2(2.0, 0.0));
                painter.rect_stroke(front, 0.0, stroke, egui::StrokeKind::Inside);
                painter.line(vec![glyph.min + egui::vec2(2.5, 2.0), glyph.min + egui::vec2(2.5, 0.5), glyph.right_top() + egui::vec2(-0.5, 0.5), glyph.right_bottom() - egui::vec2(0.5, 2.5), glyph.right_bottom() - egui::vec2(2.0, 2.5)], stroke);
            }
            WindowButton::Maximize => {
                painter.rect_stroke(glyph, 0.0, stroke, egui::StrokeKind::Inside);
            }
            WindowButton::Close => {
                painter.line_segment([glyph.left_top(), glyph.right_bottom()], stroke);
                painter.line_segment([glyph.right_top(), glyph.left_bottom()], stroke);
            }
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        if response.clicked() {
            match button {
                WindowButton::Minimize => ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)),
                WindowButton::Maximize => toggle_maximized(ui.ctx()),
                WindowButton::Close => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }
}

/// The edges and corners of the window: where each one is, which way it resizes, and its cursor.
fn edges(window: Rect) -> [(Rect, ResizeDirection, CursorIcon); 8] {
    const GRIP: f32 = 5.0;
    let inner = window.shrink(GRIP);
    let across = [window.left()..=inner.left(), inner.left()..=inner.right(), inner.right()..=window.right()];
    let down = [window.top()..=inner.top(), inner.top()..=inner.bottom(), inner.bottom()..=window.bottom()];
    let part = |column: usize, row: usize| Rect::from_x_y_ranges(across[column].clone(), down[row].clone());
    [
        (part(0, 0), ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (part(1, 0), ResizeDirection::North, CursorIcon::ResizeNorth),
        (part(2, 0), ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (part(0, 1), ResizeDirection::West, CursorIcon::ResizeWest),
        (part(2, 1), ResizeDirection::East, CursorIcon::ResizeEast),
        (part(0, 2), ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (part(1, 2), ResizeDirection::South, CursorIcon::ResizeSouth),
        (part(2, 2), ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
    ]
}

/// Without the system's frame, the edges of the window are ours to drag. They lie above everything: pressed in the corner, the close
/// button would take the end of the resizing for a click.
pub fn resize_edges(ctx: &egui::Context) {
    if !IS_OURS || is_maximized(ctx) {
        return;
    }
    for (index, (rect, direction, cursor)) in edges(ctx.content_rect()).into_iter().enumerate() {
        let area = egui::Area::new(egui::Id::new(("window-edge", index)))
            .order(egui::Order::Tooltip)
            .constrain(false)
            .fade_in(false)
            // without the keyboard's focus, which nothing would show
            .sense(Sense::DRAG)
            .default_size(rect.size())
            .fixed_pos(rect.min);
        let edge = area.show(ctx, |ui| ui.allocate_space(rect.size())).response;
        if edge.hovered() {
            ctx.set_cursor_icon(cursor);
        }
        if edge.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_corners_resize() {
        let window = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 80.0));
        let direction = |x, y| {
            let under: Vec<ResizeDirection> = edges(window).into_iter().filter(|edge| edge.0.contains(egui::pos2(x, y))).map(|edge| edge.1).collect();
            assert!(under.len() <= 1, "{under:?}");
            under.first().copied()
        };
        assert_eq!(direction(50.0, 40.0), None);
        assert_eq!((direction(1.0, 1.0), direction(99.0, 79.0)), (Some(ResizeDirection::NorthWest), Some(ResizeDirection::SouthEast)));
        assert_eq!((direction(1.0, 40.0), direction(50.0, 79.0)), (Some(ResizeDirection::West), Some(ResizeDirection::South)));
        assert_eq!((direction(99.0, 1.0), direction(200.0, 40.0)), (Some(ResizeDirection::NorthEast), None));
    }

    /// The close button reaches the corner: pressed there, it must hear nothing, even when nothing moves.
    #[test]
    fn a_press_in_the_corner_is_not_a_click_on_what_lies_under_it() {
        let ctx = egui::Context::default();
        let window = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let clicks_at = |pos: egui::Pos2| {
            let mut clicks = 0;
            for events in [vec![], vec![], vec![egui::Event::PointerMoved(pos)], vec![press(pos, true)], vec![press(pos, false)], vec![]] {
                let input = egui::RawInput { screen_rect: Some(window), events, ..Default::default() };
                let _ = ctx.run_ui(input, |ui| {
                    resize_edges(ui.ctx());
                    let button = Rect::from_min_max(egui::pos2(354.0, 0.0), egui::pos2(400.0, 29.0));
                    clicks += usize::from(ui.interact(button, ui.id().with("close"), Sense::click()).clicked());
                });
            }
            clicks
        };
        assert_eq!(clicks_at(egui::pos2(377.0, 15.0)), 1);
        assert_eq!(clicks_at(egui::pos2(398.0, 2.0)), usize::from(!IS_OURS));
    }
}
