//! The chance to be seen: of an echo of a chosen size, at one altitude, at each turn of the chosen radar. Worked out off the interface's
//! thread, from what a controller knows: their radars and the map of the terrain.

use super::outline::{HALF, outline};
use super::{color, is_working, radars};
use crate::app::App;
use crate::charts::{self, Axes};
use crate::latest::Sketch;
use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::geometry::{self, METRES_PER_FOOT, distance_m};
use picture::{Flat, RadarStatus};
use radar::inspection::{self, Above, ChanceMap, Cut, Frame, Surroundings, UsualEcho};
use scope::{PolarImage, PolarLayer, PolarLook};
use std::sync::{Arc, Mutex};
use ui::theme;

/// An airborne radar moves: its pictures are made again only when this far from where it was.
const MOVED_M: f64 = 2000.0;
/// The cut goes a little beyond the point.
const BEYOND: f64 = 1.12;
/// How far the mouse goes before the place under it is looked at again.
const GAP_STEP_M: f64 = 200.0;
const CUT_COLUMNS: usize = 560;
const CUT_ROWS: usize = 200;
/// How much a certain echo colours the map, and the cut.
const MAP_STRENGTH: f32 = 0.26;
const CUT_STRENGTH: f32 = 0.45;

/// A radar and where its antenna is, as far as a picture depends on it.
#[derive(Clone, PartialEq, Debug)]
struct Place {
    radar: String,
    /// In steps of `MOVED_M`.
    square: [i64; 2],
}

impl Place {
    fn of(radar: &RadarStatus) -> Place {
        Place { radar: radar.name.clone(), square: radar.position.map(|metres| (metres / MOVED_M).round() as i64) }
    }
}

#[derive(Clone, PartialEq, Debug)]
struct MapKey {
    place: Place,
    altitude_ft: f64,
    echo: UsualEcho,
}

struct Map {
    image: PolarImage,
    /// Of what is seen one turn in two, for the line around it.
    outline: PolarImage,
    centre: Flat,
    chance: ChanceMap,
}

#[derive(Clone, PartialEq, Debug)]
struct CutKey {
    place: Place,
    point: Flat,
    ceiling_ft: f64,
    echo: UsualEcho,
    color: Color32,
}

struct CutPicture {
    cut: Cut,
    texture: TextureHandle,
    /// From which altitude one is seen one turn in two, column by column.
    half_from_m: Vec<Option<f64>>,
}

#[derive(Clone, PartialEq, Debug)]
struct PointKey {
    point: Flat,
    altitude_ft: f64,
    echo: UsualEcho,
    places: Vec<Place>,
}

/// What a radar sees above the chosen point; none out of its reach.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seen {
    pub radar: usize,
    pub above: Option<Above>,
    /// Between two lobes of the wave only, where it sees the echo lower and not at the chosen altitude.
    pub again_from_m: Option<f64>,
}

#[derive(Clone, PartialEq, Debug)]
struct GapKey {
    map: MapKey,
    /// In steps of `GAP_STEP_M`.
    square: [i64; 2],
}

type LastSurroundings = Arc<Mutex<Option<(Place, Arc<Surroundings>)>>>;

#[derive(Default)]
pub struct State {
    pub echo: UsualEcho,
    map: Sketch<MapKey, Map>,
    cut: Sketch<CutKey, CutPicture>,
    /// Kept while the altitude is dragged: the map alone is then worked out again.
    around: LastSurroundings,
    seen: Sketch<PointKey, Vec<Seen>>,
    /// Whether the place under the mouse is between two lobes.
    gap: Sketch<GapKey, bool>,
}

impl State {
    /// Without any picture yet.
    pub fn for_echo(echo: UsualEcho) -> State {
        State { echo, ..State::default() }
    }

    pub fn is_late(&self) -> bool {
        self.map.is_late() || self.cut.is_late() || self.seen.is_late() || self.gap.is_late()
    }
}

pub fn echo_text(echo: UsualEcho) -> &'static str {
    match echo {
        UsualEcho::FighterAhead => tr!("a fighter seen from the front"),
        UsualEcho::FighterAside => tr!("a fighter seen from the side"),
        UsualEcho::Transport => tr!("a transport"),
        UsualEcho::Helicopter => tr!("a helicopter"),
        UsualEcho::Drone => tr!("a drone"),
    }
}

/// "3 m²".
pub fn size_text(echo: UsualEcho) -> String {
    let square_metres = inspection::echo_m2(echo);
    tr!("{size} m²", size = i18n::format_decimal(square_metres, if square_metres < 1.0 { 1 } else { 0 }))
}

/// "64 %".
pub fn percent(chance: f64) -> String {
    tr!("{chance} %", chance = (chance * 100.0).round())
}

/// On the ground of the scope: what the chosen radar sees, then the line around it.
pub fn layers(app: &mut App, ctx: &egui::Context) -> Vec<PolarLayer> {
    let Some((_, map)) = chosen_map(app, ctx) else { return Vec::new() };
    let fill = color(app.coverage.chosen_radar).gamma_multiply(MAP_STRENGTH);
    let layer = |image: &PolarImage, look: PolarLook| PolarLayer { image: image.clone(), centre: map.centre, range_m: map.chance.range_m, look };
    vec![
        // its line, all around the thin gaps too, has the tint of what is under it: it is not seen
        layer(&map.image, PolarLook::Chance { fill, line: fill.gamma_multiply(0.5) }),
        layer(&map.outline, PolarLook::Chance { fill: Color32::TRANSPARENT, line: bright(app.coverage.chosen_radar) }),
    ]
}

/// The last one that is ready: the slider never waits.
fn chosen_map(app: &mut App, ctx: &egui::Context) -> Option<(MapKey, Arc<Map>)> {
    let radar = radars(app).get(app.coverage.chosen_radar).filter(|radar| is_working(radar))?.clone();
    let world = app.session.as_ref()?.player.world.clone();
    let state = &mut app.coverage;
    let key = MapKey { place: Place::of(&radar), altitude_ft: state.altitude_ft, echo: state.chance.echo };
    let (altitude_m, echo_m2) = (state.altitude_ft * METRES_PER_FOOT, inspection::echo_m2(state.chance.echo));
    let (last, wanted) = (state.chance.around.clone(), key.place.clone());
    let chosen = state.chosen_radar;
    let (made_for, map) = state.chance.map.follow(ctx, key, || {
        move || {
            let mut last = last.lock().expect("working out a coverage does not panic");
            let around = match &*last {
                Some((place, around)) if *place == wanted => around.clone(),
                _ => Arc::new(Surroundings::new(&world.terrain, &radar)),
            };
            *last = Some((wanted, around.clone()));
            let chance = inspection::chance_map(&world.terrain, &around, altitude_m, echo_m2);
            let image = |values: &[u8]| PolarImage::new(chance.cells, chance.bearings, values, values);
            let (tint, line) = (image(&chance.chance), image(&outline(&chance)));
            Map { image: tint, outline: line, centre: around.from, chance }
        }
    })?;
    // another radar was chosen, and its map is not ready
    (made_for.place.radar == radars(app)[chosen].name).then_some((made_for, map))
}

/// The wave cancels itself there: the chosen radar sees the echo lower and higher, not at the chosen altitude.
pub fn is_between_lobes(app: &mut App, ctx: &egui::Context, place: Flat) -> bool {
    let Some((map_key, map)) = chosen_map(app, ctx) else { return false };
    let chances = &map.chance;
    let cell = (distance_m(map.centre, place) / chances.range_m * chances.cells as f64) as usize;
    let bearing = (geometry::bearing_deg(map.centre, place).rem_euclid(360.0) / 360.0 * chances.bearings as f64) as usize % chances.bearings;
    if cell >= chances.cells || chances.chance[bearing * chances.cells + cell] >= HALF {
        return false;
    }
    let Some(radar) = radars(app).get(app.coverage.chosen_radar).cloned() else { return false };
    let Some(world) = app.session.as_ref().map(|session| session.player.world.clone()) else { return false };
    let (altitude_m, echo_m2) = (map_key.altitude_ft * METRES_PER_FOOT, inspection::echo_m2(map_key.echo));
    let key = GapKey { map: map_key, square: place.map(|metres| (metres / GAP_STEP_M).round() as i64) };
    let answer = app.coverage.chance.gap.follow(ctx, key.clone(), || {
        move || {
            let above_at = |altitude_m: f64| inspection::above(&world.terrain, &radar, place, altitude_m, echo_m2);
            above_at(altitude_m).and_then(|here| again_from_m(here, altitude_m, above_at)).is_some()
        }
    });
    answer.is_some_and(|(made_for, is_between)| made_for == key && *is_between)
}

/// The next altitude where an echo that is seen lower, and not at `altitude_m`, is seen again; none when it is not between two lobes.
fn again_from_m(here: Above, altitude_m: f64, above_at: impl Fn(f64) -> Option<Above>) -> Option<f64> {
    if here.chance >= 0.5 || here.half_from_m.is_none_or(|from_m| from_m >= altitude_m) {
        return None;
    }
    // the lobes of a short wave are close to one another, those of a long one thousands of feet high
    let near_ft = (1..=50).map(|step| f64::from(step) * 100.0);
    let far_ft = (11..=60).map(|step| f64::from(step) * 500.0);
    near_ft.chain(far_ft).map(|more_ft| altitude_m + more_ft * METRES_PER_FOOT).find(|&higher_m| above_at(higher_m).is_some_and(|above| above.chance >= 0.5))
}

/// Of the line where one is seen one turn in two.
fn bright(radar: usize) -> Color32 {
    color(radar).lerp_to_gamma(Color32::WHITE, 0.65)
}

/// Above the chosen point, those that see it the lowest first; those of a moment ago while the altitude is dragged.
pub fn seen_at_point(app: &mut App, ctx: &egui::Context) -> Arc<Vec<Seen>> {
    let (Some(session), Some(point)) = (&app.session, app.coverage.point) else { return Arc::default() };
    let all = &session.picture().radars;
    let state = &mut app.coverage;
    let key = PointKey { point, altitude_ft: state.altitude_ft, echo: state.chance.echo, places: all.iter().filter(|radar| is_working(radar)).map(Place::of).collect() };
    let (altitude_m, echo_m2) = (state.altitude_ft * METRES_PER_FOOT, inspection::echo_m2(state.chance.echo));
    let made = state.chance.seen.follow(ctx, key, || {
        let (world, all) = (session.player.world.clone(), all.clone());
        move || {
            let of_radar = |(radar, status): (usize, &RadarStatus)| {
                let above_at = |altitude_m: f64| inspection::above(&world.terrain, status, point, altitude_m, echo_m2);
                let above = above_at(altitude_m);
                Seen { radar, above, again_from_m: above.and_then(|here| again_from_m(here, altitude_m, above_at)) }
            };
            let mut seen: Vec<Seen> = all.iter().enumerate().filter(|(_, radar)| is_working(radar)).map(of_radar).collect();
            let lowest_m = |seen: &Seen| seen.above.map_or(f64::INFINITY, |above| above.half_from_m.unwrap_or(f64::MAX));
            seen.sort_by(|a, b| lowest_m(a).total_cmp(&lowest_m(b)));
            seen
        }
    });
    made.map(|(_, seen)| seen).unwrap_or_default()
}

/// "seen at every turn at 3,000 ft".
pub fn chance_text(chance: f64, height: &str) -> String {
    match (chance * 100.0).round() as u32 {
        0 => tr!("never seen at {height}", height = height),
        99.. => tr!("seen at every turn at {height}", height = height),
        percent => tr!("seen {percent} % of the turns at {height}", percent = percent, height = height),
    }
}

/// The cut from the radar to the point and a little farther.
pub fn show_cut(app: &mut App, ui: &mut Ui) {
    let Some(point) = app.coverage.point else { return charts::message(ui, ui.available_rect_before_wrap(), tr!("Click the map to choose a point")) };
    let Some(radar) = radars(app).get(app.coverage.chosen_radar).cloned() else { return };
    if !is_working(&radar) {
        return ui::panels::message(ui, tr!("This radar is lost"));
    }
    let above = seen_at_point(app, ui.ctx()).iter().find(|seen| seen.radar == app.coverage.chosen_radar).and_then(|seen| seen.above);
    let Some(world) = app.session.as_ref().map(|session| session.player.world.clone()) else { return };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ui.available_height().max(150.0)), Sense::hover());
    let state = &mut app.coverage;
    let (altitude_ft, echo) = (state.altitude_ft, state.chance.echo);
    // the altitude that is shown, and the one from which it is seen, are both on the picture
    let highest_ft = altitude_ft.max(above.and_then(|above| above.half_from_m).unwrap_or(0.0) / METRES_PER_FOOT);
    let ceiling_ft = [3500.0, 7000.0, 12_000.0, 20_000.0, 35_000.0].into_iter().find(|&ceiling_ft| highest_ft * 1.25 < ceiling_ft).unwrap_or(50_000.0);
    let color = color(state.chosen_radar);
    let key = CutKey { place: Place::of(&radar), point, ceiling_ft, echo, color };
    let ctx = ui.ctx().clone();
    let to_point_m = distance_m(radar.position, point).max(1.0);
    let made = state.chance.cut.follow(&ctx.clone(), key, || {
        let radar = radar.clone();
        move || {
            let frame = Frame { range_m: to_point_m * BEYOND, ceiling_m: ceiling_ft * METRES_PER_FOOT, columns: CUT_COLUMNS, rows: CUT_ROWS };
            let cut = inspection::chance_cut(&world.terrain, &radar, geometry::bearing_deg(radar.position, point), frame, inspection::echo_m2(echo));
            let ramp = [(0.0, charts::PLOT_GROUND), (1.0, charts::PLOT_GROUND.lerp_to_gamma(color, CUT_STRENGTH))];
            let texture = ctx.load_texture("chance", charts::picture_of(&cut, &ramp, |chance| chance), TextureOptions::LINEAR);
            CutPicture { half_from_m: half_line(&cut), cut, texture }
        }
    });
    let plot = Rect::from_min_max(rect.min + vec2(60.0, 8.0), rect.max - vec2(30.0, 26.0));
    let Some((_, picture)) = made.filter(|(made_for, _)| made_for.place.radar == radar.name) else { return };
    let axes = Axes { plot, range_m: picture.cut.range_m, ceiling_m: picture.cut.ceiling_m };
    ui.painter().rect_filled(plot, 0.0, charts::PLOT_GROUND);
    ui.painter().add(Shape::image(picture.texture.id(), plot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE));
    let columns = picture.half_from_m.len() as f64;
    let places: Vec<Option<Pos2>> = picture.half_from_m.iter().enumerate().map(|(column, from_m)| Some(pos2(axes.x((column as f64 + 0.5) / columns * axes.range_m), axes.y((*from_m)?)))).collect();
    let line = bright(app.coverage.chosen_radar);
    for part in places.split(Option::is_none).filter(|part| part.len() > 8) {
        ui.painter().line(part.iter().copied().flatten().collect(), Stroke::new(1.3_f32, line));
    }
    axes.draw_ground(ui, &picture.cut.ground_m);
    axes.draw_scales(ui, Color32::from_white_alpha(18));

    let height = crate::widgets::feet(altitude_ft);
    let (x, y) = (axes.x(to_point_m), axes.y(altitude_ft * METRES_PER_FOOT));
    ui.painter().extend(Shape::dashed_line(&[pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0_f32, Color32::from_white_alpha(140)), 4.0, 4.0));
    let caution = app.theme.caution;
    ui.painter().vline(x, plot.y_range(), Stroke::new(1.0_f32, caution));
    ui.painter().circle(pos2(x, y), 4.5, caution, Stroke::new(2.0_f32, theme::PANEL));
    const WORDS: Color32 = Color32::from_rgb(0xdf, 0xe6, 0xea);
    charts::text(ui, pos2(plot.left() + 10.0, y - 10.0), Align2::LEFT_CENTER, &height, 12.0, WORDS);
    let is_near_the_end = x + 100.0 > plot.right();
    let (align, shift) = if is_near_the_end { (Align2::RIGHT_CENTER, -9.0) } else { (Align2::LEFT_CENTER, 9.0) };
    charts::text(ui, pos2(x + shift, plot.top() + 14.0), align, tr!("Chosen point"), 12.0, caution);
    let ground_m = f64::from(picture.cut.ground_m[((1.0 / BEYOND * columns) as usize).min(picture.cut.ground_m.len() - 1)]);
    let says = match above {
        _ if altitude_ft * METRES_PER_FOOT < ground_m => tr!("under the ground").to_string(),
        None => tr!("out of range").to_string(),
        Some(above) if above.chance < 0.005 => tr!("not seen").to_string(),
        Some(above) => percent(above.chance),
    };
    charts::text(ui, pos2(x - 10.0, y + 13.0), Align2::RIGHT_CENTER, &says, 12.0, WORDS);
    if response.hover_pos().is_some_and(|pointer| plot.contains(pointer) && is_gap(&picture.cut, axes.at(pointer))) {
        response.on_hover_text_at_pointer(tr!("The wave bounced off the ground cancels it here"));
    }
}

/// Not seen there, but lower and higher.
fn is_gap(cut: &Cut, (distance_m, altitude_m): (f64, f64)) -> bool {
    let column = ((distance_m / cut.range_m * cut.columns as f64) as usize).min(cut.columns - 1);
    let row = ((altitude_m / cut.ceiling_m * cut.rows as f64) as usize).min(cut.rows - 1);
    let is_seen = |row: usize| cut.values[row * cut.columns + column] >= 0.5;
    !is_seen(row) && (0..row).any(is_seen) && (row..cut.rows).any(is_seen)
}

/// The altitude from which it is seen one turn in two, in each column, without the pieces that only skim the ground: scattered dashes
/// say nothing.
fn half_line(cut: &Cut) -> Vec<Option<f64>> {
    const LEAST_ROWS: f64 = 8.0;
    let least_m = LEAST_ROWS * cut.ceiling_m / cut.rows as f64;
    let mut line = lowest_seen(cut);
    let mut column = 0;
    for part in line.chunk_by_mut(|a, b| a.is_some() == b.is_some()) {
        let ground_m = &cut.ground_m[column..];
        column += part.len();
        if !part.iter().zip(ground_m).any(|(from_m, ground_m)| from_m.is_some_and(|from_m| from_m - f64::from(*ground_m) > least_m)) {
            part.fill(None);
        }
    }
    line
}

/// The lowest row that is seen one turn in two, in each column; none where it is seen from the ground up.
fn lowest_seen(cut: &Cut) -> Vec<Option<f64>> {
    let row_m = cut.ceiling_m / cut.rows as f64;
    let of_column = |column: usize| {
        let chance = |row: usize| f64::from(cut.values[row * cut.columns + column]);
        let row = (0..cut.rows).find(|&row| chance(row) >= 0.5)?;
        if row as f64 * row_m < f64::from(cut.ground_m[column]) + 3.0 * row_m {
            return None;
        }
        // between the last row under and the first one above
        let part = if row == 0 { 1.0 } else { (0.5 - chance(row - 1)) / (chance(row) - chance(row - 1)) };
        Some(((row as f64 - 0.5 + part) * row_m).max(0.0))
    };
    (0..cut.columns).map(of_column).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_one_turn_in_two_is_between_two_rows() {
        let of_row = |row: usize| [[0.0, 0.0], [0.2, 0.0], [0.8, 0.1], [1.0, 0.2]][row.saturating_sub(4).min(3)];
        let cut = Cut { columns: 2, rows: 8, range_m: 100.0, ceiling_m: 800.0, values: (0..8).flat_map(of_row).collect(), ground_m: vec![0.0; 2] };
        // the middles of the sixth and seventh rows are at 550 and 650 m
        let line = lowest_seen(&cut);
        assert!((line[0].unwrap() - 600.0).abs() < 1e-3 && line[1].is_none(), "{line:?}");
        // over a hill that hides nothing, there is no line
        assert_eq!(lowest_seen(&Cut { ground_m: vec![450.0; 2], ..cut }), [None, None]);
    }

    #[test]
    fn a_line_that_skims_the_ground_is_not_drawn() {
        // two columns seen from the fifth row on, one from the ground, two from the fifteenth
        let from_row: [usize; 5] = [5, 5, 0, 15, 15];
        let values = (0..20).flat_map(|row| from_row.map(|from| if row >= from { 1.0 } else { 0.0 })).collect();
        let cut = Cut { columns: 5, rows: 20, range_m: 100.0, ceiling_m: 2000.0, values, ground_m: vec![0.0; 5] };
        let is_drawn: Vec<bool> = half_line(&cut).iter().map(Option::is_some).collect();
        assert_eq!(is_drawn, [false, false, false, true, true]);
    }

    #[test]
    fn a_gap_is_between_two_heights_that_are_seen() {
        let values = vec![0.0, 1.0, 0.1, 1.0, 0.0];
        let cut = Cut { columns: 1, rows: 5, range_m: 100.0, ceiling_m: 500.0, values, ground_m: vec![0.0] };
        assert_eq!([50.0, 150.0, 250.0, 350.0, 450.0].map(|altitude_m| is_gap(&cut, (50.0, altitude_m))), [false, false, true, false, false]);
    }

    #[test]
    fn between_two_lobes_it_says_from_where_one_is_seen_again() {
        let above_at = |altitude_m: f64| {
            let is_seen = altitude_m >= 300.0 && !(900.0..1100.0).contains(&altitude_m);
            Some(Above { half_from_m: Some(300.0), chance: if is_seen { 0.9 } else { 0.1 } })
        };
        let again = |altitude_m: f64| again_from_m(above_at(altitude_m).unwrap(), altitude_m, above_at);
        assert!((1100.0..1131.0).contains(&again(1000.0).unwrap()));
        // seen here, then under the first lobe
        assert_eq!([again(500.0), again(200.0)], [None, None]);
        // over the last one
        assert_eq!(again_from_m(above_at(1000.0).unwrap(), 1000.0, |_| None), None);
    }

    #[test]
    fn chances_are_said_in_words() {
        assert_eq!([0.001, 0.64, 0.999].map(|chance| chance_text(chance, "3,000 ft")), ["never seen at 3,000 ft", "seen 64 % of the turns at 3,000 ft", "seen at every turn at 3,000 ft"]);
        assert_eq!((size_text(UsualEcho::Drone), size_text(UsualEcho::FighterAhead)), ("0.5 m²".to_string(), "4 m²".to_string()));
    }
}
