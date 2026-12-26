//! Everything that comes back to the radar, all around it, under the beam that turns. One chooses here where to look.

use super::{Aim, bearing_deg, contact_of, look_at, target_name, target_place, working_radar};
use crate::app::App;
use crate::charts;
use crate::control::draw::{self, Segment};
use egui::{Color32, CursorIcon, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::geometry::{self, METRES_PER_NM, distance_m, offset};
use picture::{Contact, Flat, RadarStatus};
use scope::canvas::text_width;
use scope::{Canvas, PolarLayer, PolarLook, Theme, View};
use ui::theme;

const RING: Color32 = Color32::from_rgb(0x3b, 0x49, 0x51);
const PLOT: Color32 = Color32::from_rgb(0xf4, 0xf7, 0xf8);
/// Around an aircraft: its echo is seen inside.
const RING_RADIUS: f32 = 9.0;
/// A click this near is for the aircraft.
const NEAR: f32 = 12.0;

pub fn note(app: &App) -> String {
    working_radar(app).map(|radar| tr!("{distance} NM, click an aircraft or drag to aim", distance = (radar.echo_range_m / METRES_PER_NM).round())).unwrap_or_default()
}

/// Before or after the filters; returns where it begins.
pub fn stage_switch(app: &mut App, ui: &mut Ui, right: f32, middle: f32) -> f32 {
    let is_filtered = app.inspector.is_filtered;
    let segments = [
        Segment { text: tr!("Raw"), is_on: !is_filtered, fill_on: theme::SEL_BG, tooltip: tr!("All that the antenna receives") },
        Segment { text: tr!("Filtered"), is_on: is_filtered, fill_on: theme::SEL_BG, tooltip: tr!("Once what does not move is taken away") },
    ];
    let (rect, clicked) = draw::low_segments(ui, pos2(right, middle), ui.id().with("stage"), &segments);
    if let Some(clicked) = clicked {
        app.inspector.is_filtered = clicked == 1;
        ui.ctx().request_repaint();
    }
    rect.left()
}

/// An aircraft on the picture.
struct Mark {
    aim: Aim,
    place: Pos2,
    name: String,
    /// The radar has it, or another one, or none.
    has_it: Option<bool>,
}

fn marks(app: &App, radar: &RadarStatus, view: &View) -> Vec<Mark> {
    let Some(session) = &app.session else { return Vec::new() };
    let is_in_range = |position: Flat| distance_m(radar.position, position) < radar.echo_range_m;
    let of_contact = |contact: &Contact| Mark {
        aim: Aim::Track(contact.track.number),
        place: view.to_screen(contact.track.position),
        name: contact.name(),
        has_it: Some(contact.track.seen_by.contains(&app.inspector.radar)),
    };
    let tracks = session.contacts.iter().filter(|contact| is_in_range(contact.track.position)).map(of_contact);
    // empty while a mission goes on
    let unseen = session.moment.hidden.iter().filter(|aircraft| is_in_range(aircraft.position));
    let unseen = unseen.map(|aircraft| Mark { aim: Aim::Unseen { kind: aircraft.kind.clone(), position: aircraft.position }, place: view.to_screen(aircraft.position), name: aircraft.kind.clone(), has_it: None });
    tracks.chain(unseen).collect()
}

fn is_chosen(app: &App, mark: &Mark, target: Option<Pos2>) -> bool {
    match (&app.inspector.aim, &mark.aim) {
        (Some(Aim::Track(chosen)), Aim::Track(number)) => chosen == number,
        // it moved since it was chosen
        (Some(Aim::Unseen { kind: chosen, .. }), Aim::Unseen { kind, .. }) => chosen == kind && target.is_some_and(|target| target.distance(mark.place) < 3.0 * NEAR),
        _ => false,
    }
}

pub fn show(app: &mut App, ui: &mut Ui, body: Rect) {
    let Some(radar) = working_radar(app).cloned() else { return };
    let radius = (body.size().min_elem() / 2.0 - 8.0).max(20.0);
    let view = View { centre: radar.position, metres_per_point: radar.echo_range_m / f64::from(radius), up_deg: app.preferences.north_deg(&app.chart), rect: body };
    app.inspector.around = View { rect: Rect::from_center_size(body.center(), Vec2::splat(2.0 * radius)), ..view };
    let centre = body.center();
    let marks = marks(app, &radar, &view);
    let response = ui.interact(body, ui.id().with("around"), Sense::click_and_drag());
    let near = |pointer: Pos2| marks.iter().min_by(|a, b| a.place.distance(pointer).total_cmp(&b.place.distance(pointer))).filter(|mark| mark.place.distance(pointer) < NEAR);
    let hovered = response.hover_pos().and_then(near);
    if response.hovered() {
        ui.ctx().set_cursor_icon(if hovered.is_some() { CursorIcon::PointingHand } else { CursorIcon::Crosshair });
    }
    let chosen = if response.clicked() || response.dragged() { response.interact_pointer_pos() } else { None };
    let aim = chosen.filter(|pointer| pointer.distance(centre) > 2.0).map(|pointer| match near(pointer).filter(|_| response.clicked()) {
        Some(mark) => mark.aim.clone(),
        None => Aim::Bearing(geometry::bearing_deg(radar.position, view.to_flat(pointer))),
    });
    if let Some(aim) = aim {
        look_at(app, aim);
        ui.ctx().request_repaint();
    }

    let mut canvas = Canvas::new();
    let range_nm = radar.echo_range_m / METRES_PER_NM;
    let step_nm = charts::round_step(range_nm, 10.0, 3.0);
    let on_rings = |distance_nm: f64| (distance_nm / range_nm) as f32 * radius;
    for ring in 1..(range_nm / step_nm).ceil() as u32 {
        let distance_nm = f64::from(ring) * step_nm;
        canvas.large_ring(centre, on_rings(distance_nm), 1.0, RING, body);
    }
    canvas.large_ring(centre, radius, 1.0, RING, body);
    let beam_s = app.session.as_mut().map(|session| session.follow_beam());
    let mut layers = Vec::new();
    if let Some((picture, beam_deg)) = beam_s.and_then(|beam_s| app.session.as_ref()?.video_at(beam_s)).filter(|(picture, _)| picture.video.radar == app.inspector.radar) {
        let image = if app.inspector.is_filtered { &picture.filtered } else { &picture.raw };
        let look = PolarLook::Video { color: charts::BLUE, strongest: Color32::WHITE, strength: 1.0, beam_deg, afterglow: 0.4 };
        layers.push(PolarLayer { image: image.clone(), centre: picture.video.centre, range_m: picture.video.range_m, look });
        let end = view.to_screen(offset(radar.position, beam_deg, radar.echo_range_m));
        canvas.line(centre, end, 1.2, Color32::from_white_alpha(120));
    }
    let caution = app.theme.caution;
    if let Some(bearing) = bearing_deg(app) {
        canvas.line(centre, view.to_screen(offset(radar.position, bearing, radar.echo_range_m)), 1.2, caution.gamma_multiply(0.85));
    }
    let target = target_place(app).map(|position| view.to_screen(position));
    for mark in &marks {
        let is_hovered = hovered.is_some_and(|hovered| hovered.aim == mark.aim);
        match mark.has_it {
            _ if is_chosen(app, mark, target) => {}
            Some(true) => canvas.ring(mark.place, RING_RADIUS, if is_hovered { 1.8 } else { 0.9 }, PLOT),
            Some(false) => canvas.ring(mark.place, RING_RADIUS, if is_hovered { 1.8 } else { 0.9 }, app.theme.not_concerned.gamma_multiply(0.75)),
            None => crate::debrief::dashed_circle(&mut canvas, mark.place, RING_RADIUS, app.theme.unseen),
        }
    }
    let chosen_place = marks.iter().find(|mark| is_chosen(app, mark, target)).map(|mark| mark.place).or(target);
    if let (Some(place), Some(name)) = (chosen_place, target_name(app)) {
        canvas.ring(place, RING_RADIUS + 2.0, 1.4, caution);
        name_beside(&mut canvas, body, place, &name, caution);
    }
    for ring in 1..(range_nm / step_nm).ceil() as u32 {
        let distance_nm = f64::from(ring) * step_nm;
        let place = centre + vec2(4.0, on_rings(distance_nm) - 4.0);
        haloed(&mut canvas, place, &distance_nm.to_string(), 10.5, app.theme.map_text);
    }
    if let Some(mark) = hovered.filter(|mark| !is_chosen(app, mark, target)) {
        name_beside(&mut canvas, body, mark.place, &mark.name, if mark.has_it.is_some() { PLOT } else { app.theme.unseen });
    }
    let ground = Theme { land: charts::SCOPE_GROUND, ..app.theme.clone() };
    scope::render::paint_with(ui.painter(), &view, None, layers, &ground, canvas);
    // the beam turns while time runs, and nothing else moves
    if app.session.as_ref().is_some_and(|session| session.moment.is_playing) {
        ui.ctx().request_repaint();
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, tr!("What comes back")));
    if let Some(Aim::Track(number)) = hovered.map(|mark| &mark.aim) && contact_of(app, *number).is_some_and(|contact| !contact.track.seen_by.contains(&app.inspector.radar)) {
        response.on_hover_text(tr!("Another radar has it, not this one"));
    }
}

/// Letters over an echo stay readable.
fn haloed(canvas: &mut Canvas, baseline: Pos2, text: &str, size: f32, color: Color32) {
    let around = Rect::from_min_max(baseline + vec2(-2.0, -size * 0.85), baseline + vec2(text_width(text, size) + 2.0, size * 0.25));
    canvas.rounded_rect(around, 2.0, charts::SCOPE_GROUND.gamma_multiply(0.72), egui::Stroke::NONE);
    canvas.text(baseline, text, size, false, color);
}

/// On the side where there is room, the left first, as in the mock-up.
fn name_beside(canvas: &mut Canvas, body: Rect, place: Pos2, name: &str, color: Color32) {
    const SIZE: f32 = 12.0;
    let width = text_width(name, SIZE);
    let left = place.x - 16.0 - width;
    let baseline = pos2(if left < body.left() + 4.0 { place.x + 16.0 } else { left }, place.y + 4.0);
    haloed(canvas, baseline, name, SIZE, color);
}
