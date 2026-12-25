//! Pieces of the editor's columns: title strips, rows, choices, buttons with an icon. Sizes and colours are those of the mock-up.

use crate::control::draw;
use egui::{Align, Color32, ImageSource, Layout, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use std::borrow::Cow;
use ui::icons::{self, icon};
use ui::panels::{body_font, fit_text};
use ui::{dialog, theme};

pub const ROW_HEIGHT: f32 = 24.0;
const FIELD_HEIGHT: f32 = 24.0;
const FIELD_GAP: f32 = 5.0;
/// Room for the names before the fields of a form.
const NAME_WIDTH: f32 = 92.0;

/// A part of the window with its own widgets and no space between them; it does not move the cursor of `ui`.
pub fn part(ui: &mut Ui, name: &str, rect: Rect) -> Ui {
    let mut part = ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect).layout(Layout::top_down(Align::Min)));
    part.set_clip_rect(rect.intersect(ui.clip_rect()));
    part.spacing_mut().item_spacing = Vec2::ZERO;
    part
}

/// The strip above a section, which folds it. Returns its place, for a button at its end, and whether the section is open.
pub fn section(ui: &mut Ui, title: &str, note: &str, is_folded: &mut bool) -> (Rect, bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if response.clicked() {
        *is_folded = !*is_folded;
    }
    ui.painter().rect_filled(rect, 0.0, theme::HEADER);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
    let caret = pos2(rect.left() + 10.5, rect.center().y);
    let corners = if *is_folded { [(-2.0, -3.5), (2.5, 0.0), (-2.0, 3.5)] } else { [(-3.5, -2.0), (3.5, -2.0), (0.0, 2.5)] };
    ui.painter().add(Shape::convex_polygon(corners.map(|(x, y)| caret + vec2(x, y)).to_vec(), theme::WEAK, Stroke::NONE));
    let title_rect = fit_text(ui, pos2(rect.left() + 21.0, rect.center().y), title, theme::semibold(12.0), theme::MENU_TEXT, rect.width() - 50.0);
    if !note.is_empty() {
        fit_text(ui, pos2(title_rect.right() + 6.0, rect.center().y), note, body_font(), theme::WEAK, rect.right() - 30.0 - title_rect.right());
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::CollapsingHeader, true, title));
    (rect, !*is_folded)
}

/// A button at the end of a strip, the first one at the edge.
pub fn strip_button(ui: &mut Ui, strip: Rect, from_right: u8, icon: ImageSource<'static>, tooltip: &str) -> Response {
    let place = Rect::from_min_size(pos2(strip.right() - 25.0 - 22.0 * f32::from(from_right), strip.top() + 2.0), Vec2::splat(20.0));
    icons::button_at(ui, place, ui.id().with(("strip", tooltip)), icon, tooltip, true, false)
}

pub fn list_row(ui: &mut Ui, is_selected: bool, square: Option<Color32>, text: &str, note: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if is_selected || response.hovered() {
        ui.painter().rect_filled(rect, 0.0, if is_selected { theme::SEL_BG } else { theme::HOVER });
    }
    let mut left = rect.left() + 8.0;
    if let Some(color) = square {
        ui.painter().rect_filled(Rect::from_center_size(pos2(rect.left() + 14.5, rect.center().y), Vec2::splat(9.0)), 0.0, color);
        left += 19.0;
    }
    let note = draw::cut(ui, note, body_font(), if is_selected { theme::SEL_NOTE } else { theme::WEAK }, 90.0);
    let note_rect = draw::put(ui, pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, note);
    fit_text(ui, pos2(left, rect.center().y), text, body_font(), if is_selected { theme::SEL_TEXT } else { theme::TEXT }, note_rect.left() - 8.0 - left);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, is_selected, text));
    response
}

/// A name in a list, as "In the air".
pub fn list_title(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    fit_text(ui, pos2(rect.left() + 8.0, rect.center().y), text, theme::semibold(12.0), theme::MENU_TEXT, rect.width() - 16.0);
}

/// One line of a form: writes the name and returns the place of the field.
pub fn named(ui: &mut Ui, name: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD_HEIGHT + FIELD_GAP), Sense::hover());
    let line = Rect::from_min_size(rect.min + vec2(8.0, 0.0), vec2(rect.width() - 16.0, FIELD_HEIGHT));
    fit_text(ui, line.left_center(), name, body_font(), theme::WEAK, NAME_WIDTH);
    Rect::from_min_max(pos2(line.left() + NAME_WIDTH + 8.0, line.top()), line.max)
}

/// A field that opens a list. Returns whether another value was chosen.
pub fn select<T: Copy + PartialEq>(ui: &mut Ui, rect: Rect, name: &str, value: &mut T, options: &[T], text: impl Fn(T) -> Cow<'static, str>) -> bool {
    let response = ui.interact(rect, ui.id().with(("select", name)), Sense::click());
    let is_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let border = if is_open || response.has_focus() {
        theme::FOCUS
    } else if response.hovered() {
        theme::DISABLED
    } else {
        draw::FIELD_LINE
    };
    ui.painter().rect(rect, 2.0, draw::FIELD, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let chosen = text(*value);
    fit_text(ui, pos2(rect.left() + 8.0, rect.center().y), &chosen, body_font(), dialog::TITLE, rect.width() - 32.0);
    icons::paint(ui, icon!("chevron-down"), pos2(rect.right() - 13.0, rect.center().y), 10.0, theme::WEAK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, format!("{name}: {chosen}")));
    choose(&response, rect.width(), value, options, text)
}

/// The list that a click on `response` opens. Returns whether another value was chosen.
pub fn choose<T: Copy + PartialEq>(response: &Response, width: f32, value: &mut T, options: &[T], text: impl Fn(T) -> Cow<'static, str>) -> bool {
    let mut is_changed = false;
    draw::popup(response).show(|ui| {
        egui::ScrollArea::vertical().max_height(12.0 * ROW_HEIGHT).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for &option in options {
                if draw::menu_row(ui, width, &text(option), "", option == *value) && option != *value {
                    *value = option;
                    is_changed = true;
                }
            }
        });
    });
    is_changed
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonLook {
    Plain,
    Primary,
    /// A field that is already in the label.
    Used,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The 22-point button of the mock-up. An empty text leaves the icon alone.
pub fn button(ui: &mut Ui, icon: Option<ImageSource<'static>>, text: &str, look: ButtonLook, is_enabled: bool, sense: Sense) -> Response {
    let (fill, hovered_fill, border, color) = match look {
        _ if !is_enabled => (hex(0x202327), hex(0x202327), draw::FIELD_LINE, theme::DISABLED),
        ButtonLook::Plain => (hex(0x2a2d33), hex(0x32363d), hex(0x3b4047), hex(0xdfe3e8)),
        ButtonLook::Primary => (hex(0x2d5b94), hex(0x3467a7), hex(0x3f74b6), Color32::WHITE),
        ButtonLook::Used => (hex(0x1f2226), hex(0x2a2d33), hex(0x3b4047), theme::STATUS_TEXT),
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), body_font(), color);
    let icon_width = match (&icon, text.is_empty()) {
        (None, _) => 0.0,
        (Some(_), true) => 12.0,
        (Some(_), false) => 19.0,
    };
    let size = vec2((galley.size().x + icon_width + 18.0).ceil(), 22.0);
    let (rect, response) = ui.allocate_exact_size(size, if is_enabled { sense } else { Sense::hover() });
    let is_lit = is_enabled && response.hovered() && !response.is_pointer_button_down_on();
    let border = if response.has_focus() { theme::FOCUS } else { border };
    ui.painter().rect(rect, 3.0, if is_lit { hovered_fill } else { fill }, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if let Some(icon) = icon {
        icons::paint(ui, icon, pos2(rect.left() + 15.0, rect.center().y), 12.0, color);
    }
    ui.painter().galley(pos2(rect.left() + 9.0 + icon_width, rect.center().y - galley.size().y / 2.0), galley, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, is_enabled, text));
    response
}
