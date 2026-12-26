//! The chance to be seen from one turn to the next: all around a radar at one altitude, over a bearing, above a place. For an echo of a known
//! size at a speed that suits the filters.

use super::sheet::radar_of;
use super::{Above, ChanceMap, Cut, Frame};
use crate::detection::Antenna;
use crate::engine::{Machine, grid, machine};
use crate::sight::drop_m;
use crate::stand::{Stand, in_parallel};
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, bearing_deg, distance_m, offset};
use picture::{Flat, RadarStatus};
use std::sync::Arc;
use wave::ground::{Level as GroundOf, Wind, near_gain};
use wave::path::{Bearing, Level, Path, Walk};
use wave::receiver::GroundLevel;
use wave::{from_db, to_db};
use world::Terrain;

const CELLS: usize = 740;
const BEARINGS: usize = 720;
/// Farther than this a turn of the slider would be too long: half as many bearings.
const FAR_M: f64 = 120.0 * METRES_PER_NM;
/// Places along a bearing where the path of the wave is worked out; the chance goes evenly from one to the next.
const PLACES: usize = 240;
const THREADS: usize = 4;
/// Seen from there, an aircraft is seen more often than not.
const HALF: f64 = 0.5;

/// A radar and where its antenna is.
struct Rig {
    radar: &'static wave::Radar,
    machine: &'static Machine,
    antenna: Antenna,
    stand: Arc<Stand>,
    range_m: f64,
    ceiling_m: f64,
    losses: Losses,
}

/// What the ground costs to an echo, by its level: a step for each two decibels, for land and for sea.
struct Losses([Vec<f32>; 2]);

const LEVEL_STEP_DB: f64 = 2.0;
const LEVELS: usize = 50;

impl Losses {
    fn new(machine: &Machine) -> Losses {
        let of = |ground: &dyn Fn(f64) -> GroundLevel| (0..LEVELS).map(|step| machine.receiver.ground_loss_db(ground(from_db(step as f64 * LEVEL_STEP_DB - 10.0))) as f32).collect();
        Losses([of(&|land| GroundLevel { land, sea: 0.0 }), of(&|sea| GroundLevel { land: 0.0, sea })])
    }

    /// The worse of the two: there is seldom much of both.
    fn of(&self, ground: GroundOf) -> f32 {
        let read = |table: &[f32], level: f64| {
            let place = (to_db(level) + 10.0) / LEVEL_STEP_DB;
            if level <= 0.0 || place <= 0.0 { 0.0 } else { table[(place.round() as usize).min(LEVELS - 1)] }
        };
        read(&self.0[0], ground.land).max(read(&self.0[1], ground.sea))
    }
}

impl Rig {
    fn new(terrain: &Terrain, status: &RadarStatus) -> Option<Rig> {
        let radar = radar_of(status)?;
        let machine = machine(radar);
        let antenna = Antenna { position: status.position, altitude_m: status.antenna_altitude_m, facing_deg: 0.0 };
        let stand = Stand::shared(radar, antenna, radar.is_airborne, terrain, Wind::default(), machine.pulse_level_db);
        Some(Rig { radar, machine, antenna, stand, range_m: status.echo_range_m, ceiling_m: radar.ceiling_ft * METRES_PER_FOOT, losses: Losses::new(machine) })
    }

    /// Of one pulse over the noise for an echo of 1 m²; none where the radar does not look.
    fn strength_db(&self, path: &Path, ground_m: f64, altitude_m: f64) -> Option<f64> {
        let above_m = altitude_m - self.antenna.altitude_m - drop_m(ground_m);
        let slant_m = ground_m.hypot(above_m);
        let elevation_deg = above_m.atan2(ground_m).to_degrees();
        let is_looked_at = slant_m <= self.range_m && altitude_m <= self.ceiling_m && (self.radar.lowest_elevation_deg..=self.radar.highest_elevation_deg).contains(&elevation_deg);
        is_looked_at.then(|| to_db(self.machine.receiver.strength(1.0, slant_m) * near_gain(self.radar, slant_m)) + 2.0 * path.strength_db)
    }

    /// `more_db`: what the echo has over 1 m², less what the ground costs.
    fn chance(&self, path: Option<Path>, ground_m: f64, altitude_m: f64, more_db: f64) -> f32 {
        let strength_db = path.and_then(|path| self.strength_db(&path, ground_m, altitude_m));
        strength_db.map_or(0.0, |strength_db| self.machine.receiver.chance_in_clear(strength_db + more_db) as f32)
    }

    fn path(&self, bearing: &mut Bearing, index: usize, altitude_m: f64) -> Option<Path> {
        bearing.path(index, Level::Altitude(altitude_m), self.machine.wave, |elevation_deg| self.radar.pattern_db(elevation_deg))
    }

    fn loss_db(&self, bearing_deg: f64, distance_m: f64) -> f32 {
        self.losses.of(self.stand.level(self.antenna, offset(self.antenna.position, bearing_deg, distance_m)))
    }
}

/// Where along a bearing the path of the wave is worked out: at whole steps of the walk.
#[derive(Clone, Copy)]
struct Places {
    step_m: f64,
    stride: usize,
    count: usize,
}

impl Places {
    fn new(bearing: &Bearing, most: usize) -> Places {
        let stride = bearing.len().div_ceil(most).max(1);
        Places { step_m: bearing.step_m() * stride as f64, stride, count: bearing.len() / stride }
    }

    fn index(&self, place: usize) -> usize {
        (place + 1) * self.stride - 1
    }

    fn distance_m(&self, place: usize) -> f64 {
        (place + 1) as f64 * self.step_m
    }

    /// The two places around a distance, and how far it is from the first to the second.
    fn around(&self, distance_m: f64) -> (usize, usize, f32) {
        let place = (distance_m / self.step_m - 1.0).clamp(0.0, (self.count - 1) as f64);
        let first = place as usize;
        (first, (first + 1).min(self.count - 1), (place - first as f64) as f32)
    }
}

/// All that surrounds a radar and does not change with the altitude: `from` is where its antenna was.
pub struct Surroundings {
    pub from: Flat,
    rig: Option<Rig>,
    bearings: usize,
    /// What the ground costs in each place, bearing after bearing.
    losses_db: Vec<Vec<f32>>,
}

/// In the middle of its share of the circle.
fn middle_deg(bearing: usize, bearings: usize) -> f64 {
    (bearing as f64 + 0.5) * 360.0 / bearings as f64
}

fn walked(rig: &Rig, terrain: &Terrain, bearing_deg: f64, range_m: f64) -> Bearing {
    let mut bearing = Bearing::default();
    bearing.go(&grid(terrain), rig.antenna.position, rig.antenna.altitude_m, bearing_deg, range_m);
    bearing
}

impl Surroundings {
    pub fn new(terrain: &Terrain, status: &RadarStatus) -> Surroundings {
        let bearings = if status.echo_range_m > FAR_M { BEARINGS / 2 } else { BEARINGS };
        let rig = Rig::new(terrain, status);
        let losses_db = rig.as_ref().map_or(Vec::new(), |rig| {
            // made here once, and not by the first of the threads
            rig.stand.has_map();
            in_parallel(bearings, THREADS, |index| {
                let bearing_deg = middle_deg(index, bearings);
                let places = Places::new(&walked(rig, terrain, bearing_deg, rig.range_m), PLACES);
                (0..places.count).map(|place| rig.loss_db(bearing_deg, places.distance_m(place))).collect()
            })
        });
        Surroundings { from: status.position, rig, bearings, losses_db }
    }
}

pub fn chance_map(terrain: &Terrain, around: &Surroundings, altitude_m: f64, echo_m2: f64) -> ChanceMap {
    let Surroundings { rig, bearings, losses_db, .. } = around;
    let Some(rig) = rig else { return ChanceMap { cells: 1, bearings: 1, range_m: 1.0, chance: vec![0] } };
    let echo_db = to_db(echo_m2);
    let cell_m = rig.range_m / CELLS as f64;
    let rows = in_parallel(*bearings, THREADS, |index| {
        let mut bearing = walked(rig, terrain, middle_deg(index, *bearings), rig.range_m);
        let places = Places::new(&bearing, PLACES);
        let chances: Vec<f32> = (0..places.count)
            .map(|place| {
                let path = rig.path(&mut bearing, places.index(place), altitude_m);
                rig.chance(path, places.distance_m(place), altitude_m, echo_db - f64::from(losses_db[index][place]))
            })
            .collect();
        let of_cell = |cell: usize| {
            let (first, second, part) = places.around((cell as f64 + 0.5) * cell_m);
            ((chances[first] + (chances[second] - chances[first]) * part) * 255.0).round() as u8
        };
        (0..CELLS).map(of_cell).collect::<Vec<u8>>()
    });
    ChanceMap { cells: CELLS, bearings: *bearings, range_m: rig.range_m, chance: rows.concat() }
}

/// Chance to be seen in one turn, 0 to 1, for each place of the cut.
pub fn chance_cut(terrain: &Terrain, status: &RadarStatus, bearing_deg: f64, frame: Frame, echo_m2: f64) -> Cut {
    let Frame { range_m, ceiling_m, columns, rows } = frame;
    let column_m = range_m / columns as f64;
    let distance_m = |column: usize| (column as f64 + 0.5) * column_m;
    let ground_m = (0..columns).map(|column| terrain.height_m(offset(status.position, bearing_deg, distance_m(column))) as f32).collect();
    let mut cut = Cut { columns, rows, range_m, ceiling_m, values: vec![0.0; columns * rows], ground_m };
    let Some(rig) = Rig::new(terrain, status) else { return cut };
    rig.stand.has_map();
    let walked = walked(&rig, terrain, bearing_deg, range_m);
    let places = Places::new(&walked, columns);
    let echo_db = to_db(echo_m2);
    let altitude_m = |row: usize| (row as f64 + 0.5) * ceiling_m / rows as f64;
    // each thread takes some places, which are the longer to work out the farther they are
    const BATCH: usize = 8;
    let batches = in_parallel(places.count.div_ceil(BATCH), THREADS, |batch| {
        let mut bearing = walked.clone();
        let of_place = |place: usize| -> Vec<f32> {
            let at_m = places.distance_m(place);
            let more_db = echo_db - f64::from(rig.loss_db(bearing_deg, at_m));
            (0..rows)
                .map(|row| {
                    let path = rig.path(&mut bearing, places.index(place), altitude_m(row));
                    rig.chance(path, at_m, altitude_m(row), more_db)
                })
                .collect()
        };
        (batch * BATCH..((batch + 1) * BATCH).min(places.count)).map(of_place).collect::<Vec<_>>()
    });
    let chances: Vec<Vec<f32>> = batches.into_iter().flatten().collect();
    for column in 0..columns {
        let (first, second, part) = places.around(distance_m(column));
        for row in (0..rows).filter(|&row| altitude_m(row) > f64::from(cut.ground_m[column])) {
            let (near, far) = (chances[first][row], chances[second][row]);
            cut.values[row * columns + column] = near + (far - near) * part;
        }
    }
    cut
}

/// At one place, in the air above it. None when it is out of reach.
pub fn above(terrain: &Terrain, status: &RadarStatus, place: Flat, altitude_m: f64, echo_m2: f64) -> Option<Above> {
    const STEP_M: f64 = 15.0;
    /// Between two lobes of the wave one is lost again: what is seen over a smaller height than this does not count.
    const LEAST_M: f64 = 150.0;
    let rig = Rig::new(terrain, status)?;
    let ground_m = distance_m(rig.antenna.position, place).max(1.0);
    if ground_m > rig.range_m {
        return None;
    }
    let mut walk = Walk::new(&grid(terrain), rig.antenna.position, rig.antenna.altitude_m, place);
    let more_db = to_db(echo_m2) - f64::from(rig.loss_db(bearing_deg(rig.antenna.position, place), ground_m));
    let foot_m = terrain.height_m(place);
    let mut chance = |altitude_m: f64| {
        let path = (altitude_m > foot_m).then(|| walk.strength(altitude_m, rig.machine.wave, |elevation_deg| rig.radar.pattern_db(elevation_deg)));
        f64::from(rig.chance(path, ground_m, altitude_m, more_db))
    };
    let steps = ((rig.ceiling_m - foot_m) / STEP_M).max(0.0) as usize;
    let mut seen_from_m = None;
    let mut lasting_from_m = None;
    for altitude_m in (0..=steps).map(|step| foot_m + 1.0 + step as f64 * STEP_M) {
        if chance(altitude_m) < HALF {
            seen_from_m = None;
            continue;
        }
        let from_m = *seen_from_m.get_or_insert(altitude_m);
        if altitude_m - from_m >= LEAST_M {
            lasting_from_m = Some(from_m);
            break;
        }
    }
    Some(Above { half_from_m: lasting_from_m, chance: chance(altitude_m) })
}
