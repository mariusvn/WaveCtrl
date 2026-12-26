//! The large label: its fields on a grid of characters, chosen, moved and thrown away with the mouse.

use super::edit::{self, Place, Spot};
use super::sample;
use crate::app::App;
use crate::control::draw;
use egui::{Color32, CursorIcon, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use i18n::tr;
use scope::label::{Cell, ClimbArrow, Composed, Field, FieldKind, LabelContext, Line, compose_lines};
use scope::{Canvas, Theme, View, font};
use ui::panels::body_font;
use ui::theme;

/// The mock-up's drawing; everything keeps its proportions in a smaller one.
const DRAWN_SIZE: Vec2 = vec2(950.0, 340.0);
const LETTER_SIZE: f32 = 34.0;
const ROW_HEIGHT: f32 = 51.0;
/// Place of the first character, and top of the first line.
const GRID_START: Vec2 = vec2(330.0, 64.0);
const GRID_COLUMNS: usize = 24;
/// Of a field that says nothing now.
const DIM: f32 = 0.45;
/// Close to the edge between two lines, as a part of a line: a new line is made there.
const EDGE: f32 = 0.13;
const GHOST_LETTER_SIZE: f32 = 22.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dragged {
    Field(Spot),
    /// Not in the label yet.
    Chip(FieldKind),
}

/// A field on the grid.
struct Placed {
    spot: Spot,
    /// The climb arrow stands half a character away from its level.
    column: f32,
    columns: usize,
    /// What the label says there; none: nothing now.
    cell: Option<Cell>,
    rect: Rect,
}

/// Memory kept from one frame to the next.
#[derive(Default)]
pub struct Drawing {
    composed: Composed,
    placed: Vec<Placed>,
    pub dragged: Option<Dragged>,
}

/// Where the grid is, and how large.
#[derive(Clone, Copy)]
struct Grid {
    area: Rect,
    left: f32,
    top: f32,
    /// 1 at the size of the mock-up.
    scale: f32,
    line_count: usize,
}

impl Grid {
    fn new(area: Rect, columns: f32, line_count: usize) -> Grid {
        let stretch = area.size() / DRAWN_SIZE;
        let (left, top) = (area.left() + GRID_START.x * stretch.x.min(1.2), area.top() + GRID_START.y * stretch.y);
        // room for one more line, where a field can be dropped
        let by_height = (area.bottom() - 8.0 - top) / ((line_count + 1) as f32 * ROW_HEIGHT);
        let by_width = (area.right() - 24.0 - left) / (columns.max(1.0) * LETTER_SIZE * font::ADVANCE_EM);
        Grid { area, left, top, scale: by_height.min(by_width).clamp(0.3, 1.0), line_count }
    }

    fn letter_size(&self) -> f32 {
        LETTER_SIZE * self.scale
    }

    fn advance(&self) -> f32 {
        self.letter_size() * font::ADVANCE_EM
    }

    fn line_top(&self, line: usize) -> f32 {
        self.top + line as f32 * ROW_HEIGHT * self.scale
    }

    fn box_of(&self, line: usize, column: f32, columns: f32) -> Rect {
        let left = self.left + column * self.advance() - 5.0 * self.scale;
        Rect::from_min_size(pos2(left, self.line_top(line) + 6.7 * self.scale), vec2(columns * self.advance() + 10.0 * self.scale, 43.5 * self.scale))
    }

    /// Where a field would go. None: it would be thrown away.
    fn place_at(&self, pointer: Pos2, placed: &[Placed]) -> Option<Place> {
        let target = Rect::from_min_max(pos2(self.left - 30.0, self.top - 40.0), self.area.max).intersect(self.area);
        if !target.contains(pointer) {
            return None;
        }
        let row = (pointer.y - self.top) / (ROW_HEIGHT * self.scale);
        if row >= self.line_count as f32 {
            return Some(Place::NewLine(self.line_count));
        }
        if row < EDGE {
            return Some(Place::NewLine(0));
        }
        let (line, part) = (row as usize, row.fract());
        if part < EDGE {
            return Some(Place::NewLine(line));
        }
        if part > 1.0 - EDGE {
            return Some(Place::NewLine(line + 1));
        }
        let field = placed.iter().filter(|field| field.spot.line == line && field.rect.center().x < pointer.x).count();
        Some(Place::Before(Spot { line, field }))
    }
}

fn letter_count(text: &str) -> usize {
    text.chars().count()
}

/// Gives each field its columns, also those that say nothing now. Returns the width of the longest line.
fn place_fields(placed: &mut Vec<Placed>, lines: &[Line], composed: &Composed) -> f32 {
    placed.clear();
    let mut cells = composed.lines().flatten().peekable();
    let mut longest = 0.0f32;
    for (line, fields) in lines.iter().enumerate() {
        let mut end = 0.0f32;
        for (index, field) in fields.iter().enumerate() {
            let cell = cells.next_if(|cell| cell.style_line == line && cell.style_field == index).copied();
            let of_example = || if field.width > 0 { field.width as usize } else { letter_count(&field.prefix) + letter_count(sample::example(field.shows)) };
            let columns = cell.map_or_else(of_example, |cell| cell.columns);
            let column = match (index, field.shows) {
                (0, _) => 0.0,
                (_, FieldKind::ClimbArrow) => end + 0.5,
                _ => (end + 0.5).ceil(),
            };
            end = column + columns as f32;
            placed.push(Placed { spot: Spot { line, field: index }, column, columns, cell, rect: Rect::NOTHING });
        }
        longest = longest.max(end);
    }
    longest
}

/// Draws it over the width of `ui`, and changes the profile when a field is dropped.
pub fn show(app: &mut App, ui: &mut Ui, height: f32) {
    let (area, background) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let (kind, size) = (app.labels.kind, app.labels.size);
    let of_state = sample::color_now(app);
    let Drawing { mut composed, mut placed, mut dragged } = std::mem::take(&mut app.labels.drawing);
    let lines = app.profile.style(kind).lines(size);
    let (contact, _) = app.labels.sample.contact(app.session.as_ref());
    compose_lines(&mut composed, lines, contact, &context(app, false));
    let longest = place_fields(&mut placed, lines, &composed);
    let grid = Grid::new(area, longest, lines.len());

    let mut selected = app.labels.selected;
    let mut hovered = None;
    for field in &mut placed {
        field.rect = grid.box_of(field.spot.line, field.column, field.columns as f32);
        let mut response = ui.interact(field.rect, background.id.with((field.spot.line, field.spot.field)), Sense::click_and_drag());
        let name = edit::field(lines, field.spot).map_or("", |field| field.shows.label());
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected == Some(field.spot), name));
        if response.drag_started_by(egui::PointerButton::Primary) {
            dragged = Some(Dragged::Field(field.spot));
        }
        if response.clicked() || response.drag_started() {
            selected = Some(field.spot);
        }
        if response.hovered() && dragged.is_none() {
            hovered = Some(field.spot);
            if field.cell.is_none() {
                response = response.on_hover_text(tr!("{field}: nothing to say now, this is an example", field = name));
            }
            response.on_hover_cursor(CursorIcon::Grab);
        }
    }
    if background.clicked() {
        selected = None;
    }

    let pointer = ui.input(|input| input.pointer.latest_pos());
    let place = pointer.filter(|_| dragged.is_some()).and_then(|pointer| grid.place_at(pointer, &placed));
    let mut canvas = Canvas::new();
    canvas.rect(area, app.theme.sea, Stroke::NONE);
    draw_grid(&mut canvas, &app.theme, &grid);
    draw_symbol(&mut canvas, &grid, of_state);
    for field in &placed {
        let Some(style) = edit::field(lines, field.spot) else { continue };
        let state = match (selected == Some(field.spot), hovered == Some(field.spot)) {
            _ if dragged == Some(Dragged::Field(field.spot)) => BoxState::Leaving,
            (true, _) => BoxState::Selected,
            (_, true) => BoxState::Hovered,
            _ => BoxState::Plain,
        };
        draw_field(&mut canvas, &grid, &composed, field, style, state, (&app.theme, of_state));
    }
    if let Some(place) = place {
        draw_insertion(&mut canvas, &grid, &placed, place, longest);
    }
    scope::render::paint(ui.painter(), &View { rect: area, ..View::default() }, None, &app.theme, canvas);

    let number_painter = ui.painter().with_clip_rect(area);
    for line in 0..lines.len() {
        let at = pos2(grid.left - 22.0, grid.line_top(line) + 28.0 * grid.scale);
        number_painter.text(at, egui::Align2::RIGHT_CENTER, line + 1, body_font(), app.theme.area_text);
    }
    let note_top = grid.line_top(lines.len()) + 11.0 * grid.scale;
    let note = match (dragged, place, selected.and_then(|selected| placed.iter().find(|field| field.spot == selected))) {
        (Some(Dragged::Field(_)), None, _) => tr!("Release here to take the field out").to_string(),
        (Some(_), ..) => String::new(),
        (None, _, Some(field)) => {
            let name = lower_first(edit::field(lines, field.spot).map_or("", |field| field.shows.label()));
            tr!("Selected: {field}, line {line}, column {column}", field = name, line = field.spot.line + 1, column = field.column as usize + 1)
        }
        (None, ..) if lines.is_empty() => tr!("This label is empty: click a field below, or drag it here").to_string(),
        (None, ..) => String::new(),
    };
    if !note.is_empty() && note_top + 24.0 < area.bottom() {
        draw_note(ui, pos2(grid.left - 5.0, note_top), &note, area.right() - 10.0);
    }

    let mut dropped = None;
    if let (Some(moved), Some(pointer)) = (dragged, pointer) {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let name = match moved {
            Dragged::Chip(kind) => kind.label(),
            Dragged::Field(spot) => edit::field(lines, spot).map_or("", |field| field.shows.label()),
        };
        let is_thrown_away = place.is_none() && matches!(moved, Dragged::Field(_));
        draw_ghost(ui, &app.theme, pointer, name, is_thrown_away);
        let (is_down, is_released, is_cancelled) = ui.input(|input| (input.pointer.primary_down(), input.pointer.primary_released(), input.key_pressed(egui::Key::Escape)));
        if is_cancelled || !is_down {
            dragged = None;
            // released while another view was shown: nothing was dropped here
            dropped = Some((moved, place)).filter(|_| is_released && !is_cancelled);
        }
        ui.ctx().request_repaint();
    }
    if let Some((moved, place)) = dropped {
        selected = drop_field(app, moved, place);
    }
    app.labels.selected = selected;
    app.labels.drawing = Drawing { composed, placed, dragged };
}

/// Returns where the field is now, if it is still in the label.
fn drop_field(app: &mut App, moved: Dragged, place: Option<Place>) -> Option<Spot> {
    let (kind, size) = (app.labels.kind, app.labels.size);
    match (moved, place) {
        (Dragged::Field(from), Some(place)) => Some(edit::move_to(app.profile.style_mut(kind).lines_mut(size), from, place)),
        (Dragged::Field(from), None) => {
            edit::remove(app.profile.style_mut(kind).lines_mut(size), from);
            None
        }
        (Dragged::Chip(field), Some(place)) => {
            let field = super::usual_field(app, field);
            Some(edit::insert(app.profile.style_mut(kind).lines_mut(size), place, field))
        }
        (Dragged::Chip(_), None) => app.labels.selected,
    }
}

/// What the labels of the editor need besides their contact.
pub fn context(app: &App, shows_alternate: bool) -> LabelContext<'_> {
    LabelContext {
        time_s: app.session.as_ref().map_or(0.0, |session| session.time_s()),
        variation_deg: app.chart.variation_deg,
        day_start_s: app.session.as_ref().map_or(0.0, |session| session.day_start_s()),
        bullseye: app.chart.bullseye,
        chart: &app.chart,
        shows_alternate,
        plugin_texts: &app.traffic.plugin_texts,
    }
}

pub fn lower_first(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

// ---------------- drawing ----------------

fn draw_grid(canvas: &mut Canvas, theme: &Theme, grid: &Grid) {
    let color = theme.rings.gamma_multiply(0.5);
    let room = ((grid.area.right() - 10.0 - grid.left) / grid.advance()).max(1.0) as usize;
    let columns = room.min((GRID_COLUMNS as f32 / grid.scale) as usize);
    let bottom = (grid.line_top(grid.line_count.max(1)) + 32.0 * grid.scale).min(grid.area.bottom());
    for column in 0..=columns {
        let x = grid.left + column as f32 * grid.advance();
        canvas.line(pos2(x, grid.top - 6.0), pos2(x, bottom), 1.0, color);
    }
    for line in 1..=grid.line_count {
        let y = grid.line_top(line);
        canvas.line(pos2(grid.left - 10.0, y), pos2(grid.left + columns as f32 * grid.advance(), y), 1.0, color);
    }
}

/// The aircraft of the label, on its left, with its vector and leader.
fn draw_symbol(canvas: &mut Canvas, grid: &Grid, color: Color32) {
    let stretch = vec2((grid.left - grid.area.left()) / GRID_START.x, grid.area.height() / DRAWN_SIZE.y);
    let at = |x: f32, y: f32| grid.area.min + vec2(x, y) * stretch;
    let scale = stretch.min_elem().min(1.0);
    let centre = at(150.0, 252.0);
    canvas.line(centre, at(52.0, 296.0), 3.0 * scale, color);
    canvas.line(at(165.0, 240.0), at(286.0, 139.7), 2.0 * scale, color.gamma_multiply(0.6));
    canvas.disc(centre, 11.0 * scale, color);
}

#[derive(Clone, Copy, PartialEq)]
enum BoxState {
    Plain,
    Hovered,
    Selected,
    /// Being dragged elsewhere.
    Leaving,
}

fn dashed_box(canvas: &mut Canvas, rect: Rect, width: f32, color: Color32) {
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
    canvas.dashed_polyline(&corners, width, color, 4.0, 3.0);
}

fn draw_field(canvas: &mut Canvas, grid: &Grid, composed: &Composed, placed: &Placed, field: &Field, state: BoxState, (theme, of_state): (&Theme, Color32)) {
    match state {
        BoxState::Selected => canvas.rect(placed.rect, theme::SEL_BG, Stroke::new(1.5_f32, theme::FOCUS)),
        BoxState::Hovered => {
            canvas.rect(placed.rect, theme::SEL_BG.gamma_multiply(0.5), Stroke::NONE);
            dashed_box(canvas, placed.rect, 1.0, theme::FOCUS);
        }
        BoxState::Plain | BoxState::Leaving => dashed_box(canvas, placed.rect, 1.0, theme.ring_text.gamma_multiply(0.6)),
    }
    let is_bold = field.is_bold;
    let (color, arrow) = match placed.cell {
        Some(cell) => (cell.color.in_theme(theme, of_state), cell.arrow),
        None => (field.color.in_theme(theme, of_state).gamma_multiply(DIM), (field.shows == FieldKind::ClimbArrow).then_some(ClimbArrow::Up)),
    };
    let color = if state == BoxState::Leaving { color.gamma_multiply(0.4) } else { color };
    let baseline = pos2(grid.left + placed.column * grid.advance(), grid.line_top(placed.spot.line) + 40.0 * grid.scale);
    if let Some(arrow) = arrow {
        // as `Composed::paint` draws it
        let em = grid.letter_size() / 12.5;
        let (tip, base) = if arrow == ClimbArrow::Up { (-7.2, 5.1) } else { (-1.3, -5.1) };
        let tip = baseline + vec2(grid.advance() / 2.0, tip * em);
        canvas.triangle([tip, tip + vec2(-3.0, base) * em, tip + vec2(3.0, base) * em], color);
        return;
    }
    match &placed.cell {
        Some(cell) => {
            canvas.text(baseline, composed.text(cell), grid.letter_size(), is_bold, color);
        }
        None => {
            let example_start = baseline.x + letter_count(&field.prefix).min(placed.columns) as f32 * grid.advance();
            let example = sample::example(field.shows);
            let room = placed.columns.saturating_sub(letter_count(&field.prefix)).min(example.len());
            canvas.text(baseline, if room > 0 { &field.prefix } else { "" }, grid.letter_size(), is_bold, color);
            canvas.text(pos2(example_start, baseline.y), &example[..room], grid.letter_size(), is_bold, color);
        }
    }
}

/// A bar where the dragged field would go: between two fields, or between two lines.
fn draw_insertion(canvas: &mut Canvas, grid: &Grid, placed: &[Placed], place: Place, longest: f32) {
    let color = theme::FOCUS;
    match place {
        Place::NewLine(line) => {
            let y = grid.line_top(line) + 3.0 * grid.scale;
            let right = (grid.left + longest.max(8.0) * grid.advance()).min(grid.area.right() - 8.0);
            canvas.line(pos2(grid.left - 5.0, y), pos2(right, y), 2.5, color);
        }
        Place::Before(spot) => {
            let before = placed.iter().filter(|field| field.spot.line == spot.line && field.spot.field < spot.field).map(|field| field.rect.right()).next_back();
            let gap = 7.0 * grid.scale;
            let x = before.map_or(grid.left - 5.0 * grid.scale - gap, |right| right + gap);
            let row = grid.box_of(spot.line, 0.0, 1.0).y_range();
            canvas.line(pos2(x, row.min - 3.0), pos2(x, row.max + 3.0), 2.5, color);
        }
    }
}

fn draw_note(ui: &Ui, at: Pos2, text: &str, right: f32) {
    let galley = draw::cut(ui, text, body_font(), theme::TEXT, right - at.x - 18.0);
    let rect = Rect::from_min_size(at, vec2(galley.size().x + 18.0, 24.0));
    ui.painter().rect(rect, 3.0, theme::HEADER, Stroke::new(1.0_f32, Color32::from_rgb(0x4a, 0x50, 0x5a)), StrokeKind::Inside);
    ui.painter().galley(pos2(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0), galley, theme::TEXT);
}

/// What is dragged, beside the mouse and above everything, in the letters of the labels.
fn draw_ghost(ui: &Ui, scope_theme: &Theme, pointer: Pos2, name: &str, is_thrown_away: bool) {
    let window = ui.ctx().content_rect();
    let size = vec2(letter_count(name) as f32 * GHOST_LETTER_SIZE * font::ADVANCE_EM + 24.0, 38.0);
    let corner = pointer + vec2(14.0, -size.y / 2.0);
    let rect = Rect::from_min_size(corner.min(window.max - size).max(window.min), size);
    let (fill, border, color) = if is_thrown_away {
        (Color32::from_rgb(0x2a, 0x1b, 0x1c), theme::ERROR, ui::dialog::DANGER)
    } else {
        (Color32::from_rgb(0x22, 0x30, 0x3f), theme::FOCUS, Color32::from_rgb(0xa9, 0xca, 0xf3))
    };
    let mut canvas = Canvas::new();
    canvas.rect(rect, fill, Stroke::NONE);
    dashed_box(&mut canvas, rect.shrink(0.5), 1.0, border);
    canvas.text(rect.min + vec2(12.0, 26.0), name, GHOST_LETTER_SIZE, false, color);
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::new("dragged-label-field")));
    scope::render::paint(&painter, &View { rect, ..View::default() }, None, scope_theme, canvas);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_lines() -> (Grid, Vec<Placed>) {
        let lines = [vec![Field::new(FieldKind::Callsign), Field::new(FieldKind::NextSector)], vec![Field::new(FieldKind::Level), Field::new(FieldKind::ClimbArrow), Field::new(FieldKind::ExitPoint)], vec![Field::new(FieldKind::Type)]];
        let mut placed = Vec::new();
        let longest = place_fields(&mut placed, &lines, &Composed::default());
        let grid = Grid::new(Rect::from_min_size(pos2(250.0, 110.0), DRAWN_SIZE), longest, lines.len());
        placed.iter_mut().for_each(|field| field.rect = grid.box_of(field.spot.line, field.column, field.columns as f32));
        (grid, placed)
    }

    #[test]
    fn fields_stand_on_the_grid_of_the_mock_up() {
        let (grid, placed) = three_lines();
        assert_eq!(grid.scale, 1.0);
        let columns: Vec<f32> = placed.iter().map(|field| field.column).collect();
        // "HERKY51 SU", then "140", its arrow half a column away and "RIKSO"
        assert_eq!(columns, [0.0, 8.0, 0.0, 3.5, 5.0, 0.0]);
    }

    #[test]
    fn the_mouse_finds_where_a_field_goes() {
        let (grid, placed) = three_lines();
        let at = |field: usize, x: f32, y: f32| grid.place_at(placed[field].rect.center() + vec2(x, y), &placed);
        assert_eq!(at(1, -2.0, 0.0), Some(Place::Before(Spot { line: 0, field: 1 })));
        assert_eq!(at(1, 2.0, 0.0), Some(Place::Before(Spot { line: 0, field: 2 })));
        assert_eq!(at(2, 0.0, ROW_HEIGHT / 2.0 - 1.0), Some(Place::NewLine(2)));
        assert_eq!(at(5, 0.0, ROW_HEIGHT), Some(Place::NewLine(3)));
        // on the symbol, or below the drawing
        assert_eq!(at(0, -250.0, 0.0), None);
        assert_eq!(at(0, 0.0, 400.0), None);
    }
}
