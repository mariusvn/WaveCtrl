//! What terrain and the curve of the Earth hide. `lowest_visible` keeps the arithmetic of the function of the same name in
//! `tools/make_samples.py`: samples/senaki.sight.csv is its reference.

use picture::RadarStatus;
use picture::geometry::distance_m;
use world::{Flat, Terrain};

/// Twice 4/3 of the Earth's radius: the ground drops by d² / this at distance d, for a radio wave bent by the air.
const TWICE_BENT_RADIUS_M: f64 = 2.0 * 8_494_667.0;
/// Without a terrain there is only the curve of the Earth to follow.
const FLAT_STEP_M: f64 = 500.0;
/// A finer grid than this would cost much and tell nothing more.
const SHORTEST_STEP_M: f64 = 10.0;
/// What hides is the horizon rather than a ridge when the ground stands no higher there: sea or coastal plain.
const HORIZON_GROUND_M: f64 = 10.0;
/// Coverage goes on behind a shadow no longer than this many steps.
const LONGEST_SHADOW_STEPS: u32 = 3;

/// The highest point of the ground between an antenna and a target, as the antenna sees it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ridge {
    /// From the antenna.
    pub distance_m: f64,
    pub position: Flat,
    pub ground_m: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sight {
    /// Above the sea. An aircraft must be higher than this to be seen there.
    pub lowest_visible_m: f64,
    /// What hides below that altitude; none when it is the ground under the target itself.
    pub ridge: Option<Ridge>,
    pub distance_m: f64,
}

/// One point of the cut of the terrain between an antenna and a target.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ProfilePoint {
    pub distance_m: f64,
    pub ground_m: f64,
    /// Lowest altitude seen there: never under the ground.
    pub line_m: f64,
}

impl Ridge {
    /// No relief stands there: the curve of the Earth hides by itself.
    pub fn is_horizon(&self) -> bool {
        self.ground_m <= HORIZON_GROUND_M
    }
}

/// How far the Earth's surface has dropped under the horizontal at that distance.
pub(crate) fn drop_m(distance_m: f64) -> f64 {
    distance_m * distance_m / TWICE_BENT_RADIUS_M
}

fn step_m(terrain: &Terrain) -> f64 {
    if terrain.is_flat() { FLAT_STEP_M } else { terrain.cell_m().max(SHORTEST_STEP_M) }
}

/// Climbs along a ray, keeping the steepest slope met so far.
struct Skyline {
    antenna_altitude_m: f64,
    slope: f64,
    /// Distance and height of the ground which gave that slope.
    highest: Option<(f64, f64)>,
}

impl Skyline {
    fn new(antenna_altitude_m: f64) -> Skyline {
        Skyline { antenna_altitude_m, slope: f64::NEG_INFINITY, highest: None }
    }

    #[inline]
    fn pass(&mut self, walked_m: f64, ground_m: f64) {
        let slope = (ground_m - drop_m(walked_m) - self.antenna_altitude_m) / walked_m;
        if slope > self.slope {
            self.slope = slope;
            self.highest = Some((walked_m, ground_m));
        }
    }

    /// Minus infinity while nothing was met.
    #[inline]
    fn altitude_at(&self, distance_m: f64) -> f64 {
        self.antenna_altitude_m + self.slope * distance_m + drop_m(distance_m)
    }
}

/// Lowest altitude above `target` that an antenna sees.
pub fn lowest_visible(terrain: &Terrain, antenna_position: Flat, antenna_altitude_m: f64, target: Flat) -> Sight {
    let distance_m = distance_m(antenna_position, target);
    let along = |walked_m: f64| {
        let part = walked_m / distance_m;
        [antenna_position[0] + (target[0] - antenna_position[0]) * part, antenna_position[1] + (target[1] - antenna_position[1]) * part]
    };
    if terrain.is_flat() {
        // the ray touches the sea at the horizon, and rises from there
        let horizon_m = (antenna_altitude_m.max(0.0) * TWICE_BENT_RADIUS_M).sqrt();
        let is_beyond = distance_m > horizon_m;
        let ridge = is_beyond.then(|| Ridge { distance_m: horizon_m, position: along(horizon_m), ground_m: 0.0 });
        return Sight { lowest_visible_m: if is_beyond { drop_m(distance_m - horizon_m) } else { 0.0 }, ridge, distance_m };
    }
    let step_m = step_m(terrain);
    let mut skyline = Skyline::new(antenna_altitude_m);
    let mut walked_m = step_m;
    while walked_m < distance_m {
        skyline.pass(walked_m, terrain.height_m(along(walked_m)));
        walked_m += step_m;
    }
    let ground_m = terrain.height_m(target);
    let seen_m = skyline.altitude_at(distance_m);
    let highest = skyline.highest.filter(|_| seen_m > ground_m);
    let ridge = highest.map(|(ridge_m, ridge_ground_m)| Ridge { distance_m: ridge_m, position: along(ridge_m), ground_m: ridge_ground_m });
    Sight { lowest_visible_m: if ridge.is_some() { seen_m } else { ground_m }, ridge, distance_m }
}

/// The ground from an antenna to a target and the lowest altitude seen above each point: what the line of sight window draws.
pub fn sight_profile(terrain: &Terrain, antenna_position: Flat, antenna_altitude_m: f64, target: Flat) -> Vec<ProfilePoint> {
    let whole_m = distance_m(antenna_position, target);
    let step_m = step_m(terrain);
    let mut skyline = Skyline::new(antenna_altitude_m);
    let foot_m = terrain.height_m(antenna_position);
    let mut profile = Vec::with_capacity((whole_m / step_m) as usize + 2);
    profile.push(ProfilePoint { distance_m: 0.0, ground_m: foot_m, line_m: foot_m });
    let mut walked_m = step_m;
    while walked_m < whole_m {
        let part = walked_m / whole_m;
        let position = [0, 1].map(|axis| antenna_position[axis] + (target[axis] - antenna_position[axis]) * part);
        let ground_m = terrain.height_m(position);
        profile.push(ProfilePoint { distance_m: walked_m, ground_m, line_m: skyline.altitude_at(walked_m).max(ground_m) });
        skyline.pass(walked_m, ground_m);
        walked_m += step_m;
    }
    if whole_m > 0.0 {
        let ground_m = terrain.height_m(target);
        profile.push(ProfilePoint { distance_m: whole_m, ground_m, line_m: skyline.altitude_at(whole_m).max(ground_m) });
    }
    profile
}

/// Where a radar sees the echo of a large aircraft at one altitude: a ring, between the hole over its antenna and `reach_m`.
#[derive(Clone, PartialEq, Debug)]
pub struct Cover {
    /// In each direction, clockwise from north; zero where nothing is seen.
    pub reach_m: Vec<f64>,
    /// Nearer than this the aircraft is in the blind cone, or under the beam of an airborne radar. The same in every direction.
    pub hole_m: f64,
}

/// Distances between which an altitude is inside the beam, `None` when it never is.
fn in_beam_m(radar: &RadarStatus, altitude_m: f64) -> Option<(f64, f64)> {
    let above_m = altitude_m - radar.antenna_altitude_m;
    // the beam's edge at distance d is d × tan(elevation) + d² / (twice the radius) above the antenna
    let edge = |elevation_deg: f64| elevation_deg.to_radians().tan();
    let bend = |slope: f64| slope * slope + 4.0 * above_m / TWICE_BENT_RADIUS_M;
    let lowest = -edge(radar.lowest_elevation_deg);
    if bend(lowest) < 0.0 {
        return None;
    }
    let nearest_m = if above_m >= 0.0 {
        let highest = edge(radar.blind_cone_deg);
        2.0 * above_m / (highest + bend(highest).sqrt()).max(f64::MIN_POSITIVE)
    } else if lowest > 0.0 {
        -2.0 * above_m / (lowest + bend(lowest).sqrt())
    } else {
        return None;
    };
    let farthest_m = TWICE_BENT_RADIUS_M / 2.0 * (lowest + bend(lowest).sqrt());
    (nearest_m < farthest_m).then_some((nearest_m, farthest_m))
}

/// Altitudes between which a radar sees the echo of a large aircraft there; none when it sees none at all. Where `sight` comes from
/// `lowest_visible`, with the antenna of that radar.
pub fn echo_heights_m(radar: &RadarStatus, sight: &Sight) -> Option<(f64, f64)> {
    if sight.distance_m > radar.echo_range_m {
        return None;
    }
    let edge_m = |elevation_deg: f64| radar.antenna_altitude_m + sight.distance_m * elevation_deg.to_radians().tan() + drop_m(sight.distance_m);
    let lowest_m = sight.lowest_visible_m.max(edge_m(radar.lowest_elevation_deg));
    let highest_m = radar.ceiling_m.min(edge_m(radar.blind_cone_deg));
    (lowest_m < highest_m).then_some((lowest_m, highest_m))
}

/// Where that radar sees the echo of a large aircraft at `altitude_m` above the sea, in each of `bearings` directions. The distance is
/// the last one before a shadow longer than a few cells.
pub fn coverage(terrain: &Terrain, radar: &RadarStatus, altitude_m: f64, bearings: usize) -> Cover {
    let in_beam = in_beam_m(radar, altitude_m).filter(|_| altitude_m <= radar.ceiling_m);
    let Some((hole_m, farthest_m)) = in_beam.filter(|&(nearest_m, _)| nearest_m < radar.echo_range_m) else {
        return Cover { reach_m: vec![0.0; bearings], hole_m: 0.0 };
    };
    let mut reach_m = clear_reach(terrain, radar.position, radar.antenna_altitude_m, altitude_m, farthest_m.min(radar.echo_range_m), bearings);
    // the whole of what is clear there is inside the hole
    reach_m.iter_mut().filter(|reach_m| **reach_m <= hole_m).for_each(|reach_m| *reach_m = 0.0);
    Cover { reach_m, hole_m }
}

/// How far nothing stands between, for terrain and the curve of the Earth alone.
fn clear_reach(terrain: &Terrain, antenna_position: Flat, antenna_altitude_m: f64, altitude_m: f64, range_m: f64, bearings: usize) -> Vec<f64> {
    if terrain.is_flat() {
        let to_the_horizon_m = |height_m: f64| (height_m.max(0.0) * TWICE_BENT_RADIUS_M).sqrt();
        let farthest_m = to_the_horizon_m(antenna_altitude_m) + to_the_horizon_m(altitude_m);
        return vec![farthest_m.min(range_m); bearings];
    }
    let step_m = step_m(terrain);
    let along_one_ray = |index: usize| {
        let (sine, cosine) = (std::f64::consts::TAU * index as f64 / bearings as f64).sin_cos();
        let mut skyline = Skyline::new(antenna_altitude_m);
        let (mut farthest_m, mut shadow_steps, mut walked_m) = (0.0, 0, step_m);
        while walked_m <= range_m && shadow_steps <= LONGEST_SHADOW_STEPS {
            let ground_m = terrain.height_m([antenna_position[0] + sine * walked_m, antenna_position[1] + cosine * walked_m]);
            if altitude_m > skyline.altitude_at(walked_m).max(ground_m) {
                farthest_m = walked_m;
                shadow_steps = 0;
            } else {
                shadow_steps += 1;
            }
            skyline.pass(walked_m, ground_m);
            walked_m += step_m;
        }
        // the last step stops short of the range: a clear ray reaches the circle itself
        if range_m - farthest_m < step_m { range_m } else { farthest_m }
    };
    (0..bearings).map(along_one_ray).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_horizon_of_a_flat_sea() {
        let sea = Terrain::flat();
        let near = lowest_visible(&sea, [0.0, 0.0], 25.0, [0.0, 10_000.0]);
        assert_eq!((near.lowest_visible_m, near.ridge), (0.0, None));
        // 25 m high, the horizon is at 20.6 km; 50 km away one must be 50.8 m high
        let far = lowest_visible(&sea, [0.0, 0.0], 25.0, [0.0, 50_000.0]);
        let horizon = far.ridge.unwrap();
        assert!((horizon.distance_m - 20_609.0).abs() < 1.0 && horizon.is_horizon());
        assert!((far.lowest_visible_m - 50.8).abs() < 0.1, "{}", far.lowest_visible_m);
        let reach_m = coverage(&sea, &radar(25.0, 1e6), far.lowest_visible_m, 4).reach_m;
        assert!(reach_m.iter().all(|reach_m| (reach_m - 50_000.0).abs() < 1.0), "{reach_m:?}");
    }

    /// An approach radar: it sees from 2 degrees below the horizontal to 45 above, up to 25,000 ft.
    fn radar(antenna_altitude_m: f64, echo_range_m: f64) -> RadarStatus {
        RadarStatus { antenna_altitude_m, echo_range_m, ceiling_m: 7620.0, lowest_elevation_deg: -2.0, blind_cone_deg: 45.0, ..RadarStatus::default() }
    }

    #[test]
    fn coverage_has_a_hole_and_a_ceiling() {
        let sea = Terrain::flat();
        let approach = radar(25.0, 111_120.0);
        let cover = coverage(&sea, &approach, 6000.0, 4);
        // at 45 degrees one is as far as high
        assert!((cover.hole_m - 5973.0).abs() < 5.0, "{cover:?}");
        assert_eq!(cover.reach_m, [111_120.0; 4]);
        assert_eq!(coverage(&sea, &approach, 9144.0, 4), Cover { reach_m: vec![0.0; 4], hole_m: 0.0 });
        // under an airborne radar whose beam goes down to 45 degrees
        let airborne = RadarStatus { ceiling_m: 30_000.0, lowest_elevation_deg: -45.0, ..radar(9000.0, 400_000.0) };
        assert!((coverage(&sea, &airborne, 1000.0, 1).hole_m - 8000.0).abs() < 10.0);
        // on a mountain, a beam that hardly goes down passes above the plain
        assert_eq!(coverage(&sea, &RadarStatus { lowest_elevation_deg: 0.0, ..radar(2000.0, 111_120.0) }, 500.0, 1).reach_m, [0.0]);
    }

    /// The outline and the detection model must say the same.
    #[test]
    fn heights_seen_above_a_point_agree_with_the_coverage() {
        let sea = Terrain::flat();
        let approach = radar(25.0, 111_120.0);
        for distance_m in [2000.0, 6000.0, 40_000.0, 110_000.0, 112_000.0] {
            let heights_m = echo_heights_m(&approach, &lowest_visible(&sea, [0.0, 0.0], 25.0, [0.0, distance_m]));
            for altitude_m in [100.0, 1500.0, 5000.0, 7600.0, 8000.0] {
                let cover = coverage(&sea, &approach, altitude_m, 1);
                let is_covered = cover.hole_m < distance_m && distance_m < cover.reach_m[0];
                let is_seen = heights_m.is_some_and(|(lowest_m, highest_m)| lowest_m < altitude_m && altitude_m <= highest_m);
                assert_eq!(is_covered, is_seen, "{altitude_m} m high at {distance_m} m: {heights_m:?}, {cover:?}");
            }
        }
    }
}
