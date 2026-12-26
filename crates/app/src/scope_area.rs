//! The scope as a part of the window: what the mouse does on it, and the order its layers are drawn in.

use crate::app::App;
use crate::control::draw;
use crate::work::{Tool, vectoring};
use crate::session::Session;
use egui::{Pos2, Rect, Sense, Ui};
use i18n::tr;
use picture::chart::Airfield;
use picture::geometry::distance_m;
use picture::surface::Pavement;
use picture::{Contact, Subject};
use scope::label::{ClickAction, FieldKind};
use scope::traffic::{Hit, Part, Scene};
use scope::{Canvas, View, surface};
use std::sync::Arc;

/// A click on the traffic or on the map.
pub enum Click {
    /// What the field of the label under the mouse asks, and where the menu opens.
    Label { subject: Subject, action: ClickAction, at: Pos2 },
    Symbol { subject: Subject, at: Pos2, is_secondary: bool },
    Map { is_secondary: bool },
}

/// Draws the scope over what is left of `ui` and handles the mouse. `under` adds shapes between the map and the traffic,
/// `over` above everything; `App::polar_layers` go between the relief and the map. `contacts`: none, those of the session.
pub fn show(app: &mut App, ui: &mut Ui, contacts: Option<&[Contact]>, under: impl FnOnce(&App, &mut Canvas), over: impl FnOnce(&App, &mut Canvas)) -> (egui::Response, Option<Click>) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    place(app, rect);
    let click = follow_mouse(app, ui, &response);
    app.obstacles.extend(crate::work::measure::rects(app));
    let pavement = pavement_in_view(app, ui.ctx());
    let mut canvas = Canvas::new();
    let own_sectors = app.own_sectors();
    scope::map::draw(&mut canvas, &app.view, &app.theme, &app.chart, &app.map_shapes, &app.layers, &own_sectors);
    let mut quiet_areas = Vec::new();
    scope::map::quiet_areas(&mut quiet_areas, &app.view, &app.chart, &app.map_shapes, &app.layers, &own_sectors);
    if app.layers.shows_radars(app.profile.symbols)
        && let Some(session) = &app.session
    {
        scope::map::draw_radars(&mut canvas, &mut quiet_areas, &app.view, &app.theme, &app.chart, &session.picture().radars, &app.layers);
    }
    if app.layers.ground
        && let Some(session) = &app.session
    {
        draw_ground(app, session, pavement.as_deref(), &mut canvas, &mut quiet_areas);
    }
    crate::shared::on_map::draw(app, &mut canvas);
    crate::shared::on_map::quiet_areas(app, &mut quiet_areas);
    let bearings = scope::map::bearing_scale(&mut quiet_areas, &app.view, &app.chart, &app.map_shapes, &app.layers);
    under(app, &mut canvas);
    // taken out while it reads the rest of the app
    let mut traffic = std::mem::take(&mut app.traffic);
    traffic.moves_at_turns = app.preferences.moves_at_turns;
    if let Some(session) = &app.session {
        // after a jump nothing is where it was: labels take their best places at once
        let time_s = session.time_s();
        let fastest_step_s = 2.0 * session.moment.speed as f64;
        if app.is_automated() || !(0.0..=fastest_step_s).contains(&(time_s - app.drawn_time_s)) {
            traffic.settle();
        }
        app.drawn_time_s = time_s;
        let (now_s, delta_s) = ui.input(|input| (input.time, input.stable_dt.min(0.1)));
        // the pictures of a check must not depend on how fast it runs
        if !app.is_automated() {
            traffic.catch_up(now_s, delta_s);
        }
        traffic.draw(
            &mut canvas,
            &Scene {
                view: &app.view,
                theme: &app.theme,
                layers: &app.layers,
                profile: &app.profile,
                contacts: contacts.unwrap_or(&session.contacts),
                time_s: session.time_s(),
                conflicts: &session.conflicts,
                selected: app.selected.as_ref(),
                hovered: app.hovered.as_ref(),
                speaking: app.control.speaking(session),
                obstacles: &app.obstacles,
                quiet_areas: &quiet_areas,
                variation_deg: app.chart.variation_deg,
                day_start_s: session.day_start_s(),
                bullseye: app.chart.bullseye,
                chart: &app.chart,
                delta_s,
            },
        );
        // without a recording nothing would ever stop it
        if traffic.is_moving() {
            ui.ctx().request_repaint();
        } else if let Some(seconds) = traffic.changes_in_s() {
            // two fields that take turns in one place
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(seconds.max(0.05) as f64));
        }
    }
    let has_traffic = app.session.is_some();
    scope::map::draw_bearings(&mut canvas, &app.theme, &app.layers, &bearings, |area| has_traffic && traffic.is_under_label(area));
    app.traffic = traffic;
    over(app, &mut canvas);
    crate::shared::on_map::draw_over(app, &mut canvas, response.hover_pos());
    let relief = app.session.as_ref().and_then(|session| session.relief.as_ref()).filter(|_| app.layers.relief);
    let polars = std::mem::take(&mut app.polar_layers);
    let relief = relief.cloned();
    scope::render::paint_with(ui.painter(), &app.view, relief.as_ref(), polars, &app.theme, canvas);
    if app.session.is_none() && !app.is_opening() && !app.welcome.is_open() {
        nothing_open(ui, rect);
    }
    (response, click)
}

fn nothing_open(ui: &Ui, scope: Rect) {
    let place = scope.center_bottom() - egui::vec2(0.0, 84.0);
    ui.painter().rect(Rect::from_center_size(place + egui::vec2(0.0, 9.0), egui::vec2(332.0, 54.0)), 3.0, ui::theme::PANEL, egui::Stroke::new(1.0_f32, draw::OUTLINE), egui::StrokeKind::Inside);
    let lines = [(tr!("No recording is open"), ui::theme::semibold(13.0), ui::theme::TEXT), (tr!("The File menu opens one, or connects to a server"), draw::body(), ui::theme::WEAK)];
    for (i, (text, font, color)) in lines.into_iter().enumerate() {
        draw::put(ui, place + egui::vec2(0.0, 18.0 * i as f32), egui::Align2::CENTER_CENTER, draw::cut(ui, text, font, color, scope.width() - 40.0));
    }
}

/// Of the airport that one looks at, if DCS is here to tell and once it is read.
fn pavement_in_view(app: &mut App, ctx: &egui::Context) -> Option<Arc<Pavement>> {
    const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(50);
    if !app.layers.ground || !surface::is_shown(&app.view) {
        return None;
    }
    let pavements = app.session.as_mut()?.pavements.as_mut()?;
    let from_centre_m = |airfield: &&Airfield| distance_m(airfield.position, app.view.centre);
    let airfield = app.chart.airfields.iter().min_by(|a, b| from_centre_m(a).total_cmp(&from_centre_m(b)))?;
    if from_centre_m(&airfield) > app.view.visible_radius_m() + surface::AIRPORT_WITHIN_M {
        return None;
    }
    let (pavement, is_coming) = pavements.at(airfield.position);
    if is_coming {
        ctx.request_repaint_after(LOOK_AGAIN);
    }
    pavement
}

/// The airports from close: their plans, the runways where somebody is, and the aircraft on the ground.
fn draw_ground(app: &App, session: &Session, pavement: Option<&Pavement>, canvas: &mut Canvas, quiet_areas: &mut Vec<Rect>) {
    let (view, theme) = (&app.view, &app.theme);
    surface::draw_plans(canvas, view, theme, &session.plans_of_airports, pavement, &session.picture().surface, app.layers.brightness.ground);
    for axis in &session.busy_runways {
        // known by either end
        let is_alert = session.occupied.iter().any(|occupied| occupied.threshold == axis.threshold || occupied.threshold == axis.end);
        surface::draw_occupied(canvas, view, theme, axis, is_alert);
    }
    for target in &session.picture().surface {
        // once it rolls or flies, the other radars have a track of it, which says its name already
        let is_tracked = target.code.is_some() && session.contacts.iter().any(|contact| contact.track.code == target.code);
        let name = target.code.filter(|_| !is_tracked).map(|code| {
            let plan = session.plans.iter().find(|plan| plan.code == Some(code));
            plan.map_or_else(|| format!("{code:04}"), |plan| plan.callsign.clone())
        });
        let is_speaking = session.moment.speaking_on_ground.contains(&target.position);
        quiet_areas.extend(surface::draw_target(canvas, view, theme, target, name.as_deref().unwrap_or_default(), is_speaking));
    }
}

/// Follows the size of the window; the first time, puts the position a little below the centre, as in the mock-ups.
fn place(app: &mut App, rect: Rect) {
    app.view.rect = rect;
    if !app.is_view_placed {
        app.is_view_placed = true;
        // the origin of the chart, or where the radars are when they are far from it
        app.view = View { rect, centre: app.map_shapes.rings_centre, up_deg: app.view.up_deg, ..View::default() };
        // the mock-ups show 47 NM from the centre to the top at this size
        app.view.pan(egui::vec2(-6.0, -7.0));
    }
}

/// What the wheel does, from its first notch until it rests.
#[derive(Default)]
pub struct Wheel {
    /// The value it changes; none: it zooms.
    target: Option<(Subject, FieldKind)>,
    last_s: f64,
    /// Turned and not yet worth a step.
    points: f32,
}

impl Wheel {
    /// Between two notches, or two events of a trackpad, there is less.
    const REST_S: f64 = 0.25;
    /// A notch of a mouse is about that, and a trackpad gives them one by one.
    const POINTS_PER_STEP: f32 = 40.0;

    /// The value to change and by how many steps; none: zoom. While one zooms, labels come under the mouse: they must not catch the wheel,
    /// or the end of the movement would be an order.
    fn turn(&mut self, now_s: f64, scroll: f32, under_mouse: impl FnOnce() -> Option<(Subject, FieldKind)>) -> Option<(Subject, FieldKind, i32)> {
        if now_s - self.last_s > Wheel::REST_S {
            (self.target, self.points) = (under_mouse(), 0.0);
        }
        self.last_s = now_s;
        let (subject, field) = self.target.clone()?;
        self.points += scroll;
        let steps = (self.points / Wheel::POINTS_PER_STEP).trunc();
        self.points -= steps * Wheel::POINTS_PER_STEP;
        Some((subject, field, steps as i32))
    }
}

/// The level, the heading or the speed under the mouse, when the wheel can change it.
fn value_under(app: &App, hit: Option<&Hit>) -> Option<(Subject, FieldKind)> {
    let Some(Hit { subject, part: Part::Label { field: Some((field, clicks)), .. } }) = hit else { return None };
    (clicks.wheel == ClickAction::UpOrDown10 && crate::work::can_turn(app, subject, *field)).then(|| (subject.clone(), *field))
}

fn turn_wheel(app: &mut App, hit: Option<&Hit>, now_s: f64, scroll: f32, pointer: Pos2) {
    // taken out while it reads the rest of the app
    let mut wheel = std::mem::take(&mut app.work.wheel);
    let turned = wheel.turn(now_s, scroll, || value_under(app, hit));
    app.work.wheel = wheel;
    match turned {
        Some((_, _, 0)) => {}
        Some((subject, field, steps)) => crate::work::turn_value(app, &subject, field, steps),
        None => app.view.zoom_at((scroll as f64 / 240.0).exp(), pointer),
    }
}

fn follow_mouse(app: &mut App, ui: &Ui, response: &egui::Response) -> Option<Click> {
    // released while another view was shown: this one never heard of it
    if !response.drag_stopped() && ui.input(|input| !input.pointer.any_down()) {
        app.work.let_go();
    }
    let pointer = response.hover_pos();
    let hit = pointer.and_then(|pointer| app.traffic.hit(pointer));
    if let Some(pointer) = pointer {
        let (now_s, scroll, pinch, turn) = ui.input(|input| (input.time, input.smooth_scroll_delta().y, input.zoom_delta(), input.multi_touch().map_or(0.0, |touch| touch.rotation_delta)));
        if pinch != 1.0 {
            app.view.zoom_at(pinch as f64, pointer);
        } else if scroll != 0.0 {
            turn_wheel(app, hit.as_ref(), now_s, scroll, pointer);
        }
        if turn != 0.0 {
            app.view.turn(-turn.to_degrees() as f64);
        }
    }
    // a label keeps the mouse while it is dragged
    if !response.dragged() {
        let in_list = app.control.hovered_in_list.take();
        let hovered = match &app.work.menu {
            // its label stays whole beside its menu, wherever the mouse goes
            Some(menu) => Some(menu.subject.clone()),
            None => hit.as_ref().map(|hit| hit.subject.clone()).or(in_list),
        };
        if hovered != app.hovered {
            app.hovered = hovered;
            // the lists were drawn before the scope: they show it in the next frame
            ui.ctx().request_repaint();
        }
    }
    let is_selecting = app.work.tool == Tool::Select;
    if response.drag_started() {
        let origin = ui.input(|input| input.pointer.press_origin());
        let hit = origin.and_then(|origin| app.traffic.hit(origin)).filter(|_| is_selecting && response.dragged_by(egui::PointerButton::Primary));
        app.work.dragged_label = None;
        match hit {
            Some(Hit { subject, part: Part::Label { .. } }) => app.work.dragged_label = Some(subject),
            Some(Hit { subject, part: Part::Symbol }) => vectoring::begin(app, subject, response.interact_pointer_pos().unwrap_or_default()),
            None => {}
        }
    }
    let is_vectoring = app.work.vectoring.is_some();
    if response.dragged() && is_vectoring {
        vectoring::drag(app, ui, response.interact_pointer_pos());
    } else if response.dragged() {
        match &app.work.dragged_label {
            Some(subject) => app.traffic.drag_label(subject, response.drag_delta()),
            // the tools use the left button
            None if is_selecting || !response.dragged_by(egui::PointerButton::Primary) => app.view.pan(response.drag_delta()),
            None => {}
        }
    }
    if response.drag_stopped() {
        app.work.dragged_label = None;
        // egui ends a drag on Escape: nothing is given, and the key has done its work
        if is_vectoring && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            app.work.vectoring = None;
        }
        vectoring::release(app);
    }
    if is_vectoring {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    } else if app.work.dragged_label.is_some() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hit.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    } else if !is_selecting && pointer.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    let (primary, secondary, middle) = (response.clicked(), response.secondary_clicked(), response.middle_clicked());
    if !(primary || secondary || middle) {
        return None;
    }
    let at = response.interact_pointer_pos()?;
    let Some(hit) = hit else { return Some(Click::Map { is_secondary: secondary }) };
    if let Part::Label { field: Some((_, clicks)), .. } = &hit.part {
        let action = if primary { clicks.left } else if secondary { clicks.right } else { clicks.middle };
        return Some(Click::Label { subject: hit.subject, action, at });
    }
    Some(Click::Symbol { subject: hit.subject, at, is_secondary: secondary })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_that_comes_under_a_turning_wheel_does_not_catch_it() {
        let level = || Some((Subject::Track(1), FieldKind::ClearedLevel));
        let mut wheel = Wheel::default();
        // it zooms, and the zoom brings a label under the mouse
        assert_eq!(wheel.turn(10.0, 40.0, || None), None);
        assert_eq!(wheel.turn(10.1, 40.0, level), None);
        // it rested: now the label is meant
        assert_eq!(wheel.turn(11.0, 25.0, level), Some((Subject::Track(1), FieldKind::ClearedLevel, 0)));
        assert_eq!(wheel.turn(11.1, 25.0, || None), Some((Subject::Track(1), FieldKind::ClearedLevel, 1)));
        // what was left of a step does not pass to another flight
        let other = || Some((Subject::Track(2), FieldKind::ClearedLevel));
        assert_eq!(wheel.turn(12.0, 35.0, other), Some((Subject::Track(2), FieldKind::ClearedLevel, 0)));
    }
}
