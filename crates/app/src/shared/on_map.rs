//! What controllers show each other on the map: the state of the areas, a place that somebody points at, lines, zones and notes.

use super::areas::{ASKED, CLOSED, Card, HOT, state_text, users};
use super::ask;
use crate::app::App;
use crate::control::draw;
use crate::work::Tool;
use egui::{Color32, Key, Pos2, Rect, Stroke, Vec2, vec2};
use i18n::tr;
use picture::{Area, AreaState, Contact, Flat, Subject};
use scope::{Canvas, Theme, View, canvas::text_width};
use together::{Ask, MarkKind};
use ui::theme;

#[derive(Default)]
pub struct State {
    /// The corners of the line that is being drawn.
    drawn: Vec<Flat>,
    /// The menu of the map: where it was opened.
    menu: Option<(Pos2, Flat)>,
    /// A note, or the name of a zone, being written.
    writing: Option<Writing>,
    /// The last flight that was heard on one's frequency, until the host knows it.
    pub heard: Option<Subject>,
}

struct Writing {
    kind: MarkKind,
    places: Vec<Flat>,
    at: Pos2,
    text: String,
    /// The zone becomes an area of this name.
    is_area: bool,
    is_new: bool,
}

/// "Here" goes away by itself after this.
const HERE_FOR_S: f64 = 12.0;
const SIZE: f32 = 10.5;
/// The end of a drawing that a click takes.
const CLOSE_TO: f32 = 9.0;

fn on_screen(view: &View, places: &[Flat]) -> Vec<Pos2> {
    places.iter().map(|&place| view.to_screen(place)).collect()
}

fn outline(canvas: &mut Canvas, view: &View, limits: &[Flat], width: f32, color: Color32, dashes: Option<[f32; 2]>) {
    let closed = limits.iter().chain(limits.first()).map(|&place| view.to_screen(place));
    canvas.clipped_polyline(closed, Stroke::new(width, color), dashes, view.rect);
}

fn color_of(area: &Area) -> Option<Color32> {
    match area.state {
        AreaState::Hot => Some(HOT),
        AreaState::Closed => Some(CLOSED),
        AreaState::Cold => area.asked_by.is_some().then_some(ASKED),
    }
}

/// Behind the state of an area: dark on every theme, as its colours are the same on all of them and fade on Eurocontrol's grey.
fn plate(theme: &Theme) -> Color32 {
    theme.filled_label_text
}

/// The name of an area and its state, in a frame: a rectangle that the labels avoid.
fn tag(app: &App, area: &Area) -> Option<(Rect, String, String)> {
    let session = app.session.as_ref()?;
    let place = app.view.to_screen(area.middle()?);
    let names: Vec<String> = users(session, &area.name).map(Contact::name).collect();
    let state = state_text(area).0.to_uppercase();
    let detail = match &names[..] {
        [] => state,
        [only] => format!("{state} {only}"),
        [first, others @ ..] => format!("{state} {first} +{}", others.len()),
    };
    let width = text_width(&area.name, SIZE).max(text_width(&detail, SIZE)) + 12.0;
    // far away they would lie on each other: only the outlines are left
    let is_large_enough = {
        let corners = on_screen(&app.view, &area.limits);
        Rect::from_points(&corners).width() > 34.0
    };
    let rect = Rect::from_center_size(place, vec2(width, 32.0));
    (is_large_enough && app.view.rect.intersects(rect)).then_some((rect, area.name.clone(), detail))
}

/// Under the traffic. Call it with the map.
pub fn draw(app: &App, canvas: &mut Canvas) {
    let Some(shared) = super::view(app) else { return };
    let view = &app.view;
    // the cold ones under the others: they share their sides
    let weak = app.theme.area_line;
    for area in shared.room.areas.iter().filter(|area| color_of(area).is_none() && area.limits.len() > 2) {
        outline(canvas, view, &area.limits, 1.0, weak, None);
        let width = Rect::from_points(&on_screen(view, &area.limits)).width();
        if width > text_width(&area.name, SIZE) + 14.0
            && let Some(middle) = area.middle().map(|middle| view.to_screen(middle)).filter(|middle| view.is_visible(*middle, 60.0))
        {
            canvas.centred_text(middle + vec2(0.0, 4.0), &area.name, SIZE, false, app.theme.area_text);
        }
    }
    for area in &shared.room.areas {
        let Some(color) = color_of(area).filter(|_| area.limits.len() > 2) else { continue };
        let dashes = if area.state == AreaState::Hot { None } else { Some([6.0, 4.0]) };
        outline(canvas, view, &area.limits, 1.5, color.gamma_multiply(0.75), dashes);
        if let Some((rect, name, detail)) = tag(app, area) {
            canvas.rect(rect, plate(&app.theme), Stroke::new(1.0_f32, color.gamma_multiply(0.6)));
            canvas.centred_text(rect.center() + vec2(0.0, -3.0), &name, SIZE, true, color);
            canvas.centred_text(rect.center() + vec2(0.0, 10.5), &detail, SIZE, false, color);
        }
    }
    let ink = app.theme.speaking;
    for mark in &shared.room.marks {
        match mark.kind {
            MarkKind::Here => {}
            MarkKind::Line => canvas.clipped_polyline(on_screen(view, &mark.places), Stroke::new(1.4_f32, ink.gamma_multiply(0.8)), None, view.rect),
            MarkKind::Zone => outline(canvas, view, &mark.places, 1.4, ink.gamma_multiply(0.8), None),
            MarkKind::Note => {}
        }
        if !mark.text.is_empty()
            && let Some(&place) = mark.places.first()
        {
            let at = view.to_screen(place);
            if view.is_visible(at, 200.0) {
                if mark.kind == MarkKind::Note {
                    canvas.disc(at, 2.5, ink);
                }
                canvas.text(at + vec2(7.0, 4.0), &mark.text, SIZE + 0.5, false, ink);
            }
        }
    }
}

/// Above the traffic: a place that somebody points at must be seen, and the line one draws.
pub fn draw_over(app: &App, canvas: &mut Canvas, pointer: Option<Pos2>) {
    let Some(shared) = super::view(app) else { return };
    let view = &app.view;
    let ink = app.theme.speaking;
    let now_s = app.session.as_ref().map_or(0.0, |session| session.time_s());
    for mark in shared.room.marks.iter().filter(|mark| mark.kind == MarkKind::Here) {
        let Some(&place) = mark.places.first() else { continue };
        let left = (1.0 - (now_s - mark.time_s).max(0.0) / HERE_FOR_S).clamp(0.25, 1.0) as f32;
        let at = view.to_screen(place);
        if view.is_visible(at, 40.0) {
            canvas.ring(at, 16.0, 1.8, ink.gamma_multiply(left));
            canvas.ring(at, 28.0, 1.0, ink.gamma_multiply(left * 0.5));
            canvas.text(at + vec2(34.0, 4.0), &mark.author, SIZE + 1.0, true, ink.gamma_multiply(left));
            continue;
        }
        // out of the scope: an arrow at its edge says where
        let inside = view.rect.shrink(26.0);
        let centre = inside.center();
        let towards = (at - centre).normalized();
        let reach = (inside.width() / 2.0 / towards.x.abs().max(1e-3)).min(inside.height() / 2.0 / towards.y.abs().max(1e-3));
        let tip = centre + towards * reach;
        let across = towards.rot90() * 6.0;
        canvas.triangle([tip, tip - towards * 14.0 + across, tip - towards * 14.0 - across], ink);
        canvas.centred_text(tip - towards * 28.0, &mark.author, SIZE + 1.0, true, ink);
    }
    // what was drawn stays there while one writes its name
    if let Some(writing) = &app.shared.on_map.writing {
        match writing.kind {
            MarkKind::Zone => outline(canvas, view, &writing.places, 1.6, ink, None),
            MarkKind::Line => canvas.clipped_polyline(on_screen(view, &writing.places), Stroke::new(1.6_f32, ink), None, view.rect),
            MarkKind::Here | MarkKind::Note => {}
        }
    }
    let drawn = on_screen(view, &app.shared.on_map.drawn);
    if let Some(&last) = drawn.last() {
        canvas.polyline(&drawn, 1.6, ink);
        drawn.iter().for_each(|&corner| canvas.disc(corner, 2.5, ink));
        if let Some(pointer) = pointer.filter(|pointer| view.rect.contains(*pointer)) {
            canvas.dashed_line(last, pointer, 1.2, ink, 4.0, 4.0);
        }
        if drawn.len() > 2 {
            canvas.ring(drawn[0], CLOSE_TO, 1.0, ink.gamma_multiply(0.6));
        }
    }
}

/// Where the labels do not go.
pub fn quiet_areas(app: &App, areas: &mut Vec<Rect>) {
    let Some(shared) = super::view(app) else { return };
    areas.extend(shared.room.areas.iter().filter(|area| color_of(area).is_some()).filter_map(|area| tag(app, area)).map(|(rect, ..)| rect));
}

// ---------------- the mouse ----------------

/// A click of the drawing tool: another corner, or the first one again, which closes a zone.
pub fn draw_corner(app: &mut App, at: Pos2) {
    let first = app.shared.on_map.drawn.first().map(|&place| app.view.to_screen(place));
    if app.shared.on_map.drawn.len() > 2 && first.is_some_and(|first| first.distance(at) <= CLOSE_TO) {
        return finish(app, at, MarkKind::Zone);
    }
    let place = app.view.to_flat(at);
    app.shared.on_map.drawn.push(place);
}

fn finish(app: &mut App, at: Pos2, kind: MarkKind) {
    let places = std::mem::take(&mut app.shared.on_map.drawn);
    app.shared.on_map.writing = Some(Writing { kind, places, at, text: String::new(), is_area: false, is_new: true });
    app.work.set_tool(Tool::Select);
}

/// The name of an area was clicked: its card opens. Returns whether there was one there.
pub fn open_area_at(app: &mut App, at: Pos2) -> bool {
    let Some(shared) = super::view(app) else { return false };
    let is_there = |area: &&Area| tag(app, area).filter(|_| color_of(area).is_some()).is_some_and(|(rect, ..)| rect.contains(at));
    let card = shared.room.areas.iter().find(is_there).map(|area| Card::of(area, at));
    let is_found = card.is_some();
    if is_found {
        app.shared.areas.open = card;
    }
    is_found
}

/// The right button on the map, away from the traffic.
pub fn open_menu(app: &mut App, at: Pos2) {
    if super::view(app).is_some() {
        app.shared.on_map.menu = Some((at, app.view.to_flat(at)));
    }
}

/// A finger on the map: everybody sees it.
pub fn show_here(app: &mut App, place: Flat) {
    ask(app, Ask::Draw { kind: MarkKind::Here, places: vec![place], text: String::new() });
}

/// What the mouse does with the drawings, their menu and the text one gives them. Call it after the scope is drawn.
pub fn follow(app: &mut App, ctx: &egui::Context) {
    if super::view(app).is_none() {
        return;
    }
    if app.work.tool == Tool::Draw && !ctx.egui_wants_keyboard_input() {
        let (is_done, is_given_up) = ctx.input_mut(|input| (input.consume_key(egui::Modifiers::NONE, Key::Enter), input.key_pressed(Key::Escape)));
        if is_done && app.shared.on_map.drawn.len() > 1 {
            let at = app.view.to_screen(app.shared.on_map.drawn[app.shared.on_map.drawn.len() - 1]);
            return finish(app, at, MarkKind::Line);
        }
        if is_given_up {
            app.shared.on_map.drawn.clear();
            app.work.set_tool(Tool::Select);
            app.is_escape_taken = true;
            return;
        }
    } else if app.work.tool != Tool::Draw && !app.shared.on_map.drawn.is_empty() {
        app.shared.on_map.drawn.clear();
    }
    let Some(shared) = super::view(app) else { return };
    let has_position = shared.own().is_some();
    if let Some((at, place)) = app.shared.on_map.menu {
        let near = |mark: &&together::Mark| mark.kind != MarkKind::Here && distance_to(&on_screen(&app.view, &mark.places), at, mark.kind == MarkKind::Zone) < 8.0;
        let mark = shared.room.marks.iter().rfind(near).map(|mark| (mark.number, mark.author.clone(), mark.kind, mark.places.clone()));
        let areas: Vec<(String, &'static str)> = shared.room.areas.iter().filter(|area| area.contains(place, None)).map(|area| (area.name.clone(), state_text(area).0)).collect();
        const WIDTH: f32 = 250.0;
        enum Chosen {
            Here,
            Note,
            Draw,
            Erase(u32),
            MakeArea(Vec<Flat>, u32),
            Area(String),
        }
        let mut chosen = None;
        let shown = egui::Area::new(egui::Id::new("map-menu")).order(egui::Order::Foreground).fixed_pos(at + vec2(2.0, 2.0)).constrain(true).show(ctx, |ui| {
            let frame = egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, draw::OUTLINE)).corner_radius(3).shadow(ctx.global_style().visuals.window_shadow);
            frame.show(ui, |ui| {
                ui.set_width(WIDTH);
                draw::menu_title(ui, WIDTH, tr!("For everybody"));
                if draw::menu_row(ui, WIDTH, tr!("Show This Place"), "", false) {
                    chosen = Some(Chosen::Here);
                }
                if draw::menu_row(ui, WIDTH, tr!("Write a Note Here…"), "", false) {
                    chosen = Some(Chosen::Note);
                }
                if draw::menu_row(ui, WIDTH, tr!("Draw a Line or a Zone"), "D", false) {
                    chosen = Some(Chosen::Draw);
                }
                if let Some((number, author, kind, places)) = &mark {
                    if *kind == MarkKind::Zone && has_position && draw::menu_row(ui, WIDTH, tr!("Make This Zone an Area…"), "", false) {
                        chosen = Some(Chosen::MakeArea(places.clone(), *number));
                    }
                    if draw::menu_row(ui, WIDTH, tr!("Erase This Drawing"), author, false) {
                        chosen = Some(Chosen::Erase(*number));
                    }
                }
                if !areas.is_empty() {
                    draw::menu_title(ui, WIDTH, tr!("Areas"));
                    for (name, state) in &areas {
                        if draw::menu_row(ui, WIDTH, name, state, false) {
                            chosen = Some(Chosen::Area(name.clone()));
                        }
                    }
                }
            });
        });
        let is_away = shown.response.clicked_elsewhere() && ctx.input(|input| input.pointer.any_click() && input.pointer.interact_pos() != Some(at));
        if chosen.is_some() || is_away || ctx.input(|input| input.key_pressed(Key::Escape)) {
            app.shared.on_map.menu = None;
            app.is_escape_taken = true;
            ctx.request_repaint();
        }
        match chosen {
            Some(Chosen::Here) => show_here(app, place),
            Some(Chosen::Note) => app.shared.on_map.writing = Some(Writing { kind: MarkKind::Note, places: vec![place], at, text: String::new(), is_area: false, is_new: true }),
            Some(Chosen::Draw) => app.work.set_tool(Tool::Draw),
            Some(Chosen::Erase(number)) => ask(app, Ask::Erase(number)),
            Some(Chosen::MakeArea(places, number)) => {
                ask(app, Ask::Erase(number));
                app.shared.on_map.writing = Some(Writing { kind: MarkKind::Zone, places, at, text: String::new(), is_area: true, is_new: true });
            }
            Some(Chosen::Area(name)) => {
                let card = super::view(app).and_then(|shared| shared.room.areas.iter().find(|area| area.name == name)).map(|area| Card::of(area, at));
                app.shared.areas.open = card;
            }
            None => {}
        }
    }
    write(app, ctx);
}

/// The little field beside a new note, line or zone.
fn write(app: &mut App, ctx: &egui::Context) {
    let Some(mut writing) = app.shared.on_map.writing.take() else { return };
    const WIDTH: f32 = 230.0;
    let mut is_done = false;
    egui::Area::new(egui::Id::new("map-writing")).order(egui::Order::Foreground).fixed_pos(writing.at + vec2(8.0, -14.0)).constrain(true).show(ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, draw::OUTLINE)).corner_radius(3).inner_margin(6.0).show(ui, |ui| {
            let hint = match (writing.kind, writing.is_area) {
                (_, true) => tr!("Name of the area"),
                (MarkKind::Note, _) => tr!("Your note"),
                _ => tr!("A name, if you want one"),
            };
            let response = ui.add_sized(Vec2::new(WIDTH, 24.0), egui::TextEdit::singleline(&mut writing.text).hint_text(hint));
            if std::mem::take(&mut writing.is_new) {
                response.request_focus();
            }
            is_done = response.lost_focus();
        });
    });
    let has_escaped = ctx.input(|input| input.key_pressed(Key::Escape));
    if has_escaped {
        app.is_escape_taken = true;
        return;
    }
    if !is_done {
        app.shared.on_map.writing = Some(writing);
        return;
    }
    let text = writing.text.trim().to_string();
    match (writing.kind, writing.is_area) {
        (MarkKind::Note, _) if text.is_empty() => {}
        (_, true) => {
            let own = super::desk(app).and_then(|desk| desk.for_areas().map(str::to_string)).unwrap_or_default();
            if text.is_empty() {
                // it was a drawing, and stays one
                ask(app, Ask::Draw { kind: MarkKind::Zone, places: writing.places, text });
            } else {
                ask(app, Ask::Area(Area { name: text.to_uppercase(), holder: own.clone(), owner: own, limits: writing.places, ..Area::default() }));
            }
        }
        (kind, _) => ask(app, Ask::Draw { kind, places: writing.places, text }),
    }
}

/// From a place to the nearest side of a drawing, in points.
fn distance_to(points: &[Pos2], at: Pos2, is_closed: bool) -> f32 {
    let closing = if is_closed && points.len() > 2 { Some([points[points.len() - 1], points[0]]) } else { None };
    let sides = points.windows(2).map(|ends| [ends[0], ends[1]]).chain(closing);
    let from_side = |[from, to]: [Pos2; 2]| {
        let along = to - from;
        let part = ((at - from).dot(along) / along.length_sq().max(1e-6)).clamp(0.0, 1.0);
        (from + along * part).distance(at)
    };
    sides.map(from_side).chain(points.iter().map(|point| point.distance(at))).fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_drawing_is_found_by_its_sides() {
        let square = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0), pos2(0.0, 100.0)];
        assert_eq!(distance_to(&square, pos2(50.0, 3.0), false), 3.0);
        assert!(distance_to(&square, pos2(0.0, 50.0), false) > 40.0 && distance_to(&square, pos2(0.0, 50.0), true) == 0.0);
        assert_eq!(distance_to(&square[..1], pos2(3.0, 4.0), false), 5.0);
    }
    #[test]
    fn the_state_of_an_area_can_be_read_on_every_theme() {
        for theme in [Theme::night(), Theme::eurocontrol(), Theme::american()] {
            for state in [HOT, CLOSED, ASKED] {
                assert!(scope::theme::contrast(state, plate(&theme)) >= 4.5, "{:?}: {state:?}", theme.name);
            }
        }
    }
}
