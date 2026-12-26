//! Tables and pairs of the mock-ups' panels, which Casing does not have: rows one can choose, numbers on the right, colours by cell.

use egui::{Color32, FontId, Rect, Sense, Stroke, Ui, Vec2};
use std::borrow::Cow;
use ui::theme;

pub const ROW_HEIGHT: f32 = 24.0;
const MARGIN: f32 = 7.0;
const TICK_WIDTH: f32 = 20.0;
pub const GOOD: Color32 = Color32::from_rgb(0x7c, 0xc0, 0x8a);

pub struct Column {
    pub title: Cow<'static, str>,
    /// Part of the width of the table.
    pub share: f32,
    pub is_right: bool,
}

impl Column {
    pub fn left(title: impl Into<Cow<'static, str>>, share: f32) -> Column {
        Column { title: title.into(), share, is_right: false }
    }

    /// For numbers.
    pub fn right(title: impl Into<Cow<'static, str>>, share: f32) -> Column {
        Column { title: title.into(), share, is_right: true }
    }
}

pub struct Cell {
    pub text: String,
    pub color: Color32,
    pub is_strong: bool,
    /// A box before the text, of this colour when it is ticked.
    pub tick: Option<(Color32, bool)>,
}

impl Cell {
    pub fn new(text: impl Into<String>) -> Cell {
        Cell { text: text.into(), color: theme::TEXT, is_strong: false, tick: None }
    }

    pub fn weak(text: impl Into<String>) -> Cell {
        Cell { color: theme::WEAK, ..Cell::new(text) }
    }

    pub fn colored(text: impl Into<String>, color: Color32) -> Cell {
        Cell { color, ..Cell::new(text) }
    }

    pub fn strong(self) -> Cell {
        Cell { is_strong: true, ..self }
    }

    pub fn ticked(self, color: Color32, is_on: bool) -> Cell {
        Cell { tick: Some((color, is_on)), ..self }
    }
}

/// Returns the row that was clicked.
pub fn table(ui: &mut Ui, columns: &[Column], rows: &[Vec<Cell>], selected: Option<usize>) -> Option<usize> {
    table_with_ticks(ui, columns, rows, selected).map(|(row, _)| row)
}

/// The right button opens a menu on a row: `menu` fills it.
pub fn table_with_menus(ui: &mut Ui, columns: &[Column], rows: &[Vec<Cell>], selected: Option<usize>, mut menu: impl FnMut(&mut Ui, usize)) -> Option<usize> {
    any_table(ui, columns, rows, selected, |row, response| drop(response.context_menu(|ui| menu(ui, row)))).map(|(row, _)| row)
}

/// Returns the row that was clicked, and whether on its box.
pub fn table_with_ticks(ui: &mut Ui, columns: &[Column], rows: &[Vec<Cell>], selected: Option<usize>) -> Option<(usize, bool)> {
    any_table(ui, columns, rows, selected, |_, _| {})
}

fn any_table(ui: &mut Ui, columns: &[Column], rows: &[Vec<Cell>], selected: Option<usize>, mut on_row: impl FnMut(usize, &egui::Response)) -> Option<(usize, bool)> {
    let width = ui.available_width();
    let shares: f32 = columns.iter().map(|column| column.share).sum();
    let mut lefts = Vec::with_capacity(columns.len() + 1);
    let mut left = 0.0;
    for column in columns {
        lefts.push(left);
        left += column.share / shares * width;
    }
    lefts.push(width);
    let cell_rect = |row: Rect, i: usize| Rect::from_x_y_ranges(row.left() + lefts[i] + MARGIN..=row.left() + lefts[i + 1] - MARGIN, row.y_range());
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::hover());
    ui.painter().rect_filled(head, 0.0, theme::TABLE_HEAD);
    ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, theme::TABLE_HEAD_LINE));
    for (i, column) in columns.iter().enumerate() {
        text_in(ui, cell_rect(head, i), &column.title, FontId::proportional(12.0), theme::WEAK, column.is_right);
    }
    let mut clicked = None;
    for (index, cells) in rows.iter().enumerate() {
        let (row, response) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());
        if !ui.is_rect_visible(row) {
            continue;
        }
        if selected == Some(index) {
            ui.painter().rect_filled(row, 0.0, theme::SEL_BG);
        } else if response.hovered() {
            ui.painter().rect_filled(row, 0.0, theme::HOVER);
        }
        ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
        for (i, cell) in cells.iter().enumerate().take(columns.len()) {
            let font = if cell.is_strong { theme::semibold(12.0) } else { FontId::proportional(12.0) };
            let mut place = cell_rect(row, i);
            // a long name goes over the empty cell beside it
            if !columns[i].is_right && cells.get(i + 1).is_some_and(|next| next.text.is_empty()) && i + 1 < columns.len() {
                place.max.x = cell_rect(row, i + 1).right();
            }
            if let Some((color, is_on)) = cell.tick {
                tick(ui, Rect::from_center_size(egui::pos2(place.left() + 6.5, place.center().y), Vec2::splat(13.0)), color, is_on);
                place.min.x += TICK_WIDTH;
            }
            text_in(ui, place, &cell.text, font, cell.color, columns[i].is_right);
        }
        let name = cells.first().map(|cell| cell.text.clone()).unwrap_or_default();
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected == Some(index), &name));
        on_row(index, &response);
        if response.clicked() {
            let on_box = response.interact_pointer_pos().is_some_and(|at| at.x < row.left() + MARGIN + TICK_WIDTH);
            clicked = Some((index, on_box && cells.first().is_some_and(|cell| cell.tick.is_some())));
        }
    }
    clicked
}

fn tick(ui: &Ui, rect: Rect, color: Color32, is_on: bool) {
    let (fill, border) = if is_on { (color, color) } else { (theme::FIELD, theme::DISABLED) };
    ui.painter().rect(rect, 2.0, fill, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    if is_on {
        let points = [(-3.0, 0.0), (-1.0, 2.5), (3.5, -3.0)].map(|(x, y)| rect.center() + Vec2::new(x, y));
        ui.painter().add(egui::Shape::line(points.to_vec(), Stroke::new(1.8_f32, theme::APP_BG)));
    }
}

/// One line cut to `rect`, centred vertically.
fn text_in(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32, is_right: bool) {
    let job = egui::text::LayoutJob { wrap: egui::text::TextWrapping::truncate_at_width(rect.width().max(8.0)), ..egui::text::LayoutJob::simple_singleline(text.to_string(), font, color) };
    let galley = ui.painter().layout_job(job);
    let left = if is_right { rect.right() - galley.size().x } else { rect.left() };
    ui.painter().galley(egui::pos2(left, rect.center().y - galley.size().y / 2.0), galley, color);
}

/// A name in weak text and its value, `label_width` points farther.
pub fn pair(ui: &mut Ui, label_width: f32, label: &str, value: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 21.0), Sense::hover());
    let rect = rect.shrink2(Vec2::new(8.0, 0.0));
    text_in(ui, Rect::from_x_y_ranges(rect.left()..=rect.left() + label_width, rect.y_range()), label, FontId::proportional(12.0), theme::WEAK, false);
    text_in(ui, Rect::from_x_y_ranges(rect.left() + label_width + 8.0..=rect.right(), rect.y_range()), value, FontId::proportional(12.0), color, false);
}

/// "4,400 ft".
pub fn feet(feet: f64) -> String {
    let rounded = (feet / 100.0).round() as i64 * 100;
    i18n::tr!("{height} ft", height = i18n::group_digits(rounded))
}

/// Six dots, to move a line of a list with the mouse, or with the arrows once it has the keyboard. Returns whether it was just taken, and how
/// many lines down the arrows ask for.
pub fn grip(ui: &mut Ui, rect: Rect, id: egui::Id, tooltip: &str, is_dragged: bool) -> (bool, isize) {
    let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_text(tooltip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tooltip));
    if is_dragged || response.hovered() {
        ui.ctx().set_cursor_icon(if is_dragged { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    let color = if is_dragged || response.has_focus() { theme::ACCENT } else if response.hovered() { theme::TEXT } else { theme::WEAK };
    for dot in 0..6 {
        let place = rect.center() + Vec2::new(if dot % 2 == 0 { -2.5 } else { 2.5 }, (dot / 2) as f32 * 5.0 - 5.0);
        ui.painter().circle_filled(place, 1.2, color);
    }
    let mut step = 0;
    if response.has_focus() {
        // the arrows would go to the next field
        let keeps_arrows = egui::EventFilter { vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, keeps_arrows));
        step = ui.input(|input| isize::from(input.key_pressed(egui::Key::ArrowDown)) - isize::from(input.key_pressed(egui::Key::ArrowUp)));
    }
    (response.drag_started(), step)
}

/// While a line is dragged: from which one to which one it goes now, and `dragged` follows it.
pub fn dragged_line(ui: &Ui, dragged: &mut Option<usize>, lines: &[Rect]) -> Option<(usize, usize)> {
    let from = (*dragged)?;
    if !ui.input(|input| input.pointer.any_down()) {
        *dragged = None;
        return None;
    }
    let pointer = ui.input(|input| input.pointer.is_decidedly_dragging().then(|| input.pointer.interact_pos()).flatten())?;
    let to = line_at(lines, pointer.y).filter(|&to| to != from)?;
    *dragged = Some(to);
    Some((from, to))
}

pub fn move_line<T>(list: &mut Vec<T>, from: usize, to: usize) {
    let moved = list.remove(from);
    list.insert(to, moved);
}

/// The line under that height; beyond the ends, the first or the last one.
fn line_at(lines: &[Rect], y: f32) -> Option<usize> {
    lines.iter().position(|line| y < line.bottom()).or(lines.len().checked_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_where_the_mouse_is() {
        let lines = [0.0, 32.0, 64.0].map(|top| Rect::from_min_size(egui::pos2(0.0, top), Vec2::new(400.0, 24.0)));
        assert_eq!([-50.0, 10.0, 28.0, 40.0, 500.0].map(|y| line_at(&lines, y)), [Some(0), Some(0), Some(1), Some(1), Some(2)]);
        assert_eq!(line_at(&[], 10.0), None);
    }
}
