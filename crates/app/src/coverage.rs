//! Coverage: how far each radar sees at an altitude, and from which height it sees a point. Made of what a controller knows: where
//! their radars are, what they can do, and the map of the terrain. The truth about aircraft is not read here.

mod chance;
mod outline;
mod profile;

use crate::app::App;
use crate::control::draw;
use crate::mode::Panel;
use crate::widgets::{self, Cell, Column};
use egui::{Color32, FontId, Rect, Sense, Stroke, Ui, Vec2};
use i18n::tr;
use picture::geometry::{self, METRES_PER_FOOT, METRES_PER_NM};
use picture::{Flat, RadarState, RadarStatus};
use radar::inspection::UsualEcho;
use scope::traffic::Traffic;
use scope::{Canvas, View};
use std::sync::{Arc, Weak};
use ui::theme;

const COLORS: [Color32; 6] = [
    Color32::from_rgb(0x5e, 0x8d, 0xf6),
    Color32::from_rgb(0x07, 0xb9, 0xd6),
    Color32::from_rgb(0xc5, 0x95, 0x5b),
    Color32::from_rgb(0x9f, 0x8c, 0xe8),
    Color32::from_rgb(0x6f, 0xb9, 0x7a),
    Color32::from_rgb(0xd0, 0x7f, 0xa8),
];
const BEARINGS: usize = 720;
/// Marks of the slider, in feet, equally spaced: the low altitudes are where it matters.
const ALTITUDE_MARKS_FT: [f64; 4] = [500.0, 5000.0, 15_000.0, 30_000.0];
/// An airborne radar moves: its coverage is computed again only when this far from where it was.
const MOVED_M: f64 = 2000.0;

/// What the map tells of each radar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Shown {
    /// How far it sees a large aircraft.
    Edges,
    /// How often it sees an echo of the size one chose.
    #[default]
    Chance,
}

pub struct State {
    altitude_ft: f64,
    shown: Shown,
    /// Radars that are not drawn, by index. At first the fifth: with more outlines than that nothing is readable.
    hidden_radars: Vec<usize>,
    chosen_radar: usize,
    point: Option<Flat>,
    /// Kept apart from that of Control.
    view: View,
    is_view_placed: bool,
    /// Without any aircraft; the labels of Control wait in theirs.
    traffic: Traffic,
    drawn_time_s: f64,
    outlines: Vec<Outline>,
    chance: chance::State,
    /// Of the recording that all this was chosen and computed for.
    world: Weak<world::World>,
}

impl Default for State {
    fn default() -> State {
        State { altitude_ft: 3000.0, shown: Shown::default(), hidden_radars: vec![4], chosen_radar: 0, point: None, view: View::default(), is_view_placed: false, traffic: Traffic::default(), drawn_time_s: 0.0, outlines: Vec::new(), chance: Default::default(), world: Weak::new() }
    }
}

impl State {
    pub fn view(&self) -> &View {
        &self.view
    }

    /// And whether it is placed: false puts it back at the first place.
    pub fn view_mut(&mut self) -> (&mut View, &mut bool) {
        (&mut self.view, &mut self.is_view_placed)
    }

    /// A picture is still being worked out.
    pub fn is_late(&self) -> bool {
        self.chance.is_late()
    }
}

/// The edge of what one radar sees, and what it was computed for.
struct Outline {
    radar: usize,
    altitude_ft: f64,
    from: Flat,
    /// Of the blind cone, then the farthest seen, in each direction.
    inner: Vec<Flat>,
    edge: Vec<Flat>,
}

/// One radar's answer about the chosen point.
struct Seen {
    radar: usize,
    lowest_ft: f64,
    ridge_m: Option<f64>,
}

fn radars(app: &App) -> &[RadarStatus] {
    app.session.as_ref().map_or(&[], |session| &session.picture().radars)
}

fn is_working(radar: &RadarStatus) -> bool {
    radar.state == RadarState::Working
}

/// Of a radar, by its index in the picture.
pub fn color(radar: usize) -> Color32 {
    COLORS[radar % COLORS.len()]
}

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    follow_recording(app);
    crate::bars::tool_palette(app, ui);
    if !app.panels_hidden {
        crate::panels::docks(app, ui, "Coverage");
    }
    refresh(app);
    if app.coverage.shown == Shown::Chance {
        app.polar_layers = chance::layers(app, ui.ctx());
    }
    exchange_scopes(app);
    if !app.is_view_placed {
        // wider than Control, as in the mock-up; where the radars are when they are far from the chart
        app.view = View { centre: app.map_shapes.rings_centre, metres_per_point: METRES_PER_NM / 7.05, up_deg: app.preferences.north_deg(&app.chart), ..View::default() };
        app.view.rect = ui.available_rect_before_wrap();
        app.view.pan(egui::vec2(-2.0, 63.0));
        app.is_view_placed = true;
    }
    let nothing: &[picture::Contact] = &[];
    // sectors would be lost under the coverage, and hide its edges; so would the scale of the bearings
    let layers = app.layers;
    app.layers = scope::map::Layers { sectors: false, bearings: false, radars: Some(false), ..layers };
    // a click chooses a point and a drag moves the map, whatever tool Control uses
    let tool = std::mem::take(&mut app.work.tool);
    let (response, click) = crate::scope_area::show(app, ui, Some(nothing), draw_coverage, draw_point);
    app.work.tool = tool;
    app.layers = layers;
    if click.is_some()
        && let Some(at) = response.interact_pointer_pos()
    {
        app.coverage.point = Some(app.view.to_flat(at));
    }
    if app.coverage.shown == Shown::Chance
        && let Some(place) = response.hover_pos().map(|pointer| app.view.to_flat(pointer))
        && chance::is_between_lobes(app, ui.ctx(), place)
    {
        response.clone().on_hover_text_at_pointer(tr!("The wave bounced off the ground cancels it here"));
    }
    if app.session.is_some() {
        altitude_slider(app, ui, response.rect);
        point_box(app, ui, response.rect);
    }
    exchange_scopes(app);
}

/// Radars are chosen by index and outlines depend on the terrain: another recording starts afresh, at the same altitude.
fn follow_recording(app: &mut App) {
    let Some(session) = &app.session else { return };
    let world = &session.player.world;
    if app.coverage.world.as_ptr() != Arc::as_ptr(world) {
        let State { altitude_ft, shown, chance, .. } = std::mem::take(&mut app.coverage);
        app.coverage = State { altitude_ft, shown, chance: chance::State::for_echo(chance.echo), world: Arc::downgrade(world), ..State::default() };
    }
}

/// Between the scope of Control and the one of this view.
fn exchange_scopes(app: &mut App) {
    std::mem::swap(&mut app.view, &mut app.coverage.view);
    std::mem::swap(&mut app.is_view_placed, &mut app.coverage.is_view_placed);
    std::mem::swap(&mut app.traffic, &mut app.coverage.traffic);
    std::mem::swap(&mut app.drawn_time_s, &mut app.coverage.drawn_time_s);
}

/// Computes the outlines that changed, one thread for each radar.
fn refresh(app: &mut App) {
    let Some(session) = &app.session else { return app.coverage.outlines.clear() };
    let (state, terrain) = (&mut app.coverage, &session.player.world.terrain);
    let all = &session.picture().radars;
    let altitude_ft = state.altitude_ft;
    state.outlines.retain(|outline| {
        let is_same_place = all.get(outline.radar).is_some_and(|radar| is_working(radar) && geometry::distance_m(radar.position, outline.from) < MOVED_M);
        is_same_place && outline.altitude_ft == altitude_ft && !state.hidden_radars.contains(&outline.radar)
    });
    if state.shown == Shown::Chance {
        return;
    }
    let missing: Vec<(usize, &RadarStatus)> = all
        .iter()
        .enumerate()
        .filter(|(i, radar)| is_working(radar) && !state.hidden_radars.contains(i) && state.outlines.iter().all(|outline| outline.radar != *i))
        .collect();
    if missing.is_empty() {
        return;
    }
    let made: Vec<Outline> = std::thread::scope(|scope| {
        let threads: Vec<_> = missing
            .into_iter()
            .map(|(radar, status)| {
                scope.spawn(move || {
                    let cover = radar::coverage(terrain, status, altitude_ft * METRES_PER_FOOT, BEARINGS);
                    let place = |(i, distance_m): (usize, f64)| geometry::offset(status.position, i as f64 * 360.0 / BEARINGS as f64, distance_m);
                    let is_blind = cover.reach_m.iter().all(|&reach_m| reach_m <= cover.hole_m);
                    let reach_m = if is_blind { Vec::new() } else { cover.reach_m };
                    let inner = reach_m.iter().map(|&reach_m| reach_m.min(cover.hole_m)).enumerate().map(place).collect();
                    Outline { radar, altitude_ft, from: status.position, inner, edge: reach_m.into_iter().enumerate().map(place).collect() }
                })
            })
            .collect();
        threads.into_iter().map(|thread| thread.join().expect("computing a coverage does not panic")).collect()
    });
    state.outlines.extend(made);
    // the first radars on top, as they are listed
    state.outlines.sort_by_key(|outline| std::cmp::Reverse(outline.radar));
}

fn draw_coverage(app: &App, canvas: &mut Canvas) {
    let view = &app.view;
    let chosen = radars(app).get(app.coverage.chosen_radar).filter(|radar| is_working(radar) && app.coverage.shown == Shown::Chance);
    if let Some(radar) = chosen {
        let radius = (radar.echo_range_m / view.metres_per_point) as f32;
        canvas.large_ring(view.to_screen(radar.position), radius, 1.0, color(app.coverage.chosen_radar).gamma_multiply(0.4), view.rect);
    }
    let outlines = if app.coverage.shown == Shown::Edges { app.coverage.outlines.as_slice() } else { &[] };
    for outline in outlines {
        let line = color(outline.radar);
        let closed = |places: &[Flat]| -> Vec<egui::Pos2> { places.iter().chain(places.first()).map(|&position| view.to_screen(position)).collect() };
        let (inner, edge) = (closed(&outline.inner), closed(&outline.edge));
        for (near, far) in inner.windows(2).zip(edge.windows(2)) {
            canvas.fill_triangle([near[0], far[0], far[1]], line.gamma_multiply(0.12));
            canvas.fill_triangle([near[0], far[1], near[1]], line.gamma_multiply(0.12));
        }
        canvas.polyline(&edge, 1.4, line);
        // the blind cone, when it is large enough to be seen
        if inner.first().is_some_and(|first| first.distance(view.to_screen(outline.from)) > 3.0) {
            canvas.polyline(&inner, 1.0, line.gamma_multiply(0.7));
        }
    }
    for (i, radar) in radars(app).iter().enumerate() {
        let place = view.to_screen(radar.position);
        if !view.is_visible(place, 200.0) {
            continue;
        }
        if is_working(radar) {
            let square = Rect::from_center_size(place, Vec2::splat(12.0));
            canvas.rect(square, color(i), Stroke::new(2.0_f32, app.theme.sea));
            // the airfield under it already has its name on the map
            let is_named = app.chart.airfields.iter().any(|airfield| airfield.name == radar.name);
            if !is_named {
                canvas.text(place + egui::vec2(12.0, -8.0), &radar.name, 12.0, false, color(i));
            }
        } else {
            let lost = theme::ERROR;
            canvas.line(place - egui::vec2(7.0, 7.0), place + egui::vec2(7.0, 7.0), 2.5, lost);
            canvas.line(place + egui::vec2(7.0, -7.0), place + egui::vec2(-7.0, 7.0), 2.5, lost);
            canvas.text(place + egui::vec2(13.0, 5.0), &tr!("{radar}, lost", radar = radar.name), 12.0, false, lost);
        }
    }
}

fn draw_point(app: &App, canvas: &mut Canvas) {
    let Some(point) = app.coverage.point else { return };
    let (place, color) = (app.view.to_screen(point), app.theme.caution);
    if let Some(radar) = radars(app).get(app.coverage.chosen_radar) {
        canvas.line(app.view.to_screen(radar.position), place, 1.4, color);
    }
    canvas.line(place - egui::vec2(8.0, 0.0), place + egui::vec2(8.0, 0.0), 2.0, color);
    canvas.line(place - egui::vec2(0.0, 8.0), place + egui::vec2(0.0, 8.0), 2.0, color);
    canvas.ring(place, 6.0, 1.5, color);
}

/// What each working radar sees above the chosen point, the lowest first.
fn seen_at_point(app: &App) -> Vec<Seen> {
    let (Some(session), Some(point)) = (&app.session, app.coverage.point) else { return Vec::new() };
    let terrain = &session.player.world.terrain;
    let of_radar = |(radar, status): (usize, &RadarStatus)| {
        let sight = radar::lowest_visible(terrain, status.position, status.antenna_altitude_m, point);
        radar::echo_heights_m(status, &sight).map(|(lowest_m, _)| Seen { radar, lowest_ft: lowest_m / METRES_PER_FOOT, ridge_m: sight.ridge.map(|ridge| ridge.distance_m) })
    };
    let mut seen: Vec<Seen> = session.picture().radars.iter().enumerate().filter(|(_, radar)| is_working(radar)).filter_map(of_radar).collect();
    seen.sort_by(|a, b| a.lowest_ft.total_cmp(&b.lowest_ft));
    seen
}

/// "027/35.8 from Senaki".
fn point_text(app: &App) -> Option<String> {
    let (point, radar) = (app.coverage.point?, radars(app).get(app.coverage.chosen_radar)?);
    Some(tr!("{bearing} from {place}", bearing = geometry::bearing_and_range_text(radar.position, point, app.chart.variation_deg), place = radar.name))
}

fn point_box(app: &mut App, ui: &Ui, scope_rect: Rect) {
    let (Some(point), Some(title)) = (app.coverage.point, point_text(app)) else { return };
    let place = app.view.to_screen(point);
    if !scope_rect.contains(place) {
        return;
    }
    let lines = point_lines(app, ui.ctx());
    let is_left = place.x + 330.0 > scope_rect.right();
    let corner = place + egui::vec2(if is_left { -16.0 } else { 16.0 }, -34.0);
    let pivot = if is_left { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP };
    egui::Area::new(egui::Id::new("coverage-point")).pivot(pivot).fixed_pos(corner).constrain_to(scope_rect.shrink(8.0)).interactable(false).show(ui.ctx(), |ui| {
        ui::dialog::frame().shadow(egui::Shadow::NONE).corner_radius(3).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(290.0);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(egui::RichText::new(title).font(theme::semibold(12.0)));
            let (first, second) = lines;
            ui.label(first);
            if let Some(second) = second.filter(|second| !second.is_empty()) {
                ui.label(egui::RichText::new(second).color(theme::WEAK));
            }
        });
    });
}

/// What the box of the chosen point says, the second line in weak text.
fn point_lines(app: &mut App, ctx: &egui::Context) -> (String, Option<String>) {
    if app.coverage.shown == Shown::Edges {
        return match seen_at_point(app).first() {
            Some(lowest) => (tr!("Nothing is seen here below {height}", height = widgets::feet(lowest.lowest_ft)), Some(tr!("{radar} sees the lowest", radar = radars(app)[lowest.radar].name))),
            None => (tr!("Out of range of every radar").to_string(), None),
        };
    }
    let chosen = app.coverage.chosen_radar;
    let Some(name) = radars(app).get(chosen).map(|radar| radar.name.clone()) else { return Default::default() };
    let seen = chance::seen_at_point(app, ctx);
    if !is_working(&radars(app)[chosen]) {
        return (tr!("This radar is lost").to_string(), None);
    }
    // not worked out yet
    let Some(seen) = seen.iter().find(|seen| seen.radar == chosen) else { return Default::default() };
    let Some(above) = seen.above else { return (tr!("Out of range of {radar}", radar = name), None) };
    let from = match (seen.again_from_m, above.half_from_m) {
        (Some(again_from_m), _) => tr!("Between two lobes here; seen again from {height}", height = widgets::feet(again_from_m / METRES_PER_FOOT)),
        (None, Some(from_m)) => tr!("First seen from {height}, 1 turn in 2", height = widgets::feet(from_m / METRES_PER_FOOT)),
        (None, None) => tr!("At no altitude 1 turn in 2").to_string(),
    };
    (tr!("{radar}: {chance}", radar = name, chance = chance::chance_text(above.chance, &widgets::feet(app.coverage.altitude_ft))), Some(from))
}

/// Place of an altitude on the slider, 0 to 1, and back.
fn part_of(altitude_ft: f64) -> f64 {
    let last = ALTITUDE_MARKS_FT.len() - 1;
    let i = ALTITUDE_MARKS_FT.windows(2).position(|marks| altitude_ft <= marks[1]).unwrap_or(last - 1);
    (i as f64 + (altitude_ft - ALTITUDE_MARKS_FT[i]) / (ALTITUDE_MARKS_FT[i + 1] - ALTITUDE_MARKS_FT[i])) / last as f64
}

fn altitude_of(part: f64) -> f64 {
    let last = ALTITUDE_MARKS_FT.len() - 1;
    let place = part.clamp(0.0, 1.0) * last as f64;
    let i = (place as usize).min(last - 1);
    let altitude_ft = ALTITUDE_MARKS_FT[i] + (place - i as f64) * (ALTITUDE_MARKS_FT[i + 1] - ALTITUDE_MARKS_FT[i]);
    let step_ft = if altitude_ft < 5000.0 { 100.0 } else { 500.0 };
    (altitude_ft / step_ft).round() * step_ft
}

fn altitude_slider(app: &mut App, ui: &Ui, scope_rect: Rect) {
    const WIDTH: f32 = 326.0;
    let area = egui::Area::new(egui::Id::new("coverage-altitude")).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(scope_rect.left_bottom() + egui::vec2(12.0, -12.0));
    area.show(ui.ctx(), |ui| {
        ui::dialog::frame().shadow(egui::Shadow::NONE).corner_radius(3).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let state = &mut app.coverage;
            let (choice, _) = ui.allocate_exact_size(Vec2::new(WIDTH, 24.0), Sense::hover());
            let is_chance = state.shown == Shown::Chance;
            if let Some(chosen) = draw::wide_segments(ui, choice, ui.id().with("shown"), &[(tr!("Edges"), !is_chance), (tr!("Chance to be seen"), is_chance)]) {
                state.shown = [Shown::Edges, Shown::Chance][chosen];
            }
            ui.add_space(8.0);
            let (rect, response) = ui.allocate_exact_size(Vec2::new(WIDTH, 66.0), Sense::click_and_drag());
            let painter = ui.painter();
            let title = painter.text(rect.left_top() + egui::vec2(0.0, 10.0), egui::Align2::LEFT_CENTER, tr!("At"), theme::semibold(12.0), theme::TEXT);
            painter.text(egui::pos2(title.right() + 8.0, title.center().y), egui::Align2::LEFT_CENTER, widgets::feet(state.altitude_ft), theme::semibold(16.0), draw::BRIGHT);
            painter.text(egui::pos2(rect.right(), title.center().y), egui::Align2::RIGHT_CENTER, tr!("above the sea"), FontId::proportional(12.0), theme::WEAK);
            let line = Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 13.0), egui::pos2(rect.right(), rect.bottom() - 7.0));
            let five_thousand = i18n::group_digits(5000);
            for (i, mark) in ["500", &five_thousand, "FL150", "FL300"].into_iter().enumerate() {
                let part = i as f32 / 3.0;
                let align = [egui::Align2::LEFT_CENTER, egui::Align2::CENTER_CENTER, egui::Align2::CENTER_CENTER, egui::Align2::RIGHT_CENTER][i];
                painter.text(egui::pos2(line.left() + part * line.width(), rect.top() + 36.0), align, mark, FontId::proportional(12.0), theme::WEAK);
            }
            if let Some(pointer) = response.interact_pointer_pos() {
                state.altitude_ft = altitude_of(((pointer.x - line.left()) / line.width()) as f64);
            }
            let x = line.left() + part_of(state.altitude_ft) as f32 * line.width();
            painter.rect(line, 3.0, Color32::from_rgb(0x3a, 0x3f, 0x46), Stroke::NONE, egui::StrokeKind::Inside);
            painter.rect_filled(Rect::from_min_max(line.min, egui::pos2(x, line.bottom())), 3.0, theme::ACCENT);
            painter.circle_filled(egui::pos2(x.clamp(line.left() + 7.0, line.right() - 7.0), line.center().y), 7.0, theme::ACCENT);
            response.widget_info(|| egui::WidgetInfo::slider(true, state.altitude_ft, tr!("Coverage at")));
            if state.shown == Shown::Chance {
                ui.add_space(6.0);
                echo_choice(state, ui, WIDTH);
                ui.add_space(10.0);
                chance_scale(state, ui, WIDTH);
            }
        });
    });
}

/// "For a fighter seen from the front, 4 m²".
fn echo_choice(state: &mut State, ui: &mut Ui, width: f32) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
    let name = draw::put(ui, row.left_center(), egui::Align2::LEFT_CENTER, draw::cut(ui, tr!("For"), draw::body(), theme::WEAK, 60.0));
    let size = draw::put(ui, row.right_center(), egui::Align2::RIGHT_CENTER, draw::figures(ui, &chance::size_text(state.chance.echo), draw::body(), theme::WEAK));
    // the widest size: the field does not move from one echo to the other
    let field = Rect::from_x_y_ranges(name.right() + 8.0..=size.left().min(row.right() - 40.0) - 8.0, row.y_range());
    crate::labels::pieces::select(ui, field, tr!("Echo"), &mut state.chance.echo, &UsualEcho::ALL, |echo| chance::echo_text(echo).into());
}

/// How the map says a chance: the line is one turn in two.
fn chance_scale(state: &State, ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
    let bar = Rect::from_min_size(rect.min, Vec2::new(width, 9.0));
    let (none, sure) = (Color32::from_rgb(0x10, 0x19, 0x1c), Color32::from_rgb(0x10, 0x19, 0x1c).lerp_to_gamma(color(state.chosen_radar), 0.42));
    crate::charts::ramp_bar(ui, bar, &[(0.0, none), (1.0, sure)]);
    ui.painter().rect_stroke(bar, 0.0, Stroke::new(1.0_f32, draw::OUTLINE), egui::StrokeKind::Inside);
    ui.painter().rect_filled(Rect::from_center_size(bar.center(), Vec2::new(3.0, 9.0)), 0.0, color(state.chosen_radar).lerp_to_gamma(Color32::WHITE, 0.65));
    let y = rect.bottom() - 6.0;
    for (x, align, text) in [(bar.left(), egui::Align2::LEFT_CENTER, "0 %"), (bar.center().x, egui::Align2::CENTER_CENTER, "50 %"), (bar.right(), egui::Align2::RIGHT_CENTER, tr!("100 % a turn"))] {
        draw::put(ui, egui::pos2(x, y), align, draw::figures(ui, text, draw::body(), theme::WEAK));
    }
}

// ---------------- panels ----------------

pub fn panel(app: &mut App, ui: &mut Ui, panel: Panel) {
    if app.session.is_none() && panel != Panel::Answers {
        return ui::panels::message(ui, tr!("No recording is open"));
    }
    match panel {
        Panel::Detection => detection(ui),
        Panel::CoverageRadars => list(app, ui),
        Panel::ChosenPoint => chosen_point(app, ui),
        Panel::RadarDetails => details(app, ui),
        Panel::Answers => answers(ui),
        Panel::LineOfSight if app.coverage.shown == Shown::Chance => chance::show_cut(app, ui),
        Panel::LineOfSight => profile::show(app, ui),
        _ => {}
    }
}

pub fn panel_note(app: &App, panel: Panel) -> String {
    let radars = radars(app);
    match panel {
        Panel::CoverageRadars if !radars.is_empty() => {
            let working = radars.iter().filter(|radar| is_working(radar)).count();
            tr!("{working} of {count} working", working = working, count = radars.len())
        }
        Panel::ChosenPoint => point_text(app).unwrap_or_default(),
        Panel::RadarDetails => radars.get(app.coverage.chosen_radar).map(|radar| radar.name.clone()).unwrap_or_default(),
        Panel::LineOfSight => match (point_text(app), radars.get(app.coverage.chosen_radar)) {
            (Some(_), Some(radar)) if app.coverage.shown == Shown::Chance => tr!("by {radar}, {echo}, height in feet, distance in NM", radar = radar.name, echo = chance::echo_text(app.coverage.chance.echo)),
            (Some(_), Some(radar)) => tr!("from {radar}, height in feet, distance in NM", radar = radar.name),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn detection(ui: &mut Ui) {
    egui::Frame::NONE.inner_margin(egui::Margin { left: 10, right: 10, top: 10, bottom: 12 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
        ui.horizontal(|ui| {
            // a server will choose; a recording has nobody to ask
            let mut chosen = 1;
            ui.add_enabled_ui(false, |ui| ui::dialog::segmented(ui, &mut chosen, &["DCS", tr!("Our model")]));
            // cut rather than widen the column
            ui.add(egui::Label::new(egui::RichText::new(tr!("A recording always uses our model")).color(theme::WEAK)).truncate());
        });
        ui.label(tr!("On a server, mission radars can show what DCS says they detect. Airfield radars always use our model."));
    });
}

fn list(app: &mut App, ui: &mut Ui) {
    let state = &app.coverage;
    let row = |(i, radar): (usize, &RadarStatus)| {
        let is_on = is_working(radar) && !state.hidden_radars.contains(&i);
        let status = if is_working(radar) { Cell::new(tr!("Working")) } else { Cell::colored(tr!("Lost"), theme::ERROR) };
        vec![
            Cell::new(&radar.name).ticked(color(i), is_on),
            Cell::new(crate::control::radars::kind_text(radar)),
            Cell::new(tr!("{distance} NM", distance = (radar.echo_range_m / METRES_PER_NM).round())),
            status,
        ]
    };
    let rows: Vec<Vec<Cell>> = radars(app).iter().enumerate().map(row).collect();
    if rows.is_empty() {
        return ui::panels::message(ui, tr!("No radar on your side"));
    }
    let columns = [Column::left(tr!("On map"), 116.0), Column::left(tr!("Type"), 116.0), Column::right(tr!("Range"), 74.0), Column::left(tr!("State"), 74.0)];
    if let Some((clicked, is_on_box)) = widgets::table_with_ticks(ui, &columns, &rows, Some(app.coverage.chosen_radar)) {
        let hidden = &mut app.coverage.hidden_radars;
        match (is_on_box, hidden.iter().position(|&radar| radar == clicked)) {
            (false, _) => app.coverage.chosen_radar = clicked,
            (true, Some(there)) => drop(hidden.remove(there)),
            (true, None) => hidden.push(clicked),
        }
    }
}

fn chosen_point(app: &mut App, ui: &mut Ui) {
    if app.coverage.point.is_none() {
        return ui::panels::message(ui, tr!("Click the map to choose a point"));
    }
    if app.coverage.shown == Shown::Chance {
        return chosen_point_by_chance(app, ui);
    }
    let seen = seen_at_point(app);
    if seen.is_empty() {
        return ui::panels::message(ui, tr!("Out of range of every radar"));
    }
    let row = |seen: &Seen| {
        let ridge = seen.ridge_m.map_or_else(|| tr!("no ridge").to_string(), |ridge_m| tr!("{distance} NM", distance = (ridge_m / METRES_PER_NM).round()));
        vec![Cell::new(&radars(app)[seen.radar].name), Cell::new(widgets::feet(seen.lowest_ft)), Cell::weak(ridge)]
    };
    let rows: Vec<Vec<Cell>> = seen.iter().map(row).collect();
    let selected = seen.iter().position(|seen| seen.radar == app.coverage.chosen_radar);
    let columns = [Column::left(tr!("Radar"), 170.0), Column::right(tr!("Sees from"), 105.0), Column::right(tr!("Ridge at"), 105.0)];
    if let Some(clicked) = widgets::table(ui, &columns, &rows, selected) {
        app.coverage.chosen_radar = seen[clicked].radar;
    }
}

/// From where each radar sees the chosen echo above the point, and how often at the altitude of the slider.
fn chosen_point_by_chance(app: &mut App, ui: &mut Ui) {
    let seen = chance::seen_at_point(app, ui.ctx());
    let row = |seen: &chance::Seen| {
        let name = Cell::new(&radars(app)[seen.radar].name);
        let Some(above) = seen.above else { return vec![name, Cell::weak(tr!("out of range")), Cell::weak(chance::percent(0.0))] };
        let from = above.half_from_m.map_or_else(|| Cell::weak(tr!("never")), |from_m| Cell::new(widgets::feet(from_m / METRES_PER_FOOT)));
        let percent = chance::percent(above.chance);
        vec![name, from, if above.chance < 0.005 { Cell::weak(percent) } else { Cell::new(percent) }]
    };
    let rows: Vec<Vec<Cell>> = seen.iter().map(row).collect();
    let selected = seen.iter().position(|seen| seen.radar == app.coverage.chosen_radar);
    let columns = [Column::left(tr!("Radar"), 140.0), Column::right(tr!("First seen from"), 120.0), Column::right(tr!("At {height}", height = widgets::feet(app.coverage.altitude_ft)), 120.0)];
    if let Some(clicked) = widgets::table(ui, &columns, &rows, selected) {
        app.coverage.chosen_radar = seen[clicked].radar;
    }
}

fn details(app: &App, ui: &mut Ui) {
    let Some(radar) = radars(app).get(app.coverage.chosen_radar) else { return };
    let miles = |distance_m: f64| (distance_m / METRES_PER_NM).round();
    let kind = match (radar.measures_altitude, radar.transponder_range_m.is_some()) {
        (false, true) => tr!("2D with transponder"),
        (false, false) => tr!("2D, echoes only"),
        (true, true) => tr!("3D with transponder"),
        (true, false) => tr!("3D, echoes only"),
    };
    let altitude = match (radar.measures_altitude, radar.transponder_range_m.is_some()) {
        (true, _) => tr!("Measured by the radar"),
        (false, true) => tr!("From the transponder only"),
        (false, false) => tr!("Never known"),
    };
    let echoes = tr!("{distance} NM, up to {height}", distance = miles(radar.echo_range_m), height = widgets::feet(radar.ceiling_m / METRES_PER_FOOT));
    let transponder = radar.transponder_range_m.map_or_else(|| tr!("none").to_string(), |range_m| tr!("{distance} NM", distance = miles(range_m)));
    ui.add_space(6.0);
    for (label, value) in [
        (tr!("Kind"), format!("{}, {kind}", crate::control::radars::kind_text(radar))),
        (tr!("Turns in"), tr!("{seconds} s", seconds = i18n::format_decimal(radar.turn_s, 1))),
        (tr!("Echoes"), echoes),
        (tr!("Transponder"), transponder),
        (tr!("Blind cone"), tr!("{angle}° above the antenna", angle = radar.blind_cone_deg.round())),
        (tr!("Altitude"), altitude.to_string()),
    ] {
        widgets::pair(ui, 92.0, label, &value, theme::TEXT);
    }
    ui.add_space(6.0);
}

fn answers(ui: &mut Ui) {
    let unknown = || Cell::weak(tr!("not shown"));
    let yes = || Cell::new(tr!("Yes"));
    let rows = [
        vec![Cell::new(tr!("Echo only, 2D")), unknown(), unknown(), unknown()],
        vec![Cell::new(tr!("Echo only, 3D")), yes(), unknown(), unknown()],
        vec![Cell::new(tr!("Mode 3/A and C")), yes(), Cell::new(tr!("Code")), unknown()],
        vec![Cell::new(tr!("Matched flight plan")), yes(), yes(), Cell::new(tr!("Planned"))],
        vec![Cell::new(tr!("Mode 4")), unknown(), unknown(), Cell::new(tr!("Friend"))],
    ];
    let columns = [Column::left(tr!("Answer received"), 140.0), Column::left(tr!("Level"), 80.0), Column::left(tr!("Name"), 80.0), Column::left(tr!("Side"), 80.0)];
    widgets::table(ui, &columns, &rows, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_and_the_altitudes_agree() {
        for altitude_ft in [500.0, 3000.0, 5000.0, 9500.0, 15_000.0, 30_000.0] {
            assert_eq!(altitude_of(part_of(altitude_ft)), altitude_ft);
        }
        assert_eq!((altitude_of(-1.0), altitude_of(2.0)), (500.0, 30_000.0));
    }
}
