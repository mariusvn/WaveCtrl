//! The published map under the traffic: sea, sectors, rings, airfields, airways, points. Sizes and distances are those of the mock-ups
//! (`docs/mockups/source/Main.html`).

use crate::canvas::{Canvas, text_width};
use crate::theme::Theme;
use crate::view::View;
use egui::{Color32, Pos2, Stroke, vec2};
use picture::Flat;
use picture::chart::{Airfield, Chart};
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, offset};
use serde::{Deserialize, Serialize};

/// What the controller chose to see.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layers {
    pub relief: bool,
    pub rings: bool,
    /// Limits, minimum levels, names of the neighbours.
    pub sectors: bool,
    /// Points, beacons and airways.
    pub points: bool,
    pub history: bool,
    pub vectors: bool,
}

impl Default for Layers {
    fn default() -> Layers {
        Layers { relief: true, rings: true, sectors: true, points: true, history: true, vectors: true }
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
}

struct SectorShape {
    surface: Vec<[Flat; 3]>,
    title: String,
}

impl MapShapes {
    pub fn new(chart: &Chart) -> MapShapes {
        let sector_shape = |sector: &picture::chart::Sector| SectorShape { surface: triangles(&sector.limits), title: sector.name.to_uppercase() };
        MapShapes {
            rings_centre: [0.0, 0.0],
            sea: triangles(&chart.sea),
            sectors: chart.sectors.iter().map(sector_shape).collect(),
            airways: chart.airways.iter().filter_map(|(one, other)| Some([chart.point(one)?, chart.point(other)?])).collect(),
        }
    }
}

/// `shapes` was made from the same `chart`. `own_sector`: the code of the sector the controller holds.
pub fn draw(canvas: &mut Canvas, view: &View, theme: &Theme, chart: &Chart, shapes: &MapShapes, layers: &Layers, own_sector: &str) {
    fill(canvas, view, &shapes.sea, theme.sea);
    if layers.sectors {
        for (sector, shape) in chart.sectors.iter().zip(&shapes.sectors) {
            if sector.code == own_sector {
                fill(canvas, view, &shape.surface, theme.own_sector);
            }
        }
    }
    canvas.clipped_polyline(chart.coast.iter().map(|&position| view.to_screen(position)), Stroke::new(1.2_f32, theme.coast), None, view.rect);
    if layers.sectors {
        sector_limits(canvas, view, theme, chart);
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
        neighbour_names(canvas, view, theme, chart, shapes, own_sector);
    }
    if layers.points {
        points(canvas, view, theme, chart);
    }
}

/// Below this many points per nautical mile, names would lie on each other.
const NAMES_FROM: f32 = 2.5;

fn fill(canvas: &mut Canvas, view: &View, surface: &[[Flat; 3]], color: Color32) {
    for triangle in surface {
        let corners = triangle.map(|corner| view.to_screen(corner));
        if egui::Rect::from_points(&corners).intersects(view.rect) {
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
        let label = view.to_screen(area.label_position);
        if view.is_visible(label, 20.0) && view.points_per_nm() > NAMES_FROM {
            canvas.centred_text(label + vec2(0.0, 4.0), &area.level.to_string(), 13.0, false, theme.area_text);
        }
    }
    for sector in &chart.sectors {
        outline(canvas, view, &sector.limits, theme.sector_line, Some([9.0, 5.0]));
    }
}

/// Nautical miles between two rings, so that they stay at least 50 points apart.
fn ring_spacing_nm(points_per_nm: f32) -> u32 {
    let spacings = [2, 5, 10, 20, 50, 100, 200];
    spacings.into_iter().find(|&spacing| spacing as f32 * points_per_nm >= 50.0).unwrap_or(200)
}

fn rings(canvas: &mut Canvas, view: &View, theme: &Theme, centre: Flat) {
    let spacing_nm = ring_spacing_nm(view.points_per_nm());
    let spacing = spacing_nm as f32 * view.points_per_nm();
    let centre = view.to_screen(centre);
    let (away, half_diagonal) = (centre.distance(view.rect.center()), view.rect.size().length() / 2.0);
    let first = ((away - half_diagonal) / spacing).max(1.0) as u32;
    let last = ((away + half_diagonal) / spacing) as u32;
    for i in first..=last {
        let radius = i as f32 * spacing;
        canvas.large_ring(centre, radius, 1.0, theme.rings, view.rect);
        let label = centre + vec2(4.0, -radius - 4.0);
        if i % 2 == 0 && view.is_visible(label, 30.0) {
            canvas.text(label, &(i * spacing_nm).to_string(), 10.5, false, theme.ring_text);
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
    // its true size, or the least that reads as a runway
    let direction = view.direction_to_screen(offset([0.0, 0.0], heading_deg, 1000.0)).normalized();
    let half_length = (airfield.runway.length_ft * METRES_PER_FOOT / 2.0 / view.metres_per_point).max(5.5) as f32;
    let width = (RUNWAY_WIDTH_M / view.metres_per_point).max(3.5) as f32;
    canvas.line(centre - direction * half_length, centre + direction * half_length, width, theme.runway);
    if points_per_nm > NAMES_FROM {
        canvas.text(centre + vec2(11.0, 17.0), &airfield.name, 12.0, false, theme.map_text);
    }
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

fn neighbour_names(canvas: &mut Canvas, view: &View, theme: &Theme, chart: &Chart, shapes: &MapShapes, own_sector: &str) {
    const SPACING: f32 = 1.5;
    if view.points_per_nm() < NAMES_FROM {
        return;
    }
    for (sector, shape) in chart.sectors.iter().zip(&shapes.sectors) {
        let place = view.to_screen(sector.name_position);
        // the chart leaves at its origin the names it does not place
        if sector.code == own_sector || sector.name_position == [0.0, 0.0] || !view.is_visible(place, 150.0) {
            continue;
        }
        let width = text_width(&shape.title, 11.0) + SPACING * shape.title.chars().count() as f32;
        canvas.spaced_text(place - vec2(width / 2.0, 0.0), &shape.title, 11.0, false, theme.sector_name, SPACING);
        canvas.centred_text(place + vec2(0.0, 15.0), &sector.frequency, 10.0, false, theme.sector_name);
    }
}

fn points(canvas: &mut Canvas, view: &View, theme: &Theme, chart: &Chart) {
    let has_names = view.points_per_nm() > NAMES_FROM;
    for point in &chart.points {
        let centre = view.to_screen(point.position);
        if !view.is_visible(centre, 60.0) {
            continue;
        }
        let corners = [vec2(0.0, -6.0), vec2(5.0, 3.0), vec2(-5.0, 3.0), vec2(0.0, -6.0)].map(|corner| centre + corner);
        canvas.polyline(&corners, 1.0, theme.map_text);
        if has_names {
            canvas.text(centre + vec2(9.0, 3.0), &point.name, 11.0, false, theme.map_text);
        }
    }
    for &beacon in &chart.beacons {
        let centre = view.to_screen(beacon);
        if view.is_visible(centre, 10.0) {
            canvas.ring(centre, 6.0, 1.0, theme.map_text);
            canvas.ring(centre, 1.5, 1.0, theme.map_text);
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
    use picture::chart::{Point, Runway, Sector};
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

    fn close(instance: &Instance, from: [f32; 2], to: [f32; 2]) -> bool {
        let near = |one: [f32; 2], other: [f32; 2]| (one[0] - other[0]).abs() < 0.2 && (one[1] - other[1]).abs() < 0.2;
        near(instance.a, from) && near(instance.b, to)
    }

    #[test]
    fn the_map_stands_where_the_mock_up_has_it() {
        let nautical = |east: f64, north: f64| [east * METRES_PER_NM, north * METRES_PER_NM];
        let runway = Runway { name: "09".into(), true_heading_deg: 94.0, length_ft: 7860.0, glide_path_deg: 3.0, decision_altitude_ft: 243.0 };
        let chart = Chart {
            airfields: vec![Airfield { name: "Senaki".into(), code: "SNK".into(), position: [0.0, 0.0], elevation_ft: 43.0, runway }],
            points: vec![Point { name: "LANOR".into(), position: nautical(-48.86, -8.52) }, Point { name: "OSTIR".into(), position: nautical(-14.66, 3.48) }],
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
        draw(&mut canvas, &view, &theme, &chart, &shapes, &Layers::default(), "SA");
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

        let mut bare = Canvas::default();
        let layers = Layers { rings: false, sectors: false, points: false, ..Layers::default() };
        draw(&mut bare, &view, &theme, &chart, &shapes, &layers, "SA");
        assert!(bare.instances.len() < canvas.instances.len() / 2);
        // far away from everything, nothing but rings is sent
        view.centre = nautical(900.0, 900.0);
        let mut far = Canvas::default();
        draw(&mut far, &view, &theme, &chart, &shapes, &layers, "SA");
        assert!(far.instances.is_empty());
    }
}
