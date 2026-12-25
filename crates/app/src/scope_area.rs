//! The scope as a part of the window: what the mouse does on it, and the order its layers are drawn in.

use crate::app::App;
use crate::work::Tool;
use egui::{Pos2, Sense, Ui};
use picture::{Contact, Subject};
use scope::label::ClickAction;
use scope::traffic::{Hit, Part, Scene};
use scope::{Canvas, View};

/// A click on the traffic or on the map.
pub enum Click {
    /// What the field of the label under the mouse asks, and where the menu opens.
    Label { subject: Subject, action: ClickAction, at: Pos2 },
    Symbol { subject: Subject, at: Pos2, is_secondary: bool },
    Map { is_secondary: bool },
}

/// Draws the scope over what is left of `ui` and handles the mouse. `under` adds shapes between the map and the traffic,
/// `over` above everything. `contacts`: none, those of the session.
pub fn show(app: &mut App, ui: &mut Ui, contacts: Option<&[Contact]>, under: impl FnOnce(&App, &mut Canvas), over: impl FnOnce(&App, &mut Canvas)) -> (egui::Response, Option<Click>) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    place(app, rect);
    let click = follow_mouse(app, ui, &response);
    app.obstacles.extend(crate::work::measure_rects(app));
    let mut canvas = Canvas::new();
    scope::map::draw(&mut canvas, &app.view, &app.theme, &app.chart, &app.map_shapes, &app.layers, app.own_sector());
    let mut quiet_areas = Vec::new();
    scope::map::quiet_areas(&mut quiet_areas, &app.view, &app.chart, &app.map_shapes, &app.layers, app.own_sector());
    under(app, &mut canvas);
    // taken out while it reads the rest of the app
    let mut traffic = std::mem::take(&mut app.traffic);
    if let Some(session) = &app.session {
        // after a jump nothing is where it was: labels take their best places at once
        let time_s = session.time_s();
        let fastest_step_s = 2.0 * session.moment.speed as f64;
        if app.is_automated() || !(0.0..=fastest_step_s).contains(&(time_s - app.drawn_time_s)) {
            traffic.settle();
        }
        app.drawn_time_s = time_s;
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
                bullseye: app.chart.bullseye,
                chart: &app.chart,
                delta_s: ui.input(|input| input.stable_dt.min(0.1)),
            },
        );
    }
    if traffic.is_moving() {
        ui.ctx().request_repaint();
    } else if let Some(seconds) = traffic.changes_in_s() {
        // two fields that take turns in one place
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(seconds.max(0.05) as f64));
    }
    app.traffic = traffic;
    over(app, &mut canvas);
    let relief = app.session.as_ref().and_then(|session| session.relief.as_ref()).filter(|_| app.layers.relief);
    scope::render::paint(ui.painter(), &app.view, relief, &app.theme, canvas);
    (response, click)
}

/// Follows the size of the window; the first time, puts the position a little below the centre, as in the mock-ups.
fn place(app: &mut App, rect: egui::Rect) {
    app.view.rect = rect;
    if !app.is_view_placed {
        app.is_view_placed = true;
        app.view = View { rect, up_deg: app.view.up_deg, ..View::default() };
        // the mock-ups show 47 NM from the centre to the top at this size
        app.view.pan(egui::vec2(-6.0, -7.0));
    }
}

/// The wheel over a level, a heading or a speed changes it instead of zooming. False when it is over something else.
fn turn_value(app: &mut App, hit: Option<&Hit>, scroll: f32) -> bool {
    let Some(Hit { subject, part: Part::Label { field: Some((field, clicks)), .. } }) = hit else { return false };
    if clicks.wheel != ClickAction::UpOrDown10 {
        return false;
    }
    // a notch of a mouse is about 40 points, and a trackpad gives them one by one
    app.work.wheel_points += scroll;
    let steps = (app.work.wheel_points / 40.0).trunc();
    app.work.wheel_points -= steps * 40.0;
    if steps != 0.0 {
        crate::work::turn_value(app, subject, *field, steps as i32);
    }
    true
}

fn follow_mouse(app: &mut App, ui: &Ui, response: &egui::Response) -> Option<Click> {
    let pointer = response.hover_pos();
    let hit = pointer.and_then(|pointer| app.traffic.hit(pointer));
    if let Some(pointer) = pointer {
        let (scroll, pinch, turn) = ui.input(|input| (input.smooth_scroll_delta().y, input.zoom_delta(), input.multi_touch().map_or(0.0, |touch| touch.rotation_delta)));
        if pinch != 1.0 {
            app.view.zoom_at(pinch as f64, pointer);
        } else if scroll != 0.0 && !turn_value(app, hit.as_ref(), scroll) {
            app.view.zoom_at((scroll as f64 / 240.0).exp(), pointer);
        }
        if turn != 0.0 {
            app.view.turn(-turn.to_degrees() as f64);
        }
    }
    // a label keeps the mouse while it is dragged
    if !response.dragged() {
        app.hovered = hit.as_ref().map(|hit| hit.subject.clone());
    }
    let is_selecting = app.work.tool == Tool::Select;
    if response.drag_started() {
        let origin = ui.input(|input| input.pointer.press_origin());
        let hit = origin.and_then(|origin| app.traffic.hit(origin));
        app.work.dragged_label = hit.filter(|hit| matches!(hit.part, Part::Label { .. }) && is_selecting && response.dragged_by(egui::PointerButton::Primary)).map(|hit| hit.subject);
    }
    if response.dragged() {
        match &app.work.dragged_label {
            Some(subject) => app.traffic.drag_label(subject, response.drag_delta()),
            // the tools use the left button
            None if is_selecting || !response.dragged_by(egui::PointerButton::Primary) => app.view.pan(response.drag_delta()),
            None => {}
        }
    }
    if response.drag_stopped() {
        app.work.dragged_label = None;
    }
    if app.work.dragged_label.is_some() || response.dragged() {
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
