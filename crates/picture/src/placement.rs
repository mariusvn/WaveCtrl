//! Where a chart lies on the flat map of a recording. A simulator flattens the Earth in its own way: its origin is anywhere, its north
//! turns away from the true one, and nobody says how. The recording gives places both ways, by longitude and latitude and flat: the
//! chart follows them.

use crate::geometry::{METRES_PER_NM, bearing_deg, distance_m};
use crate::{Chart, Flat};
use std::ops::{Add, Mul, Sub};

/// `[longitude, latitude]` in degrees, and the same place on the flat map.
pub type Anchor = ([f64; 2], Flat);

/// Beyond this from every anchor, the chart is of another part of the world.
const COVERED_M: f64 = 400_000.0;
/// The map is the chart's own when the places agree this well.
const SAME_MAP_M: f64 = 5.0;
/// An anchor is damage when it is this far from the others' opinion, and much farther than most.
const DAMAGED_ANCHOR_M: f64 = 50.0;
const FITS: usize = 3;
const MAX_TERMS: usize = 4;

// WGS84
const EQUATOR_RADIUS_M: f64 = 6_378_137.0;
const ECCENTRICITY: f64 = 0.081_819_190_842_622;

/// From the flat metres of a chart, which count from its own origin, to those of a recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placement {
    /// None: they are the same map.
    fit: Option<Fit>,
}

/// Maps of simulators keep angles, as nearly all maps do. From one such map to another there is a function of complex numbers, and a few
/// terms of its series are exact to a few metres over a theatre: offset, then turn and scale, then their change with distance.
#[derive(Clone, Debug, PartialEq)]
struct Fit {
    /// Of the chart: `[longitude, latitude]`.
    origin_deg: [f64; 2],
    /// Where `Tangent` touches the Earth.
    centre_deg: [f64; 2],
    /// Divides the coordinates, so that their powers stay near 1.
    scale_m: f64,
    terms: [Complex; MAX_TERMS],
}

impl Placement {
    /// None when the recording is not on this chart, or gives no place by longitude and latitude.
    pub fn of(chart: &Chart, anchors: &[Anchor]) -> Option<Placement> {
        if !covers(chart, anchors) {
            return None;
        }
        let origin_deg = origin_of(chart);
        let is_same = |(place, flat): &&Anchor| distance_m(chart_position(origin_deg, *place), *flat) < SAME_MAP_M;
        // a damaged line may have given a wrong one
        if anchors.iter().filter(is_same).count() * 10 >= anchors.len() * 9 {
            return Some(Placement::default());
        }
        let mut kept = anchors.to_vec();
        let mut fit = Fit::of(origin_deg, &kept)?;
        for _ in 1..FITS {
            let errors_m: Vec<f64> = kept.iter().map(|&(place, flat)| distance_m(fit.flat_of(place), flat)).collect();
            let mut sorted_m = errors_m.clone();
            sorted_m.sort_by(f64::total_cmp);
            let limit_m = (3.0 * sorted_m[sorted_m.len() / 2]).max(DAMAGED_ANCHOR_M);
            if sorted_m.last().is_some_and(|&worst_m| worst_m <= limit_m) {
                break;
            }
            let mut errors_m = errors_m.into_iter();
            kept.retain(|_| errors_m.next().is_some_and(|error_m| error_m <= limit_m));
            fit = Fit::of(origin_deg, &kept)?;
        }
        Some(Placement { fit: Some(fit) })
    }

    pub fn is_same_map(&self) -> bool {
        self.fit.is_none()
    }

    pub fn on_map(&self, on_chart: Flat) -> Flat {
        self.fit.as_ref().map_or(on_chart, |fit| fit.flat_of(place_of(fit.origin_deg, on_chart)))
    }

    /// The other way, for longitudes and latitudes (`Chart::latitude_longitude`).
    pub fn on_chart(&self, on_map: Flat) -> Flat {
        if self.fit.is_none() {
            return on_map;
        }
        const STEP_M: f64 = 100.0;
        const GOOD_M: f64 = 0.01;
        let mut position = [0.0, 0.0];
        // Newton's method: two maps of one theatre are nearly alike, and a few steps are enough
        for _ in 0..12 {
            let here = self.on_map(position);
            let missing = [on_map[0] - here[0], on_map[1] - here[1]];
            if missing[0].hypot(missing[1]) < GOOD_M {
                break;
            }
            let there = self.on_map([position[0], position[1] + STEP_M]);
            // a step north on the chart, as a complex number whose unit is north: the maps keep angles
            let (north, east) = ((there[1] - here[1]) / STEP_M, (there[0] - here[0]) / STEP_M);
            let squared = north * north + east * east;
            if squared == 0.0 {
                break;
            }
            position[0] += (missing[0] * north - missing[1] * east) / squared;
            position[1] += (missing[1] * north + missing[0] * east) / squared;
        }
        position
    }

    /// What turns a true bearing into one of the flat map there: minus the convergence of its grid.
    pub fn turn_deg(&self, on_chart: Flat) -> f64 {
        if self.fit.is_none() {
            return 0.0;
        }
        let there = self.on_map([on_chart[0], on_chart[1] + 1000.0]);
        (bearing_deg(self.on_map(on_chart), there) + 180.0).rem_euclid(360.0) - 180.0
    }

    /// The chart with everything where the recording has it. Bearings are then those of the flat map: the headings of the runways turn
    /// with it, and so does the variation, which leads from them to the magnetic ones.
    pub fn placed(&self, chart: &Chart) -> Chart {
        let mut placed = chart.clone();
        if self.fit.is_none() {
            return placed;
        }
        let place = |position: &mut Flat| *position = self.on_map(*position);
        placed.bullseye.iter_mut().for_each(place);
        placed.sea.iter_mut().chain(&mut placed.coast).chain(&mut placed.beacons).for_each(place);
        placed.points.iter_mut().for_each(|point| place(&mut point.position));
        placed.airfield_radars.iter_mut().for_each(|radar| place(&mut radar.position));
        for sector in &mut placed.sectors {
            sector.limits.iter_mut().for_each(place);
            // at the origin of the chart: its name is not drawn, and must stay so
            if sector.name_position != [0.0, 0.0] {
                place(&mut sector.name_position);
            }
        }
        for area in &mut placed.minimum_areas {
            area.limits.iter_mut().chain([&mut area.label_position]).for_each(place);
        }
        for airfield in &mut placed.airfields {
            let heading_deg = &mut airfield.runway.true_heading_deg;
            *heading_deg = (*heading_deg + self.turn_deg(airfield.position)).rem_euclid(360.0);
            place(&mut airfield.position);
        }
        // one for the whole theatre (PLAN.md, 3)
        placed.variation_deg += self.turn_deg([0.0, 0.0]);
        placed
    }
}

/// Whether something of the recording happens on the chart or near it.
pub fn covers(chart: &Chart, anchors: &[Anchor]) -> bool {
    let origin_deg = origin_of(chart);
    anchors.iter().any(|&(place, _)| distance_m([0.0, 0.0], chart_position(origin_deg, place)) < COVERED_M)
}

fn origin_of(chart: &Chart) -> [f64; 2] {
    [chart.origin_longitude, chart.origin_latitude]
}

/// A minute of latitude for each nautical mile, as `Chart::latitude_longitude` counts: this is how charts are written.
fn chart_position(origin_deg: [f64; 2], place: [f64; 2]) -> Flat {
    let across_deg = (place[0] - origin_deg[0] + 180.0).rem_euclid(360.0) - 180.0;
    [across_deg * 60.0 * origin_deg[1].to_radians().cos() * METRES_PER_NM, (place[1] - origin_deg[1]) * 60.0 * METRES_PER_NM]
}

fn place_of(origin_deg: [f64; 2], on_chart: Flat) -> [f64; 2] {
    let minutes = on_chart.map(|metres| metres / METRES_PER_NM);
    [origin_deg[0] + minutes[0] / (60.0 * origin_deg[1].to_radians().cos()), origin_deg[1] + minutes[1] / 60.0]
}

/// The stereographic plane that touches the Earth at a place: it keeps angles, and is nearly exact around there.
struct Tangent {
    longitude: f64,
    sine: f64,
    cosine: f64,
    diameter_m: f64,
}

/// Latitude, in radians, on the sphere where the ellipsoid lies without a change of angles.
fn conformal_latitude(latitude_deg: f64) -> f64 {
    let sine = latitude_deg.to_radians().sin();
    (sine.atanh() - ECCENTRICITY * (ECCENTRICITY * sine).atanh()).sinh().atan()
}

impl Tangent {
    fn at(centre_deg: [f64; 2]) -> Tangent {
        let (sine, cosine) = conformal_latitude(centre_deg[1]).sin_cos();
        let (true_sine, true_cosine) = centre_deg[1].to_radians().sin_cos();
        let normal_m = EQUATOR_RADIUS_M / (1.0 - (ECCENTRICITY * true_sine).powi(2)).sqrt();
        Tangent { longitude: centre_deg[0].to_radians(), sine, cosine, diameter_m: 2.0 * normal_m * true_cosine / cosine }
    }

    fn position(&self, place: [f64; 2]) -> Complex {
        let (sine, cosine) = conformal_latitude(place[1]).sin_cos();
        let (across_sine, across_cosine) = (place[0].to_radians() - self.longitude).sin_cos();
        let stretch_m = self.diameter_m / (1.0 + self.sine * sine + self.cosine * cosine * across_cosine);
        Complex { east: stretch_m * cosine * across_sine, north: stretch_m * (self.cosine * sine - self.sine * cosine * across_cosine) }
    }
}

impl Fit {
    /// Least squares over the anchors. None when there is none, or when they are all the same place several times.
    fn of(origin_deg: [f64; 2], anchors: &[Anchor]) -> Option<Fit> {
        let count = anchors.len() as f64;
        let first = anchors.first()?.0;
        // the shorter way round, should the theatre lie across the 180th meridian
        let across_deg = anchors.iter().map(|(place, _)| (place[0] - first[0] + 180.0).rem_euclid(360.0) - 180.0).sum::<f64>() / count;
        let centre_deg = [first[0] + across_deg, anchors.iter().map(|(place, _)| place[1]).sum::<f64>() / count];
        let tangent = Tangent::at(centre_deg);
        let positions: Vec<Complex> = anchors.iter().map(|&(place, _)| tangent.position(place)).collect();
        let spread_m = (positions.iter().map(|position| position.squared()).sum::<f64>() / count).sqrt();

        // few places, or places close together, say nothing of what is far from them
        let term_count = match (anchors.len(), spread_m) {
            (8.., 15_000.0..) => 4,
            (5.., 3_000.0..) => 3,
            (2.., 1.0..) => 2,
            _ => 1,
        };
        let scale_m = spread_m.max(1.0);
        let mut equations = [[Complex::ZERO; MAX_TERMS + 1]; MAX_TERMS];
        for (position, &(_, flat)) in positions.iter().zip(anchors) {
            let powers = powers_of(position.scaled(1.0 / scale_m));
            let target = Complex { east: flat[0], north: flat[1] };
            for (row, equation) in equations.iter_mut().enumerate().take(term_count) {
                for column in 0..term_count {
                    equation[column] = equation[column] + powers[row].conjugate() * powers[column];
                }
                equation[MAX_TERMS] = equation[MAX_TERMS] + powers[row].conjugate() * target;
            }
        }
        let mut terms = solve(&mut equations, term_count)?;
        if term_count == 1 {
            // nothing tells how it is turned: taken as true
            terms[1] = Complex { east: scale_m, north: 0.0 };
        }
        Some(Fit { origin_deg, centre_deg, scale_m, terms })
    }

    fn flat_of(&self, place: [f64; 2]) -> Flat {
        let powers = powers_of(Tangent::at(self.centre_deg).position(place).scaled(1.0 / self.scale_m));
        let sum = self.terms.iter().zip(powers).fold(Complex::ZERO, |sum, (&term, power)| sum + term * power);
        [sum.east, sum.north]
    }
}

/// Gauss's elimination on the first `count` lines; the last column holds the right-hand side.
fn solve(equations: &mut [[Complex; MAX_TERMS + 1]; MAX_TERMS], count: usize) -> Option<[Complex; MAX_TERMS]> {
    for step in 0..count {
        let pivot = (step..count).max_by(|&a, &b| equations[a][step].squared().total_cmp(&equations[b][step].squared()))?;
        equations.swap(step, pivot);
        let line = equations[step];
        // powers of numbers around 1: only places that are all alike give so little
        if line[step].squared() < 1e-18 {
            return None;
        }
        for (row, equation) in equations.iter_mut().enumerate().take(count) {
            if row != step {
                let factor = equation[step] * line[step].inverse();
                for (value, &known) in equation.iter_mut().zip(&line) {
                    *value = *value - factor * known;
                }
            }
        }
    }
    let mut terms = [Complex::ZERO; MAX_TERMS];
    for (row, term) in terms.iter_mut().enumerate().take(count) {
        *term = equations[row][MAX_TERMS] * equations[row][row].inverse();
    }
    Some(terms)
}

fn powers_of(value: Complex) -> [Complex; MAX_TERMS] {
    let squared = value * value;
    [Complex { east: 1.0, north: 0.0 }, value, squared, squared * value]
}

/// A position as a complex number: multiplying turns and stretches. East is the real part.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Complex {
    east: f64,
    north: f64,
}

impl Complex {
    const ZERO: Complex = Complex { east: 0.0, north: 0.0 };

    fn squared(self) -> f64 {
        self.east * self.east + self.north * self.north
    }

    fn scaled(self, factor: f64) -> Complex {
        Complex { east: self.east * factor, north: self.north * factor }
    }

    fn conjugate(self) -> Complex {
        Complex { east: self.east, north: -self.north }
    }

    fn inverse(self) -> Complex {
        self.conjugate().scaled(1.0 / self.squared())
    }
}

impl Add for Complex {
    type Output = Complex;
    fn add(self, other: Complex) -> Complex {
        Complex { east: self.east + other.east, north: self.north + other.north }
    }
}

impl Sub for Complex {
    type Output = Complex;
    fn sub(self, other: Complex) -> Complex {
        Complex { east: self.east - other.east, north: self.north - other.north }
    }
}

impl Mul for Complex {
    type Output = Complex;
    fn mul(self, other: Complex) -> Complex {
        Complex { east: self.east * other.east - self.north * other.north, north: self.east * other.north + self.north * other.east }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Airfield, Runway};

    /// Western Georgia as DCS flattens it: a transverse Mercator around 33° E, by which Senaki is at U = 647 km, V = -282 km.
    const CAUCASUS: [Anchor; 12] = [
        ([41.2, 43.0], [569_008.30, -204_557.87]),
        ([40.6, 43.3], [517_030.19, -175_855.58]),
        ([41.9, 42.6], [630_836.60, -243_159.89]),
        ([42.4, 42.2], [676_859.79, -283_149.41]),
        ([42.7, 42.9], [692_663.73, -202_529.23]),
        ([43.3, 42.1], [752_619.82, -285_590.97]),
        ([41.6, 41.6], [617_473.56, -356_879.52]),
        ([44.0, 42.7], [801_849.97, -211_556.14]),
        ([42.06, 42.24], [648_279.61, -281_770.78]),
        ([40.0, 43.8], [463_641.70, -124_583.62]),
        ([43.0, 43.6], [707_780.14, -121_828.41]),
        ([41.0, 42.2], [561_153.18, -295_043.85]),
    ];

    fn chart() -> Chart {
        let airfield = |name: &str, position: Flat| {
            let runway = Runway { name: "09".into(), true_heading_deg: 94.0, length_ft: 7860.0, glide_path_deg: 3.0, decision_altitude_ft: 243.0 };
            Airfield { name: name.into(), code: name.into(), position: position.map(|nm| nm * METRES_PER_NM), elevation_ft: 43.0, runway, pattern: Default::default() }
        };
        let airfields = vec![airfield("Senaki", [0.0, 0.0]), airfield("Kobuleti", [-8.306564, -18.6])];
        Chart { origin_latitude: 42.24, origin_longitude: 42.05, variation_deg: 6.5, airfields, bullseye: Some([0.0, 0.0]), ..Chart::default() }
    }

    fn is_near(position: Flat, expected: Flat, margin_m: f64) -> bool {
        distance_m(position, expected) < margin_m
    }

    #[test]
    fn the_chart_goes_where_dcs_has_its_airfields() {
        let placement = Placement::of(&chart(), &CAUCASUS).unwrap();
        assert!(!placement.is_same_map());
        let placed = placement.placed(&chart());
        // DCS's own Senaki, whose reference point is some 100 m from that of the chart
        assert!(is_near(placed.airfields[0].position, [647_369.0, -281_713.0], 250.0), "{:?}", placed.airfields[0]);
        assert!(is_near(placed.airfields[0].position, [647_453.6, -281_859.3], 1.0), "{:?}", placed.airfields[0]);
        assert!(is_near(placed.airfields[1].position, [635_609.2, -317_955.7], 1.0), "{:?}", placed.airfields[1]);
        assert_eq!(placed.bullseye, Some(placed.airfields[0].position));
        // the grid there is turned by 6.11 degrees: 94 true is 87.9 on the map
        assert!((placed.airfields[0].runway.true_heading_deg - 87.89).abs() < 0.02, "{:?}", placed.airfields[0].runway);
        assert!((placed.variation_deg - 0.39).abs() < 0.02, "{}", placed.variation_deg);
        // a magnetic heading is the same whichever way it is reached
        let magnetic_deg = placed.airfields[0].runway.true_heading_deg - placed.variation_deg;
        assert!((magnetic_deg - (94.0 - 6.5)).abs() < 1e-6);
        let back = placement.on_chart(placed.airfields[1].position);
        assert!(is_near(back, chart().airfields[1].position, 0.1), "{back:?}");
    }

    #[test]
    fn a_damaged_anchor_moves_nothing() {
        let mut anchors = CAUCASUS.to_vec();
        anchors[3].1 = [0.0, 0.0];
        let placement = Placement::of(&chart(), &anchors).unwrap();
        assert!(is_near(placement.on_map([0.0, 0.0]), [647_453.6, -281_859.3], 5.0), "{:?}", placement.on_map([0.0, 0.0]));
    }

    #[test]
    fn a_map_that_counts_like_the_chart_is_left_alone() {
        let origin_deg = [42.05, 42.24];
        let anchors: Vec<Anchor> = CAUCASUS.iter().map(|&(place, _)| (place, chart_position(origin_deg, place).map(|metres| (metres * 10.0).round() / 10.0))).collect();
        let placement = Placement::of(&chart(), &anchors).unwrap();
        assert!(placement.is_same_map());
        assert_eq!(placement.placed(&chart()), chart());
        assert_eq!((placement.on_chart([5.0, 6.0]), placement.turn_deg([0.0, 0.0])), ([5.0, 6.0], 0.0));
    }

    #[test]
    fn few_anchors_still_place_and_none_does_not() {
        let near = |anchors: &[Anchor], margin_m: f64| is_near(Placement::of(&chart(), anchors).unwrap().on_map([0.0, 0.0]), [647_453.6, -281_859.3], margin_m);
        assert!(near(&CAUCASUS[8..9], 200.0) && near(&CAUCASUS[2..4], 200.0) && near(&CAUCASUS[..6], 100.0));
        assert_eq!(Placement::of(&chart(), &[]), None);
        // Syria is not on it
        assert_eq!(Placement::of(&chart(), &[([36.0, 35.0], [0.0, 0.0])]), None);
    }

    /// At the origin of the chart, the name of a sector is not drawn: moved with the rest, all of them would be written over Senaki.
    #[test]
    fn a_sector_without_a_place_for_its_name_still_has_none() {
        let sector = |name_position| crate::chart::Sector { name: "Tower".into(), code: "TW".into(), frequency: "124.000".into(), limits: Vec::new(), name_position };
        let chart = Chart { origin_latitude: 42.24, origin_longitude: 42.05, sectors: vec![sector([0.0, 0.0]), sector([5000.0, 0.0])], ..Chart::default() };
        let anchors: Vec<Anchor> = [[42.0, 42.2], [42.1, 42.2], [42.0, 42.3], [42.1, 42.3], [42.05, 42.25]].map(|[longitude, latitude]| ([longitude, latitude], [600_000.0 + longitude * 82_000.0, latitude * 111_000.0])).to_vec();
        let placed = Placement::of(&chart, &anchors).unwrap().placed(&chart);
        assert_eq!(placed.sectors[0].name_position, [0.0, 0.0]);
        assert!(placed.sectors[1].name_position[0] > 600_000.0);
    }
}
