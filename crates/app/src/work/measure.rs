//! Ranges and bearings pinned on the scope: between two places, or following flights.

use super::duration_text;
use crate::app::App;
use egui::{Pos2, Rect, Ui};
use i18n::tr;
use picture::geometry::{self, METRES_PER_NM};
use picture::{Contact, Flat, Subject};
use scope::Canvas;
use scope::canvas::text_width;

/// One end of a measure: it follows a flight, or stays on the map.
#[derive(Clone, PartialEq, Debug)]
pub enum End {
    Flight(Subject),
    Place(Flat),
}

fn position_of(app: &App, end: &End) -> Option<Flat> {
    match end {
        End::Place(position) => Some(*position),
        End::Flight(subject) => app.session.as_ref()?.contact(subject).map(|contact| super::shown_position(app, &contact.track)),
    }
}

fn end_at(app: &App, pointer: Pos2) -> End {
    match app.traffic.hit(pointer) {
        Some(hit) => End::Flight(hit.subject),
        None => End::Place(app.view.to_flat(pointer)),
    }
}

/// Where the text of a measure begins, and its lines.
struct MeasureText {
    ends: [Pos2; 2],
    at: Pos2,
    lines: Vec<String>,
}

impl MeasureText {
    fn rect(&self, size: f32) -> Rect {
        let width = self.lines.iter().map(|line| text_width(line, size)).fold(0.0, f32::max);
        Rect::from_min_size(self.at - egui::vec2(0.0, size), egui::vec2(width, MEASURE_LINE * self.lines.len() as f32 + 2.0))
    }
}

const MEASURE_LINE: f32 = 14.0;

fn measure_texts(app: &App) -> Vec<MeasureText> {
    let Some(session) = &app.session else { return Vec::new() };
    let of_measure = |ends: &[End; 2]| {
        let (from, to) = (position_of(app, &ends[0])?, position_of(app, &ends[1])?);
        let (from_screen, to_screen) = (app.view.to_screen(from), app.view.to_screen(to));
        // beside the middle of the line, on the side where it does not cross it
        let is_descending = (to_screen.y - from_screen.y) * (to_screen.x - from_screen.x) > 0.0;
        let at = from_screen.lerp(to_screen, 0.5) + egui::vec2(8.0, if is_descending { -6.0 } else { 14.0 });
        let mut lines = vec![geometry::bearing_and_range_text(from, to, app.chart.variation_deg)];
        // how long the first flight needs to be there
        if let (End::Flight(subject), End::Place(_)) = (&ends[0], &ends[1])
            && let Some(contact) = session.contact(subject).filter(|contact| contact.track.has_velocity && contact.track.speed_kt() > 30.0)
        {
            lines.push(duration_text(geometry::distance_nm(from, to) / contact.track.speed_kt() * 3600.0));
        }
        Some(MeasureText { ends: [from_screen, to_screen], at, lines })
    };
    app.work.measures.iter().filter_map(of_measure).collect()
}

/// Labels leave them free.
pub fn rects(app: &App) -> Vec<Rect> {
    measure_texts(app).iter().map(|text| text.rect(app.theme.label_size - 0.5)).collect()
}

pub fn draw(app: &App, canvas: &mut Canvas) {
    let theme = &app.theme;
    let size = theme.label_size - 0.5;
    for (index, (measure, ends)) in measure_texts(app).iter().zip(&app.work.measures).enumerate() {
        canvas.line(measure.ends[0], measure.ends[1], if app.work.pointed_measure == Some(index) { 2.4 } else { 1.2 }, theme.caution);
        for (end, place) in ends.iter().zip(measure.ends) {
            if matches!(end, End::Place(_)) {
                canvas.disc(place, 2.0, theme.caution);
            }
        }
        for (i, line) in measure.lines.iter().enumerate() {
            canvas.text(measure.at + egui::vec2(0.0, i as f32 * MEASURE_LINE), line, size, false, theme.caution);
        }
    }
}

/// A measure to a flight that the radars lost ends with it. Call it at each frame.
pub fn forget_lost(app: &mut App) {
    if app.session.is_none() || app.work.measures.is_empty() {
        return;
    }
    let mut measures = std::mem::take(&mut app.work.measures);
    measures.retain(|ends| ends.iter().all(|end| position_of(app, end).is_some()));
    app.work.measures = measures;
}

/// The mouse draws one.
pub fn follow(app: &mut App, ui: &Ui, response: &egui::Response) {
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        let start = end_at(app, origin);
        // one measure at a time, more with Shift
        if !ui.input(|input| input.modifiers.shift) {
            app.work.measures.clear();
        }
        app.work.measures.push([start.clone(), start]);
        app.work.is_measuring = true;
    }
    if app.work.is_measuring
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let end = end_at(app, pointer);
        if let Some(measure) = app.work.measures.last_mut() {
            measure[1] = end;
        }
    }
    if response.drag_stopped() {
        app.work.is_measuring = false;
    }
}

/// The measure whose text is under `pointer`; the last one is on top.
pub fn under(app: &App, pointer: Pos2) -> Option<usize> {
    let size = app.theme.label_size - 0.5;
    // as many texts as measures: `forget_lost` was called
    measure_texts(app).iter().rposition(|text| text.rect(size).expand(3.0).contains(pointer))
}

/// For a list: "ENFLD11 to KTS", and "324/17.4".
pub fn lines(app: &App) -> Vec<[String; 2]> {
    let line = |ends: &[End; 2]| {
        let positions = [position_of(app, &ends[0])?, position_of(app, &ends[1])?];
        let [from, to] = [0, 1].map(|i| end_name(app, &ends[i], positions[i]));
        Some([tr!("{from} to {to}", from = from, to = to), geometry::bearing_and_range_text(positions[0], positions[1], app.chart.variation_deg)])
    };
    app.work.measures.iter().filter_map(line).collect()
}

/// A flight, or what the chart has within a mile.
fn end_name(app: &App, end: &End, position: Flat) -> String {
    if let End::Flight(subject) = end {
        return app.session.as_ref().and_then(|session| session.contact(subject)).map(Contact::name).unwrap_or_default();
    }
    let places = app.chart.points.iter().map(|point| (&point.name, point.position)).chain(app.chart.airfields.iter().map(|airfield| (&airfield.code, airfield.position)));
    let near = places.map(|(name, place)| (geometry::distance_m(place, position), name)).filter(|(distance_m, _)| *distance_m < METRES_PER_NM);
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map_or_else(|| tr!("a place").to_string(), |(_, name)| name.clone())
}
