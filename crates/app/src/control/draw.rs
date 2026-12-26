//! Pieces of the mock-ups' window that Casing does not have: figures that keep their place, small buttons, joined switches, menus
//! under a button, icons of our own.

use egui::text::{LayoutJob, LayoutSection, TextFormat, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Popup, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::sync::Arc;
use ui::theme;

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Names and values that matter most.
pub const BRIGHT: Color32 = hex(0xf4f7f8);
pub const VALUE: Color32 = hex(0xe4e7eb);
/// Around windows and menus laid over the scope.
pub const OUTLINE: Color32 = hex(0x383c43);
/// Around fields and joined switches.
pub const FIELD_LINE: Color32 = hex(0x34383f);
pub const FIELD: Color32 = hex(0x141619);
pub const PRIMARY: Color32 = hex(0x2d5b94);
/// Who speaks on the radio.
pub const VOICE: Color32 = hex(0x8cc3ff);
pub const VOICE_ROW: Color32 = hex(0x182536);

/// An icon of `crates/app/assets/icons`, by its name: what `ui::icons::icon!` is for Casing's own.
macro_rules! own_icon {
    ($name:literal) => {
        egui::ImageSource::Bytes {
            uri: std::borrow::Cow::Borrowed(concat!("bytes://wavectrl-icons/", $name, ".svg")),
            bytes: egui::load::Bytes::Static(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/", $name, ".svg"))),
        }
    };
}
pub(crate) use own_icon;

pub fn body() -> FontId {
    FontId::proportional(12.0)
}

pub fn small() -> FontId {
    FontId::proportional(11.0)
}

/// Text whose digits all take the width of the widest one, so that nothing moves when a figure changes. The digits of some
/// interface fonts have several widths, and egui does not read their tabular ones.
pub fn figures(ui: &Ui, text: &str, font: FontId, color: Color32) -> Arc<Galley> {
    let widths: [f32; 10] = ui.fonts_mut(|fonts| std::array::from_fn(|digit| fonts.glyph_width(&font, char::from(b'0' + digit as u8))));
    let widest = widths.into_iter().fold(0.0, f32::max);
    let format = TextFormat::simple(font, color);
    let mut job = LayoutJob { text: text.to_string(), break_on_newline: false, ..LayoutJob::default() };
    // half of what a digit lacks goes before it, half after: the second half is added before the next character
    let mut owed = 0.0;
    let mut was_digit = true;
    for (start, character) in text.char_indices() {
        let end = start + character.len_utf8();
        let digit = character.to_digit(10);
        if digit.is_none() && !was_digit {
            if let Some(section) = job.sections.last_mut() {
                section.byte_range.end = end;
            }
            continue;
        }
        let margin = digit.map_or(0.0, |digit| (widest - widths[digit as usize]) / 2.0);
        job.sections.push(LayoutSection { leading_space: owed + margin, byte_range: start..end, format: format.clone() });
        owed = margin;
        was_digit = digit.is_some();
    }
    ui.painter().layout_job(job)
}

/// One line of text cut to `width`.
pub fn cut(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    ui.painter().layout_job(LayoutJob { wrap: TextWrapping::truncate_at_width(width.max(8.0)), ..LayoutJob::simple_singleline(text.to_string(), font, color) })
}

/// Draws a line of text with its `anchor` at `at`; returns where it is.
pub fn put(ui: &Ui, at: Pos2, anchor: Align2, galley: Arc<Galley>) -> Rect {
    let rect = anchor.anchor_size(at, galley.size());
    ui.painter().galley(rect.min, galley, theme::TEXT);
    rect
}

/// A line of a panel, over its whole width.
pub fn row(ui: &mut Ui, height: f32, sense: Sense) -> (Rect, Response) {
    ui.allocate_exact_size(Vec2::new(ui.available_width(), height), sense)
}

/// Hairline at the bottom of `rect`.
pub fn underline(ui: &Ui, rect: Rect) {
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Plain,
    Primary,
    Danger,
}

/// The 22-point button of the panels; a text too long for `max_width` is cut.
pub fn button(ui: &mut Ui, text: &str, kind: ButtonKind, max_width: f32) -> Response {
    let text_color = match kind {
        ButtonKind::Plain => hex(0xdfe3e8),
        ButtonKind::Primary => Color32::WHITE,
        ButtonKind::Danger => ui::dialog::DANGER,
    };
    let galley = cut(ui, text, body(), text_color, max_width - 16.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new((galley.size().x + 16.0).ceil(), 22.0), Sense::click());
    let (fill, border) = match (kind, response.hovered() && !response.is_pointer_button_down_on()) {
        (ButtonKind::Primary, false) => (PRIMARY, hex(0x3f74b6)),
        (ButtonKind::Primary, true) => (hex(0x3467a7), hex(0x3f74b6)),
        (_, false) => (hex(0x2a2d33), hex(0x3b4047)),
        (_, true) => (hex(0x32363d), hex(0x454a52)),
    };
    let border = if response.has_focus() { theme::FOCUS } else { border };
    ui.painter().rect(rect, 3.0, fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    put(ui, rect.center(), Align2::CENTER_CENTER, galley);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    response
}

/// The same button, which ends at `right`; returns where it is.
pub fn button_before(ui: &mut Ui, right: Pos2, id: egui::Id, text: &str) -> (Rect, Response) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), body(), hex(0xdfe3e8));
    let size = Vec2::new((galley.size().x + 16.0).ceil(), 22.0);
    let rect = Rect::from_min_size(egui::pos2((right.x - size.x).round(), (right.y - 11.0).round()), size);
    let response = ui.interact(rect, id, Sense::click());
    let is_lit = response.hovered() && !response.is_pointer_button_down_on();
    let border = if response.has_focus() { theme::FOCUS } else if is_lit { hex(0x454a52) } else { hex(0x3b4047) };
    ui.painter().rect(rect, 3.0, if is_lit { hex(0x32363d) } else { hex(0x2a2d33) }, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    put(ui, rect.center(), Align2::CENTER_CENTER, galley);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    (rect, response)
}

pub struct Segment<'a> {
    pub text: &'a str,
    pub is_on: bool,
    pub fill_on: Color32,
    /// Empty: none.
    pub tooltip: &'a str,
}

/// Switches joined in one 24-point frame that ends at `right`; returns where they are and the one that was clicked.
pub fn segments(ui: &mut Ui, right: Pos2, id: egui::Id, segments: &[Segment]) -> (Rect, Option<usize>) {
    segments_of_height(ui, right, id, segments, 24.0)
}

/// Same, for a title strip.
pub fn low_segments(ui: &mut Ui, right: Pos2, id: egui::Id, segments: &[Segment]) -> (Rect, Option<usize>) {
    segments_of_height(ui, right, id, segments, 20.0)
}

/// Switches of the same width that fill `frame`; returns the one that was clicked.
pub fn wide_segments(ui: &mut Ui, frame: Rect, id: egui::Id, segments: &[(&str, bool)]) -> Option<usize> {
    let line = Stroke::new(1.0_f32, FIELD_LINE);
    ui.painter().rect_filled(frame, 3.0, hex(0x1a1c20));
    let width = frame.width() / segments.len() as f32;
    let mut clicked = None;
    for (i, (text, is_on)) in segments.iter().enumerate() {
        let rect = Rect::from_x_y_ranges((frame.left() + i as f32 * width).round()..=(frame.left() + (i + 1) as f32 * width).round(), frame.y_range());
        let response = ui.interact(rect, id.with(i), Sense::click());
        let rounded = |is_end: bool| if is_end { 3 } else { 0 };
        let (is_first, is_last) = (i == 0, i + 1 == segments.len());
        let corners = egui::CornerRadius { nw: rounded(is_first), sw: rounded(is_first), ne: rounded(is_last), se: rounded(is_last) };
        if *is_on || response.hovered() {
            ui.painter().rect_filled(rect, corners, if *is_on { theme::SEL_BG } else { theme::HOVER });
        }
        if !is_first {
            ui.painter().vline(rect.left() + 0.5, frame.y_range(), line);
        }
        put(ui, rect.center(), Align2::CENTER_CENTER, cut(ui, text, body(), if *is_on { theme::SEL_TEXT } else { hex(0xaeb3ba) }, rect.width() - 8.0));
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, *is_on, *text));
        if response.clicked() {
            clicked = Some(i);
        }
    }
    ui.painter().rect_stroke(frame, 3.0, line, StrokeKind::Inside);
    clicked
}

fn segments_of_height(ui: &mut Ui, right: Pos2, id: egui::Id, segments: &[Segment], height: f32) -> (Rect, Option<usize>) {
    let color = |segment: &Segment| match segment.is_on {
        true if segment.fill_on == PRIMARY => Color32::WHITE,
        true => theme::SEL_TEXT,
        false => hex(0xaeb3ba),
    };
    let galleys: Vec<Arc<Galley>> = segments.iter().map(|segment| ui.painter().layout_no_wrap(segment.text.to_string(), body(), color(segment))).collect();
    let width = |galley: &Arc<Galley>| (galley.size().x + 21.0).round();
    let total: f32 = galleys.iter().map(width).sum::<f32>() + 1.0;
    let frame = Rect::from_min_size(egui::pos2((right.x - total).round(), (right.y - height / 2.0).round()), Vec2::new(total, height));
    let line = Stroke::new(1.0_f32, FIELD_LINE);
    ui.painter().rect_filled(frame, 3.0, hex(0x1a1c20));
    let mut clicked = None;
    let mut left = frame.left();
    let last = segments.len().saturating_sub(1);
    for (i, (segment, galley)) in segments.iter().zip(galleys).enumerate() {
        let rect = Rect::from_x_y_ranges(left..=left + width(&galley) + if i == last { 1.0 } else { 0.0 }, frame.y_range());
        left = rect.right();
        let mut response = ui.interact(rect, id.with(i), Sense::click());
        let rounded = |is_end: bool| if is_end { 3 } else { 0 };
        let corners = egui::CornerRadius { nw: rounded(i == 0), sw: rounded(i == 0), ne: rounded(i == last), se: rounded(i == last) };
        if segment.is_on {
            ui.painter().rect_filled(rect, corners, segment.fill_on);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, corners, theme::HOVER);
        }
        if i > 0 {
            ui.painter().vline(rect.left() + 0.5, frame.y_range(), line);
        }
        put(ui, rect.center(), Align2::CENTER_CENTER, galley);
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, segment.is_on, segment.text));
        if !segment.tooltip.is_empty() {
            response = response.on_hover_text(segment.tooltip);
        }
        if response.clicked() {
            clicked = Some(i);
        }
    }
    ui.painter().rect_stroke(frame, 3.0, line, StrokeKind::Inside);
    (frame, clicked)
}

/// The menu a button opens and closes. Its lines come from `menu_title` and `menu_row`.
pub fn popup<'a>(button: &Response) -> Popup<'a> {
    let frame = egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, OUTLINE)).corner_radius(3).shadow(button.ctx.global_style().visuals.window_shadow);
    Popup::from_toggle_button_response(button).gap(2.0).frame(frame)
}

pub fn menu_title(ui: &mut Ui, width: f32, title: &str) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, theme::HEADER);
    underline(ui, rect);
    put(ui, egui::pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, cut(ui, title, theme::semibold(12.0), theme::MENU_TEXT, width - 20.0));
}

/// Returns whether it was clicked.
pub fn menu_row(ui: &mut Ui, width: f32, text: &str, note: &str, is_current: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    if is_current || response.hovered() {
        ui.painter().rect_filled(rect, 0.0, if is_current { theme::SEL_BG } else { theme::HOVER });
    }
    let mut room = width - 20.0;
    if !note.is_empty() {
        let note_rect = put(ui, egui::pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, figures(ui, note, body(), if is_current { theme::SEL_NOTE } else { theme::WEAK }));
        room -= note_rect.width() + 8.0;
    }
    put(ui, egui::pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, cut(ui, text, body(), if is_current { theme::SEL_TEXT } else { theme::TEXT }, room));
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, is_current, text));
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_that_changes_moves_nothing() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let place_of_last = |text: &str| {
                let galley = figures(ui, text, FontId::proportional(12.0), Color32::WHITE);
                galley.rows[0].row.glyphs.iter().find(|glyph| glyph.chr == 'e').map(|glyph| glyph.pos.x)
            };
            let (narrow, wide) = (place_of_last("11:11 e").unwrap(), place_of_last("08:46 e").unwrap());
            assert!((narrow - wide).abs() < 0.6, "{narrow} {wide}");
        });
    }
}
