//! The wave along the beam, cut open: how strong it is at each height and distance, and what stands in its way.

use super::{Aim, bearing_deg, bearing_text, contact_of, target_name, target_place, working_radar};
use crate::app::App;
use crate::charts::{self, Axes};
use crate::widgets;
use egui::{Align2, Color32, CursorIcon, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, distance_m};
use picture::{Flat, RadarStatus};
use radar::inspection::{self, Cut, Frame, Term};
use ui::theme;

/// Decibels of the darkest, of the middle and of the brightest colour: what matters is near empty space.
const SCALE_DB: [f32; 3] = [-45.0, -8.0, 5.0];
const COLUMNS: usize = 744;
const ROWS: usize = 400;
/// Darker than this behind a ridge, one is in its shadow.
const SHADOW_DB: f32 = -14.0;
/// Of the picture, that the words "In the shadow" need.
const SHADOW_COLUMNS: usize = 60;
const SHADOW_ROWS: usize = 24;

/// What a picture was made for.
#[derive(Clone, PartialEq, Debug)]
pub struct Key {
    radar: String,
    from: Flat,
    antenna_altitude_m: f64,
    /// Tenths of a degree: finer, nothing changes that one can see.
    bearing: i32,
}

pub struct Picture {
    cut: Cut,
    texture: TextureHandle,
    /// Where the largest shadow is, in distance and altitude.
    shadow: Option<(f64, f64)>,
}

pub fn note(app: &App) -> String {
    let (Some(radar), Some(bearing)) = (working_radar(app), bearing_deg(app)) else { return String::new() };
    tr!("{bearing} from {radar}, strength compared with empty space, height in feet, distance in NM", bearing = bearing_text(app, bearing), radar = radar.name)
}

fn part_of(decibels: f32) -> f32 {
    let [low, middle, high] = SCALE_DB;
    if decibels > middle { 0.5 + 0.5 * (decibels - middle) / (high - middle) } else { 0.5 * (decibels - low) / (middle - low) }
}

/// High enough for the traffic of that radar, and for the radar itself.
fn ceiling_ft(radar: &RadarStatus) -> f64 {
    let is_far = radar.echo_range_m > 100.0 * METRES_PER_NM;
    let usual_ft = if is_far { 50_000.0 } else { 20_000.0 };
    let above_antenna_ft = radar.antenna_altitude_m / METRES_PER_FOOT * 1.3;
    if above_antenna_ft > usual_ft { (above_antenna_ft / 10_000.0).ceil() * 10_000.0 } else { usual_ft }
}

fn make(ctx: &egui::Context, terrain: &world::Terrain, radar: &RadarStatus, bearing_deg: f64) -> Picture {
    let frame = Frame { range_m: radar.echo_range_m, ceiling_m: ceiling_ft(radar) * METRES_PER_FOOT, columns: COLUMNS, rows: ROWS };
    // a bearing that is dragged is followed: each picture is worked out to its end
    let nothing = || Cut { columns: COLUMNS, rows: ROWS, range_m: frame.range_m, ceiling_m: frame.ceiling_m, values: vec![SCALE_DB[0]; COLUMNS * ROWS], ground_m: vec![0.0; COLUMNS] };
    let cut = inspection::wave_cut(terrain, radar, bearing_deg, frame, || true).unwrap_or_else(nothing);
    let texture = ctx.load_texture("wave", charts::picture_of(&cut, &charts::WAVE_RAMP, part_of), TextureOptions::LINEAR);
    Picture { shadow: widest_shadow(&cut), cut, texture }
}

/// The middle of the largest dark place above the ground, if words fit in it.
fn widest_shadow(cut: &Cut) -> Option<(f64, f64)> {
    let first_row = |column: usize| (f64::from(cut.ground_m[column].max(0.0)) / cut.ceiling_m * cut.rows as f64).ceil() as usize;
    let dark_rows = |column: usize| (first_row(column)..cut.rows).take_while(|row| cut.values[row * cut.columns + column] < SHADOW_DB).count();
    let heights: Vec<usize> = (0..cut.columns).map(dark_rows).collect();
    // the words need the same height all along: the top of the ground and the bottom of the light, over their whole width
    let room = |start: usize| {
        let columns = start..start + SHADOW_COLUMNS;
        let bottom = columns.clone().map(first_row).max()?;
        let top = columns.map(|column| first_row(column) + heights[column]).min()?;
        Some((top.checked_sub(bottom)?, start, bottom))
    };
    // the words themselves stay on the picture
    let margin = cut.columns / 12;
    let (rows, start, bottom) = (margin..cut.columns.checked_sub(SHADOW_COLUMNS + margin)?).step_by(4).filter_map(room).max_by_key(|&(rows, ..)| rows)?;
    let column = start + SHADOW_COLUMNS / 2;
    let row_m = cut.ceiling_m / cut.rows as f64;
    (rows >= SHADOW_ROWS).then(|| (column as f64 / cut.columns as f64 * cut.range_m, (bottom as f64 + rows as f64 / 2.0) * row_m))
}

/// Under the ground there is none.
fn strength_at(cut: &Cut, distance_m: f64, altitude_m: f64) -> Option<f32> {
    let column = ((distance_m / cut.range_m * cut.columns as f64) as usize).min(cut.columns - 1);
    let row = ((altitude_m / cut.ceiling_m * cut.rows as f64) as usize).min(cut.rows - 1);
    (altitude_m >= f64::from(cut.ground_m[column])).then(|| cut.values[row * cut.columns + column])
}

fn strength_text(decibels: f32) -> String {
    let difference = i18n::format_decimal(f64::from(decibels.abs()), if decibels.abs() < 10.0 { 1 } else { 0 });
    if decibels.abs() < 0.05 {
        tr!("As strong as in empty space").to_string()
    } else if decibels < 0.0 {
        tr!("{difference} dB less than in empty space", difference = difference)
    } else {
        tr!("{difference} dB more than in empty space", difference = difference)
    }
}

pub fn show(app: &mut App, ui: &mut Ui, body: Rect) {
    ui.painter().rect_filled(body, 0.0, charts::SCOPE_GROUND);
    let (Some(radar), Some(bearing)) = (working_radar(app).cloned(), bearing_deg(app)) else { return };
    let Some(world) = app.session.as_ref().map(|session| session.player.world.clone()) else { return };
    let key = Key { radar: radar.name.clone(), from: radar.position, antenna_altitude_m: radar.antenna_altitude_m, bearing: (bearing * 10.0).round() as i32 };
    let ctx = ui.ctx().clone();
    let made = app.inspector.wave.follow(&ctx.clone(), key, || {
        let radar = radar.clone();
        move || make(&ctx, &world.terrain, &radar, bearing)
    });
    let plot = Rect::from_min_max(body.min + vec2(52.0, 10.0), body.max - vec2(16.0, 27.0));
    // the picture on show may still be that of the radar before
    let Some(picture) = made.filter(|(made_for, _)| made_for.radar == radar.name).map(|(_, picture)| picture) else { return };
    let axes = Axes { plot, range_m: picture.cut.range_m, ceiling_m: picture.cut.ceiling_m };
    ui.painter().add(Shape::image(picture.texture.id(), plot, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE));
    axes.draw_ground(ui, &picture.cut.ground_m);
    axes.draw_scales(ui, Color32::from_white_alpha(18));
    draw_legend(ui, plot.min + vec2(14.0, 12.0));
    let mark = draw_target(app, ui, &axes, &radar);
    if let Some((distance_m, altitude_m)) = picture.shadow {
        // over a plain it is the Earth itself that hides
        let is_plain = f64::from(picture.cut.ground_m.iter().copied().fold(0.0, f32::max)) < 0.03 * picture.cut.ceiling_m;
        let says = if is_plain { tr!("Below the horizon") } else { tr!("In the shadow of the ridges") };
        let words = ui.painter().layout_no_wrap(says.to_string(), egui::FontId::proportional(11.5), theme::MENU_TEXT);
        let half = words.size() / 2.0;
        let x = axes.x(distance_m).clamp(plot.left() + half.x + 6.0, (plot.right() - half.x - 6.0).max(plot.left() + half.x + 6.0));
        let centre = pos2(x, axes.y(altitude_m));
        // the aircraft in that shadow, and what is said of it, tell more
        let is_free = mark.is_none_or(|mark| (mark.x - centre.x).abs() > half.x + 200.0 || (mark.y - centre.y).abs() > 80.0);
        if is_free {
            ui.painter().galley(centre - half, words, theme::MENU_TEXT);
        }
    }
    let response = ui.interact(plot, ui.id().with("wave"), Sense::hover());
    let is_read = response.hover_pos().is_some_and(|pointer| read_under_mouse(ui, pointer, &axes, &picture.cut));
    if !is_read && let Some(place) = mark {
        describe_target(app, ui, place, &axes, &picture);
    }
}

/// The colours, from what is lost to what the plain adds.
fn draw_legend(ui: &Ui, at: egui::Pos2) {
    const SIZE: Vec2 = Vec2::new(190.0, 8.0);
    let bar = Rect::from_min_size(at, SIZE);
    // readable over the light too
    ui.painter().rect_filled(Rect::from_min_max(bar.min - vec2(8.0, 7.0), bar.max + vec2(8.0, 22.0)), 3.0, charts::SCOPE_GROUND.gamma_multiply(0.72));
    charts::ramp_bar(ui, bar, &charts::WAVE_RAMP);
    ui.painter().rect_stroke(bar.expand(0.5), 0.0, Stroke::new(1.0_f32, crate::control::draw::OUTLINE), StrokeKind::Outside);
    let [low, middle, high] = SCALE_DB.map(|decibels| charts::signed(decibels.into(), 0));
    let y = bar.bottom() + 11.0;
    charts::text(ui, pos2(bar.left(), y), Align2::LEFT_CENTER, &tr!("{strength} dB", strength = low), 11.0, theme::WEAK);
    charts::text(ui, pos2(bar.center().x, y), Align2::CENTER_CENTER, &middle, 11.0, theme::WEAK);
    charts::text(ui, pos2(bar.right(), y), Align2::RIGHT_CENTER, &tr!("{strength} dB", strength = high), 11.0, theme::WEAK);
}

/// Its altitude: the truth of a recording, else what its transponder or a 3D radar said.
fn target_altitude_ft(app: &App) -> Option<f64> {
    let session = app.session.as_ref()?;
    match (&session.moment.study, app.inspector.aim.as_ref()?) {
        (Some(study), _) => Some(study.altitude_ft),
        (None, Aim::Track(number)) => contact_of(app, *number)?.track.altitude_ft,
        _ => None,
    }
}

/// Returns where it is, once its altitude is known.
fn draw_target(app: &App, ui: &Ui, axes: &Axes, radar: &RadarStatus) -> Option<egui::Pos2> {
    let distance_m = distance_m(radar.position, target_place(app)?);
    if distance_m > axes.range_m {
        return None;
    }
    let (x, color) = (axes.x(distance_m), app.theme.caution);
    ui.painter().extend(Shape::dashed_line(&[pos2(x, axes.plot.top()), pos2(x, axes.plot.bottom())], Stroke::new(1.0_f32, color.gamma_multiply(0.55)), 3.0, 4.0));
    let place = pos2(x, axes.y(target_altitude_ft(app)? * METRES_PER_FOOT).max(axes.plot.top() + 6.0));
    for (width, color) in [(4.5_f32, charts::SCOPE_GROUND), (2.0, color)] {
        let stroke = Stroke::new(width, color);
        ui.painter().line_segment([place - vec2(6.0, 0.0), place + vec2(6.0, 0.0)], stroke);
        ui.painter().line_segment([place - vec2(0.0, 6.0), place + vec2(0.0, 6.0)], stroke);
    }
    Some(place)
}

fn describe_target(app: &App, ui: &Ui, place: egui::Pos2, axes: &Axes, picture: &Picture) {
    let Some(name) = target_name(app) else { return };
    let is_echo = matches!(app.inspector.aim, Some(Aim::Track(number)) if contact_of(app, number).is_some_and(|contact| contact.track.code.is_none() && contact.plan.is_none() && contact.track.source == picture::Source::Echo));
    let is_unseen = matches!(app.inspector.aim, Some(Aim::Unseen { .. }));
    let title = if is_echo { tr!("{name}, an echo", name = name) } else if is_unseen { tr!("{name}, seen by no radar", name = name) } else { name };
    let mut lines = vec![(title, charts::BRIGHT)];
    let (distance_m, altitude_m) = axes.at(place);
    let study = app.session.as_ref().and_then(|session| session.moment.study.as_ref()).filter(|study| study.radar == app.inspector.radar);
    // the number of the budget where there is one: a cell of the picture is wider than the edge of a shadow
    let path_db = study.and_then(|study| study.budget.iter().find(|(term, _)| *term == Term::Path)).map(|(_, decibels)| *decibels as f32);
    let strength = path_db.map(|decibels| tr!("{strength}, there and back", strength = strength_text(decibels)));
    lines.extend(strength.or_else(|| strength_at(&picture.cut, distance_m, altitude_m).map(strength_text)).map(|text| (text, theme::WEAK)));
    match study {
        // the truth, in its own colour
        Some(study) => {
            let height = widgets::feet(study.altitude_ft);
            lines.push((if is_unseen { height } else { format!("{}, {height}", study.kind) }, app.theme.unseen));
        }
        None => lines.extend(target_altitude_ft(app).map(|altitude_ft| (widgets::feet(altitude_ft), theme::WEAK))),
    }
    charts::note_box(ui, place, axes.plot, &lines);
}

/// Height, distance and strength there.
fn read_under_mouse(ui: &Ui, pointer: egui::Pos2, axes: &Axes, cut: &Cut) -> bool {
    let (distance_m, altitude_m) = axes.at(pointer);
    let stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(70));
    ui.painter().hline(axes.plot.left()..=pointer.x, pointer.y, stroke);
    ui.painter().vline(pointer.x, pointer.y..=axes.plot.bottom(), stroke);
    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    let place = tr!("{height} at {distance}", height = widgets::feet(altitude_m / METRES_PER_FOOT), distance = charts::miles(distance_m));
    let strength = strength_at(cut, distance_m, altitude_m).map_or_else(|| tr!("Under the ground").to_string(), strength_text);
    charts::note_box(ui, pointer, axes.plot, &[(place, charts::BRIGHT), (strength, theme::WEAK)]);
    true
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_puts_empty_space_in_the_light() {
        assert_eq!((part_of(-45.0), part_of(-8.0), part_of(5.0)), (0.0, 0.5, 1.0));
        assert!(part_of(0.0) > 0.75);
    }

    #[test]
    fn words_go_where_the_shadow_is_wide_enough() {
        let (columns, rows) = (400, 100);
        // a shadow of 40 rows between the columns 200 and 390, over a hill of 10 rows
        let is_dark = |column: usize, row: usize| (200..390).contains(&column) && row < 50;
        let values = (0..columns * rows).map(|i| if is_dark(i % columns, i / columns) { -40.0 } else { 0.0 }).collect();
        let cut = Cut { columns, rows, range_m: 400.0, ceiling_m: 100.0, values, ground_m: vec![10.0; columns] };
        let (distance_m, altitude_m) = widest_shadow(&cut).unwrap();
        assert!((230.0..360.0).contains(&distance_m) && (altitude_m - 30.0).abs() < 1.0, "{distance_m} {altitude_m}");
        assert_eq!(strength_at(&cut, 300.0, 5.0), None);
        assert_eq!((strength_at(&cut, 300.0, 20.0), strength_at(&cut, 300.0, 80.0)), (Some(-40.0), Some(0.0)));
        assert_eq!(widest_shadow(&Cut { values: vec![0.0; columns * rows], ..cut }), None);
    }

    #[test]
    fn strengths_are_said_in_words() {
        assert_eq!([strength_text(-0.6), strength_text(2.04), strength_text(-27.4)], ["0.6 dB less than in empty space", "2.0 dB more than in empty space", "27 dB less than in empty space"]);
    }
}
