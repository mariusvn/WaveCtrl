//! The published map under the traffic: sea, sectors, rings, airfields, airways, points. Sizes and distances are those of the mock-ups
//! (`docs/mockups/source/Main.html`).

use crate::canvas::{Canvas, text_width};
use crate::label::layout::part_inside;
use crate::symbol::{self, SymbolSet};
use crate::theme::{Theme, at_brightness};
use crate::view::View;
use egui::{Color32, Pos2, Rect, Stroke, Vec2, vec2};
use picture::Flat;
use picture::chart::{Airfield, Chart, MinimumArea, Point, Sector};
use picture::map_file::{MapFile, MapName};
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, distance_nm, offset};
use picture::{RadarState, RadarStatus};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::ops::RangeInclusive;

/// What the controller chose to see.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layers {
    pub relief: bool,
    pub rings: bool,
    /// Bearings from the centre of the rings, along the edges of the scope.
    pub bearings: bool,
    /// Limits, minimum levels, names of the neighbours, and the maps of the user.
    pub sectors: bool,
    /// Points, beacons, airways and the bullseye.
    pub points: bool,
    pub history: bool,
    pub vectors: bool,
    /// The radars of the controller's side; none: as the symbols of the label profile want it (`shows_radars`).
    pub radars: Option<bool>,
    /// The plan of the airports and the aircraft on it, from close.
    pub ground: bool,
    pub brightness: Brightness,
    /// Speed vectors show where an aircraft will be then.
    pub vector_length_s: u16,
    /// Former positions of an aircraft, `picture::HISTORY_LENGTH` at most.
    pub history_dots: u8,
    pub levels: LevelFilter,
}

/// Traffic between two levels is shown whole, the rest as a faint symbol: a radar sees it, so it never disappears.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LevelFilter {
    pub is_on: bool,
    /// Hundreds of feet, both included.
    pub lowest: u16,
    pub highest: u16,
}

impl Default for LevelFilter {
    /// Off; the airspace of an approach once it is switched on.
    fn default() -> LevelFilter {
        LevelFilter { is_on: false, lowest: 0, highest: 245 }
    }
}

impl LevelFilter {
    pub const GREATEST: u16 = 600;

    /// An aircraft whose level no radar gave may be anywhere: it is never left out.
    pub fn leaves_out(&self, flight_level: Option<i32>) -> bool {
        self.is_on && flight_level.is_some_and(|level| !(i32::from(self.lowest)..=i32::from(self.highest)).contains(&level))
    }

    /// In order and within reach, whatever a file or two fields say.
    pub fn within_limits(self) -> LevelFilter {
        let highest = self.highest.min(LevelFilter::GREATEST);
        LevelFilter { lowest: self.lowest.min(highest), highest, ..self }
    }
}

impl Default for Layers {
    fn default() -> Layers {
        let brightness = Brightness::default();
        Layers { relief: true, rings: true, bearings: true, sectors: true, points: true, history: true, vectors: true, radars: None, ground: true, brightness, vector_length_s: 60, history_dots: picture::HISTORY_LENGTH as u8, levels: LevelFilter::default() }
    }
}

impl Layers {
    /// Until the controller chose: with the symbols of air defence, whose radars may be lost.
    pub fn shows_radars(&self, symbols: SymbolSet) -> bool {
        self.radars.unwrap_or(symbols == SymbolSet::Identity)
    }

    /// With every number within its limits: a settings file can hold anything.
    pub fn within_limits(mut self) -> Layers {
        let Brightness { relief, rings, bearings, sectors, points, history, vectors, radars, ground } = &mut self.brightness;
        for percent in [relief, rings, bearings, sectors, points, history, vectors, radars, ground] {
            *percent = (*percent).clamp(*BRIGHTNESS_PERCENT.start(), *BRIGHTNESS_PERCENT.end());
        }
        self.vector_length_s = self.vector_length_s.clamp(30, 300);
        self.history_dots = self.history_dots.min(picture::HISTORY_LENGTH as u8);
        self.levels = self.levels.within_limits();
        self
    }
}

pub const BRIGHTNESS_PERCENT: RangeInclusive<u8> = 20..=150;

/// Of each layer, in percent of what the theme has.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Brightness {
    /// Drawn by `render::paint`, from the colours that `Theme::with_relief_at` gives.
    pub relief: u8,
    pub rings: u8,
    pub bearings: u8,
    pub sectors: u8,
    pub points: u8,
    pub history: u8,
    pub vectors: u8,
    pub radars: u8,
    /// Of the plan alone: aircraft keep theirs.
    pub ground: u8,
}

impl Default for Brightness {
    fn default() -> Brightness {
        Brightness { relief: 100, rings: 100, bearings: 100, sectors: 100, points: 100, history: 100, vectors: 100, radars: 100, ground: 100 }
    }
}

/// The theme with the colours that only one layer uses at the brightness of that layer. Points share theirs with the airfields, which are
/// always there: `draw` sees to it.
fn lit(theme: &Theme, brightness: &Brightness) -> Theme {
    let of_rings = |color| at_brightness(color, brightness.rings);
    let of_sectors = |color| at_brightness(color, brightness.sectors);
    Theme {
        rings: of_rings(theme.rings),
        ring_text: of_rings(theme.ring_text),
        own_sector: of_sectors(theme.own_sector),
        sector_line: of_sectors(theme.sector_line),
        area_line: of_sectors(theme.area_line),
        area_text: of_sectors(theme.area_text),
        sector_name: of_sectors(theme.sector_name),
        airway: at_brightness(theme.airway, brightness.points),
        ..theme.clone()
    }
}

/// What is worked out once from a chart instead of at each frame.
pub struct MapShapes {
    /// Where the range rings are centred: the radar or the airfield of the position; at first, the origin of the chart.
    pub rings_centre: Flat,
    sea: Vec<[Flat; 3]>,
    /// In the order of `Chart::sectors`.
    sectors: Vec<SectorShape>,
    airways: Vec<[Flat; 2]>,
    /// The maps of the user that are shown, on this chart.
    pub files: Vec<MapFile>,
}

struct SectorShape {
    surface: Vec<[Flat; 3]>,
    title: String,
}

impl MapShapes {
    pub fn new(chart: &Chart) -> MapShapes {
        let sector_shape = |sector: &Sector| SectorShape { surface: triangles(&sector.limits), title: sector.name.to_uppercase() };
        MapShapes {
            rings_centre: [0.0, 0.0],
            sea: chart.sea.iter().flat_map(|polygon| triangles(polygon)).collect(),
            sectors: chart.sectors.iter().map(sector_shape).collect(),
            airways: chart.airways.iter().filter_map(|(one, other)| Some([chart.point(one)?, chart.point(other)?])).collect(),
            files: Vec::new(),
        }
    }
}

/// `shapes` was made from the same `chart`. `own_sectors`: the codes of those that the controller holds.
pub fn draw(canvas: &mut Canvas, view: &View, theme: &Theme, chart: &Chart, shapes: &MapShapes, layers: &Layers, own_sectors: &[&str]) {
    let theme = &lit(theme, &layers.brightness);
    fill(canvas, view, &shapes.sea, theme.sea);
    canvas.ground_count = canvas.instances.len();
    if layers.sectors {
        for (sector, shape) in chart.sectors.iter().zip(&shapes.sectors) {
            if own_sectors.contains(&sector.code.as_str()) {
                fill(canvas, view, &shape.surface, theme.own_sector);
            }
        }
    }
    for coast in &chart.coast {
        canvas.clipped_polyline(coast.iter().map(|&position| view.to_screen(position)), Stroke::new(1.2_f32, theme.coast), None, view.rect);
    }
    if layers.sectors {
        sector_limits(canvas, view, theme, chart);
        shapes.files.iter().for_each(|file| draw_file(canvas, view, theme, file, layers.brightness.sectors));
    }
    if layers.rings {
        rings(canvas, view, theme, shapes.rings_centre);
    }
    for airfield in &chart.airfields {
        draw_airfield(canvas, view, theme, airfield);
    }
    if layers.points {
        airways(canvas, view, theme, &shapes.airways);
    }
    if layers.sectors {
        neighbour_names(canvas, view, theme, chart, shapes, own_sectors);
    }
    if layers.points {
        points(canvas, view, at_brightness(theme.map_text, layers.brightness.points), chart);
    }
}

/// Fills `areas` with the rectangles of the texts and runways that `draw` draws with the same arguments, so that labels can leave them free
/// (`traffic::Scene::quiet_areas`).
pub fn quiet_areas(areas: &mut Vec<Rect>, view: &View, chart: &Chart, shapes: &MapShapes, layers: &Layers, own_sectors: &[&str]) {
    areas.clear();
    let mut add = |area: Rect| {
        if area.intersects(view.rect) {
            areas.push(area);
        }
    };
    if layers.rings {
        ring_names(view, shapes.rings_centre).for_each(|name| add(name.rect()));
    }
    for airfield in &chart.airfields {
        // in pieces: the rectangle around a slanting line is mostly empty
        let (start, end, width) = runway_line(view, airfield);
        let pieces = (start.distance(end) / 32.0).ceil().clamp(1.0, 100.0) as usize;
        let step = (end - start) / pieces as f32;
        for i in 0..pieces {
            let from = start + step * i as f32;
            add(Rect::from_two_pos(from, from + step).expand(width / 2.0 + NAME_MARGIN));
        }
        airfield_name(view, airfield).into_iter().for_each(|name| add(name.rect()));
    }
    if layers.sectors {
        chart.minimum_areas.iter().filter_map(|area| level_name(view, area)).for_each(|name| add(name.rect()));
        shapes.files.iter().flat_map(|file| &file.names).filter_map(|name| name_in_file(view, name)).for_each(|name| add(name.rect()));
        for (sector, shape) in chart.sectors.iter().zip(&shapes.sectors) {
            sector_names(view, sector, shape, own_sectors).into_iter().flatten().for_each(|name| add(name.rect()));
        }
    }
    if layers.points {
        for point in &chart.points {
            // with its triangle
            let triangle = Rect::from_points(&point_triangle(view.to_screen(point.position)));
            point_name(view, point).into_iter().for_each(|name| add(name.rect().union(triangle)));
            point_altitude(view, point).into_iter().for_each(|altitude| add(altitude.rect()));
        }
        bullseye_name(view, chart).into_iter().for_each(|name| add(name.rect()));
    }
}

/// An antenna higher than any mountain flies: the traffic shows its aircraft.
const AIRBORNE_FROM_M: f64 = 5000.0;

/// The radars of the controller's side, each a small mast, crossed once nothing comes from it any more. What they cover is added to
/// `areas`: call it after `quiet_areas`.
pub fn draw_radars(canvas: &mut Canvas, areas: &mut Vec<Rect>, view: &View, theme: &Theme, chart: &Chart, radars: &[RadarStatus], layers: &Layers) {
    for radar in radars.iter().filter(|radar| radar.antenna_altitude_m < AIRBORNE_FROM_M) {
        // beside the runway of its airfield, not on it; the airfield has its name already
        let is_on_airfield = chart.airfields.iter().any(|airfield| distance_nm(airfield.position, radar.position) < 2.0);
        let centre = view.to_screen(radar.position) + if is_on_airfield { vec2(-12.0, -8.0) } else { vec2(0.0, 0.0) };
        if !view.is_visible(centre, 60.0) {
            continue;
        }
        let is_working = radar.state == RadarState::Working;
        let color = at_brightness(if is_working { theme.map_text } else { theme.caution }, layers.brightness.radars);
        symbol::own_radar(canvas, centre, is_working, color);
        areas.push(Rect::from_min_max(centre - vec2(7.0, 9.0), centre + vec2(7.0, 7.0)));
        if !is_on_airfield && view.points_per_nm() > NAMES_FROM {
            let name = Name::new(centre + vec2(10.0, 4.0), radar.name.as_str(), 11.0);
            name.draw(canvas, color);
            areas.push(name.rect());
        }
    }
}

/// A text of the map where it stands.
struct Name<'a> {
    baseline: Pos2,
    text: Cow<'a, str>,
    size: f32,
    /// Points added after each letter.
    spacing: f32,
}

/// Free around a name.
const NAME_MARGIN: f32 = 2.0;

impl<'a> Name<'a> {
    fn new(baseline: Pos2, text: impl Into<Cow<'a, str>>, size: f32) -> Name<'a> {
        Name { baseline, text: text.into(), size, spacing: 0.0 }
    }

    fn width(&self) -> f32 {
        text_width(&self.text, self.size) + self.spacing * self.text.chars().count() as f32
    }

    fn centred(mut self) -> Name<'a> {
        self.baseline.x -= self.width() / 2.0;
        self
    }

    fn draw(&self, canvas: &mut Canvas, color: Color32) {
        canvas.spaced_text(self.baseline, &self.text, self.size, false, color, self.spacing);
    }

    /// From the top of the capitals to the bottom of the tails.
    fn rect(&self) -> Rect {
        let (top, bottom) = (self.baseline.y - 0.75 * self.size, self.baseline.y + 0.2 * self.size);
        Rect::from_min_max(Pos2::new(self.baseline.x, top), Pos2::new(self.baseline.x + self.width(), bottom)).expand(NAME_MARGIN)
    }
}

/// Below this many points per nautical mile, names would lie on each other.
const NAMES_FROM: f32 = 2.5;

fn fill(canvas: &mut Canvas, view: &View, surface: &[[Flat; 3]], color: Color32) {
    for triangle in surface {
        let corners = triangle.map(|corner| view.to_screen(corner));
        if Rect::from_points(&corners).intersects(view.rect) {
            canvas.fill_triangle(corners, color);
        }
    }
}

fn outline(canvas: &mut Canvas, view: &View, limits: &[Flat], color: Color32, dash_and_gap: Option<[f32; 2]>) {
    let closed = limits.iter().chain(limits.first());
    canvas.clipped_polyline(closed.map(|&corner| view.to_screen(corner)), Stroke::new(1.0_f32, color), dash_and_gap, view.rect);
}

fn sector_limits(canvas: &mut Canvas, view: &View, theme: &Theme, chart: &Chart) {
    for area in &chart.minimum_areas {
        outline(canvas, view, &area.limits, theme.area_line, None);
        if let Some(name) = level_name(view, area) {
            name.draw(canvas, theme.area_text);
        }
    }
    for sector in &chart.sectors {
        outline(canvas, view, &sector.limits, theme.sector_line, Some([9.0, 5.0]));
    }
}

/// `theme`: already at that brightness.
fn draw_file(canvas: &mut Canvas, view: &View, theme: &Theme, file: &MapFile, brightness: u8) {
    let color_of = |color: Option<[u8; 3]>, opacity: f32, usual: Color32| color.map_or(usual, |[red, green, blue]| at_brightness(Color32::from_rgb(red, green, blue).gamma_multiply(opacity), brightness));
    for line in &file.lines {
        let stroke = Stroke::new(1.0_f32, color_of(line.color, 0.7, theme.sector_line));
        canvas.clipped_polyline(line.places.iter().map(|&place| view.to_screen(place)), stroke, None, view.rect);
    }
    for name in &file.names {
        if let Some(drawn) = name_in_file(view, name) {
            drawn.draw(canvas, color_of(name.color, 1.0, theme.area_text));
        }
    }
}

fn name_in_file<'a>(view: &View, name: &'a MapName) -> Option<Name<'a>> {
    let place = view.to_screen(name.place);
    let is_drawn = view.is_visible(place, 60.0) && view.points_per_nm() > NAMES_FROM;
    let drawn = is_drawn.then(|| Name::new(place + vec2(0.0, 4.0), name.text.as_str(), 11.0).centred())?;
    // a name wider than its area says nothing of where it is
    name.width_m.is_none_or(|width_m| width_m / view.metres_per_point > f64::from(drawn.width())).then_some(drawn)
}

fn level_name(view: &View, area: &MinimumArea) -> Option<Name<'static>> {
    let place = view.to_screen(area.label_position);
    let is_drawn = view.is_visible(place, 20.0) && view.points_per_nm() > NAMES_FROM;
    is_drawn.then(|| Name::new(place + vec2(0.0, 4.0), area.level.to_string(), 13.0).centred())
}

/// Nautical miles between two rings, so that they stay at least 50 points apart.
fn ring_spacing_nm(points_per_nm: f32) -> u32 {
    let spacings = [2, 5, 10, 20, 50, 100, 200];
    spacings.into_iter().find(|&spacing| spacing as f32 * points_per_nm >= 50.0).unwrap_or(200)
}

/// Nautical miles and radius in points of the rings that may be visible.
fn ring_radii(view: &View, centre: Pos2) -> impl Iterator<Item = (u32, f32)> + use<> {
    let spacing_nm = ring_spacing_nm(view.points_per_nm());
    let spacing = spacing_nm as f32 * view.points_per_nm();
    let (away, half_diagonal) = (centre.distance(view.rect.center()), view.rect.size().length() / 2.0);
    let first = ((away - half_diagonal) / spacing).max(1.0) as u32;
    let last = ((away + half_diagonal) / spacing) as u32;
    (first..=last).map(move |i| (i * spacing_nm, i as f32 * spacing))
}

/// The distance, on top of every other ring.
fn ring_names(view: &View, centre: Flat) -> impl Iterator<Item = Name<'static>> {
    let spacing_nm = ring_spacing_nm(view.points_per_nm());
    let centre = view.to_screen(centre);
    let every_other = ring_radii(view, centre).filter(move |(radius_nm, _)| radius_nm / spacing_nm % 2 == 0);
    let names = every_other.map(move |(radius_nm, radius)| Name::new(centre + vec2(4.0, -radius - 4.0), radius_nm.to_string(), 10.5));
    names.filter(move |name| view.is_visible(name.baseline, 30.0))
}

fn rings(canvas: &mut Canvas, view: &View, theme: &Theme, centre: Flat) {
    let on_screen = view.to_screen(centre);
    for (_, radius) in ring_radii(view, on_screen) {
        canvas.large_ring(on_screen, radius, 1.0, theme.rings, view.rect);
    }
    ring_names(view, centre).for_each(|name| name.draw(canvas, theme.ring_text));
}

/// A bearing where its ray leaves the scope.
pub struct BearingMark {
    at_edge: Pos2,
    towards_centre: Vec2,
    is_long: bool,
    /// Every other mark has its number, where nothing else is written.
    name: Option<Name<'static>>,
}

const BEARING_TICK: f32 = 8.0;
const BEARING_SIZE: f32 = 10.0;

/// Degrees between two numbers, for a scope whose edge is `to_edge` points away from the centre of the rings.
fn bearing_spacing_deg(to_edge: f32, is_centre_visible: bool) -> u32 {
    let apart = |degrees: u32| to_edge * (degrees as f32).to_radians();
    if is_centre_visible {
        // the edges are read at a glance: tens, as on a compass
        return if apart(10) >= 40.0 { 10 } else { 30 };
    }
    [2, 4, 10].into_iter().find(|&degrees| apart(degrees) >= 70.0).unwrap_or(30)
}

/// Magnetic, as every bearing that is said or written.
fn bearing_marks(view: &View, centre: Flat, variation_deg: f64) -> impl Iterator<Item = BearingMark> {
    let (view, on_screen) = (*view, view.to_screen(centre));
    let is_centre_visible = view.rect.contains(on_screen);
    let half = view.rect.size().min_elem() / 2.0;
    let spacing_deg = bearing_spacing_deg(if is_centre_visible { half } else { on_screen.distance(view.rect.center()) }, is_centre_visible);
    let reach = on_screen.distance(view.rect.center()) + view.rect.size().length();
    (0..720 / spacing_deg).filter_map(move |half_step| {
        let magnetic_deg = f64::from(half_step * spacing_deg) / 2.0;
        let outwards = view.direction_to_screen(offset([0.0, 0.0], magnetic_deg + variation_deg, 1e6)).normalized();
        let [_, leaves] = part_inside(on_screen, on_screen + outwards * reach, view.rect)?;
        let at_edge = on_screen + outwards * reach * leaves;
        let name = half_step.is_multiple_of(2).then(|| {
            // north is said 360, never 000
            let text = format!("{:03}", if half_step == 0 { 360 } else { half_step * spacing_deg / 2 });
            let half_text = vec2(text_width(&text, BEARING_SIZE), 0.75 * BEARING_SIZE) / 2.0;
            let from_edge = BEARING_TICK + 5.0 + outwards.x.abs() * half_text.x + outwards.y.abs() * half_text.y;
            Name::new(at_edge - outwards * from_edge + vec2(0.0, half_text.y), text, BEARING_SIZE).centred()
        });
        Some(BearingMark { at_edge, towards_centre: -outwards, is_long: name.is_some(), name })
    })
}

/// The scale of the edges, without the numbers that would lie on what is in `areas`; those that stay are added to it, so that labels leave
/// them free. Call it after `quiet_areas`.
pub fn bearing_scale(areas: &mut Vec<Rect>, view: &View, chart: &Chart, shapes: &MapShapes, layers: &Layers) -> Vec<BearingMark> {
    if !layers.bearings {
        return Vec::new();
    }
    let map_texts = areas.len();
    let mut marks: Vec<BearingMark> = bearing_marks(view, shapes.rings_centre, chart.variation_deg).collect();
    for mark in &mut marks {
        if let Some(rect) = mark.name.as_ref().map(Name::rect) {
            if areas[..map_texts].iter().any(|area| area.intersects(rect)) {
                mark.name = None;
            } else {
                areas.push(rect);
            }
        }
    }
    marks
}

/// Over the traffic: `is_covered` says where a label stands all the same.
pub fn draw_bearings(canvas: &mut Canvas, theme: &Theme, layers: &Layers, marks: &[BearingMark], is_covered: impl Fn(Rect) -> bool) {
    let color = at_brightness(theme.ring_text, layers.brightness.bearings);
    for mark in marks {
        let length = if mark.is_long { BEARING_TICK } else { BEARING_TICK / 2.0 };
        canvas.line(mark.at_edge, mark.at_edge + mark.towards_centre * length, 1.0, color);
        if let Some(name) = mark.name.as_ref().filter(|name| !is_covered(name.rect())) {
            name.draw(canvas, color);
        }
    }
}

/// How far the axis of a final is drawn, in nautical miles from the threshold.
const FINAL_NM: u32 = 12;

fn draw_airfield(canvas: &mut Canvas, view: &View, theme: &Theme, airfield: &Airfield) {
    let centre = view.to_screen(airfield.position);
    let points_per_nm = view.points_per_nm();
    if !view.is_visible(centre, (FINAL_NM + 2) as f32 * points_per_nm + 100.0) {
        return;
    }
    let heading_deg = airfield.runway.true_heading_deg;
    if points_per_nm > NAMES_FROM {
        let threshold = view.to_screen(airfield.threshold());
        let one_nm = view.direction_to_screen(offset([0.0, 0.0], heading_deg + 180.0, METRES_PER_NM));
        let mut stroke = |from: Pos2, to: Pos2, opacity: f32| {
            canvas.clipped_polyline([from, to], Stroke::new(1.0_f32, theme.map_text.gamma_multiply(opacity)), None, view.rect);
        };
        for i in (1..FINAL_NM).step_by(2) {
            stroke(threshold + one_nm * i as f32, threshold + one_nm * (i + 1) as f32, 0.6);
        }
        let half_tick = one_nm.normalized().rot90() * 5.0;
        for distance_nm in [5.0, 10.0] {
            let there = threshold + one_nm * distance_nm;
            stroke(there - half_tick, there + half_tick, 0.7);
        }
    }
    let (start, end, width) = runway_line(view, airfield);
    canvas.line(start, end, width, theme.runway);
    if let Some(name) = airfield_name(view, airfield) {
        name.draw(canvas, theme.map_text);
    }
}

/// Both ends and the width of a runway: its true size, or the least that reads as one.
fn runway_line(view: &View, airfield: &Airfield) -> (Pos2, Pos2, f32) {
    let centre = view.to_screen(airfield.position);
    let direction = view.direction_to_screen(offset([0.0, 0.0], airfield.runway.true_heading_deg, 1000.0)).normalized();
    let half_length = (airfield.runway.length_ft * METRES_PER_FOOT / 2.0 / view.metres_per_point).max(5.5) as f32;
    let width = (RUNWAY_WIDTH_M / view.metres_per_point).max(3.5) as f32;
    (centre - direction * half_length, centre + direction * half_length, width)
}

fn airfield_name<'a>(view: &View, airfield: &'a Airfield) -> Option<Name<'a>> {
    (view.points_per_nm() > NAMES_FROM && !crate::surface::is_shown(view)).then(|| Name::new(view.to_screen(airfield.position) + vec2(11.0, 17.0), airfield.name.as_str(), 12.0))
}

const RUNWAY_WIDTH_M: f64 = 45.0;

fn airways(canvas: &mut Canvas, view: &View, theme: &Theme, airways: &[[Flat; 2]]) {
    for ends in airways {
        let [from, to] = ends.map(|end| view.to_screen(end));
        // the symbols at both ends stay free
        let gap = (to - from).normalized() * 9.0;
        if from.distance(to) > 20.0 {
            canvas.clipped_polyline([from + gap, to - gap], Stroke::new(1.0_f32, theme.airway), None, view.rect);
        }
    }
}

fn neighbour_names(canvas: &mut Canvas, view: &View, theme: &Theme, chart: &Chart, shapes: &MapShapes, own_sectors: &[&str]) {
    for (sector, shape) in chart.sectors.iter().zip(&shapes.sectors) {
        for name in sector_names(view, sector, shape, own_sectors).into_iter().flatten() {
            name.draw(canvas, theme.sector_name);
        }
    }
}

/// The name of a neighbour and its frequency.
fn sector_names<'a>(view: &View, sector: &'a Sector, shape: &'a SectorShape, own_sectors: &[&str]) -> Option<[Name<'a>; 2]> {
    let place = view.to_screen(sector.name_position);
    // the chart leaves at its origin the names it does not place
    if view.points_per_nm() < NAMES_FROM || own_sectors.contains(&sector.code.as_str()) || sector.name_position == [0.0, 0.0] || !view.is_visible(place, 150.0) {
        return None;
    }
    let title = Name { spacing: 1.5, ..Name::new(place, shape.title.as_str(), 11.0) };
    Some([title.centred(), Name::new(place + vec2(0.0, 15.0), sector.frequency.as_str(), 10.0).centred()])
}

fn point_triangle(centre: Pos2) -> [Pos2; 4] {
    [vec2(0.0, -6.0), vec2(5.0, 3.0), vec2(-5.0, 3.0), vec2(0.0, -6.0)].map(|corner| centre + corner)
}

fn point_name<'a>(view: &View, point: &'a Point) -> Option<Name<'a>> {
    let centre = view.to_screen(point.position);
    let is_drawn = view.points_per_nm() > NAMES_FROM && view.is_visible(centre, 60.0);
    is_drawn.then(|| Name::new(centre + vec2(9.0, 3.0), point.name.as_str(), 11.0))
}

/// Under its name, from closer: it matters to who flies there.
fn point_altitude<'a>(view: &View, point: &'a Point) -> Option<Name<'a>> {
    const ALTITUDES_FROM: f32 = 9.0;
    let centre = view.to_screen(point.position);
    let is_drawn = !point.altitude.is_empty() && view.points_per_nm() > ALTITUDES_FROM && view.is_visible(centre, 60.0);
    is_drawn.then(|| Name::new(centre + vec2(9.0, 15.0), point.altitude.as_str(), 10.0))
}

fn bullseye_name<'a>(view: &View, chart: &'a Chart) -> Option<Name<'a>> {
    let centre = view.to_screen(chart.bullseye?);
    let is_drawn = !chart.bullseye_name.is_empty() && view.points_per_nm() > NAMES_FROM && view.is_visible(centre, 60.0);
    is_drawn.then(|| Name::new(centre + vec2(10.0, 4.0), chart.bullseye_name.as_str(), 11.0))
}

fn points(canvas: &mut Canvas, view: &View, color: Color32, chart: &Chart) {
    for point in &chart.points {
        let centre = view.to_screen(point.position);
        if !view.is_visible(centre, 60.0) {
            continue;
        }
        canvas.polyline(&point_triangle(centre), 1.0, color);
        for name in [point_name(view, point), point_altitude(view, point)].into_iter().flatten() {
            name.draw(canvas, color);
        }
    }
    for &beacon in &chart.beacons {
        let centre = view.to_screen(beacon);
        if view.is_visible(centre, 10.0) {
            canvas.ring(centre, 6.0, 1.0, color);
            canvas.ring(centre, 1.5, 1.0, color);
        }
    }
    if let Some(bullseye) = chart.bullseye {
        let centre = view.to_screen(bullseye);
        if view.is_visible(centre, 10.0) {
            symbol::bullseye(canvas, centre, color);
        }
        if let Some(name) = bullseye_name(view, chart) {
            name.draw(canvas, color);
        }
    }
}

// ---------------- surfaces ----------------

/// Twice the surface of a triangle, positive when its corners turn from east to north.
fn turn(a: Flat, b: Flat, c: Flat) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Cuts a polygon that does not cross itself into triangles, by its ears: corners whose triangle holds no other corner. Fast enough for
/// the few hundred corners of a chart.
fn triangles(polygon: &[Flat]) -> Vec<[Flat; 3]> {
    let mut left = polygon.to_vec();
    left.dedup();
    while left.len() > 1 && left.first() == left.last() {
        left.pop();
    }
    if left.len() < 3 {
        return Vec::new();
    }
    let origin = left[0];
    if left.windows(2).map(|side| turn(origin, side[0], side[1])).sum::<f64>() < 0.0 {
        left.reverse();
    }
    let mut triangles = Vec::with_capacity(left.len());
    while left.len() >= 3 {
        let around = |i: usize| [left[(i + left.len() - 1) % left.len()], left[i], left[(i + 1) % left.len()]];
        let is_ear = |&i: &usize| {
            let [a, b, c] = around(i);
            let surface = turn(a, b, c);
            let holds = |&point: &Flat| ![a, b, c].contains(&point) && turn(a, b, point) >= 0.0 && turn(b, c, point) >= 0.0 && turn(c, a, point) >= 0.0;
            // three corners in line have no surface: the middle one goes
            surface == 0.0 || (surface > 0.0 && !left.iter().any(holds))
        };
        // none: the polygon crosses itself. Better a small fault in the drawing than none at all.
        let ear = (0..left.len()).find(is_ear).unwrap_or(0);
        let corners = around(ear);
        if turn(corners[0], corners[1], corners[2]) > 0.0 {
            triangles.push(corners);
        }
        left.remove(ear);
    }
    triangles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{Instance, kind};
    use picture::chart::Runway;
    use picture::geometry::is_inside;

    fn surface(triangles: &[[Flat; 3]]) -> f64 {
        triangles.iter().map(|&[a, b, c]| turn(a, b, c) / 2.0).sum()
    }

    #[test]
    fn a_polygon_is_cut_into_triangles_without_losing_or_adding_ground() {
        // a comb, whose teeth hide each other, in both directions and closed twice
        let mut comb = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [80.0, 5.0], [60.0, 50.0], [40.0, 5.0], [20.0, 50.0], [10.0, 5.0], [0.0, 50.0], [0.0, 25.0], [0.0, 0.0]];
        for _ in 0..2 {
            let cut = triangles(&comb);
            let expected = comb.windows(2).map(|side| side[0][0] * side[1][1] - side[1][0] * side[0][1]).sum::<f64>().abs() / 2.0;
            assert!((surface(&cut) - expected).abs() < 1e-6, "{} instead of {expected}", surface(&cut));
            assert!(cut.iter().all(|corners| is_inside(&comb, [0, 1].map(|axis| corners.iter().map(|corner| corner[axis]).sum::<f64>() / 3.0))));
            comb.reverse();
        }
        assert!(triangles(&comb[..2]).is_empty() && triangles(&[]).is_empty());
        // one that crosses itself still ends
        triangles(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]);
    }

    #[test]
    fn a_long_winding_coast_is_cut_exactly() {
        let coast: Vec<Flat> = (0..400)
            .map(|i| {
                let angle = i as f64 / 400.0 * std::f64::consts::TAU;
                offset([3000.0, -7000.0], angle.to_degrees(), 150_000.0 * (1.0 + 0.4 * (angle * 23.0).sin()))
            })
            .collect();
        let expected = coast.iter().zip(coast.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() / 2.0;
        assert!((surface(&triangles(&coast)) / expected - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rings_are_never_crowded() {
        assert_eq!([0.46, 1.2, 4.0, 8.7, 12.0, 40.0, 1852.0].map(ring_spacing_nm), [200, 50, 20, 10, 5, 2, 2]);
    }

    #[test]
    fn the_scale_of_the_edges_reads_as_a_bearing_that_is_said() {
        // magnetic, on a scope that is turned
        let view = View { up_deg: 40.0, ..View::default() };
        let (centre, variation_deg) = ([10_000.0, -20_000.0], 6.5);
        let marks: Vec<BearingMark> = bearing_marks(&view, centre, variation_deg).collect();
        assert_eq!((marks.len(), marks.iter().filter(|mark| mark.name.is_some()).count()), (72, 36));
        for mark in &marks {
            assert!(view.rect.expand(0.1).contains(mark.at_edge) && !view.rect.shrink(0.1).contains(mark.at_edge));
            if let Some(name) = &mark.name {
                let read = picture::geometry::bearing_and_range_text(centre, view.to_flat(mark.at_edge), variation_deg);
                assert!(read.starts_with(&*name.text) && view.rect.contains_rect(name.rect()), "{} at {read}", name.text);
            }
        }
    }

    #[test]
    fn a_number_of_the_scale_gives_way_to_the_texts_of_the_map() {
        let (view, chart) = (View::default(), Chart::default());
        let shapes = MapShapes::new(&chart);
        // a name in the middle of the right edge: 090 is under it
        let name = Rect::from_center_size(view.rect.right_center(), vec2(60.0, 14.0));
        let mut areas = vec![name];
        let marks = bearing_scale(&mut areas, &view, &chart, &shapes, &Layers::default());
        assert_eq!((marks.len(), areas.len()), (72, 36));
        assert!(marks.iter().all(|mark| mark.name.as_ref().is_none_or(|name| name.text != "090")));
        let drawn = |is_covered: bool| {
            let mut canvas = Canvas::default();
            draw_bearings(&mut canvas, &Theme::night(), &Layers::default(), &marks, |_| is_covered);
            canvas.instances.len()
        };
        assert_eq!((drawn(true), drawn(false)), (72, 72 + 35 * 3));
        assert!(bearing_scale(&mut areas, &view, &chart, &shapes, &Layers { bearings: false, ..Layers::default() }).is_empty());
    }

    #[test]
    fn the_scale_gets_finer_when_its_centre_leaves_the_scope() {
        let names = |centre: Flat| bearing_marks(&View::default(), centre, 0.0).filter_map(|mark| mark.name).count();
        // far to the west: only what is towards the east, and still something to read
        assert!((3..40).contains(&names([-400_000.0, 0.0])), "{}", names([-400_000.0, 0.0]));
        assert_eq!([287.0, 417.0, 720.0, 200.0].map(|to_edge| bearing_spacing_deg(to_edge, true)), [10, 10, 10, 30]);
    }

    #[test]
    fn a_level_that_nobody_gave_is_never_left_out() {
        let filter = LevelFilter { is_on: true, lowest: 50, highest: 245 };
        assert_eq!([Some(49), Some(50), Some(245), Some(246), None].map(|level| filter.leaves_out(level)), [true, false, false, true, false]);
        assert!(!LevelFilter { is_on: false, ..filter }.leaves_out(Some(300)));
        let upside_down = LevelFilter { lowest: 900, highest: 100, ..filter }.within_limits();
        assert_eq!((upside_down.lowest, upside_down.highest), (100, 100));
    }

    #[test]
    fn the_maps_of_the_user_are_drawn_with_the_sectors() {
        let chart = Chart { origin_latitude: 36.0, origin_longitude: -115.0, ..Chart::default() };
        let area = r##"{"type": "Feature", "properties": {"name": "ELGIN", "stroke": "#ff0000"}, "geometry": {"type": "Polygon", "coordinates": [[[-115.1, 35.9], [-114.9, 35.9], [-114.9, 36.1], [-115.1, 36.1], [-115.1, 35.9]]]}}"##;
        let mut shapes = MapShapes::new(&chart);
        shapes.files.push(MapFile::read(area).unwrap().on(&chart));
        let drawn = |layers: &Layers| {
            let (mut canvas, mut areas) = (Canvas::default(), Vec::new());
            draw(&mut canvas, &View::default(), &Theme::night(), &chart, &shapes, layers, &[]);
            quiet_areas(&mut areas, &View::default(), &chart, &shapes, layers, &[]);
            (canvas.instances.iter().filter(|instance| instance.kind == kind::LINE).count(), areas.len())
        };
        let layers = Layers { rings: false, points: false, ..Layers::default() };
        assert_eq!((drawn(&layers), drawn(&Layers { sectors: false, ..layers })), ((4, 1), (0, 0)));
    }

    fn close(instance: &Instance, from: [f32; 2], to: [f32; 2]) -> bool {
        let near = |one: [f32; 2], other: [f32; 2]| (one[0] - other[0]).abs() < 0.2 && (one[1] - other[1]).abs() < 0.2;
        near(instance.a, from) && near(instance.b, to)
    }

    #[test]
    fn the_map_stands_where_the_mock_up_has_it() {
        let nautical = |east: f64, north: f64| [east * METRES_PER_NM, north * METRES_PER_NM];
        let runway = Runway { name: "09".into(), true_heading_deg: 94.0, length_ft: 7860.0, glide_path_deg: 3.0, decision_altitude_ft: 243.0 };
        let chart = Chart {
            airfields: vec![Airfield { name: "Senaki".into(), code: "SNK".into(), position: [0.0, 0.0], elevation_ft: 43.0, runway, other_runways: Vec::new(), pattern: Default::default() }],
            points: vec![Point { name: "LANOR".into(), position: nautical(-48.86, -8.52), altitude: String::new() }, Point { name: "OSTIR".into(), position: nautical(-14.66, 3.48), altitude: String::new() }],
            airways: vec![("LANOR".into(), "OSTIR".into()), ("LANOR".into(), "NOWHERE".into())],
            sectors: vec![Sector { name: "Kutaisi Centre".into(), code: "KC".into(), frequency: "134.000".into(), limits: Vec::new(), name_position: nautical(53.0, 8.0) }],
            ..Chart::default()
        };
        let shapes = MapShapes::new(&chart);
        assert_eq!(shapes.airways.len(), 1);
        let mut view = View::default();
        // the mock-ups have Senaki at 616, 410
        view.pan(vec2(-6.0, -7.0));
        let theme = Theme::night();
        let mut canvas = Canvas::default();
        draw(&mut canvas, &view, &theme, &chart, &shapes, &Layers::default(), &["SA"]);
        let lines: Vec<&Instance> = canvas.instances.iter().filter(|instance| instance.kind == kind::LINE).collect();
        for (from, to) in [
            // runway, first dash of the final, airway
            ([610.4, 409.6], [621.6, 410.4]),
            ([601.7, 409.0], [593.0, 408.4]),
            ([199.4, 481.1], [480.0, 382.7]),
        ] {
            assert!(lines.iter().any(|line| close(line, from, to)), "{from:?} {to:?}");
        }
        assert!(canvas.instances.iter().any(|instance| instance.kind == kind::GLYPH));

        // every letter and the runway are in a quiet area
        let mut quiet = Vec::new();
        quiet_areas(&mut quiet, &view, &chart, &shapes, &Layers::default(), &["SA"]);
        // the middle: a glyph has empty margins around its ink
        let is_quiet = |instance: &&Instance| quiet.iter().any(|area| area.contains(Pos2::from(instance.a).lerp(Pos2::from(instance.b), 0.5)));
        let drawn = canvas.instances.iter().filter(|instance| instance.kind == kind::GLYPH || instance.color == theme.runway.to_array());
        assert_eq!(drawn.clone().filter(is_quiet).count(), drawn.count());
        let names = |texts: &Layers| {
            let mut areas = Vec::new();
            quiet_areas(&mut areas, &view, &chart, &shapes, texts, &["SA"]);
            areas.len()
        };
        let layers = Layers { rings: false, sectors: false, points: false, ..Layers::default() };
        // the runway and its name; then the points on screen; then the neighbour and its frequency
        assert_eq!(names(&layers), 2);
        assert_eq!(names(&Layers { points: true, ..layers }), 4);
        assert_eq!(names(&Layers { sectors: true, ..layers }), 4);

        let mut bare = Canvas::default();
        draw(&mut bare, &view, &theme, &chart, &shapes, &layers, &["SA"]);
        assert!(bare.instances.len() < canvas.instances.len() / 2);

        // the brightness of a layer changes its colours alone
        let dim_points = Layers { brightness: Brightness { points: 20, ..Brightness::default() }, ..Layers::default() };
        let mut dim = Canvas::default();
        draw(&mut dim, &view, &theme, &chart, &shapes, &dim_points, &["SA"]);
        let count = |canvas: &Canvas, color: Color32| canvas.instances.iter().filter(|instance| instance.color == color.to_array()).count();
        assert_eq!(dim.instances.len(), canvas.instances.len());
        let [letters_before, letters_after] = [&canvas, &dim].map(|canvas| count(canvas, theme.map_text));
        assert!(letters_after > 0 && letters_after < letters_before, "the name of the airfield stays as it was: {letters_after} of {letters_before}");
        assert_eq!(count(&dim, theme.airway), 0);
        assert_eq!(count(&dim, theme.rings), count(&canvas, theme.rings));

        // far away from everything, nothing but rings is sent
        view.centre = nautical(900.0, 900.0);
        let mut far = Canvas::default();
        draw(&mut far, &view, &theme, &chart, &shapes, &layers, &["SA"]);
        assert!(far.instances.is_empty());
    }

    #[test]
    fn radars_are_masts_and_those_that_fly_are_aircraft() {
        let radar = |name: &str, antenna_altitude_m, state| RadarStatus { name: name.into(), antenna_altitude_m, state, ..RadarStatus::default() };
        let radars = [radar("EWR", 200.0, RadarState::Working), radar("LOST", 200.0, RadarState::Lost { since_s: 1.0 }), radar("E-3A", 9000.0, RadarState::Working)];
        let drawn = |radars: &[RadarStatus]| {
            let (mut canvas, mut areas) = (Canvas::default(), Vec::new());
            draw_radars(&mut canvas, &mut areas, &View::default(), &Theme::night(), &Chart::default(), radars, &Layers::default());
            (canvas.instances.iter().filter(|instance| instance.kind == kind::LINE).count(), areas.len())
        };
        // the mast and its name; two lines more once it is lost
        let (working, lost) = (drawn(&radars[..1]), drawn(&radars[1..2]));
        assert_eq!((working.1, lost.0), (2, working.0 + 2));
        assert_eq!(drawn(&radars[2..]), (0, 0));
        let layers = Layers::default();
        assert!(!layers.shows_radars(SymbolSet::Control) && layers.shows_radars(SymbolSet::Identity));
        assert!(!Layers { radars: Some(false), ..layers }.shows_radars(SymbolSet::Identity));
    }

    #[test]
    fn layers_of_a_former_or_damaged_settings_file_are_usable() {
        let damaged = Layers { brightness: Brightness { rings: 0, points: 255, ..Brightness::default() }, vector_length_s: 60_000, history_dots: 99, ..Layers::default() }.within_limits();
        assert_eq!((damaged.brightness.rings, damaged.brightness.points), (20, 150));
        assert_eq!((damaged.vector_length_s, damaged.history_dots), (300, picture::HISTORY_LENGTH as u8));
        assert_eq!(Layers::default().within_limits(), Layers::default());
    }
}
