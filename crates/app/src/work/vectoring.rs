//! A heading or a direct route given with the mouse: dragged from the aircraft, with the turn it would make.

use crate::app::App;
use egui::{Pos2, Rect, Stroke, Ui, vec2};
use i18n::tr;
use picture::geometry::{MPS_PER_KNOT, bearing_and_range_text, bearing_deg, distance_m, offset};
use picture::{Chart, ControlState, Flat, Order, Subject, Track};
use scope::canvas::text_width;
use scope::{Canvas, View};

/// Three degrees a second: a full turn in two minutes.
const STANDARD_RATE_DEG_S: f64 = 3.0;
/// The mouse takes a point of the chart from this far, in points.
const POINT_REACH: f32 = 10.0;
/// Back this near the symbol, in points, nothing is given.
const CANCEL_REACH: f32 = 12.0;
/// A change of heading that is not worth the name of a turn.
const STRAIGHT_DEG: f64 = 2.5;
const DEGREES_PER_SEGMENT: f64 = 4.0;
/// Drawn after the turn even when the mouse is nearer.
const LEAST_LEG_M: f64 = 1500.0;

/// While the button is held.
pub struct Vectoring {
    pub subject: Subject,
    pointer: Pos2,
    /// To the degree instead of five.
    is_fine: bool,
}

/// A turn at standard rate, from a course to another.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Turn {
    from: Flat,
    course_deg: f64,
    radius_m: f64,
    /// Positive to the right.
    change_deg: f64,
}

impl Turn {
    /// By the shorter side.
    fn to_heading(from: Flat, course_deg: f64, speed_mps: f64, heading_deg: f64) -> Turn {
        Turn { from, course_deg, radius_m: radius_m(speed_mps), change_deg: (heading_deg - course_deg + 180.0).rem_euclid(360.0) - 180.0 }
    }

    /// The one after which the aircraft flies straight over `to`, by the side that turns less. None: too near to be reached so.
    fn towards(from: Flat, course_deg: f64, speed_mps: f64, to: Flat) -> Option<Turn> {
        let radius_m = radius_m(speed_mps);
        let by_side = |side: f64| {
            let centre = offset(from, course_deg + 90.0 * side, radius_m);
            let distance_m = distance_m(centre, to);
            let straight_m = (distance_m * distance_m - radius_m * radius_m).max(0.0).sqrt();
            // the straight leg is a tangent of the circle
            let heading_deg = bearing_deg(centre, to) + side * radius_m.atan2(straight_m).to_degrees();
            let turned_deg = (side * (heading_deg - course_deg)).rem_euclid(360.0);
            // straight ahead may come out a hair under a full turn
            let turned_deg = if turned_deg > 359.99 { 0.0 } else { turned_deg };
            (distance_m > radius_m).then_some(Turn { from, course_deg, radius_m, change_deg: side * turned_deg })
        };
        [by_side(-1.0), by_side(1.0)].into_iter().flatten().min_by(|a, b| a.change_deg.abs().total_cmp(&b.change_deg.abs()))
    }

    fn heading_deg(&self) -> f64 {
        (self.course_deg + self.change_deg).rem_euclid(360.0)
    }

    /// Where it is after a change of `turned_deg`, of the same sign as the whole one.
    fn at(&self, turned_deg: f64) -> Flat {
        let outwards_deg = -90.0 * self.change_deg.signum();
        let centre = offset(self.from, self.course_deg - outwards_deg, self.radius_m);
        offset(centre, self.course_deg + turned_deg + outwards_deg, self.radius_m)
    }

    fn roll_out(&self) -> Flat {
        self.at(self.change_deg)
    }

    /// The curve, both ends included.
    fn points(&self) -> impl Iterator<Item = Flat> + '_ {
        let segments = (self.change_deg.abs() / DEGREES_PER_SEGMENT).ceil().max(1.0) as u32;
        (0..=segments).map(move |i| self.at(self.change_deg * i as f64 / segments as f64))
    }
}

fn radius_m(speed_mps: f64) -> f64 {
    speed_mps / STANDARD_RATE_DEG_S.to_radians()
}

/// 1 to 360, a multiple of `step_deg`: north is said 360.
fn snapped_heading(heading_deg: f64, step_deg: f64) -> u16 {
    let heading = ((heading_deg / step_deg).round() * step_deg).rem_euclid(360.0) as u16;
    if heading == 0 { 360 } else { heading }
}

/// What would be given if the button were released now.
struct Asked {
    order: Order,
    turn: Turn,
    end: Flat,
    /// The point of the chart that was caught.
    place: Option<Flat>,
}

fn heading_asked(track: &Track, to: Flat, step_deg: f64, variation_deg: f64) -> Asked {
    let (from, course_deg, speed_mps) = (track.position, track.course_deg(), track.speed_kt() * MPS_PER_KNOT);
    // more than half a turn would be flown by the other side: then the plain bearing, as when the place is inside the turn
    let through = Turn::towards(from, course_deg, speed_mps, to).filter(|turn| turn.change_deg.abs() <= 180.0);
    let wished_deg = through.map_or_else(|| bearing_deg(from, to), |turn| turn.heading_deg());
    let heading = snapped_heading(wished_deg - variation_deg, step_deg);
    let turn = Turn::to_heading(from, course_deg, speed_mps, heading as f64 + variation_deg);
    let roll_out = turn.roll_out();
    let along_m = distance_m(roll_out, to) * (bearing_deg(roll_out, to) - turn.heading_deg()).to_radians().cos();
    Asked { order: Order::Heading(Some(heading)), turn, end: offset(roll_out, turn.heading_deg(), along_m.max(LEAST_LEG_M)), place: None }
}

fn direct_asked(track: &Track, name: &str, to: Flat) -> Asked {
    let (from, course_deg, speed_mps) = (track.position, track.course_deg(), track.speed_kt() * MPS_PER_KNOT);
    let turn = Turn::towards(from, course_deg, speed_mps, to).unwrap_or_else(|| Turn::to_heading(from, course_deg, speed_mps, bearing_deg(from, to)));
    Asked { order: Order::Direct(name.to_string()), turn, end: to, place: Some(to) }
}

/// The point or the airfield under the mouse, by the name an order gives it.
fn point_under<'a>(chart: &'a Chart, view: &View, has_points: bool, pointer: Pos2) -> Option<(&'a str, Flat)> {
    let points = chart.points.iter().filter(|_| has_points).map(|point| (point.name.as_str(), point.position));
    let places = points.chain(chart.airfields.iter().map(|airfield| (airfield.code.as_str(), airfield.position)));
    let near = places.map(|(name, position)| (view.to_screen(position).distance(pointer), name, position)).filter(|near| near.0 <= POINT_REACH);
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, name, position)| (name, position))
}

/// None: nothing would be given.
fn asked(app: &App) -> Option<Asked> {
    let vectoring = app.work.vectoring.as_ref()?;
    let track = &app.session.as_ref()?.contact(&vectoring.subject)?.track;
    // from the symbol that the mouse holds
    let track = &Track { position: super::shown_position(app, track), ..track.clone() };
    if app.view.to_screen(track.position).distance(vectoring.pointer) < CANCEL_REACH {
        return None;
    }
    Some(match point_under(&app.chart, &app.view, app.layers.points, vectoring.pointer) {
        Some((name, position)) => direct_asked(track, name, position),
        None => heading_asked(track, app.view.to_flat(vectoring.pointer), if vectoring.is_fine { 1.0 } else { 5.0 }, app.chart.variation_deg),
    })
}

/// A drag begins on the symbol of `subject`. When it is not a flight one may turn, nothing begins: the map moves.
pub fn begin(app: &mut App, subject: Subject, pointer: Pos2) {
    let contact = app.session.as_ref().and_then(|session| session.contact(&subject));
    let can_turn = contact.is_some_and(|contact| contact.work.state == ControlState::Assumed && contact.track.has_velocity);
    if can_turn {
        app.work.menu = None;
        app.work.vectoring = Some(Vectoring { subject, pointer, is_fine: false });
    }
}

pub fn drag(app: &mut App, ui: &Ui, pointer: Option<Pos2>) {
    let is_lost = app.work.vectoring.as_ref().is_some_and(|vectoring| app.session.as_ref().is_none_or(|session| session.contact(&vectoring.subject).is_none()));
    if let Some(vectoring) = &mut app.work.vectoring {
        vectoring.pointer = pointer.unwrap_or(vectoring.pointer);
        vectoring.is_fine = ui.input(|input| input.modifiers.shift);
    }
    if is_lost {
        app.status = Some((tr!("No radar sees it any more").into(), true));
        ui.ctx().stop_dragging();
        app.work.vectoring = None;
    }
}

/// The button is released: the order is given.
pub fn release(app: &mut App) {
    let asked = asked(app);
    let Some(vectoring) = app.work.vectoring.take() else { return };
    if let Some(asked) = asked {
        app.selected = Some(vectoring.subject.clone());
        super::give(app, &vectoring.subject, asked.order);
    }
}

pub fn draw(app: &App, canvas: &mut Canvas) {
    let (Some(vectoring), Some(asked)) = (&app.work.vectoring, asked(app)) else { return };
    let (theme, view) = (&app.theme, &app.view);
    let color = theme.speaking;
    let path = asked.turn.points().chain([asked.end]).map(|position| view.to_screen(position));
    canvas.clipped_polyline(path, Stroke::new(1.6_f32, color), None, view.rect);
    let end = view.to_screen(asked.end);
    match asked.place {
        Some(place) => canvas.ring(view.to_screen(place), POINT_REACH, 1.6, color),
        None => {
            let ahead = view.direction_to_screen(offset([0.0, 0.0], asked.turn.heading_deg(), view.metres_per_point));
            let side = vec2(-ahead.y, ahead.x) * 4.0;
            canvas.triangle([end + ahead * 9.0, end + side, end - side], color);
        }
    }
    let lines = match &asked.order {
        Order::Direct(point) => {
            let range = bearing_and_range_text(asked.turn.from, asked.end, app.chart.variation_deg);
            [tr!("Direct to {point}", point = point), range]
        }
        Order::Heading(Some(heading)) => {
            let heading = format!("{heading:03}");
            let change_deg = asked.turn.change_deg;
            let said = if change_deg.abs() < STRAIGHT_DEG {
                tr!("Straight on, heading {heading}", heading = heading)
            } else if change_deg < 0.0 {
                tr!("Left turn, heading {heading}", heading = heading)
            } else {
                tr!("Right turn, heading {heading}", heading = heading)
            };
            [said, String::new()]
        }
        _ => return,
    };
    write_beside(canvas, app, vectoring.pointer, &lines);
}

/// Beside the mouse, inside the scope, on a ground of its own: labels do not move for it.
fn write_beside(canvas: &mut Canvas, app: &App, pointer: Pos2, lines: &[String]) {
    const LINE: f32 = 15.0;
    let theme = &app.theme;
    let size = theme.label_size - 0.5;
    let lines = lines.iter().filter(|line| !line.is_empty());
    let width = lines.clone().map(|line| text_width(line, size)).fold(0.0, f32::max) + 12.0;
    let height = LINE * lines.clone().count() as f32 + 6.0;
    let scope = app.view.rect.shrink(4.0);
    let left = if pointer.x + 18.0 + width > scope.right() { pointer.x - 14.0 - width } else { pointer.x + 18.0 };
    let top = (pointer.y - 8.0 - height).max(scope.top());
    let ground = Rect::from_min_size(egui::pos2(left, top), vec2(width, height));
    canvas.rounded_rect(ground, 2.0, theme.sea.gamma_multiply(0.88), Stroke::new(1.0_f32, theme.speaking.gamma_multiply(0.5)));
    for (i, line) in lines.enumerate() {
        canvas.text(ground.min + vec2(6.0, 14.0 + LINE * i as f32), line, size, i == 0, theme.speaking);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_near(one: Flat, other: Flat) -> bool {
        distance_m(one, other) < 0.5
    }

    #[test]
    fn a_quarter_turn_each_way() {
        // 300 kt northwards: 2948 m of radius
        let radius_m = radius_m(300.0 * MPS_PER_KNOT);
        assert!((radius_m - 2947.6).abs() < 1.0);
        let turn = |heading_deg| Turn::to_heading([0.0, 0.0], 0.0, 300.0 * MPS_PER_KNOT, heading_deg);
        assert!(is_near(turn(90.0).roll_out(), [radius_m, radius_m]) && is_near(turn(270.0).roll_out(), [-radius_m, radius_m]));
        assert!(is_near(turn(90.0).at(0.0), [0.0, 0.0]) && is_near(turn(270.0).at(0.0), [0.0, 0.0]));
        assert!((turn(200.0).change_deg + 160.0).abs() < 1e-9);
        // straight on: the curve is the aircraft itself
        assert!(turn(0.0).points().all(|point| is_near(point, [0.0, 0.0])));
    }

    /// The straight leg after the turn passes over the place that was shown, whatever the side.
    #[test]
    fn the_turn_leads_to_the_place() {
        let (from, course_deg, speed_mps) = ([1000.0, -500.0], 200.0, 150.0);
        for bearing in (0..360).step_by(15) {
            let to = offset(from, bearing as f64, 20_000.0);
            let turn = Turn::towards(from, course_deg, speed_mps, to).unwrap();
            let roll_out = turn.roll_out();
            assert!(is_near(offset(roll_out, turn.heading_deg(), distance_m(roll_out, to)), to), "{bearing}: {turn:?}");
            assert!(turn.change_deg.abs() < 200.0, "{bearing}: {turn:?}");
        }
        // by the right for what is on the right
        assert!(Turn::towards([0.0, 0.0], 0.0, 150.0, [15_000.0, 5000.0]).unwrap().change_deg > 0.0);
    }

    #[test]
    fn headings_are_magnetic_and_snapped() {
        assert_eq!([358.0, 2.4, 87.6, -3.0].map(|heading_deg| snapped_heading(heading_deg, 5.0)), [360, 360, 90, 355]);
        assert_eq!([0.3, 87.6].map(|heading_deg| snapped_heading(heading_deg, 1.0)), [360, 88]);
        let track = Track { velocity_mps: [0.0, 150.0], has_velocity: true, ..Track::default() };
        // far away due east, with 6° of variation
        let asked = heading_asked(&track, [4_000_000.0, 0.0], 5.0, 6.0);
        assert_eq!(asked.order, Order::Heading(Some(85)));
        assert!((asked.turn.heading_deg() - 91.0).abs() < 1e-9);
    }

    #[test]
    fn the_nearest_point_under_the_mouse_is_caught() {
        let point = |name: &str, position| picture::chart::Point { name: name.into(), position, altitude: String::new() };
        let view = View::default();
        let there = [10_000.0, 10_000.0];
        let chart = Chart { points: vec![point("FAR", [11_500.0, 10_000.0]), point("KTS", there)], ..Chart::default() };
        let pointer = view.to_screen(there) + vec2(3.0, 0.0);
        assert_eq!(point_under(&chart, &view, true, pointer).map(|place| place.0), Some("KTS"));
        assert_eq!(point_under(&chart, &view, false, pointer), None);
        assert_eq!(point_under(&chart, &view, true, pointer + vec2(0.0, 30.0)), None);
    }
}
