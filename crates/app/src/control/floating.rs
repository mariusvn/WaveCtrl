//! The windows over the scope: who will enter the sector, the final from the side, the alerts, the measures.

use super::alerts::{self, Alerts};
use super::draw::{self, own_icon};
use crate::action::Action;
use crate::app::App;
use crate::session::Session;
use crate::widgets::{self, Cell, Column};
use egui::{Align2, Color32, FontId, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use i18n::tr;
use picture::chart::Airfield;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, is_inside};
use picture::{Chart, Contact, ControlState, Flat, FlightPlan, Subject, Work};
use scope::Theme;
use std::collections::HashMap;
use std::sync::Arc;
use ui::icons::{self, icon};
use ui::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FloatingWindow {
    SectorInbound,
    Final,
    /// Those of now and those that ended.
    Alerts,
    RawVideo,
}

/// Where a window is, from its own corner of the scope: it follows it when the main window changes size.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Placement {
    is_open: bool,
    /// None until the user folds or unfolds it: folded where it would take too much of the scope.
    folding: Option<bool>,
    offset: Vec2,
}

impl Placement {
    fn at(offset: Vec2) -> Placement {
        Placement { is_open: true, folding: None, offset }
    }

    fn is_collapsed(&self, scope: Rect) -> bool {
        // two of them side by side, or one over the other, leave more than half of a scope of this size
        const ROOMY: Vec2 = Vec2::new(900.0, 600.0);
        self.folding.unwrap_or(scope.width() < ROOMY.x || scope.height() < ROOMY.y)
    }
}

pub struct Floating {
    inbound: Placement,
    final_approach: Placement,
    alerts: Placement,
    raw_video: Placement,
    /// The program closed the list of the sector because nobody can be in it: it comes back with the next recording.
    is_inbound_put_away: bool,
    /// The list of the measures shows itself when there are several.
    measures: Placement,
    /// How far ahead the list of the sector looks.
    horizon_min: u32,
    /// Index in the chart of the airfield whose final the user wants; none: where the traffic is.
    chosen_airfield: Option<usize>,
    shown_airfield: usize,
    seen: Seen,
}

impl Default for Floating {
    fn default() -> Floating {
        Floating { inbound: Placement::at(Vec2::splat(8.0)), final_approach: Placement::at(Vec2::new(8.0, -8.0)), alerts: Placement { is_open: false, ..Placement::at(Vec2::new(0.0, 8.0)) }, raw_video: Placement { is_open: false, ..Placement::at(Vec2::new(8.0, 0.0)) }, measures: Placement::at(Vec2::splat(-8.0)), is_inbound_put_away: false, horizon_min: 15, chosen_airfield: None, shown_airfield: 0, seen: Seen::default() }
    }
}

impl Floating {
    fn placement(&mut self, window: FloatingWindow) -> &mut Placement {
        match window {
            FloatingWindow::SectorInbound => &mut self.inbound,
            FloatingWindow::Final => &mut self.final_approach,
            FloatingWindow::Alerts => &mut self.alerts,
            FloatingWindow::RawVideo => &mut self.raw_video,
        }
    }

    pub fn is_open(&self, window: FloatingWindow) -> bool {
        match window {
            FloatingWindow::SectorInbound => self.inbound.is_open,
            FloatingWindow::Final => self.final_approach.is_open,
            FloatingWindow::Alerts => self.alerts.is_open,
            FloatingWindow::RawVideo => self.raw_video.is_open,
        }
    }

    /// Opens a closed window, closes an open one.
    pub fn toggle(&mut self, window: FloatingWindow) {
        let placement = self.placement(window);
        placement.is_open = !placement.is_open;
        placement.folding = Some(false);
    }

    /// `may_come`: whether a flight of this recording can be announced to the sector. The choice of the user holds between recordings where
    /// one can.
    pub fn let_inbound(&mut self, may_come: bool) {
        if may_come && self.is_inbound_put_away {
            (self.inbound.is_open, self.is_inbound_put_away) = (true, false);
        } else if !may_come && self.inbound.is_open {
            (self.inbound.is_open, self.is_inbound_put_away) = (false, true);
        }
    }

    /// Another recording: the windows stay where they are, without what they showed.
    pub fn forget(&mut self) {
        self.seen = Seen::default();
        self.chosen_airfield = None;
        self.shown_airfield = 0;
    }

    /// Reads the traffic again if the picture or the work changed since the last frame.
    fn follow(&mut self, session: &Session, chart: &Chart, own_sector: &str, theme: &Theme) {
        let key = Some((session.moment.number, session.change_number, self.horizon_min, theme.name));
        if self.seen.key == key {
            return;
        }
        let limits = chart.sector(own_sector).map(|sector| sector.limits.as_slice()).unwrap_or_default();
        let inbound = inbound(&session.plans, &session.works, &session.contacts, limits, session.second_of_day(session.time_s()), self.horizon_min);
        let finals: Vec<Vec<OnFinal>> = chart.airfields.iter().map(|airfield| on_final(airfield, &session.contacts)).collect();
        // stays on an airfield as long as somebody lands there
        if finals.get(self.shown_airfield).is_none_or(Vec::is_empty)
            && let Some((busiest, _)) = finals.iter().enumerate().filter(|(_, aircraft)| !aircraft.is_empty()).max_by_key(|(_, aircraft)| aircraft.len())
        {
            self.shown_airfield = busiest;
        }
        self.seen = Seen { key, inbound_rows: inbound.iter().take(ROWS_SHOWN).map(|flight| flight.cells(theme)).collect(), inbound, finals };
    }
}

/// What the windows show of one picture, in words already: it is drawn many times.
#[derive(Default)]
struct Seen {
    key: Option<(u64, u64, u32, scope::theme::ThemeName)>,
    inbound: Vec<Inbound>,
    inbound_rows: Vec<Vec<Cell>>,
    /// For each airfield of the chart.
    finals: Vec<Vec<OnFinal>>,
}

/// Draws the windows over `scope`, and tells the labels where they are.
pub fn show(app: &mut App, ctx: &egui::Context, scope: Rect) {
    // taken out while the rest of the app is read
    let mut floating = std::mem::take(&mut app.control.floating);
    let mut alerts = std::mem::take(&mut app.control.alerts);
    let mut pointed = Pointed::default();
    let mut removed_measures = None;
    app.work.pointed_measure = None;
    if app.work.measures.len() < SEVERAL_MEASURES {
        floating.measures.is_open = true;
    }
    if let Some(session) = &app.session {
        floating.follow(session, &app.chart, app.own_sector(), &app.theme);
        if !app.panels_hidden {
            if floating.inbound.is_open {
                let (rect, there) = sector_inbound(&mut floating, ctx, scope, app.selected.as_ref(), app.hovered.as_ref());
                app.obstacles.push(rect);
                pointed = there;
            }
            if floating.final_approach.is_open && !app.chart.airfields.is_empty() {
                let (rect, there) = final_approach(&mut floating, ctx, scope, &app.chart, &app.theme, app.selected.as_ref(), app.hovered.as_ref());
                app.obstacles.push(rect);
                pointed = there.or(pointed);
            }
            if floating.alerts.is_open {
                let (rect, there) = alerts_window(&mut floating.alerts, &mut alerts, ctx, scope, app.selected.as_ref(), app.hovered.as_ref());
                app.obstacles.push(rect);
                pointed = there.or(pointed);
            }
            if floating.raw_video.is_open {
                let looks = Looks { id: "raw-video", title: tr!("Raw video"), note: "", corner: Align2::LEFT_CENTER, size: crate::raw_video::WINDOW_SIZE, has_settings: false };
                let (rect, _) = window(ctx, scope, &mut floating.raw_video, looks, |_| {}, |ui, place| crate::raw_video::controls(ui, place, &mut app.preferences.raw_video, &session.picture().radars));
                app.obstacles.push(rect);
            }
            if floating.measures.is_open && app.work.measures.len() >= SEVERAL_MEASURES {
                let (rect, on_measure) = measure_list(&mut floating.measures, ctx, scope, &crate::work::measure::lines(app));
                app.obstacles.push(rect);
                (app.work.pointed_measure, removed_measures) = on_measure;
            }
        }
        // under one another in the corner, the most urgent on top
        let mut corner = scope.right_top() + Vec2::new(-8.0, 8.0);
        if let Some(answer) = alerts::conflict_box(ctx, scope, corner, session, &app.theme) {
            app.obstacles.push(answer.rect);
            corner.y = answer.rect.bottom() + 8.0;
            if answer.is_acknowledged {
                app.pending.push(Action::AcknowledgeConflict);
            }
            floating.alerts.is_open |= answer.asks_history;
            pointed = answer.pointed.or(pointed);
        }
        if let Some(answer) = alerts::emergency_box(ctx, scope, corner, &alerts, &app.theme) {
            app.obstacles.push(answer.rect);
            if answer.is_acknowledged {
                alerts.acknowledge();
                ctx.request_repaint();
            }
            floating.alerts.is_open |= answer.asks_history;
            pointed = answer.pointed.or(pointed);
        }
    }
    if pointed.clicked.is_some() {
        app.selected = pointed.clicked;
    }
    if pointed.hovered.is_some() {
        app.control.hovered_in_list = pointed.hovered;
    }
    if removed_measures.is_some() {
        // their list is drawn already
        ctx.request_repaint();
    }
    match removed_measures {
        Some(Removed::One(index)) => drop(app.work.measures.remove(index)),
        Some(Removed::All) => app.work.measures.clear(),
        None => {}
    }
    app.control.floating = floating;
    app.control.alerts = alerts;
}

/// The flight that a window has under the mouse, and the one that was clicked in it.
#[derive(Default)]
pub struct Pointed {
    pub clicked: Option<Subject>,
    pub hovered: Option<Subject>,
}

impl Pointed {
    fn or(self, before: Pointed) -> Pointed {
        Pointed { clicked: self.clicked.or(before.clicked), hovered: self.hovered.or(before.hovered) }
    }
}

/// Place of a line of a table with a heading, drawn at the top of `place`.
fn row_rect(place: Rect, row: usize) -> Rect {
    Rect::from_min_size(place.min + Vec2::new(0.0, widgets::ROW_HEIGHT * (row + 1) as f32), Vec2::new(place.width(), widgets::ROW_HEIGHT))
}

/// The line under the mouse, among the `count` of a table drawn at the top of `place`.
fn row_under_mouse(ui: &Ui, place: Rect, count: usize) -> Option<usize> {
    (0..count).find(|&row| ui.rect_contains_pointer(row_rect(place, row)))
}

/// Under a table that is drawn next: the line of the flight that the mouse shows on the scope.
fn mark_row(ui: &Ui, place: Rect, row: Option<usize>) {
    if let Some(row) = row {
        ui.painter().rect_filled(row_rect(place, row), 0.0, theme::HOVER);
    }
}

// ---------------- window ----------------

const STRIP_HEIGHT: f32 = 24.0;

/// Moved inside `scope`, from its top left corner if it is too large.
fn kept_inside(rect: Rect, scope: Rect) -> Rect {
    let limit = (scope.max - rect.size()).max(scope.min);
    Rect::from_min_size(rect.min.clamp(scope.min, limit), rect.size())
}

/// What a window is, apart from its content.
struct Looks<'a> {
    id: &'static str,
    title: &'a str,
    note: &'a str,
    /// The corner of the scope it holds to.
    corner: Align2,
    /// Without the strip nor the border.
    size: Vec2,
    has_settings: bool,
}

/// A window of the scope: its strip moves, folds and closes it, and opens its `settings`. `body` draws in the place it is given.
fn window<R>(ctx: &egui::Context, scope: Rect, placement: &mut Placement, looks: Looks, settings: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui, Rect) -> R) -> (Rect, Option<R>) {
    let is_collapsed = placement.is_collapsed(scope);
    let body_height = if is_collapsed { 0.0 } else { looks.size.y };
    let at_corner = looks.corner.align_size_within_rect(Vec2::new(looks.size.x, STRIP_HEIGHT + body_height) + Vec2::splat(2.0), scope);
    let place = kept_inside(at_corner.translate(placement.offset), scope).min;
    let rect = Rect::from_min_size(place.round(), at_corner.size());
    // its place is ours: egui would push it back by the size of the last frame
    let area = egui::Area::new(egui::Id::new(looks.id)).order(egui::Order::Middle).constrain(false).fade_in(false).sense(Sense::click_and_drag()).fixed_pos(rect.min);
    let result = area.show(ctx, |ui| {
        ui.set_clip_rect(scope);
        ui.allocate_rect(rect, Sense::hover());
        ui.painter().rect_filled(rect, 3.0, theme::PANEL);
        let strip = Rect::from_min_size(rect.min + Vec2::splat(1.0), Vec2::new(looks.size.x, STRIP_HEIGHT));
        title_strip(ui, strip, place - at_corner.min, placement, is_collapsed, &looks, settings);
        let result = (body_height > 0.0).then(|| body(ui, Rect::from_min_size(strip.left_bottom(), Vec2::new(looks.size.x, body_height))));
        ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0_f32, draw::OUTLINE), StrokeKind::Inside);
        result
    });
    (rect, result.inner)
}

/// `offset` is the one it is drawn at.
fn title_strip(ui: &mut Ui, strip: Rect, offset: Vec2, placement: &mut Placement, is_collapsed: bool, looks: &Looks, settings: impl FnOnce(&mut Ui)) {
    let handle = ui.interact(strip, ui.id().with("strip"), Sense::click_and_drag());
    let painter = ui.painter();
    painter.rect_filled(strip, egui::CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, theme::HEADER);
    draw::underline(ui, strip);
    let caret = egui::pos2(strip.left() + 10.5, strip.center().y);
    let corners = if is_collapsed { [(-2.0, -3.5), (2.5, 0.0), (-2.0, 3.5)] } else { [(-3.5, -2.0), (3.5, -2.0), (0.0, 2.5)] };
    painter.add(Shape::convex_polygon(corners.map(|(x, y)| caret + Vec2::new(x, y)).to_vec(), theme::WEAK, Stroke::NONE));
    let button = |from_right: f32| Rect::from_min_size(egui::pos2(strip.right() - 4.0 - 20.0 * (from_right + 1.0) - 2.0 * from_right, strip.top() + 2.0), Vec2::splat(20.0));
    let text_right = button(if looks.has_settings { 1.0 } else { 0.0 }).left() - 6.0;
    let title_left = strip.left() + 21.0;
    let title_rect = draw::put(ui, egui::pos2(title_left, strip.center().y), Align2::LEFT_CENTER, draw::cut(ui, looks.title, theme::semibold(12.0), theme::MENU_TEXT, text_right - title_left));
    let note_left = title_rect.right() + 6.0;
    if text_right - note_left > 12.0 {
        draw::put(ui, egui::pos2(note_left, strip.center().y), Align2::LEFT_CENTER, draw::cut(ui, looks.note, draw::body(), theme::WEAK, text_right - note_left));
    }
    handle.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::CollapsingHeader, true, looks.title));
    if handle.clicked() {
        placement.folding = Some(!is_collapsed);
    }
    if handle.dragged() {
        // not from the one it had: what was asked beyond the edges is not kept
        placement.offset = offset + handle.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        ui.ctx().request_repaint();
    }
    let close = icons::button_at(ui, button(0.0), ui.id().with("close"), icon!("close"), tr!("Close"), true, false);
    if close.clicked() {
        placement.is_open = false;
    }
    if !looks.has_settings {
        return;
    }
    let gear = icons::button_at(ui, button(1.0), ui.id().with("settings"), own_icon!("settings"), tr!("Settings"), true, false);
    draw::popup(&gear).align(egui::RectAlign::BOTTOM_END).show(settings);
}

// ---------------- sector inbound ----------------

const ROWS_SHOWN: usize = 12;
/// A flight late by more than this will not come.
const GIVEN_UP_AFTER_S: i32 = 600;

/// A flight announced to the sector and not yet in it.
#[derive(Clone, PartialEq, Debug)]
struct Inbound {
    callsign: String,
    short_type: String,
    entry_point: String,
    entry_time_s: u32,
    level: Option<u16>,
    from: String,
    is_late: bool,
    is_on_radar: bool,
}

impl Inbound {
    fn cells(&self, theme: &Theme) -> Vec<Cell> {
        let time = format!("{:02}:{:02}", self.entry_time_s / 3600, self.entry_time_s / 60 % 60);
        vec![
            Cell::colored(&self.callsign, theme.state(if self.is_on_radar { ControlState::Announced } else { ControlState::NotConcerned })).strong(),
            Cell::new(&self.short_type),
            Cell::new(&self.entry_point),
            if self.is_late { Cell::colored(time, theme::WARN) } else { Cell::new(time) },
            Cell::new(self.level.map_or_else(|| "---".to_string(), |level| format!("{level:03}"))),
            Cell::new(&self.from),
        ]
    }
}

/// From plans and radar contacts, the first to enter first.
fn inbound(plans: &[Arc<FlightPlan>], works: &HashMap<Subject, Work>, contacts: &[Contact], limits: &[Flat], now_s: u32, horizon_min: u32) -> Vec<Inbound> {
    let entering = |plan: &Arc<FlightPlan>| {
        let subject = Subject::Callsign(plan.callsign.clone());
        works.get(&subject).filter(|work| work.state == ControlState::Announced)?;
        let entry_time_s = plan.entry_time_s?;
        // across midnight as well
        let in_s = (entry_time_s as i32 - now_s as i32 + 43_200).rem_euclid(86_400) - 43_200;
        if in_s > horizon_min as i32 * 60 || in_s < -GIVEN_UP_AFTER_S {
            return None;
        }
        let contact = super::find_contact(contacts, &subject);
        if contact.is_some_and(|contact| is_inside(limits, contact.track.position)) {
            return None;
        }
        let flight = Inbound {
            callsign: plan.callsign.clone(),
            short_type: plan.short_type.clone(),
            entry_point: plan.entry_point.clone(),
            entry_time_s,
            level: plan.entry_level,
            from: plan.previous_sector.clone(),
            is_late: in_s < 0,
            is_on_radar: contact.is_some(),
        };
        Some((in_s, flight))
    };
    let mut flights: Vec<(i32, Inbound)> = plans.iter().filter_map(entering).collect();
    flights.sort_by_key(|(in_s, _)| *in_s);
    flights.into_iter().map(|(_, flight)| flight).collect()
}

fn sector_inbound(floating: &mut Floating, ctx: &egui::Context, scope: Rect, selected: Option<&Subject>, hovered: Option<&Subject>) -> (Rect, Pointed) {
    const WIDTH: f32 = 388.0;
    let Floating { inbound: placement, horizon_min, seen, .. } = floating;
    let hidden = seen.inbound.len() - seen.inbound_rows.len();
    let lines = 1 + seen.inbound_rows.len().max(1) + usize::from(hidden > 0);
    let note = tr!("next {minutes} min", minutes = *horizon_min);
    let looks = Looks { id: "sector-inbound", title: tr!("Sector inbound"), note: &note, corner: Align2::LEFT_TOP, size: Vec2::new(WIDTH, widgets::ROW_HEIGHT * lines as f32), has_settings: true };
    let settings = |ui: &mut Ui| {
        draw::menu_title(ui, 130.0, tr!("Look ahead"));
        for minutes in [10, 15, 30, 60] {
            if draw::menu_row(ui, 130.0, &tr!("{minutes} min", minutes = minutes), "", minutes == *horizon_min) {
                *horizon_min = minutes;
            }
        }
    };
    let row_of = |subject: Option<&Subject>| {
        let Some(Subject::Callsign(callsign)) = subject else { return None };
        seen.inbound.iter().take(ROWS_SHOWN).position(|flight| flight.callsign == *callsign)
    };
    let (rect, rows) = window(ctx, scope, placement, looks, settings, |ui, place| {
        mark_row(ui, place, row_of(hovered));
        let mut table_ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::top_down(egui::Align::Min)));
        table_ui.spacing_mut().item_spacing = Vec2::ZERO;
        // the places of the mock-up, in points
        let columns =
            [Column::left(tr!("Callsign"), 96.0), Column::left(tr!("Type"), 53.0), Column::left(tr!("Entry"), 69.0), Column::left(tr!("Time"), 60.0), Column::right(tr!("Level"), 56.0), Column::left(tr!("From"), 54.0)];
        let clicked = widgets::table(&mut table_ui, &columns, &seen.inbound_rows, row_of(selected));
        if seen.inbound_rows.is_empty() {
            ui::panels::message(&mut table_ui, tr!("Nobody is announced"));
        } else if hidden > 0 {
            ui::panels::message(&mut table_ui, &tr!("and {count} more", count = hidden));
        }
        [clicked, row_under_mouse(ui, place, seen.inbound_rows.len())]
    });
    let [clicked, hovered] = rows.unwrap_or_default().map(|row| row.map(|row| Subject::Callsign(seen.inbound[row].callsign.clone())));
    (rect, Pointed { clicked, hovered })
}

// ---------------- alerts ----------------

fn alerts_window(placement: &mut Placement, alerts: &mut Alerts, ctx: &egui::Context, scope: Rect, selected: Option<&Subject>, hovered: Option<&Subject>) -> (Rect, Pointed) {
    let lines = 1 + alerts.rows().len().max(1);
    let note = match alerts.current_count() {
        0 => tr!("none now").to_string(),
        count => tr!("{count} now", count = count),
    };
    let looks = Looks { id: "alerts", title: tr!("Alerts"), note: &note, corner: Align2::CENTER_TOP, size: Vec2::new(430.0, widgets::ROW_HEIGHT * lines as f32), has_settings: true };
    let mut forgets = false;
    let settings = |ui: &mut Ui| {
        draw::menu_title(ui, 190.0, tr!("Alerts"));
        forgets = draw::menu_row(ui, 190.0, tr!("Forget those that ended"), "", false);
    };
    let (rect, rows) = window(ctx, scope, placement, looks, settings, |ui, place| {
        mark_row(ui, place, hovered.and_then(|subject| alerts.row_of(subject)));
        let mut table_ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::top_down(egui::Align::Min)));
        table_ui.spacing_mut().item_spacing = Vec2::ZERO;
        let columns = [Column::left(tr!("Since"), 68.0), Column::left(tr!("Alert"), 146.0), Column::left(tr!("Aircraft"), 136.0), Column::left(tr!("State"), 80.0)];
        let clicked = widgets::table(&mut table_ui, &columns, alerts.rows(), selected.and_then(|subject| alerts.row_of(subject)));
        if alerts.rows().is_empty() {
            ui::panels::message(&mut table_ui, tr!("Nothing so far"));
        }
        [clicked, row_under_mouse(ui, place, alerts.rows().len())]
    });
    let [clicked, hovered_row] = rows.unwrap_or_default();
    let pointed = Pointed { clicked: clicked.and_then(|row| alerts.next_subject(row, selected)), hovered: hovered_row.and_then(|row| alerts.next_subject(row, None)) };
    if forgets {
        alerts.forget_ended();
    }
    (rect, pointed)
}

// ---------------- measures ----------------

/// With only one, Escape is enough.
const SEVERAL_MEASURES: usize = 2;
const MEASURES_SHOWN: usize = 12;

#[derive(Clone, Copy)]
enum Removed {
    One(usize),
    All,
}

/// Returns the measure under the mouse, and what is removed.
fn measure_list(placement: &mut Placement, ctx: &egui::Context, scope: Rect, lines: &[[String; 2]]) -> (Rect, (Option<usize>, Option<Removed>)) {
    const WIDTH: f32 = 236.0;
    let shown = lines.len().min(MEASURES_SHOWN);
    let note = lines.len().to_string();
    let looks = Looks { id: "measures", title: tr!("Measures"), note: &note, corner: Align2::RIGHT_BOTTOM, size: Vec2::new(WIDTH, widgets::ROW_HEIGHT * shown as f32), has_settings: true };
    let mut removes_all = false;
    let settings = |ui: &mut Ui| {
        draw::menu_title(ui, 150.0, tr!("Measures"));
        removes_all = draw::menu_row(ui, 150.0, tr!("Remove them all"), "", false);
    };
    let (rect, on_measure) = window(ctx, scope, placement, looks, settings, |ui, place| {
        let (mut pointed, mut removed) = (None, None);
        // the last drawn first: the others may not fit
        for (row, (index, [ends, value])) in lines.iter().enumerate().rev().take(shown).enumerate() {
            let rect = Rect::from_min_size(place.min + Vec2::new(0.0, widgets::ROW_HEIGHT * row as f32), Vec2::new(place.width(), widgets::ROW_HEIGHT));
            if ui.rect_contains_pointer(rect) {
                ui.painter().rect_filled(rect, 0.0, theme::HOVER);
                pointed = Some(index);
            }
            draw::underline(ui, rect);
            let remove = Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(20.0));
            if icons::button_at(ui, remove, ui.id().with(("remove", index)), icon!("close"), tr!("Remove the measure"), true, false).clicked() {
                removed = Some(Removed::One(index));
            }
            let value_rect = draw::put(ui, egui::pos2(remove.left() - 6.0, rect.center().y), Align2::RIGHT_CENTER, draw::figures(ui, value, draw::body(), theme::WEAK));
            let left = rect.left() + 8.0;
            draw::put(ui, egui::pos2(left, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, ends, draw::body(), theme::TEXT, value_rect.left() - 8.0 - left));
        }
        (pointed, removed)
    });
    let (pointed, removed) = on_measure.unwrap_or_default();
    (rect, (pointed, if removes_all { Some(Removed::All) } else { removed }))
}

// ---------------- final ----------------

const FINAL_NM: f64 = 16.0;
/// How far from its axis an aircraft may be and still be on the final: a width at the threshold, and an angle.
const FINAL_HALF_WIDTH_M: f64 = 500.0;
const FINAL_HALF_ANGLE_DEG: f64 = 8.0;
const FINAL_TURN_DEG: f64 = 60.0;
/// Higher above the glide path, an aircraft only flies over.
const FINAL_TOO_HIGH_FT: f64 = 2500.0;
/// Drawn on both sides of the glide path.
const GLIDE_LIMIT_DEG: f64 = 0.5;

#[derive(Clone, PartialEq, Debug)]
struct OnFinal {
    subject: Subject,
    name: String,
    distance_nm: f64,
    altitude_ft: f64,
    state: ControlState,
}

fn glide_altitude_ft(airfield: &Airfield, distance_nm: f64, angle_deg: f64) -> f64 {
    airfield.elevation_ft + distance_nm * METRES_PER_NM / METRES_PER_FOOT * angle_deg.to_radians().tan()
}

/// Contacts established on the final of `airfield`, the nearest first. Those whose altitude no radar gives now have nowhere to be drawn.
fn on_final(airfield: &Airfield, contacts: &[Contact]) -> Vec<OnFinal> {
    let runway = &airfield.runway;
    let established = |contact: &Contact| {
        let track = &contact.track;
        let altitude_ft = track.altitude_ft.filter(|_| track.coasting_s.is_none())?;
        let [along_m, right_m] = airfield.along_and_right_of_final(track.position);
        let distance_nm = along_m / METRES_PER_NM;
        let half_width_m = FINAL_HALF_WIDTH_M + along_m * FINAL_HALF_ANGLE_DEG.to_radians().tan();
        let turn_deg = (track.course_deg() - runway.true_heading_deg + 180.0).rem_euclid(360.0) - 180.0;
        let is_there = (0.0..=FINAL_NM).contains(&distance_nm) && right_m.abs() <= half_width_m && (!track.has_velocity || turn_deg.abs() <= FINAL_TURN_DEG);
        let is_low = altitude_ft <= glide_altitude_ft(airfield, distance_nm, runway.glide_path_deg) + FINAL_TOO_HIGH_FT;
        (is_there && is_low).then(|| OnFinal { subject: contact.subject(), name: contact.name(), distance_nm, altitude_ft, state: contact.work.state })
    };
    let mut aircraft: Vec<OnFinal> = contacts.iter().filter_map(established).collect();
    aircraft.sort_by(|a, b| a.distance_nm.total_cmp(&b.distance_nm));
    aircraft
}

fn final_approach(floating: &mut Floating, ctx: &egui::Context, scope: Rect, chart: &Chart, theme: &Theme, selected: Option<&Subject>, hovered: Option<&Subject>) -> (Rect, Pointed) {
    let Floating { final_approach: placement, chosen_airfield, shown_airfield, seen, .. } = floating;
    let index = chosen_airfield.unwrap_or(*shown_airfield).min(chart.airfields.len() - 1);
    let airfield = &chart.airfields[index];
    let aircraft = &seen.finals[index];
    let title = tr!("Final {runway}, {airfield}", runway = airfield.runway.name, airfield = airfield.name);
    let glide_path = i18n::format_decimal(airfield.runway.glide_path_deg, 1);
    let note = tr!("{angle}°, {aircraft}", angle = glide_path, aircraft = super::aircraft_text(aircraft.len()));
    let looks = Looks { id: "final-approach", title: &title, note: &note, corner: Align2::LEFT_BOTTOM, size: Vec2::new(398.0, 156.0), has_settings: true };
    let settings = |ui: &mut Ui| {
        const WIDTH: f32 = 190.0;
        draw::menu_title(ui, WIDTH, tr!("Final shown"));
        if draw::menu_row(ui, WIDTH, tr!("Where the traffic is"), "", chosen_airfield.is_none()) {
            *chosen_airfield = None;
        }
        for (i, airfield) in chart.airfields.iter().enumerate() {
            if draw::menu_row(ui, WIDTH, &airfield.name, &airfield.runway.name, *chosen_airfield == Some(i)) {
                *chosen_airfield = Some(i);
            }
        }
    };
    let (rect, pointed) = window(ctx, scope, placement, looks, settings, |ui, place| profile(ui, place, airfield, aircraft, theme, [selected, hovered]));
    (rect, pointed.unwrap_or_default())
}

/// The final seen from the side: distance to the threshold from right to left, height upwards.
fn profile(ui: &mut Ui, place: Rect, airfield: &Airfield, aircraft: &[OnFinal], theme: &Theme, [selected, hovered]: [Option<&Subject>; 2]) -> Pointed {
    const GRID: Color32 = Color32::from_rgb(0x26, 0x2a, 0x30);
    const FEET_BETWEEN_LINES: f64 = 2000.0;
    const FEET_PER_POINT: f64 = 51.7;
    let graph = Rect::from_min_max(place.min + Vec2::new(34.0, 8.0), place.min + Vec2::new(370.0, 132.0));
    // high airfields start at their own thousand
    let lowest_ft = (airfield.elevation_ft / 1000.0).floor().max(0.0) * 1000.0;
    let at = |distance_nm: f64, altitude_ft: f64| {
        egui::pos2(graph.right() - (distance_nm / FINAL_NM) as f32 * graph.width(), graph.bottom() - ((altitude_ft - lowest_ft) / FEET_PER_POINT) as f32)
    };
    let painter = ui.painter();
    let line = Stroke::new(1.0_f32, GRID);
    let scale_font = FontId::proportional(10.5);
    for distance_nm in (0..=FINAL_NM as u32).step_by(2) {
        let x = at(distance_nm as f64, lowest_ft).x;
        painter.vline(x, graph.y_range(), line);
        painter.text(egui::pos2(x, graph.bottom() + 11.0), Align2::CENTER_CENTER, distance_nm, scale_font.clone(), theme::WEAK);
    }
    for step in 1..=2 {
        let altitude_ft = lowest_ft + FEET_BETWEEN_LINES * step as f64;
        let y = at(0.0, altitude_ft).y;
        painter.hline(graph.x_range(), y, line);
        draw::put(ui, egui::pos2(place.left() + 6.0, y), Align2::LEFT_CENTER, draw::figures(ui, &format!("{:03}", (altitude_ft / 100.0) as i64), scale_font.clone(), theme::WEAK));
    }
    let threshold = at(0.0, airfield.elevation_ft);
    let glide_path_deg = airfield.runway.glide_path_deg;
    let far_end = |angle_deg: f64| at(FINAL_NM, glide_altitude_ft(airfield, FINAL_NM, angle_deg));
    let clipped = painter.with_clip_rect(graph.intersect(ui.clip_rect()));
    clipped.line_segment([threshold, far_end(glide_path_deg)], Stroke::new(1.3_f32, theme::LINK));
    for angle_deg in [glide_path_deg - GLIDE_LIMIT_DEG, glide_path_deg + GLIDE_LIMIT_DEG] {
        clipped.extend(Shape::dashed_line(&[threshold, far_end(angle_deg)], Stroke::new(1.0_f32, theme::LINK.gamma_multiply(0.4)), 4.0, 4.0));
    }
    let mut pointed = Pointed::default();
    let mut last_text: Option<Rect> = None;
    for (i, flight) in aircraft.iter().enumerate() {
        let mut dot = at(flight.distance_nm, flight.altitude_ft);
        dot.y = dot.y.max(graph.top() + 4.0);
        let is_selected = selected == Some(&flight.subject);
        if hovered == Some(&flight.subject) {
            ui.painter().circle_filled(dot, 9.0, theme.state(flight.state).gamma_multiply(0.3));
        }
        ui.painter().circle_filled(dot, 4.0, theme.state(flight.state));
        if is_selected {
            ui.painter().circle_stroke(dot, 7.0, Stroke::new(1.2_f32, theme.state(flight.state)));
        }
        let name = draw::figures(ui, &flight.name, theme::semibold(12.0), theme.state(flight.state));
        let level = draw::figures(ui, &format!("{:03}", (flight.altitude_ft / 100.0).round() as i64), draw::body(), theme::ICON);
        let size = Vec2::new(name.size().x + 6.0 + level.size().x, name.size().y);
        // above and to the right; under the path when the flight ahead is there already, on the left at the end of the final
        let left = (dot.x + 9.0).min(place.right() - 6.0 - size.x);
        let above = Rect::from_min_size(egui::pos2(left, dot.y - 12.0 - size.y / 2.0), size);
        let is_taken = above.top() < place.top() || last_text.is_some_and(|last| last.expand(2.0).intersects(above));
        let text = if is_taken { Rect::from_min_size(egui::pos2((dot.x - 9.0 - size.x).max(place.left() + 4.0), dot.y + 5.0), size) } else { above };
        last_text = Some(text);
        draw::put(ui, text.left_center(), Align2::LEFT_CENTER, name);
        draw::put(ui, text.right_center(), Align2::RIGHT_CENTER, level);
        let target = Rect::from_center_size(dot, Vec2::splat(12.0)).union(text);
        let response = ui.interact(target, ui.id().with(("on-final", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, is_selected, &flight.name));
        if response.hovered() {
            pointed.hovered = Some(flight.subject.clone());
        }
        if response.clicked() {
            pointed.clicked = Some(flight.subject.clone());
        }
    }
    pointed
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Pos2;
    use picture::Track;
    use picture::chart::Runway;
    use picture::geometry::offset;

    fn plan(callsign: &str, entry_time_s: u32) -> Arc<FlightPlan> {
        Arc::new(FlightPlan { callsign: callsign.into(), entry_time_s: Some(entry_time_s), ..FlightPlan::default() })
    }

    #[test]
    fn windows_fold_on_a_small_scope_until_the_user_says_otherwise() {
        let [large, small] = [Vec2::new(1244.0, 834.0), Vec2::new(744.0, 574.0)].map(|size| Rect::from_min_size(egui::Pos2::ZERO, size));
        let mut placement = Placement::at(Vec2::ZERO);
        assert_eq!([large, small].map(|scope| placement.is_collapsed(scope)), [false, true]);
        placement.folding = Some(false);
        assert_eq!([large, small].map(|scope| placement.is_collapsed(scope)), [false, false]);
    }

    #[test]
    fn inbound_flights_are_announced_near_in_time_and_still_outside() {
        let plans = [plan("LATER", 1500), plan("SOON", 300), plan("LATE", 86_300), plan("INSIDE", 200), plan("ASSUMED", 200), plan("GONE", 80_000)];
        let mut works: HashMap<Subject, Work> = plans.iter().map(|plan| (Subject::Callsign(plan.callsign.clone()), Work { state: ControlState::Announced, ..Work::default() })).collect();
        works.insert(Subject::Callsign("ASSUMED".into()), Work { state: ControlState::Assumed, ..Work::default() });
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let contact = |i: usize, position| Contact { track: Track { position, ..Track::default() }, plan: Some(plans[i].clone()), work: Work::default() };
        let contacts = [contact(3, [5.0, 5.0]), contact(1, [50.0, 5.0])];
        // a minute after midnight
        let found = inbound(&plans, &works, &contacts, &square, 60, 15);
        assert_eq!(found.iter().map(|flight| (flight.callsign.as_str(), flight.is_late, flight.is_on_radar)).collect::<Vec<_>>(), [("LATE", true, false), ("SOON", false, true)]);
    }

    #[test]
    fn only_who_lands_is_on_the_final() {
        let runway = Runway { name: "07".into(), true_heading_deg: 70.0, length_ft: 0.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
        let airfield = Airfield { name: "Kobuleti".into(), code: "KBL".into(), position: [0.0, 0.0], elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Default::default() };
        let contact = |number, bearing_deg, course_deg, altitude_ft| {
            let track = Track { number, position: offset([0.0, 0.0], bearing_deg, 8.0 * METRES_PER_NM), velocity_mps: offset([0.0, 0.0], course_deg, 80.0), has_velocity: true, altitude_ft, ..Track::default() };
            Contact { track, ..Contact::default() }
        };
        let contacts = [
            contact(1, 250.0, 72.0, Some(2600.0)),
            // without an altitude, above, leaving, beside, on the other side
            contact(2, 250.0, 72.0, None),
            contact(3, 250.0, 72.0, Some(18_000.0)),
            contact(4, 250.0, 250.0, Some(2600.0)),
            contact(5, 280.0, 72.0, Some(2600.0)),
            contact(6, 70.0, 72.0, Some(2600.0)),
        ];
        let found = on_final(&airfield, &contacts);
        assert!(found.len() == 1 && found[0].subject == Subject::Track(1) && (found[0].distance_nm - 8.0).abs() < 1e-6);
        assert!((glide_altitude_ft(&airfield, 8.0, 3.0) - 2592.0).abs() < 2.0);
    }

    #[test]
    fn the_list_of_the_sector_goes_where_it_is_useless_and_comes_back() {
        let mut floating = Floating::default();
        let is_open = |floating: &Floating| floating.is_open(FloatingWindow::SectorInbound);
        floating.let_inbound(false);
        assert!(!is_open(&floating));
        floating.let_inbound(true);
        assert!(is_open(&floating));
        // closed by the user, it stays closed
        floating.toggle(FloatingWindow::SectorInbound);
        floating.let_inbound(false);
        floating.let_inbound(true);
        assert!(!is_open(&floating));
    }

    #[test]
    fn windows_stay_in_the_scope() {
        let scope = Rect::from_min_size(Pos2::new(36.0, 74.0), Vec2::new(600.0, 400.0));
        let window = |x: f32, y: f32| kept_inside(Rect::from_min_size(Pos2::new(x, y), Vec2::new(400.0, 180.0)), scope).min;
        assert_eq!((window(0.0, 100.0), window(900.0, 900.0)), (Pos2::new(36.0, 100.0), Pos2::new(236.0, 294.0)));
    }
}
