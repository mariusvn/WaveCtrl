//! The overhead pattern of the flight that is talked to: above, its altitude along what it still has to fly; below, the pattern from above.

use super::radar::{self, AXIS_TEXT, CAUTION, FOLLOWED, GRID, GROUND, LIMIT, OTHER, PATH, RUNWAY, STRONG_GRID, TITLE, text};
use super::talkdown::{Inbound, Path};
use crate::app::App;
use egui::{Align2, Color32, Painter, Pos2, Rect, Response, Shape as Drawn, Stroke, Ui, pos2, vec2};
use i18n::tr;
use picture::BreakSide;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM};
use picture::pattern::{Leg, Shape};

/// Shown before the initial point.
const BEFORE_INITIAL_NM: f64 = 1.5;
/// Deviations that are drawn as limits: from the pattern's altitude, from the axis and from the downwind.
const ALTITUDE_LIMIT_FT: f64 = 200.0;
const AXIS_LIMIT_NM: f64 = 0.3;
const DOWNWIND_LIMIT_NM: f64 = 0.4;
/// Closer than this the altitude is right.
const GOOD_ALTITUDE_FT: f64 = 100.0;

struct Plot<'a> {
    shape: Shape<'a>,
    side: Rect,
    above: Rect,
    /// Width of `side`, in miles to fly.
    range_nm: f64,
    highest_ft: f64,
    lowest_ft: f64,
    points_per_nm: f32,
    /// The touchdown point, in `above`.
    touchdown: Pos2,
}

impl<'a> Plot<'a> {
    fn new(rect: Rect, shape: Shape<'a>) -> Plot<'a> {
        let (left, right) = (rect.left() + 80.0, (rect.right() - 70.0).max(rect.left() + 180.0));
        let (top, bottom) = (rect.top() + 30.0, (rect.bottom() - 30.0).max(rect.top() + 160.0));
        let heights = bottom - top - 36.0;
        let side = Rect::from_min_max(pos2(left, top), pos2(right, top + heights * 0.42));
        let above = Rect::from_min_max(pos2(left, side.bottom() + 36.0), pos2(right, bottom));
        // the runway's end and the turn beyond it on the right, and the same scale in both directions
        let past_nm = shape.runway_end_nm() + 1.4;
        let length_nm = past_nm - shape.initial_nm() + BEFORE_INITIAL_NM;
        let points_per_nm = (above.width() / length_nm as f32).min(above.height() / (shape.width_nm + 1.0) as f32);
        // in the middle: half the pattern on each side
        let half_width = (shape.width_nm / 2.0) as f32 * points_per_nm;
        let axis = above.center().y + if shape.side == BreakSide::Left { half_width } else { -half_width };
        let elevation_ft = shape.airfield.elevation_ft;
        Plot {
            side,
            above,
            range_nm: shape.starts_nm()[0] + BEFORE_INITIAL_NM,
            highest_ft: elevation_ft + shape.airfield.pattern.height_ft * 1.5,
            lowest_ft: elevation_ft,
            points_per_nm,
            touchdown: pos2(right - past_nm as f32 * points_per_nm, axis),
            shape,
        }
    }

    fn height(&self, to_fly_nm: f64, altitude_ft: f64) -> Pos2 {
        let x = self.side.right() - (to_fly_nm / self.range_nm) as f32 * self.side.width();
        pos2(x, self.side.bottom() - ((altitude_ft - self.lowest_ft) / (self.highest_ft - self.lowest_ft)) as f32 * self.side.height())
    }

    /// `past_nm` and `aside_nm` as `Shape::seen` counts them. The runway's heading is on the right, so a left pattern is above it.
    fn place(&self, past_nm: f64, aside_nm: f64) -> Pos2 {
        let up_nm = if self.shape.side == BreakSide::Left { aside_nm } else { -aside_nm };
        self.touchdown + vec2(past_nm as f32, -up_nm as f32) * self.points_per_nm
    }

    /// Of an aircraft seen from the final.
    fn place_of(&self, to_go_nm: f64, right_ft: f64) -> Pos2 {
        self.touchdown + vec2(-to_go_nm as f32, (right_ft * METRES_PER_FOOT / METRES_PER_NM) as f32) * self.points_per_nm
    }
}

pub fn show(app: &mut App, ui: &mut Ui, response: &Response) {
    let painter = ui.painter_at(response.rect);
    painter.rect_filled(response.rect, 0.0, GROUND);
    let Some(path) = app.approach.path(app) else { return };
    let Some(place) = app.approach.followed().and_then(|inbound| inbound.place) else { return };
    let plot = Plot::new(response.rect, Shape::new(path.airfield, place.side));
    draw_altitudes(&painter, response.rect, &plot);
    draw_pattern(&painter, &plot, &path);
    let clicked = draw_flights(app, ui, &painter, &plot, response);
    if let Some(index) = clicked {
        let subject = app.approach.sequence[index].subject.clone();
        super::select(app, subject);
    }
}

fn dashed(painter: &Painter, ends: &[Pos2]) {
    painter.extend(Drawn::dashed_line(ends, Stroke::new(1.0_f32, LIMIT), 5.0, 5.0));
}

fn draw_altitudes(painter: &Painter, rect: Rect, plot: &Plot) {
    let shape = &plot.shape;
    let (elevation_ft, pattern_ft) = (shape.airfield.elevation_ft, shape.altitude_ft());
    let mut altitude_ft = (elevation_ft / 500.0).ceil() * 500.0;
    while altitude_ft < plot.highest_ft {
        let y = plot.height(0.0, altitude_ft).y.round() + 0.5;
        painter.hline(plot.side.x_range(), y, Stroke::new(1.0_f32, GRID));
        painter.text(pos2(plot.side.left() - 10.0, y), Align2::RIGHT_CENTER, i18n::group_digits(altitude_ft as i64), text(12.0), AXIS_TEXT);
        altitude_ft += 500.0;
    }
    // a line where each leg begins, its name over it, and the miles left to fly there
    let starts_nm = shape.starts_nm();
    let legs = [Leg::Initial, Leg::Break, Leg::Downwind, Leg::Base, Leg::Final];
    for (index, (leg, start_nm)) in legs.into_iter().zip(starts_nm).enumerate() {
        let from = plot.height(start_nm, elevation_ft);
        let end_nm = starts_nm.get(index + 1).copied().unwrap_or(0.0);
        let to = plot.height(end_nm, elevation_ft);
        painter.vline(from.x.round() + 0.5, plot.side.y_range(), Stroke::new(1.0_f32, STRONG_GRID));
        let name = if leg == Leg::Final { tr!("Final") } else { super::leg_text(leg) };
        painter.text(pos2((from.x + to.x) / 2.0, plot.side.top() + 9.0), Align2::CENTER_CENTER, name, text(12.0), AXIS_TEXT);
        painter.text(pos2(from.x, plot.side.bottom() + 14.0), Align2::CENTER_CENTER, i18n::format_decimal(start_nm, 1), text(12.0), AXIS_TEXT);
    }
    let touchdown = plot.height(0.0, elevation_ft);
    painter.vline(touchdown.x.round() + 0.5, plot.side.y_range(), Stroke::new(1.0_f32, STRONG_GRID));
    painter.text(pos2(touchdown.x, plot.side.bottom() + 14.0), Align2::CENTER_CENTER, tr!("TD"), text(12.0), AXIS_TEXT);

    let base_nm = starts_nm[3];
    for limit_ft in [-ALTITUDE_LIMIT_FT, ALTITUDE_LIMIT_FT] {
        dashed(painter, &[plot.height(plot.range_nm, pattern_ft + limit_ft), plot.height(base_nm, pattern_ft + limit_ft), touchdown]);
    }
    let stroke = Stroke::new(1.6_f32, PATH);
    painter.line_segment([plot.height(plot.range_nm, pattern_ft), plot.height(base_nm, pattern_ft)], stroke);
    painter.line_segment([plot.height(base_nm, pattern_ft), touchdown], stroke);
    let title = tr!("Overhead at {altitude} ft, height in feet", altitude = i18n::group_digits(pattern_ft.round() as i64));
    painter.text(pos2(plot.side.left(), rect.top() + 15.0), Align2::LEFT_CENTER, title, text(13.0), TITLE);
    painter.text(pos2(plot.above.right(), plot.above.bottom() + 15.0), Align2::RIGHT_CENTER, tr!("distance still to fly in NM"), text(12.0), AXIS_TEXT);
}

fn draw_pattern(painter: &Painter, plot: &Plot, path: &Path) {
    let shape = &plot.shape;
    let (initial_nm, break_nm, width_nm) = (shape.initial_nm(), shape.break_nm(), shape.width_nm);
    for aside_nm in [-AXIS_LIMIT_NM, AXIS_LIMIT_NM] {
        dashed(painter, &[plot.place(initial_nm, aside_nm), plot.place(break_nm, aside_nm)]);
    }
    for aside_nm in [width_nm - DOWNWIND_LIMIT_NM, width_nm + DOWNWIND_LIMIT_NM] {
        dashed(painter, &[plot.place(break_nm, aside_nm), plot.place(-1.0, aside_nm)]);
    }
    let stroke = Stroke::new(1.6_f32, PATH);
    let oval = shape.oval().into_iter().map(|position| {
        let [past_nm, aside_nm] = shape.seen(position);
        plot.place(past_nm, aside_nm)
    });
    let way: Vec<Pos2> = std::iter::once(plot.place(initial_nm - BEFORE_INITIAL_NM, 0.0)).chain(oval).collect();
    painter.add(Drawn::line(way, stroke));
    let threshold = plot.place(shape.runway_end_nm() - shape.airfield.runway.length_ft * METRES_PER_FOOT / METRES_PER_NM, 0.0);
    painter.line_segment([threshold, plot.place(shape.runway_end_nm(), 0.0)], Stroke::new(5.0_f32, RUNWAY));
    let tick = |past_nm: f64, half_nm: f64, name: &str| {
        painter.line_segment([plot.place(past_nm, -half_nm), plot.place(past_nm, half_nm)], Stroke::new(1.6_f32, TITLE));
        // on the side where nobody flies
        painter.text(plot.place(past_nm, -half_nm - 0.12), Align2::CENTER_CENTER, name, text(12.0), AXIS_TEXT);
    };
    tick(initial_nm, 0.2, tr!("Initial"));
    tick(break_nm, 0.12, tr!("Break"));
    painter.text(plot.place((break_nm - 1.0) / 2.0, width_nm + 0.12), Align2::CENTER_CENTER, tr!("Downwind"), text(12.0), AXIS_TEXT);
    painter.text(plot.place(-1.1 - width_nm / 2.0, width_nm / 2.0), if shape.side == BreakSide::Left { Align2::RIGHT_BOTTOM } else { Align2::RIGHT_TOP }, tr!("Base"), text(12.0), AXIS_TEXT);
    let course = format!("{:03}", super::talkdown::whole_heading(path.course_deg()));
    let title = if shape.side == BreakSide::Left { tr!("Course {course}°, break left", course = course) } else { tr!("Course {course}°, break right", course = course) };
    painter.text(pos2(plot.above.left(), plot.above.bottom() + 15.0), Align2::LEFT_CENTER, title, text(13.0), TITLE);
}

/// Returns the index of the flight that was clicked.
fn draw_flights(app: &App, ui: &Ui, painter: &Painter, plot: &Plot, response: &Response) -> Option<usize> {
    let state = &app.approach;
    let pointer = response.hover_pos();
    let mut nearest: Option<(f32, usize)> = None;
    let mut taken: Vec<Rect> = Vec::new();
    let followed = state.followed;
    let others = (0..state.sequence.len()).filter(|&index| Some(index) != followed);
    for index in followed.into_iter().chain(others) {
        let inbound = &state.sequence[index];
        let name = super::name_text(inbound);
        let color = if followed == Some(index) { FOLLOWED } else { OTHER };
        let trail = state.trails.iter().find(|trail| trail.subject == inbound.subject).map(|trail| trail.points.as_slice()).unwrap_or_default();
        let mut opacity = 0.72_f32;
        for point in trail {
            let color = color.gamma_multiply(opacity);
            opacity = (opacity - 0.08).max(0.16);
            let place = plot.place_of(point.to_go_nm, point.right_ft);
            if plot.above.contains(place) {
                painter.circle_filled(place, 2.0, color);
            }
            let height = point.to_fly_nm.zip(point.altitude_ft).map(|(to_fly_nm, altitude_ft)| plot.height(to_fly_nm, altitude_ft));
            if let Some(height) = height.filter(|&height| plot.side.contains(height)) {
                painter.circle_filled(height, 2.0, color);
            }
        }
        if inbound.is_lost() {
            // the last places where it was seen, and no aircraft
            if let Some(last) = trail.first().map(|last| plot.place_of(last.to_go_nm, last.right_ft)).filter(|&last| plot.above.contains(last)) {
                radar::label(painter, last, &[(tr!("Lost"), CAUTION, false), (name.as_str(), color, true)], &mut taken);
            }
            continue;
        }
        if inbound.fix.is_none() && inbound.place.is_none() {
            continue;
        }
        let place = plot.place_of(inbound.seen.to_go_nm, inbound.seen.right_ft);
        if plot.above.expand(8.0).contains(place) {
            let words = inbound.place.map_or(tr!("On final"), |place| super::leg_text(place.leg));
            radar::label(painter, place, &[(words, color, false), (name.as_str(), color, true)], &mut taken);
            radar::cross(painter, place, color);
            radar::remember_nearest(&mut nearest, pointer, place, index);
        }
        if let Some((height, words, words_color)) = altitude_words(plot, inbound, color).filter(|(height, ..)| plot.side.expand(8.0).contains(*height)) {
            radar::label(painter, height, &[(words.as_str(), words_color, false), (name.as_str(), color, true)], &mut taken);
            radar::cross(painter, height, color);
            radar::remember_nearest(&mut nearest, pointer, height, index);
        }
    }
    let (_, index) = nearest?;
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    response.clicked().then_some(index)
}

/// Where a flight by the overhead is in the upper part, and how far from the altitude it should have there.
fn altitude_words(plot: &Plot, inbound: &Inbound, color: Color32) -> Option<(Pos2, String, Color32)> {
    let (place, altitude_ft) = inbound.place.zip(inbound.seen.altitude_ft)?;
    let high_ft = altitude_ft - plot.shape.ideal_altitude_ft(place.to_go_nm);
    let words = match high_ft {
        high_ft if high_ft.abs() <= GOOD_ALTITUDE_FT => tr!("Right altitude").to_string(),
        high_ft if high_ft > 0.0 => tr!("{distance} ft high", distance = radar::rounded_feet(high_ft)),
        high_ft => tr!("{distance} ft low", distance = radar::rounded_feet(high_ft)),
    };
    // before the initial point it may still come down
    let is_out = high_ft.abs() > ALTITUDE_LIMIT_FT && place.leg >= Leg::Initial;
    Some((plot.height(place.to_go_nm, altitude_ft), words, if is_out { CAUTION } else { color }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::chart::{Airfield, Runway};

    #[test]
    fn the_whole_pattern_is_in_the_picture_on_either_side() {
        let runway = Runway { name: "07".into(), true_heading_deg: 69.0, length_ft: 7870.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
        let airfield = Airfield { name: "Kobuleti".into(), code: "KBL".into(), position: [0.0, 0.0], elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Default::default() };
        for side in [BreakSide::Left, BreakSide::Right] {
            let plot = Plot::new(Rect::from_min_size(Pos2::ZERO, vec2(1220.0, 642.0)), Shape::new(&airfield, side));
            for position in plot.shape.oval() {
                let [past_nm, aside_nm] = plot.shape.seen(position);
                let place = plot.place(past_nm, aside_nm);
                assert!(plot.above.contains(place), "{side:?}: {place:?}");
                // the same place, seen from the final as the tracks are
                let [before_threshold_m, right_m] = airfield.along_and_right_of_final(position);
                let to_go_nm = before_threshold_m / METRES_PER_NM + Path::new(&airfield, 0.0).threshold_nm();
                assert!((plot.place_of(to_go_nm, right_m / METRES_PER_FOOT) - place).length() < 0.1);
            }
            assert!(plot.above.contains(plot.place(plot.shape.initial_nm(), 0.0)));
            assert!(plot.side.contains(plot.height(plot.shape.starts_nm()[0], plot.shape.altitude_ft())));
        }
    }
}
