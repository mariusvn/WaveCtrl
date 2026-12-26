//! What a controller changes ten times an hour, in the status bar of the views that have a scope: range, vectors, history, levels. A click
//! opens the choices, the wheel goes from one to the next.

use super::StatusCells;
use crate::action::Action;
use crate::app::App;
use crate::control::draw;
use crate::mode::Mode;
use crate::preferences::{VECTOR_LENGTHS_S, vector_length_name};
use egui::{Event, MouseWheelUnit, PopupCloseBehavior, RectAlign, Response, Ui};
use i18n::tr;
use picture::HISTORY_LENGTH;
use picture::geometry::METRES_PER_NM;
use scope::View;
use scope::map::{Layers, LevelFilter};
use ui::keymap::Action as _;
use ui::theme;

/// From the middle of the scope to its top edge.
const RANGES_NM: [u32; 8] = [5, 10, 20, 40, 60, 80, 120, 200];
/// The bands one asks for most: around an airfield, under and over the limit of the upper airspace.
const BANDS: [[u16; 2]; 3] = [[0, 100], [0, 245], [245, LevelFilter::GREATEST]];
const MENU_WIDTH: f32 = 150.0;
const LEVELS_WIDTH: f32 = 236.0;

pub fn show(app: &mut App, ui: &mut Ui, cells: &mut StatusCells) {
    range(app, ui, cells);
    // Coverage draws no aircraft
    if app.mode != Mode::Coverage {
        vectors(app, ui, cells);
        history(app, ui, cells);
        levels(app, ui, cells);
    }
}

/// Notches of the wheel over `cell` in this frame, those of a trackpad added up.
fn notches(ui: &Ui, cell: &Response) -> i32 {
    if !cell.hovered() {
        return 0;
    }
    const POINTS_PER_NOTCH: f32 = 40.0;
    let turned: f32 = ui.input(|input| {
        let of_event = |event: &Event| match event {
            Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. } => delta.y,
            Event::MouseWheel { delta, .. } => delta.y * POINTS_PER_NOTCH,
            _ => 0.0,
        };
        input.events.iter().map(of_event).sum()
    });
    let left_over = cell.id.with("wheel");
    let points = turned + ui.data(|data| data.get_temp::<f32>(left_over)).unwrap_or(0.0);
    let steps = (points / POINTS_PER_NOTCH).trunc();
    ui.data_mut(|data| data.insert_temp(left_over, points - steps * POINTS_PER_NOTCH));
    steps as i32
}

/// The place `steps` further in a list, within it.
fn step(place: usize, steps: i32, count: usize) -> usize {
    (place as i32 + steps).clamp(0, count as i32 - 1) as usize
}

/// "Speed Vectors (V)", and how to change it.
fn tooltip(app: &App, ui: &Ui, action: Action) -> String {
    let keys = app.keymap.text(ui.ctx(), action);
    let name = if keys.is_empty() { action.label().to_string() } else { tr!("{name} ({keys})", name = action.label(), keys = keys) };
    format!("{name}\n{}", tr!("Click to choose, or turn the wheel"))
}

// ---------------- range ----------------

fn range_nm(view: &View) -> f64 {
    f64::from(view.rect.height()) / 2.0 * view.metres_per_point / METRES_PER_NM
}

fn range_text(range_nm: f64) -> String {
    // a hair under a whole number is that number
    if range_nm < 9.95 { i18n::format_decimal(range_nm, 1) } else { format!("{}", (range_nm + 0.05).floor()) }
}

fn range(app: &mut App, ui: &mut Ui, cells: &mut StatusCells) {
    let now_nm = range_nm(app.view_on_show());
    let longest = tr!("Range {range} NM", range = "000");
    let cell = cells.add_choice(ui, &longest, &tr!("Range {range} NM", range = range_text(now_nm)), theme::STATUS_TEXT, &tr!("Range, from the middle of the scope to its top\nClick to choose, or turn the wheel"));
    let steps = notches(ui, &cell);
    let mut chosen = None;
    draw::popup(&cell).align(RectAlign::TOP_START).show(|ui| {
        draw::menu_title(ui, MENU_WIDTH, tr!("Range"));
        for range_nm in RANGES_NM {
            if draw::menu_row(ui, MENU_WIDTH, &tr!("{range} NM", range = range_nm), "", (now_nm - f64::from(range_nm)).abs() < 0.05) {
                chosen = Some(range_nm);
                ui.close();
            }
        }
    });
    let view = app.view_on_show_mut().0;
    if let Some(chosen_nm) = chosen {
        view.zoom_at(now_nm / f64::from(chosen_nm), view.rect.center());
    } else if steps != 0 {
        // as over the scope: up is closer
        view.zoom_at(1.25_f64.powi(steps), view.rect.center());
    }
    if chosen.is_some() || steps != 0 {
        ui.ctx().request_repaint();
    }
}

// ---------------- vectors and history ----------------

/// Off, then each length.
fn vector_place(layers: &Layers) -> usize {
    if !layers.vectors {
        return 0;
    }
    // one from a settings file may be between two
    VECTOR_LENGTHS_S.iter().position(|&length_s| length_s >= layers.vector_length_s).map_or(VECTOR_LENGTHS_S.len(), |place| place + 1)
}

fn choose_vector(layers: &mut Layers, place: usize) {
    layers.vectors = place > 0;
    if let Some(length_s) = place.checked_sub(1).and_then(|place| VECTOR_LENGTHS_S.get(place)) {
        layers.vector_length_s = *length_s;
    }
}

fn vectors(app: &mut App, ui: &mut Ui, cells: &mut StatusCells) {
    let now = vector_place(&app.layers);
    let name = |place: usize| place.checked_sub(1).map_or_else(|| tr!("No vectors").to_string(), |place| tr!("Vectors {length}", length = vector_length_name(VECTOR_LENGTHS_S[place])));
    let tooltip = tooltip(app, ui, Action::ToggleVectors);
    let cell = cells.add_choice(ui, &name(1), &name(now), theme::STATUS_TEXT, &tooltip);
    let steps = notches(ui, &cell);
    let count = VECTOR_LENGTHS_S.len() + 1;
    let mut chosen = (steps != 0).then(|| step(now, steps, count));
    draw::popup(&cell).align(RectAlign::TOP_START).show(|ui| {
        draw::menu_title(ui, MENU_WIDTH, Action::ToggleVectors.label());
        for place in 0..count {
            let text = place.checked_sub(1).map_or(tr!("Off"), |place| vector_length_name(VECTOR_LENGTHS_S[place]));
            if draw::menu_row(ui, MENU_WIDTH, text, "", place == now) {
                chosen = Some(place);
                ui.close();
            }
        }
    });
    if let Some(chosen) = chosen {
        choose_vector(&mut app.layers, chosen);
        ui.ctx().request_repaint();
    }
}

fn history_place(layers: &Layers) -> usize {
    if layers.history { usize::from(layers.history_dots) } else { 0 }
}

fn choose_history(layers: &mut Layers, dots: usize) {
    layers.history = dots > 0;
    // what the layer had comes back when it is switched on again
    if dots > 0 {
        layers.history_dots = dots as u8;
    }
}

fn history(app: &mut App, ui: &mut Ui, cells: &mut StatusCells) {
    let now = history_place(&app.layers);
    let name = |dots: usize| if dots == 0 { tr!("No history").to_string() } else { tr!("History {count}", count = dots) };
    let tooltip = tooltip(app, ui, Action::ToggleHistory);
    let cell = cells.add_choice(ui, &name(0), &name(now), theme::STATUS_TEXT, &tooltip);
    let steps = notches(ui, &cell);
    let mut chosen = (steps != 0).then(|| step(now, steps, HISTORY_LENGTH + 1));
    draw::popup(&cell).align(RectAlign::TOP_START).show(|ui| {
        draw::menu_title(ui, MENU_WIDTH, Action::ToggleHistory.label());
        for dots in 0..=HISTORY_LENGTH {
            if draw::menu_row(ui, MENU_WIDTH, &if dots == 0 { tr!("Off").to_string() } else { dots.to_string() }, "", dots == now) {
                chosen = Some(dots);
                ui.close();
            }
        }
    });
    if let Some(chosen) = chosen {
        choose_history(&mut app.layers, chosen);
        ui.ctx().request_repaint();
    }
}

// ---------------- levels ----------------

fn band_text([lowest, highest]: [u16; 2]) -> String {
    tr!("{lowest} to {highest}", lowest = format!("{lowest:03}"), highest = format!("{highest:03}"))
}

/// Amber as long as it is on: a filter that one forgets is an aircraft that one forgets.
fn levels(app: &mut App, ui: &mut Ui, cells: &mut StatusCells) {
    let filter = app.layers.levels;
    let of_band = |band| tr!("Levels {band}", band = band_text(band));
    let text = if filter.is_on { of_band([filter.lowest, filter.highest]) } else { tr!("All levels").to_string() };
    let mut tooltip = Action::ToggleLevels.label().to_string();
    let keys = app.keymap.text(ui.ctx(), Action::ToggleLevels);
    if !keys.is_empty() {
        tooltip = tr!("{name} ({keys})", name = tooltip, keys = keys);
    }
    if filter.is_on {
        tooltip = format!("{tooltip}\n{}", tr!("Reduced to their symbol: {count}", count = app.traffic.reduced_count()));
    }
    let cell = cells.add_choice(ui, &of_band([0, 0]), &text, if filter.is_on { theme::WARN } else { theme::STATUS_TEXT }, &tooltip);
    draw::popup(&cell).align(RectAlign::TOP_START).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        draw::menu_title(ui, LEVELS_WIDTH, Action::ToggleLevels.label());
        if draw::menu_row(ui, LEVELS_WIDTH, tr!("All levels"), "", !filter.is_on) {
            app.layers.levels.is_on = false;
            ui.close();
        }
        for band in BANDS {
            if draw::menu_row(ui, LEVELS_WIDTH, &band_text(band), "", filter.is_on && band == [filter.lowest, filter.highest]) {
                app.layers.levels = LevelFilter { is_on: true, lowest: band[0], highest: band[1] };
                ui.close();
            }
        }
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(LEVELS_WIDTH - 20.0);
            level_fields(ui, &mut app.layers.levels);
            ui.add_space(8.0);
            ui.label(egui::RichText::new(tr!("The rest keeps its symbol. Your flights, those that are announced, conflicts, hostiles, emergencies and echoes without a level stay whole.")).font(draw::small()).color(theme::WEAK));
        });
    });
}

/// Both limits, typed or dragged. A change switches the filter on: that is what one wants to see.
pub fn level_fields(ui: &mut Ui, filter: &mut LevelFilter) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        // menus take the frames away
        ui.visuals_mut().button_frame = true;
        let field_look = &mut ui.visuals_mut().widgets.inactive;
        (field_look.weak_bg_fill, field_look.bg_stroke) = (draw::FIELD, egui::Stroke::new(1.0_f32, draw::FIELD_LINE));
        let mut field = |value: &mut u16, range: std::ops::RangeInclusive<u16>| {
            ui.add(egui::DragValue::new(value).range(range).speed(1.0).update_while_editing(false).custom_formatter(|level, _| format!("{level:03.0}"))).changed()
        };
        let (lowest, highest) = (filter.lowest, filter.highest);
        let is_changed = [field(&mut filter.lowest, 0..=highest), field(&mut filter.highest, lowest..=LevelFilter::GREATEST)];
        if is_changed.contains(&true) {
            *filter = LevelFilter { is_on: true, ..*filter }.within_limits();
        }
        ui.label(egui::RichText::new(tr!("hundreds of feet")).font(draw::small()).color(theme::WEAK));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_that_was_chosen_reads_as_it_was_chosen() {
        let mut view = View::default();
        for range in RANGES_NM {
            view.zoom_at(range_nm(&view) / f64::from(range), view.rect.center());
            let read = range_text(range_nm(&view));
            assert_eq!(read.split(['.', ',']).next(), Some(range.to_string().as_str()));
        }
        assert_eq!(range_text(47.93), "47");
    }

    #[test]
    fn the_wheel_goes_through_every_choice_and_stops_at_both_ends() {
        let mut layers = Layers::default();
        let count = VECTOR_LENGTHS_S.len() + 1;
        for expected in [2, 3, 4, 5, 5] {
            assert_eq!(vector_place(&layers), expected);
            choose_vector(&mut layers, step(expected, 1, count));
        }
        choose_vector(&mut layers, step(5, -9, count));
        assert!(!layers.vectors && layers.vector_length_s == 300);
        // off, then on again: as it was
        choose_history(&mut layers, 3);
        choose_history(&mut layers, 0);
        assert_eq!((history_place(&layers), layers.history_dots), (0, 3));
        // between two lengths, from a file
        assert_eq!(vector_place(&Layers { vector_length_s: 90, ..Layers::default() }), 3);
    }
}
