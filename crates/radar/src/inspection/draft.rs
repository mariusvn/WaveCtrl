//! Plausible answers to the questions of `inspection`, from the tables and the lines of sight of today: a stand-in for the engine of
//! docs/RADAR_ENGINE.md, which is to replace these functions one after the other. No track and no plot depends on them.

use super::{Above, Beam, ChanceMap, Cut, EchoStudy, Measured, Pass, RangeDoppler, Sheet, SignalLine, Term, TwoTurns, UsualEcho, Video};
use crate::detection::Antenna;
use crate::model::{RadarModel, echo_of, echo_table, radar_model, radar_shown_as};
use crate::sight::drop_m;
use crate::sites::{antenna_at, carried_antenna, is_during, working_periods};
use picture::geometry::{METRES_PER_FOOT, bearing_deg, distance_m, offset};
use picture::{Flat, RadarStatus};
use std::sync::OnceLock;
use world::{Mount, Object, ObjectId, Side, Station, Terrain, World};

const LIGHT_MPS: f64 = 299_792_458.0;
/// Distance cells and bearings of what is kept all around a radar.
const CELLS: usize = 740;
const BEARINGS: usize = 720;
/// Of the reference echo at its published range, once the pulses are added: seen four turns in five.
const REFERENCE_DB: f64 = 19.5;
/// Over the noise, for a false echo now and then.
const NEEDED_DB: f64 = 13.0;
/// What the filters leave of what does not move: 45 dB less.
const FILTER_LEFT: f64 = 3.162_277_660_168_379_5e-5;
/// What comes from the ground is never taken to be farther below than this.
const DEEPEST_DB: f64 = -60.0;
const RAW_SCALE_DB: [f32; 2] = [1.0, 66.0];
const FILTERED_SCALE_DB: [f32; 2] = [6.0, 30.0];
/// Radars do not turn together: as in `replay`.
const PHASE_STEP_DEG: f64 = 137.507_764;
const PULSES: f64 = 20.0;
const NOISE_DBM: f64 = -110.0;
const LOSSES_DB: f64 = -6.0;
/// Neighbours on each side that say how much an echo needs.
const REFERENCE_CELLS: usize = 6;
const AROUND_M: f64 = 1200.0;

// ---------------- the radar ----------------

/// Frequency in megahertz, mean power in watts, pulses a second, width and height of the beam: assumed.
fn figures_of(kind: &str) -> (f64, f64, f64, f64, f64) {
    match kind {
        "approach radar" => (2800.0, 1230.0, 1100.0, 1.4, 4.8),
        "55G6" => (200.0, 9000.0, 300.0, 3.0, 12.0),
        "1L13" => (200.0, 5000.0, 300.0, 6.0, 12.0),
        "FPS-117" => (1300.0, 4900.0, 250.0, 2.2, 20.0),
        "E-3A" => (3200.0, 9000.0, 1500.0, 1.0, 5.0),
        "A-50" => (3000.0, 8000.0, 1200.0, 1.2, 5.0),
        _ => (3000.0, 2000.0, 1000.0, 1.8, 8.0),
    }
}

/// What the calculations need of a radar.
struct Rig {
    model: Option<&'static RadarModel>,
    antenna_altitude_m: f64,
    /// The ground under it.
    foot_m: f64,
    wavelength_m: f64,
    range_m: f64,
    reference_m2: f64,
    beam_width_deg: f64,
    beam_height_deg: f64,
    tilt_deg: f64,
    /// Full strength at every height, instead of one beam that fades above.
    is_stacked: bool,
    lowest_deg: f64,
    highest_deg: f64,
    ceiling_m: f64,
}

impl Rig {
    fn new(radar: &RadarStatus, terrain: &Terrain) -> Rig {
        let (frequency_mhz, _, _, beam_width_deg, beam_height_deg) = figures_of(&radar.kind);
        let model = radar_shown_as(&radar.kind);
        Rig {
            model,
            antenna_altitude_m: radar.antenna_altitude_m,
            foot_m: terrain.height_m(radar.position),
            wavelength_m: LIGHT_MPS / (frequency_mhz * 1e6),
            range_m: radar.echo_range_m,
            reference_m2: model.map_or(2.0, |model| model.reference_echo_m2),
            beam_width_deg,
            beam_height_deg,
            tilt_deg: beam_height_deg / 2.0 - 0.4,
            is_stacked: radar.measures_altitude,
            lowest_deg: radar.lowest_elevation_deg,
            highest_deg: radar.blind_cone_deg,
            ceiling_m: radar.ceiling_m,
        }
    }

    /// Under the middle of the beam, one way.
    fn pattern_db(&self, elevation_deg: f64) -> f64 {
        let beyond_deg = (self.lowest_deg - elevation_deg).max(elevation_deg - self.highest_deg).max(0.0);
        let edge_db = -8.0 * beyond_deg;
        if self.is_stacked {
            return edge_db.max(DEEPEST_DB);
        }
        let from_middle = (elevation_deg - self.tilt_deg) / self.beam_height_deg;
        let knee_deg = self.tilt_deg + self.beam_height_deg / 2.0;
        let shape_db = if elevation_deg < knee_deg {
            -12.0 * from_middle * from_middle
        } else {
            // the strength falls so that an aircraft at a constant height keeps its echo
            -3.0 - 20.0 * (elevation_deg.to_radians().sin() / knee_deg.to_radians().sin()).log10()
        };
        (shape_db + edge_db).max(DEEPEST_DB)
    }

    fn elevation_deg(&self, distance_m: f64, altitude_m: f64) -> f64 {
        (altitude_m - self.antenna_altitude_m - drop_m(distance_m)).atan2(distance_m).to_degrees()
    }

    /// Of the wave on its way to a place, compared with the middle of the beam in empty space: the beam, then what stands between.
    fn wave_db(&self, spot: &Spot, altitude_m: f64) -> f64 {
        self.pattern_db(self.elevation_deg(spot.distance_m, altitude_m)) + self.path_db(spot, altitude_m)
    }

    /// Behind a ridge the wave bends, and fades: knife edge.
    fn path_db(&self, spot: &Spot, altitude_m: f64) -> f64 {
        let Spot { distance_m, slope, ridge_m, .. } = *spot;
        if ridge_m <= 0.0 || ridge_m >= distance_m {
            return 0.0;
        }
        let line_m = self.antenna_altitude_m + slope * distance_m + drop_m(distance_m);
        let obstacle_m = (line_m - altitude_m) * ridge_m / distance_m;
        let sharpness = obstacle_m * (2.0 / self.wavelength_m * distance_m / (ridge_m * (distance_m - ridge_m))).sqrt() - 0.1;
        if sharpness < -0.88 { 0.0 } else { -(6.9 + 20.0 * ((sharpness * sharpness + 1.0).sqrt() + sharpness).log10()) }
    }

    /// The plain is a mirror: the wave that it sends back adds to the other, or takes away from it, in stripes. Finer than twice `finest_m`
    /// they would make a pattern of their own, and are left out.
    fn mirror_db(&self, spot: &Spot, altitude_m: f64, finest_m: f64) -> f64 {
        let mast_m = self.antenna_altitude_m - self.foot_m;
        let height_m = altitude_m - self.foot_m - drop_m(spot.distance_m);
        if mast_m > 500.0 || height_m <= 0.0 {
            return 0.0;
        }
        let stripe_m = self.wavelength_m * spot.distance_m / (2.0 * mast_m.max(1.0));
        let sharpness = ((stripe_m / finest_m - 2.0) / 3.0).clamp(0.0, 1.0);
        let mirror = sharpness * if self.wavelength_m > 0.5 { 0.7 } else { 0.35 };
        to_db(1.0 + mirror * mirror - 2.0 * mirror * (std::f64::consts::TAU * height_m / stripe_m).cos())
    }

    /// Of an echo, once the pulses are added.
    fn echo_db(&self, spot: &Spot, altitude_m: f64, echo_m2: f64) -> f64 {
        REFERENCE_DB + 10.0 * (echo_m2 / self.reference_m2).log10() + 40.0 * (self.range_m / spot.distance_m).log10() + 2.0 * self.wave_db(spot, altitude_m)
    }

    fn is_in_volume(&self, distance_m: f64, altitude_m: f64) -> bool {
        distance_m <= self.range_m && altitude_m <= self.ceiling_m && (self.lowest_deg..=self.highest_deg).contains(&self.elevation_deg(distance_m, altitude_m))
    }

    fn chance(&self, spot: &Spot, altitude_m: f64, echo_m2: f64) -> f64 {
        if altitude_m < spot.ground_m || !self.is_in_volume(spot.distance_m, altitude_m) {
            return 0.0;
        }
        chance_of(from_db(self.echo_db(spot, altitude_m, echo_m2)) / (1.0 + spot.left_by_the_filters()))
    }

    /// Of an echo that is not faster than what stands still, once filtered.
    fn filter_db(&self, closing_mps: f64) -> f64 {
        let slowest_mps = self.model.map_or(20.0, |model| model.slowest_kt * 1852.0 / 3600.0);
        (40.0 * (closing_mps.abs() / slowest_mps).max(1e-3).log10()).clamp(-35.0, 0.0)
    }
}

fn from_db(decibels: f64) -> f64 {
    10f64.powf(decibels / 10.0)
}

fn to_db(power: f64) -> f64 {
    10.0 * power.log10()
}

/// To pass the threshold in one turn, for an echo that changes from turn to turn.
fn chance_of(strength: f64) -> f64 {
    (-from_db(NEEDED_DB) / (1.0 + strength)).exp()
}

pub fn sheet(radar: &RadarStatus) -> Sheet {
    let rig = Rig::new(radar, &Terrain::flat());
    let (frequency_mhz, average_power_w, rate_hz, beam_width_deg, beam_height_deg) = figures_of(&radar.kind);
    Sheet {
        frequency_mhz,
        wavelength_m: rig.wavelength_m,
        average_power_w,
        cell_m: rig.model.map_or(150.0, |model| (model.resolution_m / 15.0).round() * 10.0),
        rates_hz: vec![rate_hz],
        beam_width_deg,
        beam_height_deg,
        turn_s: radar.turn_s,
        reference: (rig.reference_m2, radar.echo_range_m, 0.8),
        pattern: (-40..=360).map(|quarter| quarter as f64 / 4.0).map(|elevation_deg| (elevation_deg as f32, rig.pattern_db(elevation_deg) as f32)).collect(),
    }
}

pub fn echo_m2(echo: UsualEcho) -> f64 {
    let table = echo_table();
    match echo {
        UsualEcho::FighterAhead => table.fighter.nose_m2,
        UsualEcho::FighterAside => table.fighter.side_m2,
        UsualEcho::Transport => table.heavy.nose_m2,
        UsualEcho::Helicopter => table.helicopter.nose_m2,
        UsualEcho::Drone => table.drone.nose_m2,
    }
}

// ---------------- the ground ----------------

/// What a radar meets at one distance along one bearing.
#[derive(Clone, Copy, Debug)]
struct Spot {
    distance_m: f64,
    ground_m: f64,
    /// The steepest line over the ground met before, and where it was met; 0: nowhere.
    slope: f64,
    ridge_m: f64,
    /// Strength of the echo of the ground, over the noise.
    ground_echo: f64,
}

impl Spot {
    fn left_by_the_filters(&self) -> f64 {
        self.ground_echo * FILTER_LEFT
    }
}

/// Walks away from the antenna and says what is met in the middle of each of `columns` equal steps.
fn walk(terrain: &Terrain, rig: &Rig, from: Flat, bearing_deg: f64, range_m: f64, columns: usize, mut each: impl FnMut(usize, Spot)) {
    let column_m = range_m / columns as f64;
    let parts = if terrain.is_flat() { 1 } else { (column_m / terrain.cell_m()).ceil().clamp(1.0, 8.0) as usize };
    let step_m = column_m / parts as f64;
    let (sine, cosine) = bearing_deg.to_radians().sin_cos();
    let place = |distance_m: f64| [from[0] + sine * distance_m, from[1] + cosine * distance_m];
    let height_m = |distance_m: f64| terrain.height_m(place(distance_m));
    // past the edge of the terrain its last heights go on: they send nothing back
    let east_m = terrain.west_m()..terrain.west_m() + terrain.columns() as f64 * terrain.cell_m();
    let north_m = terrain.south_m()..terrain.south_m() + terrain.rows() as f64 * terrain.cell_m();
    let is_known = |[east, north]: Flat| terrain.is_flat() || east_m.contains(&east) && north_m.contains(&north);
    let (mut slope, mut ridge_m) = (f64::NEG_INFINITY, 0.0);
    let mut last_m = height_m(0.0);
    for column in 0..columns {
        for part in 0..parts {
            let walked_m = (column * parts + part) as f64 * step_m + step_m / 2.0;
            let ground_m = height_m(walked_m);
            if part == parts / 2 {
                let mut spot = Spot { distance_m: walked_m, ground_m, slope: if ridge_m > 0.0 { slope } else { -1.0 }, ridge_m, ground_echo: 0.0 };
                spot.ground_echo = if !is_known(place(walked_m)) { 1e-6 } else { ground_echo(rig, &spot, (ground_m - last_m) / step_m, bearing_deg, column_m) };
                each(column, spot);
            }
            let ground_slope = (ground_m - drop_m(walked_m) - rig.antenna_altitude_m) / walked_m;
            if ground_slope > slope {
                (slope, ridge_m) = (ground_slope, walked_m);
            }
            last_m = ground_m;
        }
    }
}

/// `rise`: of the ground there, away from the radar.
fn ground_echo(rig: &Rig, spot: &Spot, rise: f64, bearing_deg: f64, column_m: f64) -> f64 {
    let Spot { distance_m, ground_m, .. } = *spot;
    let seen_from_above = (rig.antenna_altitude_m - ground_m - drop_m(distance_m)) / distance_m;
    let slant = (rise + seen_from_above).clamp(0.0, 1.0);
    // open water sends little back
    let (rough, least) = if ground_m < 0.5 { (0.004, 2e-7) } else { (0.06, 2e-5) };
    let texture_db = 16.0 * (uniform(mix((distance_m * 8.0) as u64 ^ ((bearing_deg * 8.0) as u64) << 32)) - 0.6);
    let cell_m2 = (rough * slant + least) * distance_m * rig.beam_width_deg.to_radians() * column_m.min(300.0);
    let strength_db = rig.echo_db(spot, ground_m + 2.0, cell_m2) + texture_db;
    // the receiver holds no more
    from_db(strength_db.clamp(DEEPEST_DB, 82.0))
}

/// All that surrounds a radar, worked out once: `from` is where its antenna was.
pub struct Surroundings {
    pub from: Flat,
    range_m: f64,
    rig: Rig,
    /// Bearing after bearing.
    spots: Vec<PackedSpot>,
}

#[derive(Clone, Copy, Default)]
struct PackedSpot {
    ground_m: f32,
    slope: f32,
    ridge_m: f32,
    ground_echo: f32,
    /// Mean of the echoes of the ground around: what an echo is compared with.
    ground_around: f32,
}

impl Surroundings {
    pub fn new(terrain: &Terrain, radar: &RadarStatus) -> Surroundings {
        let (rig, range_m) = (Rig::new(radar, terrain), radar.echo_range_m);
        let mut spots = vec![PackedSpot::default(); CELLS * BEARINGS];
        in_parallel(&mut spots, |bearing, row| {
            walk(terrain, &rig, radar.position, bearing_of(bearing), range_m, CELLS, |cell, spot| {
                row[cell] = PackedSpot { ground_m: spot.ground_m as f32, slope: spot.slope as f32, ridge_m: spot.ridge_m as f32, ground_echo: spot.ground_echo as f32, ground_around: 0.0 };
            });
        });
        let mut around = vec![0.0; CELLS * BEARINGS];
        in_parallel(&mut around, |bearing, row| {
            let beside = [bearing + BEARINGS - 1, bearing, bearing + 1].map(|bearing| &spots[bearing % BEARINGS * CELLS..][..CELLS]);
            let sum = |cell: usize| beside.iter().map(|spots| f64::from(spots[cell].ground_echo)).sum::<f64>();
            for (cell, mean) in row.iter_mut().enumerate() {
                let cells = cell.saturating_sub(REFERENCE_CELLS)..(cell + REFERENCE_CELLS + 1).min(CELLS);
                *mean = (cells.clone().map(sum).sum::<f64>() / (3 * cells.len()) as f64) as f32;
            }
        });
        spots.iter_mut().zip(around).for_each(|(spot, mean)| spot.ground_around = mean);
        Surroundings { from: radar.position, range_m, rig, spots }
    }

    fn cell_m(&self) -> f64 {
        self.range_m / CELLS as f64
    }

    fn spot(&self, bearing: usize, cell: usize) -> Spot {
        let PackedSpot { ground_m, slope, ridge_m, ground_echo, .. } = self.spots[bearing * CELLS + cell];
        Spot { distance_m: (cell as f64 + 0.5) * self.cell_m(), ground_m: ground_m.into(), slope: slope.into(), ridge_m: ridge_m.into(), ground_echo: ground_echo.into() }
    }
}

/// In the middle of its share of the circle.
fn bearing_of(index: usize) -> f64 {
    (index as f64 + 0.5) * 360.0 / BEARINGS as f64
}

fn bearing_index(bearing_deg: f64) -> usize {
    ((bearing_deg.rem_euclid(360.0) / 360.0 * BEARINGS as f64) as usize).min(BEARINGS - 1)
}

/// Fills one row for each bearing, on several threads.
fn in_parallel<T: Send>(values: &mut [T], fill: impl Fn(usize, &mut [T]) + Sync) {
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
    let rows = BEARINGS.div_ceil(threads);
    std::thread::scope(|scope| {
        for (part, chunk) in values.chunks_mut(rows * CELLS).enumerate() {
            let fill = &fill;
            scope.spawn(move || chunk.chunks_mut(CELLS).enumerate().for_each(|(row, values)| fill(part * rows + row, values)));
        }
    });
}

// ---------------- coverage ----------------

pub fn chance_map(around: &Surroundings, altitude_m: f64, echo_m2: f64) -> ChanceMap {
    let rig = &around.rig;
    // what does not depend on the bearing: the strength of an echo that nothing hides, none out of the beam
    let in_the_clear = |cell: usize| {
        let spot = Spot { distance_m: (cell as f64 + 0.5) * around.cell_m(), ground_m: 0.0, slope: 0.0, ridge_m: 0.0, ground_echo: 0.0 };
        rig.is_in_volume(spot.distance_m, altitude_m).then(|| from_db(rig.echo_db(&spot, altitude_m, echo_m2)))
    };
    let clear: Vec<Option<f64>> = (0..CELLS).map(in_the_clear).collect();
    let mut chance = vec![0; CELLS * BEARINGS];
    in_parallel(&mut chance, |bearing, row| {
        for (cell, chance) in row.iter_mut().enumerate() {
            let Some(clear) = clear[cell] else { continue };
            let spot = Spot { ground_echo: around.spots[bearing * CELLS + cell].ground_around.into(), ..around.spot(bearing, cell) };
            if altitude_m < spot.ground_m {
                continue;
            }
            let path_db = rig.path_db(&spot, altitude_m);
            let strength = if path_db < 0.0 { clear * from_db(2.0 * path_db) } else { clear };
            *chance = (chance_of(strength / (1.0 + spot.left_by_the_filters())) * 255.0).round() as u8;
        }
    });
    ChanceMap { cells: CELLS, bearings: BEARINGS, range_m: around.range_m, chance }
}

/// Part of the window a cut fills.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub range_m: f64,
    pub ceiling_m: f64,
    pub columns: usize,
    pub rows: usize,
}

fn cut(terrain: &Terrain, radar: &RadarStatus, bearing_deg: f64, frame: Frame, value: impl Fn(&Rig, &Spot, f64) -> f64) -> Cut {
    let Frame { range_m, ceiling_m, columns, rows } = frame;
    let rig = Rig::new(radar, terrain);
    let mut spots = Vec::with_capacity(columns);
    walk(terrain, &rig, radar.position, bearing_deg, range_m, columns, |_, spot| spots.push(spot));
    // an echo is compared with what comes back from around it, not from its place alone
    let beside = (AROUND_M / (range_m / columns as f64)).round() as usize;
    let mut values = vec![0.0; columns * rows];
    for (column, spot) in spots.iter().enumerate() {
        let around = &spots[column.saturating_sub(beside)..(column + beside + 1).min(columns)];
        let spot = Spot { ground_echo: around.iter().map(|spot| spot.ground_echo).sum::<f64>() / around.len() as f64, ..*spot };
        for row in 0..rows {
            let altitude_m = (row as f64 + 0.5) * ceiling_m / rows as f64;
            values[row * columns + column] = value(&rig, &spot, altitude_m) as f32;
        }
    }
    Cut { columns, rows, range_m, ceiling_m, values, ground_m: spots.iter().map(|spot| spot.ground_m as f32).collect() }
}

/// Chance to be seen in one turn, 0 to 1, for each place of the cut.
pub fn chance_cut(terrain: &Terrain, radar: &RadarStatus, bearing_deg: f64, frame: Frame, echo_m2: f64) -> Cut {
    cut(terrain, radar, bearing_deg, frame, |rig, spot, altitude_m| rig.chance(spot, altitude_m, echo_m2))
}

/// Strength of the wave, in decibels compared with the middle of the beam in empty space.
pub fn wave_cut(terrain: &Terrain, radar: &RadarStatus, bearing_deg: f64, frame: Frame) -> Cut {
    let row_m = frame.ceiling_m / frame.rows as f64;
    cut(terrain, radar, bearing_deg, frame, |rig, spot, altitude_m| rig.wave_db(spot, altitude_m) + rig.mirror_db(spot, altitude_m, row_m))
}

/// At one place, in the air above it. None when it is out of reach.
pub fn above(terrain: &Terrain, radar: &RadarStatus, place: Flat, altitude_m: f64, echo_m2: f64) -> Option<Above> {
    const STEP_M: f64 = 15.0;
    let rig = Rig::new(radar, terrain);
    let spot = spot_at(terrain, &rig, radar.position, place).filter(|spot| spot.distance_m <= radar.echo_range_m)?;
    let steps = ((rig.ceiling_m - spot.ground_m) / STEP_M).max(0.0) as usize;
    let altitudes_m = (0..=steps).map(|step| spot.ground_m + step as f64 * STEP_M);
    let half_from_m = altitudes_m.into_iter().find(|&altitude_m| rig.chance(&spot, altitude_m, echo_m2) >= 0.5);
    Some(Above { half_from_m, chance: rig.chance(&spot, altitude_m, echo_m2) })
}

fn spot_at(terrain: &Terrain, rig: &Rig, from: Flat, place: Flat) -> Option<Spot> {
    let to_place_m = distance_m(from, place).max(1.0);
    let columns = (to_place_m / 150.0).ceil().clamp(2.0, 4000.0) as usize;
    // the middle of the last step is the place
    let range_m = to_place_m * columns as f64 / (columns as f64 - 0.5);
    let mut last = None;
    walk(terrain, rig, from, bearing_deg(from, place), range_m, columns, |_, spot| last = Some(spot));
    last
}

// ---------------- the turns ----------------

/// One radar of a side and how it turns.
pub struct Site<'a> {
    world: &'a World,
    station: &'a Station,
    model: &'static RadarModel,
    /// Among those of its side.
    number: usize,
    /// What carries it, and when it works.
    carrier: Option<(&'a Object, Vec<(f64, f64)>)>,
}

/// An aircraft when a beam passed over it: all that the echo depends on, and nothing that says who it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passage {
    pub time_s: f64,
    pub turn: i64,
    pub antenna: Antenna,
    pub position: Flat,
    pub altitude_m: f64,
    pub bearing_deg: f64,
    pub distance_m: f64,
    /// Towards the radar.
    pub closing_mps: f64,
    pub echo_m2: f64,
}

impl<'a> Site<'a> {
    /// The one that the picture of that moment has at the index `radar`.
    pub fn of_picture(world: &'a World, side: Side, radar: usize, time_s: f64) -> Option<Site<'a>> {
        let of_side = world.stations.iter().filter(|station| station.side == side);
        let known = of_side.filter_map(|station| {
            let model = radar_model(&station.kind)?;
            let carrier = match station.mount {
                Mount::Fixed { .. } => None,
                Mount::Object { id, .. } => {
                    let carrier = world.recording.object(id)?;
                    Some((carrier, working_periods(model, carrier)))
                }
            };
            Some((station, model, carrier))
        });
        let sites = known.enumerate().map(|(number, (station, model, carrier))| Site { world, station, model, number, carrier });
        let is_there = |site: &Site| site.carrier.as_ref().is_none_or(|(_, periods)| periods.first().is_some_and(|&(from_s, _)| from_s <= time_s));
        sites.filter(is_there).nth(radar)
    }

    fn antenna_at(&self, time_s: f64) -> Option<Antenna> {
        let (Some((carrier, periods)), Mount::Object { mast_m, .. }) = (&self.carrier, self.station.mount) else { return antenna_at(self.world, self.station, time_s) };
        is_during(periods, time_s).then(|| carrier.state_at(time_s)).flatten().map(|state| carried_antenna(&self.world.terrain, self.model, mast_m, &state))
    }

    pub fn name(&self) -> &str {
        &self.station.name
    }

    /// Tells its noise from that of the others.
    pub fn number(&self) -> usize {
        self.number
    }

    /// Turns are counted from the start of the recording, each from the moment when the beam passes north.
    pub fn turn_at(&self, time_s: f64) -> i64 {
        ((time_s / self.model.turn_s) + self.phase()).floor() as i64
    }

    pub fn north_s(&self, turn: i64) -> f64 {
        (turn as f64 - self.phase()) * self.model.turn_s
    }

    fn phase(&self) -> f64 {
        (self.number as f64 * PHASE_STEP_DEG / 360.0).fract()
    }

    /// Every aircraft that the beam passed in that turn, until a moment.
    pub fn passages(&self, turn: i64, until_s: f64) -> Vec<Passage> {
        self.world.recording.objects.iter().filter(|object| object.is_aircraft()).filter_map(|object| self.passage(object, turn)).filter(|passage| passage.time_s <= until_s).collect()
    }

    /// One aircraft, in each of the last `count` turns until a moment: the oldest first.
    pub fn passages_over(&self, aircraft: ObjectId, count: usize, until_s: f64) -> Vec<Passage> {
        let Some(object) = self.world.recording.object(aircraft) else { return Vec::new() };
        let last = self.turn_at(until_s);
        let passages = (last - count as i64..=last).filter_map(|turn| self.passage(object, turn)).filter(|passage| passage.time_s <= until_s);
        let mut passages: Vec<Passage> = passages.collect();
        passages.drain(..passages.len().saturating_sub(count));
        passages
    }

    fn passage(&self, object: &Object, turn: i64) -> Option<Passage> {
        if matches!(self.station.mount, Mount::Object { id, .. } if id == object.id) {
            return None;
        }
        let north_s = self.north_s(turn);
        let place_at = |time_s: f64| {
            let antenna = self.antenna_at(time_s)?;
            let state = object.state_at(time_s)?;
            Some((antenna, state, bearing_deg(antenna.position, state.position)))
        };
        // it moves little while the beam comes to it: twice is enough
        let mut time_s = north_s + self.model.turn_s / 2.0;
        for _ in 0..2 {
            time_s = north_s + place_at(time_s)?.2 / 360.0 * self.model.turn_s;
        }
        let (antenna, state, bearing_deg) = place_at(time_s)?;
        let distance_m = distance_m(antenna.position, state.position).max(1.0);
        let outwards = [0, 1].map(|axis| (state.position[axis] - antenna.position[axis]) / distance_m);
        let (heading_east, heading_north) = state.heading_deg.to_radians().sin_cos();
        let cosine_to_nose = -(outwards[0] * heading_east + outwards[1] * heading_north);
        Some(Passage {
            time_s,
            turn,
            antenna,
            position: state.position,
            altitude_m: state.altitude_m,
            bearing_deg,
            distance_m,
            closing_mps: -(state.velocity_mps[0] * outwards[0] + state.velocity_mps[1] * outwards[1]),
            echo_m2: echo_of(object).seen_from_m2(cosine_to_nose),
        })
    }
}

/// The status of the radar, with its antenna where it was then.
fn with_antenna(radar: &RadarStatus, antenna: Antenna) -> RadarStatus {
    RadarStatus { position: antenna.position, antenna_altitude_m: antenna.altitude_m, ..radar.clone() }
}

// ---------------- video ----------------

/// What one turn received, in bytes.
pub struct TurnOfVideo {
    raw: Vec<u8>,
    filtered: Vec<u8>,
}

/// An echo spread over the cells around it: bearing, distance and strength of its middle.
struct Smear {
    bearing: f64,
    cell: f64,
    raw: f64,
    filtered: f64,
    half_width: f64,
}

impl Smear {
    fn of(terrain: &Terrain, around: &Surroundings, number: usize, passage: &Passage) -> Option<Smear> {
        let spot = spot_at(terrain, &around.rig, around.from, passage.position).filter(|spot| spot.distance_m < around.range_m)?;
        let strength_db = around.rig.echo_db(&spot, passage.altitude_m, passage.echo_m2) + to_db(change(number, passage));
        Some(Smear {
            bearing: passage.bearing_deg / 360.0 * BEARINGS as f64 - 0.5,
            cell: spot.distance_m / around.cell_m() - 0.5,
            raw: from_db(strength_db - 6.0),
            filtered: from_db(strength_db + around.rig.filter_db(passage.closing_mps)),
            half_width: around.rig.beam_width_deg / 360.0 * BEARINGS as f64 / 2.0,
        })
    }

    /// Part of its strength in that cell.
    fn part(&self, bearing: f64, cell: f64) -> f64 {
        let across = (bearing - self.bearing + BEARINGS as f64 / 2.0).rem_euclid(BEARINGS as f64) - BEARINGS as f64 / 2.0;
        let (across, along) = (across / self.half_width, cell - self.cell);
        (-1.386 * across * across - 1.4 * along * along).exp()
    }
}

/// Strengths over the noise, before and after the filters. The noise only depends on the radar, the turn and the cell.
fn received(seed: u64, ground_echo: f32, raw: f64, filtered: f64) -> [f32; 2] {
    let draws = exponentials();
    let part = |shift: u32| draws[(seed >> shift) as usize & (draws.len() - 1)];
    let left = ground_echo * FILTER_LEFT as f32;
    [ground_echo * part(0) + raw as f32 + part(12), left * part(24) + filtered as f32 + part(36)]
}

/// An echo changes from turn to turn, as the aircraft shows another side: its mean is 1.
fn change(number: usize, passage: &Passage) -> f64 {
    let draws = exponentials();
    f64::from(draws[seed_of(number, passage.turn, bearing_index(passage.bearing_deg), (passage.distance_m / 150.0) as usize) as usize & (draws.len() - 1)])
}

fn seed_of(number: usize, turn: i64, bearing: usize, cell: usize) -> u64 {
    mix(mix((number as u64) << 48 ^ turn as u64) ^ (bearing as u64) << 20 ^ cell as u64)
}

/// What the radar received in one turn. `number`: that of its `Site`.
pub fn turn_of_video(terrain: &Terrain, around: &Surroundings, number: usize, turn: i64, passages: &[Passage]) -> TurnOfVideo {
    let smears: Vec<Smear> = passages.iter().filter_map(|passage| Smear::of(terrain, around, number, passage)).collect();
    let mut both = vec![[0u8; 2]; CELLS * BEARINGS];
    in_parallel(&mut both, |bearing, row| {
        let mut echoes = [[0.0; 2]; CELLS];
        for smear in &smears {
            for cell in (smear.cell as usize).saturating_sub(2)..(smear.cell as usize + 4).min(CELLS) {
                let part = smear.part(bearing as f64, cell as f64);
                echoes[cell][0] += smear.raw * part;
                echoes[cell][1] += smear.filtered * part;
            }
        }
        for (cell, bytes) in row.iter_mut().enumerate() {
            let [raw, filtered] = received(seed_of(number, turn, bearing, cell), around.spots[bearing * CELLS + cell].ground_echo, echoes[cell][0], echoes[cell][1]);
            let byte = |power: f32, [low_db, high_db]: [f32; 2]| ((10.0 * power.log10() - low_db) / (high_db - low_db) * 255.0) as u8;
            *bytes = [byte(raw, RAW_SCALE_DB), byte(filtered, FILTERED_SCALE_DB)];
        }
    });
    TurnOfVideo { raw: both.iter().map(|bytes| bytes[0]).collect(), filtered: both.iter().map(|bytes| bytes[1]).collect() }
}

/// `radar`: its index in the picture. `north_s`: when the beam passed north for `now`.
pub fn video(around: &Surroundings, radar: usize, turn_s: f64, north_s: f64, now: &TurnOfVideo, before: &TurnOfVideo) -> Video {
    Video {
        radar,
        centre: around.from,
        range_m: around.range_m,
        cells: CELLS,
        bearings: BEARINGS,
        north_s,
        turn_s,
        raw: TwoTurns { now: now.raw.clone(), before: before.raw.clone(), scale_db: RAW_SCALE_DB },
        filtered: TwoTurns { now: now.filtered.clone(), before: before.filtered.clone(), scale_db: FILTERED_SCALE_DB },
    }
}

/// What came back along one bearing in the turn `turn`, whose passages are given.
pub fn beam(terrain: &Terrain, around: &Surroundings, number: usize, radar: usize, turn: i64, time_s: f64, bearing_deg: f64, passages: &[Passage]) -> Beam {
    let bearing = bearing_index(bearing_deg);
    let mut echoes = vec![[0.0; 2]; CELLS];
    for smear in passages.iter().filter_map(|passage| Smear::of(terrain, around, number, passage)) {
        for (cell, strengths) in echoes.iter_mut().enumerate() {
            let part = smear.part(bearing as f64, cell as f64);
            strengths[0] += smear.raw * part;
            strengths[1] += smear.filtered * part;
        }
    }
    let mut signal = SignalLine { cell_m: around.cell_m(), ..SignalLine::default() };
    for cell in 0..CELLS {
        let [raw, filtered] = received(seed_of(number, turn, bearing, cell), around.spots[bearing * CELLS + cell].ground_echo, echoes[cell][0], echoes[cell][1]);
        signal.raw_db.push(10.0 * raw.log10());
        signal.filtered_db.push(10.0 * filtered.log10());
        let floor = 1.0 + f64::from(around.spots[bearing * CELLS + cell].ground_around) * FILTER_LEFT;
        signal.threshold_db.push((NEEDED_DB + to_db(floor)) as f32);
    }
    Beam { radar, time_s, bearing_deg, signal }
}

// ---------------- one aircraft ----------------

/// The truth about the aircraft that is studied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Truth {
    pub kind: String,
    /// The track that the radars of the side have of it.
    pub track: Option<u32>,
    /// Its transponder answers.
    pub code: Option<u16>,
}

/// Each turn of one radar over an aircraft. `number`: that of the `Site`.
pub fn passes(terrain: &Terrain, radar: &RadarStatus, number: usize, passages: &[Passage]) -> Vec<Pass> {
    let one = |passage: &Passage| {
        let radar = with_antenna(radar, passage.antenna);
        let rig = Rig::new(&radar, terrain);
        let Some(spot) = spot_at(terrain, &rig, radar.position, passage.position) else { return Pass { time_s: passage.time_s, strength_db: -30.0, needed_db: NEEDED_DB as f32, is_seen: false } };
        let strength = from_db(rig.echo_db(&spot, passage.altitude_m, passage.echo_m2) + rig.filter_db(passage.closing_mps));
        let strength_db = to_db(strength * change(number, passage) + 1.0) as f32;
        let needed_db = (NEEDED_DB + to_db(1.0 + spot.left_by_the_filters())) as f32;
        let is_in_volume = rig.is_in_volume(spot.distance_m, passage.altitude_m);
        Pass { time_s: passage.time_s, strength_db, needed_db, is_seen: is_in_volume && strength_db >= needed_db }
    };
    passages.iter().map(one).collect()
}

/// `passages`: the last ones, the oldest first; none when there is none. `radar_index`: in the picture.
pub fn study(terrain: &Terrain, radar: &RadarStatus, radar_index: usize, number: usize, passages: &[Passage], truth: Truth) -> Option<EchoStudy> {
    let last = *passages.last()?;
    let radar = with_antenna(radar, last.antenna);
    let rig = Rig::new(&radar, terrain);
    let spot = spot_at(terrain, &rig, radar.position, last.position)?;
    let passes = passes(terrain, &radar, number, passages);
    let mirror_db = rig.mirror_db(&spot, last.altitude_m, 1.0);
    let strength_db = rig.echo_db(&spot, last.altitude_m, last.echo_m2) + 2.0 * mirror_db;
    let pulse_db = strength_db - to_db(PULSES);
    let (elevation_db, path_db) = (rig.pattern_db(rig.elevation_deg(spot.distance_m, last.altitude_m)), rig.path_db(&spot, last.altitude_m));
    let antenna_db = 2.0 * to_db(17_000.0 / (rig.beam_width_deg * rig.beam_height_deg));
    let distance_db = 20.0 * rig.wavelength_m.log10() - 30.0 * (4.0 * std::f64::consts::PI).log10() - 40.0 * spot.distance_m.log10();
    let received_dbm = pulse_db + NOISE_DBM;
    let after_sending = [(Term::Antenna, antenna_db), (Term::Distance, distance_db), (Term::Path, 2.0 * (path_db + mirror_db)), (Term::Elevation, 2.0 * elevation_db), (Term::Aircraft, to_db(last.echo_m2)), (Term::Losses, LOSSES_DB)];
    // what is sent is what makes the published range come out
    let sent_dbm = received_dbm - after_sending.iter().map(|(_, decibels)| decibels).sum::<f64>();
    let filtered = from_db(strength_db + rig.filter_db(last.closing_mps)) / (1.0 + spot.left_by_the_filters());
    let is_seen = passes.last().is_some_and(|pass| pass.is_seen);
    Some(EchoStudy {
        radar: radar_index,
        time_s: last.time_s,
        kind: truth.kind,
        track: truth.track,
        position: last.position,
        altitude_ft: last.altitude_m / METRES_PER_FOOT,
        bearing_deg: last.bearing_deg,
        distance_m: last.distance_m,
        closing_mps: last.closing_mps,
        budget: std::iter::once((Term::Sent, sent_dbm)).chain(after_sending).collect(),
        received_dbm,
        noise_dbm: NOISE_DBM,
        pulse_db,
        chance: chance_of(filtered),
        measured: is_seen.then(|| measured(&radar, &last, truth.code)),
        speeds: Some(speeds(&radar, &rig, terrain, number, &last, pulse_db)),
        passes,
    })
}

fn measured(radar: &RadarStatus, last: &Passage, code: Option<u16>) -> Measured {
    let model = radar_shown_as(&radar.kind);
    let error = |of: fn(&RadarModel) -> f64| model.map_or(0.0, of);
    let is_heard = radar.transponder_range_m.is_some_and(|range_m| last.distance_m <= range_m);
    let code = code.filter(|_| is_heard);
    let altitude_ft = last.altitude_m / METRES_PER_FOOT;
    let blind_mps = blind_speed_mps(radar);
    Measured {
        distance_m: last.distance_m,
        error_distance_m: error(|model| model.error_range_m),
        bearing_deg: last.bearing_deg,
        error_bearing_deg: error(|model| model.error_bearing_deg),
        closing_mps: Some((wrapped(last.closing_mps, blind_mps), blind_mps)),
        altitude_ft: if code.is_some() { Some(((altitude_ft / 100.0).round() * 100.0, 50.0)) } else { radar.measures_altitude.then(|| (altitude_ft, error(|model| model.error_altitude_ft))) },
        code,
    }
}

/// The speed that moves an aircraft by half a wave between two pulses: it looks still.
fn blind_speed_mps(radar: &RadarStatus) -> f64 {
    let (frequency_mhz, _, rate_hz, ..) = figures_of(&radar.kind);
    LIGHT_MPS / (frequency_mhz * 1e6) * rate_hz / 2.0
}

fn wrapped(closing_mps: f64, blind_mps: f64) -> f64 {
    (closing_mps + blind_mps / 2.0).rem_euclid(blind_mps) - blind_mps / 2.0
}

fn speeds(radar: &RadarStatus, rig: &Rig, terrain: &Terrain, number: usize, last: &Passage, pulse_db: f64) -> RangeDoppler {
    const SPEEDS: usize = 128;
    const SHOWN: usize = 40;
    let cell_m = rig.model.map_or(150.0, |model| (model.resolution_m / 15.0).round() * 10.0);
    let first = ((last.distance_m / cell_m) as usize).saturating_sub(SHOWN / 2);
    let fastest_mps = blind_speed_mps(radar) / 2.0;
    let shown_mps = wrapped(last.closing_mps, 2.0 * fastest_mps);
    // one filter of the bank, as a part of all the speeds
    let bell = |part: f64| from_db((-1300.0 * part * part).max(-62.0));
    let draws = exponentials();
    let mut strength_db = Vec::with_capacity(SHOWN * SPEEDS);
    for index in first..first + SHOWN {
        let distance_m = (index as f64 + 0.5) * cell_m;
        let place = offset(radar.position, last.bearing_deg, distance_m);
        let ground = spot_at(terrain, rig, radar.position, place).map_or(0.0, |spot| spot.ground_echo).min(3e5);
        let away = (distance_m - last.distance_m) / cell_m;
        let aircraft = from_db(pulse_db + to_db(PULSES) - 6.0 * away * away);
        // a noise that changes from filter to filter, and is smooth between them
        let noise = |place: f64| {
            let at = |step: usize| f64::from(draws[mix(seed_of(number, last.turn, step, index)) as usize & (draws.len() - 1)]);
            let (step, part) = (place as usize, place.fract());
            at(step) * (1.0 - part) + at(step + 1) * part
        };
        for speed in 0..SPEEDS {
            let part = speed as f64 / (SPEEDS - 1) as f64 - 0.5;
            let from_aircraft = (part - shown_mps / (2.0 * fastest_mps) + 0.5).rem_euclid(1.0) - 0.5;
            let power = ground * bell(part) + aircraft * bell(from_aircraft) + noise((part + 0.5) * PULSES);
            strength_db.push(to_db(power) as f32);
        }
    }
    RangeDoppler { cells: SHOWN, speeds: SPEEDS, first_m: first as f64 * cell_m, cell_m, fastest_mps, strength_db }
}

// ---------------- chance ----------------

/// The finaliser of splitmix64.
fn mix(word: u64) -> u64 {
    let word = word.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let word = (word ^ (word >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    word ^ (word >> 31)
}

fn uniform(word: u64) -> f64 {
    (word >> 11) as f64 / (1u64 << 53) as f64
}

/// Strengths of a noise whose mean is 1, to be drawn from.
fn exponentials() -> &'static [f32; 4096] {
    static TABLE: OnceLock<[f32; 4096]> = OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|index| -((index as f32 + 0.5) / 4096.0).ln()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::geometry::METRES_PER_NM;

    fn approach() -> RadarStatus {
        RadarStatus {
            kind: "approach radar".into(),
            antenna_altitude_m: 25.0,
            echo_range_m: 60.0 * METRES_PER_NM,
            ceiling_m: 7620.0,
            turn_s: 4.8,
            lowest_elevation_deg: -2.0,
            blind_cone_deg: 45.0,
            transponder_range_m: Some(120.0 * METRES_PER_NM),
            ..RadarStatus::default()
        }
    }

    #[test]
    fn the_published_range_comes_out() {
        assert!((from_db(-45.0) - FILTER_LEFT).abs() < 1e-18);
        let radar = approach();
        // in the middle of the beam, at the edge
        let there = above(&Terrain::flat(), &radar, [0.0, 60.0 * METRES_PER_NM - 1.0], 4500.0, 2.0).unwrap();
        assert!((0.7..0.85).contains(&there.chance), "{there:?}");
        assert!(there.half_from_m.is_some_and(|half_from_m| (100.0..1500.0).contains(&half_from_m)), "{there:?}");
        assert_eq!(above(&Terrain::flat(), &radar, [0.0, 61.0 * METRES_PER_NM], 4500.0, 2.0), None);
    }

    /// A wall 20 km to the north.
    fn walled() -> Terrain {
        let heights = (0..200).flat_map(|row| [if row == 120 { 2000 } else { 0 }; 200]).collect();
        Terrain::from_heights(200, 200, -100_000.0, -100_000.0, 1000.0, heights)
    }

    #[test]
    fn a_wall_hides_and_the_wave_fades_behind_it() {
        let (terrain, radar) = (walled(), approach());
        let seen = |north_m: f64, altitude_m: f64| above(&terrain, &radar, [0.0, north_m], altitude_m, 4.0).unwrap().chance;
        assert!(seen(-60_000.0, 1500.0) > 0.9 && seen(60_000.0, 1500.0) < 0.01);
        assert!(seen(60_000.0, 7000.0) > 0.7);
        let frame = Frame { range_m: 60_000.0, ceiling_m: 6000.0, columns: 60, rows: 30 };
        let cut = wave_cut(&terrain, &radar, 0.0, frame);
        let at = |column: usize, row: usize| cut.values[row * cut.columns + column];
        assert!(cut.ground_m[20] > 900.0 && at(40, 2) < at(40, 25) - 15.0, "{} {}", at(40, 2), at(40, 25));
        // the map says the same as the point
        let around = Surroundings::new(&terrain, &radar);
        let map = chance_map(&around, 1500.0, 4.0);
        let of_map = |bearing_deg: f64, distance_m: f64| map.chance[bearing_index(bearing_deg) * map.cells + (distance_m / map.range_m * map.cells as f64) as usize];
        assert!(of_map(180.0, 60_000.0) > 230 && of_map(0.5, 60_000.0) < 3);
    }

    #[test]
    fn noise_is_the_same_at_each_run_and_changes_with_the_turn() {
        let (terrain, radar) = (Terrain::flat(), approach());
        let around = Surroundings::new(&terrain, &radar);
        let turn = |turn: i64| turn_of_video(&terrain, &around, 0, turn, &[]).filtered;
        assert!(turn(3) == turn(3) && turn(3) != turn(4));
    }

    #[test]
    fn an_aircraft_stands_out_of_the_filtered_video_unless_it_crosses() {
        let (terrain, radar) = (Terrain::flat(), approach());
        let around = Surroundings::new(&terrain, &radar);
        let antenna = Antenna { position: [0.0, 0.0], altitude_m: 25.0 };
        let passage = |closing_mps: f64| Passage { time_s: 1.2, turn: 0, antenna, position: [60_000.0, 0.0], altitude_m: 3000.0, bearing_deg: 90.0, distance_m: 60_000.0, closing_mps, echo_m2: 20.0 };
        let cell = bearing_index(90.0) * CELLS + (60_000.0 / around.cell_m()) as usize;
        let brightest = |passages: &[Passage]| {
            let received = turn_of_video(&terrain, &around, 0, 0, passages).filtered;
            *received[cell - 1..=cell + 1].iter().max().unwrap()
        };
        assert!(brightest(&[passage(150.0)]) > 120 && brightest(&[passage(2.0)]) < 100, "{} {}", brightest(&[passage(150.0)]), brightest(&[passage(2.0)]));
        // the budget adds up, and says the same as the line along the beam
        let truth = Truth { kind: "Su-24M".into(), ..Truth::default() };
        let study = study(&terrain, &radar, 0, 0, &[passage(150.0)], truth).unwrap();
        let sum: f64 = study.budget.iter().map(|(_, decibels)| decibels).sum();
        assert!((sum - study.received_dbm).abs() < 1e-6 && study.received_dbm - study.noise_dbm == study.pulse_db);
        assert!(study.chance > 0.95 && study.passes.len() == 1);
    }

    /// `cargo test --release -p radar --lib how_long -- --ignored --nocapture`
    #[test]
    #[ignore = "a measure"]
    fn how_long_each_picture_takes() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.terrain");
        let terrain = Terrain::parse(&std::fs::read(path).unwrap()).unwrap();
        let radar = approach();
        let measure = |name: &str, work: &dyn Fn()| {
            let best = (0..10).map(|_| { let start = std::time::Instant::now(); work(); start.elapsed() }).min().unwrap();
            println!("{name}: {:.1} ms", best.as_secs_f64() * 1e3);
        };
        let around = Surroundings::new(&terrain, &radar);
        measure("what surrounds a radar", &|| drop(Surroundings::new(&terrain, &radar)));
        measure("a map of the chance to be seen", &|| drop(chance_map(&around, 900.0, 4.0)));
        measure("a turn of video", &|| drop(turn_of_video(&terrain, &around, 0, 1, &[])));
        let frame = Frame { range_m: radar.echo_range_m, ceiling_m: 6000.0, columns: 744, rows: 400 };
        measure("the wave along a bearing", &|| drop(wave_cut(&terrain, &radar, 355.0, frame)));
        measure("above a place", &|| assert!(above(&terrain, &radar, [20_000.0, 60_000.0], 900.0, 4.0).is_some()));
    }
}
