//! Where a chart lies on the flat map of a recording. A simulator flattens the Earth in its own way: its origin is anywhere, its north
//! turns away from the true one, and nobody says how. The recording gives places both ways, by longitude and latitude and flat: the
//! chart follows them.

use crate::geometry::{METRES_PER_NM, bearing_deg, distance_m};
use crate::{Chart, Flat};
use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Sub};

/// `[longitude, latitude]` in degrees, and the same place on the flat map.
pub type Anchor = ([f64; 2], Flat);

/// Beyond this from every anchor, the chart is of another part of the world.
const COVERED_M: f64 = 400_000.0;
/// The map is the chart's own when the places agree this well.
const SAME_MAP_M: f64 = 5.0;
/// An anchor is damage when it is this far from the others' opinion, and much farther than most.
const DAMAGED_ANCHOR_M: f64 = 50.0;
const MAX_TERMS: usize = 4;
/// A straight map leaves the curved one by at most this, times the square of the distance: twice what a transverse Mercator does 900 km
/// from its middle.
const BEND_PER_M: f64 = 2e-8;
/// Flat maps are in metres: none stretches more.
const GREATEST_STRETCH: f64 = 0.03;
/// What a projection of the known kind leaves between an anchor and its place: the digits that a recording rounds.
const PROJECTED_M: f64 = 10.0;
/// Two places farther apart than this tell two projections apart.
const TELLING_M: f64 = 500.0;
/// Anchors taken by pairs to find most of them in agreement; every other one is heard too.
const MOST_PAIRED: usize = 24;

// WGS84
const EQUATOR_RADIUS_M: f64 = 6_378_137.0;
const ECCENTRICITY: f64 = 0.081_819_190_842_622;
/// Of the zones of UTM, whose middles are 6 degrees of longitude apart.
const UTM_SCALE: f64 = 0.9996;
/// How far from a theatre the middle of its zone may be: that of the Caucasus is Crimea's.
const ZONE_WITHIN_DEG: f64 = 30.0;

/// From the flat metres of a chart, which count from its own origin, to those of a recording.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// Of the chart: `[longitude, latitude]`.
    origin_deg: [f64; 2],
    /// None: they are the same map.
    rule: Option<Rule>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Rule {
    Zone(Zone),
    Fit(Fit),
}

/// DCS flattens each theatre by the transverse Mercator of a zone of UTM, not always the nearest one, and counts from an origin of its own.
/// Known from a few places, it is exact everywhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Zone {
    middle_deg: f64,
    /// Added to what the projection gives.
    offset: Flat,
}

/// For any other flat map. Maps of simulators keep angles, as nearly all maps do. From one such map to another there is a function of
/// complex numbers, and a few terms of its series are exact to a few metres over a theatre: offset, then turn and scale, then their change
/// with distance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Fit {
    /// Where `Tangent` touches the Earth.
    centre_deg: [f64; 2],
    /// Divides the coordinates, so that their powers stay near 1.
    scale_m: f64,
    terms: [Complex; MAX_TERMS],
}

impl Placement {
    /// None when the recording is not on this chart, or gives no place by longitude and latitude.
    pub fn of(chart: &Chart, anchors: &[Anchor]) -> Option<Placement> {
        if covers(chart, anchors) { Placement::fitted(chart, anchors) } else { None }
    }

    /// Same, for a chart known to be the right one: a theatre may be larger than what `covers` accepts. None when the anchors contradict
    /// each other so much that nothing can be said: better no chart than one in a wrong place.
    pub fn fitted(chart: &Chart, anchors: &[Anchor]) -> Option<Placement> {
        let origin_deg = origin_of(chart);
        let is_same = |(place, flat): &&Anchor| distance_m(chart_position(origin_deg, *place), *flat) < SAME_MAP_M;
        let other_count = anchors.len() - anchors.iter().filter(is_same).count();
        // a damaged line may have given a wrong one
        if !anchors.is_empty() && (other_count * 10 <= anchors.len() || other_count == 1 && anchors.len() > 2) {
            return Some(Placement::default());
        }
        let rule = Zone::of(anchors).map(Rule::Zone).or_else(|| Fit::without_damage(anchors).map(Rule::Fit))?;
        Some(Placement { origin_deg, rule: Some(rule) })
    }

    pub fn is_same_map(&self) -> bool {
        self.rule.is_none()
    }

    pub fn on_map(&self, on_chart: Flat) -> Flat {
        match &self.rule {
            None => on_chart,
            Some(Rule::Zone(zone)) => zone.flat_of(place_of(self.origin_deg, on_chart)),
            Some(Rule::Fit(fit)) => fit.flat_of(place_of(self.origin_deg, on_chart)),
        }
    }

    /// The other way, for longitudes and latitudes (`Chart::latitude_longitude`).
    pub fn on_chart(&self, on_map: Flat) -> Flat {
        self.on_chart_from(on_map, [0.0, 0.0])
    }

    /// Same, from a guess: near the answer, it is found sooner.
    pub fn on_chart_from(&self, on_map: Flat, guess: Flat) -> Flat {
        if self.is_same_map() {
            return on_map;
        }
        const STEP_M: f64 = 100.0;
        const GOOD_M: f64 = 0.01;
        let mut position = guess;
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
        if self.is_same_map() {
            return 0.0;
        }
        let there = self.on_map([on_chart[0], on_chart[1] + 1000.0]);
        (bearing_deg(self.on_map(on_chart), there) + 180.0).rem_euclid(360.0) - 180.0
    }

    /// The chart with everything where the recording has it. Bearings are then those of the flat map: the headings of the runways turn
    /// with it, and so does the variation, which leads from them to the magnetic ones.
    pub fn placed(&self, chart: &Chart) -> Chart {
        let mut placed = chart.clone();
        if self.is_same_map() {
            return placed;
        }
        let place = |position: &mut Flat| *position = self.on_map(*position);
        placed.bullseye.iter_mut().for_each(place);
        placed.sea.iter_mut().chain(&mut placed.coast).flatten().chain(&mut placed.beacons).for_each(place);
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
            let turn_deg = self.turn_deg(airfield.position);
            let others = airfield.other_runways.iter_mut().map(|end| (&mut end.centre, &mut end.runway));
            for (centre, runway) in others.chain([(&mut airfield.position, &mut airfield.runway)]) {
                runway.true_heading_deg = (runway.true_heading_deg + turn_deg).rem_euclid(360.0);
                place(centre);
            }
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

impl Zone {
    /// The zone that puts most of the anchors at one distance from their flat positions; none when that is not most of all.
    fn of(anchors: &[Anchor]) -> Option<Zone> {
        let middle_of = |mut values: Vec<f64>| {
            values.sort_by(f64::total_cmp);
            values.get(values.len() / 2).copied()
        };
        let longitude_deg = middle_of(anchors.iter().map(|(place, _)| place[0]).collect())?;
        let mut best: Option<(usize, f64, Zone)> = None;
        for zone in 0..60 {
            let middle_deg = f64::from(zone) * 6.0 - 177.0;
            if ((longitude_deg - middle_deg + 180.0).rem_euclid(360.0) - 180.0).abs() > ZONE_WITHIN_DEG {
                continue;
            }
            let projected: Vec<Flat> = anchors.iter().map(|&(place, _)| transverse_mercator(middle_deg, place)).collect();
            let offset_on = |axis: usize| middle_of(projected.iter().zip(anchors).map(|(projected, (_, flat))| flat[axis] - projected[axis]).collect());
            let zone = Zone { middle_deg, offset: [offset_on(0)?, offset_on(1)?] };
            let error_m = |projected: Flat, flat: Flat| (projected[0] + zone.offset[0] - flat[0]).hypot(projected[1] + zone.offset[1] - flat[1]);
            let good: Vec<(Flat, f64)> = projected.iter().zip(anchors).map(|(&projected, &(_, flat))| (projected, error_m(projected, flat))).filter(|(_, error_m)| *error_m < PROJECTED_M).collect();
            let reach_m = good.iter().map(|(there, _)| distance_m(good[0].0, *there)).fold(0.0, f64::max);
            let mean_m = good.iter().map(|(_, error_m)| error_m).sum::<f64>() / good.len().max(1) as f64;
            let is_best = best.as_ref().is_none_or(|(count, least_m, _)| good.len() > *count || good.len() == *count && mean_m < *least_m);
            if reach_m > TELLING_M && good.len() * 2 > anchors.len() && is_best {
                best = Some((good.len(), mean_m, zone));
            }
        }
        best.map(|(_, _, zone)| zone)
    }

    fn flat_of(&self, place: [f64; 2]) -> Flat {
        let projected = transverse_mercator(self.middle_deg, place);
        [projected[0] + self.offset[0], projected[1] + self.offset[1]]
    }
}

/// East of the middle of a zone and north of the equator, in metres. Krüger's series, exact to a millimetre over any theatre.
fn transverse_mercator(middle_deg: f64, place: [f64; 2]) -> Flat {
    // third flattening of WGS84
    const N: f64 = 0.001_679_220_386_383_7;
    const RECTIFYING_RADIUS_M: f64 = EQUATOR_RADIUS_M / (1.0 + N) * (1.0 + N * N / 4.0);
    const SERIES: [f64; 3] = [N / 2.0 - 2.0 * N * N / 3.0 + 5.0 * N * N * N / 16.0, 13.0 * N * N / 48.0 - 3.0 * N * N * N / 5.0, 61.0 * N * N * N / 240.0];
    let (sine, cosine) = conformal_latitude(place[1]).sin_cos();
    let (across_sine, across_cosine) = (place[0] - middle_deg).to_radians().sin_cos();
    let (north, east) = (sine.atan2(cosine * across_cosine), (cosine * across_sine).atanh());
    let (mut north_sum, mut east_sum) = (north, east);
    for (factor, twice) in SERIES.into_iter().zip([2.0, 4.0, 6.0]) {
        north_sum += factor * (twice * north).sin() * (twice * east).cosh();
        east_sum += factor * (twice * north).cos() * (twice * east).sinh();
    }
    [east_sum, north_sum].map(|angle| angle * UTM_SCALE * RECTIFYING_RADIUS_M)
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

/// The largest group of anchors that one straight map (moved, turned, hardly stretched) brings together, but for the bend of a curved one.
/// None when every two of them contradict each other.
fn agreeing(anchors: &[Anchor]) -> Option<Vec<Anchor>> {
    if anchors.len() < 2 {
        return (!anchors.is_empty()).then(|| anchors.to_vec());
    }
    // the middle one: a wrong place must not pull the plane to the other side of the Earth
    let middle = |axis: usize| {
        let mut values: Vec<f64> = anchors.iter().map(|(place, _)| place[axis]).collect();
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    };
    let tangent = Tangent::at([middle(0), middle(1)]);
    let both: Vec<(Complex, Complex)> = anchors.iter().map(|&(place, flat)| (tangent.position(place), Complex::of(flat))).collect();
    let paired: Vec<(Complex, Complex)> = both.iter().copied().step_by(both.len().div_ceil(MOST_PAIRED)).collect();
    let mut best: Option<(usize, f64, Complex, Complex)> = None;
    let mut is_any_pair_apart = false;
    for (i, &(one, one_flat)) in paired.iter().enumerate() {
        for &(other, other_flat) in &paired[i + 1..] {
            let between = other - one;
            // too close, they say nothing of the direction
            if between.squared() < 100.0 {
                continue;
            }
            is_any_pair_apart = true;
            let turn = (other_flat - one_flat) * between.inverse();
            if (turn.squared().sqrt() - 1.0).abs() > GREATEST_STRETCH {
                continue;
            }
            let offset = one_flat - turn * one;
            let (mut count, mut sum_m) = (0, 0.0);
            for pair in &both {
                if let Some(error_m) = agreement_m(pair, one, offset, turn) {
                    count += 1;
                    sum_m += error_m;
                }
            }
            if best.is_none_or(|(most, least_m, ..)| count > most || count == most && sum_m < least_m) {
                best = Some((count, sum_m, one, turn));
            }
        }
    }
    let Some((count, _, one, turn)) = best else {
        // all in one place: any of them will do
        return (!is_any_pair_apart).then(|| anchors[..1].to_vec());
    };
    // two agree by themselves: among many, this is chance
    if count * 2 < anchors.len() {
        return None;
    }
    let one_flat = both.iter().find(|(position, _)| *position == one)?.1;
    let offset = one_flat - turn * one;
    Some(anchors.iter().zip(&both).filter(|(_, pair)| agreement_m(pair, one, offset, turn).is_some()).map(|(anchor, _)| *anchor).collect())
}

/// How far the straight map, exact around `centre`, is from an anchor; none when the bend of a map cannot explain it.
fn agreement_m(&(position, flat): &(Complex, Complex), centre: Complex, offset: Complex, turn: Complex) -> Option<f64> {
    let error_m = (offset + turn * position - flat).squared().sqrt();
    (error_m < DAMAGED_ANCHOR_M + BEND_PER_M * (position - centre).squared()).then_some(error_m)
}

impl Fit {
    fn without_damage(anchors: &[Anchor]) -> Option<Fit> {
        // first those that one straight map brings together: a curve could bend itself to a wrong one
        let mut kept = agreeing(anchors)?;
        let mut fit = Fit::of(&kept)?;
        for _ in 0..kept.len() / 4 {
            let errors_m = fit.errors_without_each_m(&kept);
            let mut sorted_m = errors_m.clone();
            sorted_m.sort_by(f64::total_cmp);
            let limit_m = (3.0 * sorted_m[sorted_m.len() / 2]).max(DAMAGED_ANCHOR_M);
            let (worst, worst_m) = errors_m.into_iter().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
            if worst_m <= limit_m {
                break;
            }
            kept.remove(worst);
            fit = Fit::of(&kept)?;
        }
        Some(fit)
    }

    /// For each anchor, how far it is from where the others alone would put it, or nearly: a wrong one draws the curve to itself, and
    /// looks better than it is.
    fn errors_without_each_m(&self, anchors: &[Anchor]) -> Vec<f64> {
        let tangent = Tangent::at(self.centre_deg);
        let term_count = self.terms.iter().rposition(|term| *term != Complex::ZERO).map_or(1, |last| last + 1);
        let powers: Vec<[Complex; MAX_TERMS]> = anchors.iter().map(|&(place, _)| powers_of(tangent.position(place).scaled(1.0 / self.scale_m))).collect();
        let mut sums = [[Complex::ZERO; MAX_TERMS + 1]; MAX_TERMS];
        for powers in &powers {
            for row in 0..term_count {
                for column in 0..term_count {
                    sums[row][column] = sums[row][column] + powers[row].conjugate() * powers[column];
                }
            }
        }
        let error_m = |powers: &[Complex; MAX_TERMS], flat: Flat| {
            let away_m = (self.sum(powers) - Complex::of(flat)).squared().sqrt();
            // the share of its own word in what is said of it
            let mut equations = sums;
            for (row, equation) in equations.iter_mut().enumerate().take(term_count) {
                equation[MAX_TERMS] = powers[row].conjugate();
            }
            let share = solve(&mut equations, term_count).map_or(0.0, |weights| weights.iter().zip(powers).fold(Complex::ZERO, |sum, (&weight, &power)| sum + weight * power).east);
            away_m / (1.0 - share).max(0.01)
        };
        powers.iter().zip(anchors).map(|(powers, &(_, flat))| error_m(powers, flat)).collect()
    }

    fn sum(&self, powers: &[Complex; MAX_TERMS]) -> Complex {
        self.terms.iter().zip(powers).fold(Complex::ZERO, |sum, (&term, &power)| sum + term * power)
    }

    /// Least squares over the anchors. None when there is none, or when they are all the same place several times.
    fn of(anchors: &[Anchor]) -> Option<Fit> {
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
            let target = Complex::of(flat);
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
        Some(Fit { centre_deg, scale_m, terms })
    }

    fn flat_of(&self, place: [f64; 2]) -> Flat {
        let sum = self.sum(&powers_of(Tangent::at(self.centre_deg).position(place).scaled(1.0 / self.scale_m)));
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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Complex {
    east: f64,
    north: f64,
}

impl Complex {
    const ZERO: Complex = Complex { east: 0.0, north: 0.0 };

    fn of(flat: Flat) -> Complex {
        Complex { east: flat[0], north: flat[1] }
    }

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
            Airfield { name: name.into(), code: name.into(), position: position.map(|nm| nm * METRES_PER_NM), elevation_ft: 43.0, runway, other_runways: Vec::new(), pattern: Default::default() }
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
        let senaki = [647_453.6, -281_859.3];
        // every one in turn, by a flat position or by a place, far away or by a few hundred metres
        for count in [4, 6, 8, CAUCASUS.len()] {
            for damaged in 0..count {
                let mut wrong = [CAUCASUS[..count].to_vec(), CAUCASUS[..count].to_vec(), CAUCASUS[..count].to_vec(), CAUCASUS[..count].to_vec()];
                wrong[0][damaged].1 = [0.0, 0.0];
                wrong[1][damaged].1[0] += 20_000.0;
                wrong[2][damaged].1[1] -= 3000.0;
                wrong[3][damaged].0 = [0.0, 0.0];
                // the curve is known only by enough of them
                let margin_m = if count < 6 { 100.0 } else { 10.0 };
                for (kind, anchors) in wrong.iter().enumerate() {
                    let there = Placement::of(&chart(), anchors).unwrap().on_map([0.0, 0.0]);
                    assert!(is_near(there, senaki, 0.1), "{count} anchors, number {damaged} wrong in way {kind}: {:.0} m", distance_m(there, senaki));
                    // as if nothing were known of the projection
                    let there = Fit::without_damage(anchors).unwrap().flat_of([42.05, 42.24]);
                    assert!(is_near(there, senaki, margin_m), "{count} anchors, number {damaged} wrong in way {kind}: {:.0} m by a fit", distance_m(there, senaki));
                }
            }
        }
        // two that contradict each other: nobody knows which is wrong
        assert_eq!(Placement::of(&chart(), &[CAUCASUS[0], (CAUCASUS[8].0, [0.0, 0.0])]), None);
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

    /// Traffic around Senaki alone tells where the other end of the theatre is, 800 km away.
    #[test]
    fn a_zone_found_in_one_place_holds_everywhere() {
        let krasnodar = [38.94, 45.08];
        let placement = Placement::of(&chart(), &CAUCASUS[7..9]).unwrap();
        let expected = transverse_mercator(33.0, krasnodar);
        let there = placement.on_map(chart_position([42.05, 42.24], krasnodar));
        // the origin of the map of DCS, from the first anchor
        let origin = transverse_mercator(33.0, CAUCASUS[0].0);
        let offset = [CAUCASUS[0].1[0] - origin[0], CAUCASUS[0].1[1] - origin[1]];
        assert!(is_near(there, [expected[0] + offset[0], expected[1] + offset[1]], 0.1), "{there:?}");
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
