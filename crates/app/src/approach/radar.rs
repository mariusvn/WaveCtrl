//! The precision radar: above, the final from the side with heights in feet; below, the same final from above. Distances are the
//! same in both, so that an aircraft is on one vertical line.

use super::TrailPoint;
use super::talkdown::{Amount, FEET_PER_NM, Path};
use crate::app::App;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::pattern::Leg;
use ui::theme;

pub const FIRST_RANGE_NM: f64 = 10.0;
const RANGES_NM: [f64; 2] = [5.0, 20.0];

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const GROUND: Color32 = hex(0x0a100e);
pub const GRID: Color32 = hex(0x2b3a34);
pub const STRONG_GRID: Color32 = hex(0x3f5a4e);
pub const AXIS_TEXT: Color32 = hex(0x8fa79b);
pub const TITLE: Color32 = hex(0xc9d6cf);
pub const PATH: Color32 = hex(0x8fe3b8);
pub const LIMIT: Color32 = Color32::from_rgba_unmultiplied_const(0x5f, 0xae, 0x86, 178);
pub const CAUTION: Color32 = hex(0xffd84a);
pub const FOLLOWED: Color32 = hex(0xf4f7f8);
pub const OTHER: Color32 = hex(0xb5c0ba);
pub const RUNWAY: Color32 = hex(0xc9d2d6);

/// How much is left beyond the limits at the farthest distance.
const ROOM: f64 = 1.105;

/// Where distances, heights and deviations are on the screen.
struct Plot {
    /// The two parts, from the farthest distance to the touchdown point.
    side: Rect,
    above: Rect,
    range_nm: f64,
    lowest_ft: f64,
    highest_ft: f64,
    /// At the edges of the lower part.
    widest_ft: f64,
}

impl Plot {
    fn new(rect: Rect, path: &Path, range_nm: f64) -> Plot {
        let (left, right) = (rect.left() + 80.0, (rect.right() - 70.0).max(rect.left() + 180.0));
        let (top, bottom) = (rect.top() + 30.0, (rect.bottom() - 30.0).max(rect.top() + 160.0));
        // 36 points between the two, for the distances
        let heights = bottom - top - 36.0;
        let side = Rect::from_min_max(pos2(left, top), pos2(right, top + heights * 0.5515));
        let above = Rect::from_min_max(pos2(left, side.bottom() + 36.0), pos2(right, bottom));
        let limit_ft = |deg: f64| range_nm * FEET_PER_NM * deg.to_radians().tan();
        // sea level is the bottom, except for airfields in the mountains
        let lowest_ft = if path.airfield.elevation_ft < 500.0 { 0.0 } else { ((path.airfield.elevation_ft - 100.0) / 500.0).floor() * 500.0 };
        let highest_ft = lowest_ft + (path.airfield.elevation_ft - lowest_ft + limit_ft(path.glide_path_deg + path.glide_limit_deg)) * ROOM;
        Plot { side, above, range_nm, lowest_ft, highest_ft, widest_ft: limit_ft(path.course_limit_deg) * ROOM }
    }

    fn x(&self, to_go_nm: f64) -> f32 {
        self.side.right() - (to_go_nm / self.range_nm) as f32 * self.side.width()
    }

    fn height(&self, to_go_nm: f64, altitude_ft: f64) -> Pos2 {
        pos2(self.x(to_go_nm), self.side.bottom() - ((altitude_ft - self.lowest_ft) / (self.highest_ft - self.lowest_ft)) as f32 * self.side.height())
    }

    fn deviation(&self, to_go_nm: f64, right_ft: f64) -> Pos2 {
        pos2(self.x(to_go_nm), self.above.center().y + (right_ft / self.widest_ft) as f32 * self.above.height() / 2.0)
    }

    /// So that the picture has 3 to 5 lines at any range.
    fn height_step_ft(&self) -> f64 {
        [500.0, 1000.0, 2000.0].into_iter().find(|step_ft| self.highest_ft - self.lowest_ft <= step_ft * 5.0).unwrap_or(5000.0)
    }
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn show(app: &mut App, ui: &mut Ui, response: &Response) {
    let rect = response.rect;
    if response.hovered() {
        let (scroll, pinch) = ui.input(|input| (input.smooth_scroll_delta().y as f64, input.zoom_delta() as f64));
        let range_nm = &mut app.approach.settings.range_nm;
        let factor = if pinch != 1.0 { 1.0 / pinch } else { (-scroll / 400.0).exp() };
        *range_nm = (*range_nm * factor).clamp(RANGES_NM[0], RANGES_NM[1]);
        if response.double_clicked() {
            *range_nm = FIRST_RANGE_NM;
        }
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, GROUND);
    let Some(path) = app.approach.path(app) else { return };
    let plot = Plot::new(rect, &path, app.approach.settings.range_nm);
    draw_grid(&painter, &plot);
    draw_path(&painter, rect, &plot, &path);
    let clicked = if app.session.is_some() { draw_flights(app, ui, &painter, &plot, &path, response) } else { None };
    if app.session.is_none() {
        painter.text(rect.center(), Align2::CENTER_CENTER, tr!("No recording is open"), text(13.0), AXIS_TEXT);
    }
    if let Some(index) = clicked {
        let subject = app.approach.sequence[index].subject.clone();
        super::select(app, subject);
    }
}

fn draw_grid(painter: &Painter, plot: &Plot) {
    let farthest = plot.range_nm.floor() as u32;
    // the strong lines cover the others where they cross
    for is_strong in [false, true] {
        let stroke = Stroke::new(1.0_f32, if is_strong { STRONG_GRID } else { GRID });
        for nm in (0..=farthest).filter(|nm| (nm % 5 == 0) == is_strong) {
            let x = plot.x(nm as f64).round() + 0.5;
            painter.vline(x, plot.side.y_range(), stroke);
            painter.vline(x, plot.above.y_range(), stroke);
        }
        if !is_strong {
            let step_ft = plot.height_step_ft();
            let mut altitude_ft = plot.lowest_ft + step_ft;
            while altitude_ft < plot.highest_ft {
                let y = plot.height(0.0, altitude_ft).y.round() + 0.5;
                painter.hline(plot.side.x_range(), y, stroke);
                painter.text(pos2(plot.side.left() - 10.0, y), Align2::RIGHT_CENTER, i18n::group_digits(altitude_ft as i64), text(12.0), AXIS_TEXT);
                altitude_ft += step_ft;
            }
        }
    }
    let between = (plot.side.bottom() + plot.above.top()) / 2.0 - 4.0;
    for nm in 0..=farthest {
        let name = if nm == 0 { tr!("TD").to_string() } else { nm.to_string() };
        painter.text(pos2(plot.x(nm as f64), between), Align2::CENTER_CENTER, name, text(12.0), AXIS_TEXT);
    }
}

fn draw_path(painter: &Painter, rect: Rect, plot: &Plot, path: &Path) {
    let far_nm = plot.range_nm;
    let elevation_ft = path.airfield.elevation_ft;
    let far_ft = |deg: f64| far_nm * FEET_PER_NM * deg.to_radians().tan();
    let touchdown = plot.height(0.0, elevation_ft);
    let on_course = plot.deviation(0.0, 0.0);
    let mut dashes = Vec::new();
    let mut limit = |from: Pos2, to: Pos2| Shape::dashed_line_many(&[from, to], Stroke::new(1.0_f32, LIMIT), 5.0, 5.0, &mut dashes);
    for side in [-1.0, 1.0] {
        limit(touchdown, plot.height(far_nm, elevation_ft + far_ft(path.glide_path_deg + side * path.glide_limit_deg)));
        limit(on_course, plot.deviation(far_nm, side * far_ft(path.course_limit_deg)));
    }
    painter.extend(dashes);
    let stroke = Stroke::new(1.6_f32, PATH);
    painter.line_segment([touchdown, plot.height(far_nm, path.glide_altitude_ft(far_nm))], stroke);
    painter.line_segment([on_course, plot.deviation(far_nm, 0.0)], stroke);
    let runway_end = plot.x(path.runway_end_nm()).min(rect.right() - 20.0);
    painter.hline(plot.x(path.threshold_nm())..=runway_end, on_course.y, Stroke::new(5.0_f32, RUNWAY));

    let decision = plot.height(0.0, path.decision_altitude_ft);
    painter.hline(plot.x(1.6)..=decision.x, decision.y, Stroke::new(1.4_f32, CAUTION));
    let decision_text = tr!("DA {altitude}", altitude = format!("{:.0}", path.decision_altitude_ft));
    painter.text(decision + vec2(6.0, 0.0), Align2::LEFT_CENTER, decision_text, text(12.0), CAUTION);

    let title = tr!("Glide path {angle}°, height in feet", angle = i18n::format_decimal(path.glide_path_deg, 1));
    painter.text(pos2(plot.side.left(), rect.top() + 15.0), Align2::LEFT_CENTER, title, text(13.0), TITLE);
    let under = plot.above.bottom() + 15.0;
    let course = tr!("Course {course}°", course = format!("{:03}", super::talkdown::whole_heading(path.course_deg())));
    painter.text(pos2(plot.above.left(), under), Align2::LEFT_CENTER, course, text(13.0), TITLE);
    painter.text(pos2(plot.above.right(), under), Align2::RIGHT_CENTER, tr!("distance to touchdown in NM"), text(12.0), AXIS_TEXT);
}

/// Returns the index of the flight that was clicked.
fn draw_flights(app: &App, ui: &Ui, painter: &Painter, plot: &Plot, path: &Path, response: &Response) -> Option<usize> {
    let state = &app.approach;
    let pointer = response.hover_pos();
    let mut nearest: Option<(f32, usize)> = None;
    let mut taken: Vec<Rect> = Vec::new();
    // the followed one is drawn last, above the others, but its texts choose their place first
    let followed = state.followed;
    let others = (0..state.sequence.len()).filter(|&index| Some(index) != followed);
    for index in followed.into_iter().chain(others) {
        let inbound = &state.sequence[index];
        let name = super::name_text(inbound);
        let color = if followed == Some(index) { FOLLOWED } else { OTHER };
        let trail = state.trails.iter().find(|trail| trail.subject == inbound.subject);
        if inbound.is_lost() {
            // the last places where it was seen, and no aircraft
            if let Some((trail, last)) = trail.and_then(|trail| Some((trail, trail.points.first()?))).filter(|(_, last)| (0.0..=plot.range_nm).contains(&last.to_go_nm)) {
                draw_trail(painter, plot, &trail.points, f64::MIN, color);
                label(painter, plot.deviation(last.to_go_nm, last.right_ft), &[(tr!("Lost"), CAUTION, false), (name.as_str(), color, true)], &mut taken);
            }
            continue;
        }
        // those of the overhead fly along the same axis before their break, and after their base turn
        let leg = inbound.leg_in_pattern().filter(|leg| matches!(leg, Leg::Initial | Leg::Final));
        let Some(fix) = inbound.fix.or(leg.map(|_| inbound.seen)).filter(|fix| fix.to_go_nm <= plot.range_nm) else { continue };
        if let Some(trail) = trail {
            draw_trail(painter, plot, &trail.points, fix.to_go_nm, color);
        }
        let beside = plot.deviation(fix.to_go_nm, fix.right_ft);
        let (words, words_color) = match leg {
            Some(leg) => (super::leg_text(leg).to_string(), color),
            None => course_words(fix.right_ft, path.course_amount(&fix), color),
        };
        let over = fix.altitude_ft.zip(path.high_ft(&fix)).zip(path.glide_amount(&fix));
        if let Some(((altitude_ft, high_ft), amount)) = over {
            let place = plot.height(fix.to_go_nm, altitude_ft);
            // higher than the picture: its name stays readable, and it is still in the lower part
            if place.y > plot.side.top() - 8.0 {
                cross(painter, place, color);
            }
            let (glide_words, glide_color) = if leg.is_some() { (words.clone(), color) } else { glide_words(high_ft, amount, color) };
            let at = pos2(place.x, place.y.max(plot.side.top() + 40.0));
            label(painter, at, &[(glide_words.as_str(), glide_color, false), (name.as_str(), color, true)], &mut taken);
            label(painter, beside, &[(words.as_str(), words_color, false)], &mut taken);
            remember_nearest(&mut nearest, pointer, place, index);
        } else {
            label(painter, beside, &[(words.as_str(), words_color, false), (name.as_str(), color, true)], &mut taken);
        }
        cross(painter, beside, color);
        remember_nearest(&mut nearest, pointer, beside, index);
    }
    let (_, index) = nearest?;
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    response.clicked().then_some(index)
}

pub fn remember_nearest(nearest: &mut Option<(f32, usize)>, pointer: Option<Pos2>, place: Pos2, index: usize) {
    let distance = pointer.map_or(f32::MAX, |pointer| pointer.distance(place));
    if distance < 16.0 && nearest.is_none_or(|(least, _)| distance < least) {
        *nearest = Some((distance, index));
    }
}

fn draw_trail(painter: &Painter, plot: &Plot, points: &[TrailPoint], to_go_nm: f64, color: Color32) {
    let mut opacity = 0.72;
    for point in points {
        // not under the cross, nor farther than the picture
        if point.to_go_nm - to_go_nm < 6.0 / plot.side.width() as f64 * plot.range_nm || point.to_go_nm > plot.range_nm {
            continue;
        }
        let color = color.gamma_multiply(opacity);
        opacity = (opacity - 0.08_f32).max(0.16);
        painter.circle_filled(plot.deviation(point.to_go_nm, point.right_ft), 2.0, color);
        if let Some(altitude_ft) = point.altitude_ft {
            let place = plot.height(point.to_go_nm, altitude_ft);
            if place.y > plot.side.top() {
                painter.circle_filled(place, 2.0, color);
            }
        }
    }
}

pub fn cross(painter: &Painter, at: Pos2, color: Color32) {
    let stroke = Stroke::new(2.2_f32, color);
    painter.line_segment([at - vec2(8.0, 0.0), at + vec2(8.0, 0.0)], stroke);
    painter.line_segment([at - vec2(0.0, 8.0), at + vec2(0.0, 8.0)], stroke);
}

/// Lines above an aircraft, the lowest first: text, colour, whether it is a name. They go up when another one has the place.
pub fn label(painter: &Painter, aircraft: Pos2, lines: &[(&str, Color32, bool)], taken: &mut Vec<Rect>) {
    let galleys: Vec<_> = lines.iter().map(|&(words, color, is_name)| (painter.layout_no_wrap(words.to_string(), if is_name { theme::semibold(14.0) } else { text(14.0) }, color), color)).collect();
    let width = galleys.iter().map(|(galley, _)| galley.size().x).fold(0.0, f32::max);
    let height = 18.0 * lines.len() as f32;
    let lift = if lines.len() > 1 { 20.0 } else { 16.0 };
    let left = (aircraft.x + 4.0).min(painter.clip_rect().right() - 8.0 - width);
    let mut rect = Rect::from_min_size(pos2(left, aircraft.y - lift - height), Vec2::new(width, height));
    while let Some(other) = taken.iter().find(|other| other.intersects(rect)) {
        rect = rect.translate(vec2(0.0, other.top() - 1.0 - rect.bottom()));
    }
    taken.push(rect);
    let mut middle = rect.bottom() - 9.0;
    for (galley, color) in galleys {
        painter.galley(pos2(left, middle - galley.size().y / 2.0), galley, color);
        middle -= 18.0;
    }
}

/// Mode C comes by hundreds of feet and the tracker smooths it: more than tens would be a lie.
pub fn rounded_feet(feet: f64) -> String {
    i18n::group_digits((feet.abs() / 10.0).round() as i64 * 10)
}

fn glide_words(high_ft: f64, amount: Amount, color: Color32) -> (String, Color32) {
    let color = if amount == Amount::BeyondLimit { CAUTION } else { color };
    let words = match amount {
        Amount::None => tr!("On glide path").to_string(),
        _ if high_ft > 0.0 => tr!("{distance} ft high", distance = rounded_feet(high_ft)),
        _ => tr!("{distance} ft low", distance = rounded_feet(high_ft)),
    };
    (words, color)
}

fn course_words(right_ft: f64, amount: Amount, color: Color32) -> (String, Color32) {
    let color = if amount == Amount::BeyondLimit { CAUTION } else { color };
    let words = match amount {
        Amount::None => tr!("On course").to_string(),
        _ if right_ft > 0.0 => tr!("{distance} ft right", distance = rounded_feet(right_ft)),
        _ => tr!("{distance} ft left", distance = rounded_feet(right_ft)),
    };
    (words, color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::chart::{Airfield, Runway};

    #[test]
    fn the_picture_is_that_of_the_mock_up() {
        let runway = Runway { name: "07".into(), true_heading_deg: 69.0, length_ft: 7870.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
        let airfield = Airfield { name: "Kobuleti".into(), code: "KBL".into(), position: [0.0, 0.0], elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Default::default() };
        let plot = Plot::new(Rect::from_min_size(Pos2::ZERO, vec2(1220.0, 642.0)), &Path::new(&airfield, 0.0), 10.0);
        let is_near = |place: Pos2, x: f32, y: f32| (place - pos2(x, y)).length() < 2.0;
        assert!(is_near(plot.height(0.0, 45.0), 1150.0, 327.8) && is_near(plot.height(10.0, 3229.0), 80.0, 98.0), "{:?}", plot.height(10.0, 3229.0));
        assert!(is_near(plot.deviation(0.0, 0.0), 1150.0, 490.0) && is_near(plot.deviation(4.2, 180.0), 700.6, 498.1), "{:?}", plot.deviation(4.2, 180.0));
        assert_eq!(plot.height_step_ft(), 1000.0);
    }
}
