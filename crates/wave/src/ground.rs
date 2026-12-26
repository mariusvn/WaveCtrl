//! What land and sea send back to a radar, and the false plots that come of it.
//!
//! Around a radar that stands still the ground is a map, made once: `Plan`, its sectors on as many threads as the caller likes, then
//! `Ground`. A radar that moves only gets the mean, from `Reflectivity`. Strengths are ratios to the noise of the receiver, for one pulse.

mod false_plots;
mod surface;

use crate::chance::{exp, exponential, key, sin_cos};
use crate::elementary::{Draws, atan};
use crate::radar::{Chain, Radar};
use crate::{TWICE_BENT_RADIUS_M, drop_m, from_db, to_db};
use false_plots::{CLASSES, Chances, Sums, class_of, strength_over_floor};
use std::sync::OnceLock;
use surface::{Land, Sea, texture_db};

/// Metres east and north, on the flat map of the caller.
pub type Flat = [f64; 2];

/// What the caller knows of the land around.
pub trait Terrain {
    /// Above the sea.
    fn height_m(&self, place: Flat) -> f64;
    /// Of the steepest way up, over 500 m to 1 km.
    fn slope_deg(&self, place: Flat) -> f64;
    /// From the coast: a height of zero is not always the sea.
    fn is_sea(&self, place: Flat) -> bool;
}

/// Where a radar stands, and how strong it is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub position: Flat,
    /// Above the sea.
    pub antenna_altitude_m: f64,
    /// Strength over the noise of one pulse sent back by 1 m² at 1 m, in the middle of the beam, losses taken away.
    pub pulse_level_db: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    pub speed_mps: f64,
    /// Where it comes from, when somebody said it.
    pub from_deg: Option<f64>,
}

impl Default for Wind {
    /// A sea with wavelets.
    fn default() -> Wind {
        Wind { speed_mps: 5.0, from_deg: None }
    }
}

/// Times the noise, land and sea apart: the filters do not take the same part of each.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    pub land: f64,
    pub sea: f64,
}

/// How many decibels of each the receiver takes away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Improvement {
    pub land_db: f64,
    pub sea_db: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FalsePlot {
    pub position: Flat,
    pub range_m: f64,
    pub bearing_deg: f64,
    /// Over the mean of what is around it once filtered.
    pub strength_db: f64,
}

/// A turn is cut in so many parts; the first one begins at north, and they follow each other clockwise.
pub const SECTORS: usize = 32;
/// How far the map of the ground that a radar keeps is from the truth: assumed, chosen for the 10 to 20 false plots a turn of a good
/// approach radar.
pub const MAP_ERROR_DB: f64 = 3.0;
/// In a turn of 5 s: those who set the radar would not bear more. Eurocontrol asks for fewer than 20.
const MOST_FALSE_PLOTS: f64 = 20.0;
const QUIET_TURN_S: f64 = 4.8;

const PATCHES_A_BEAM: usize = 3;
/// As fine as heights every 350 to 500 m deserve, at the far end of a radar of 60 NM.
const WIDEST_RAY_DEG: f64 = 0.5;
const LONGEST_STEP_M: f64 = 300.0;
/// Shorter range cells share their mean by twos or more, and keep a texture of their own.
const SHORTEST_STEP_M: f64 = 200.0;
const MAP_BYTES: usize = 6_000_000;
/// Trees, houses and folds stand over the heights of the caller, and show before the ground does: assumed. Few are twice as high, fewer three
/// times: the part that shows falls by e each half of it.
const TOPS_OF_LAND_M: f64 = 6.0;
const TOPS_OF_SEA_M: f64 = 0.5;
/// Of those heights, hidden by which nothing shows any more: 43 dB are lost, about what the land at the horizon of an approach
/// radar has over the noise of a pulse.
const HIGHEST_TOPS: f64 = 5.0;
/// Between the sea that faces the wind and the one that turns its back to it, around the mean: assumed.
const UPWIND_DB: f64 = 3.0;
/// Speed that the waves have on the mean, with its spread: assumed.
const SEA_SPEED_MPS: f64 = 1.6;
/// What a bank of filters loses on land that moves in the wind, of general rural kind: C. Cho, Lincoln Laboratory, ATC-340, appendix A (15 for
/// forest, 5 for bare ground, which nothing here tells apart).
const STIRRED_LAND_DB: f64 = 10.0;
const TILE_M: f64 = 2000.0;
/// What a beam gathers on each side, both ways, over its width.
const GATHERED_WIDTH: f64 = 0.752_7;

/// Part of its gain that a receiver keeps at that distance: turned down near the antenna, so that an echo in the first quarter of its range
/// does not grow as it comes. It holds for aircraft as for the ground.
pub fn near_gain(radar: &Radar, range_m: f64) -> f64 {
    let part = range_m / (radar.instrumented_range_nm * METRES_PER_NM / 4.0);
    if part >= 1.0 { 1.0 } else { (part * part) * (part * part) }
}

const METRES_PER_NM: f64 = 1852.0;
const DB_BY_E: f64 = 10.0 * std::f64::consts::LOG10_E;

/// What the filters of the radar take away, limited by its best and, for a canceller, by the movement of its beam.
pub fn improvement(radar: &Radar) -> Improvement {
    let best = from_db(-radar.best_improvement_db);
    let rate_hz = radar.intervals.iter().map(|interval| interval.rate_hz).sum::<f64>() / radar.intervals.len() as f64;
    let sea_turn = 4.0 * std::f64::consts::PI * SEA_SPEED_MPS / (radar.wavelength_m() * rate_hz);
    // part of the power that is left, from the change of phase or strength between two pulses, when it follows Gauss' law
    let left = |turn: f64, delays: u32| if delays < 2 { turn * turn / 2.0 } else { turn.powi(4) / 2.0 };
    let (land, sea) = match radar.chain {
        Chain::Canceller { delays } => {
            let hits = (radar.dwell_s() * rate_hz).max(1.0);
            let scan_turn = (4.0 * std::f64::consts::LN_2).sqrt() / hits;
            (left(scan_turn, delays), left(sea_turn.hypot(scan_turn), delays))
        }
        // a bank sees the beam pass as a slow movement, which its map takes; the sea stays near its first filters
        Chain::Filters => (best * (from_db(STIRRED_LAND_DB) - 1.0), left(sea_turn, 2)),
    };
    let of = |left: f64| (-to_db(best + left)).max(0.0);
    Improvement { land_db: of(land), sea_db: of(sea) }
}

/// How the ground answers one radar, wherever it is: made once for each.
#[derive(Clone, Debug)]
pub struct Reflectivity {
    radar: Radar,
    land: Land,
    sea: Sea,
    wind_from_deg: Option<f64>,
}

/// Mean of a patch, and how uneven it is.
#[derive(Clone, Copy, Debug, Default)]
struct Mean {
    level: Level,
    spread: f64,
}

impl Reflectivity {
    pub fn new(radar: &Radar, wind: Wind) -> Reflectivity {
        let sea = Sea::new(radar.frequency_mhz, radar.polarisation, wind.speed_mps);
        Reflectivity { radar: radar.clone(), land: Land::new(radar.frequency_mhz), sea, wind_from_deg: wind.from_deg }
    }

    /// Mean strength of what the whole beam receives from the ground at the distance of `place`: for a radar that moves, whose ground is
    /// never twice the same. Nothing under the horizon; relief hides nothing here.
    pub fn mean_level(&self, site: Site, terrain: &(impl Terrain + ?Sized), place: Flat) -> Level {
        let radar = &self.radar;
        let [east_m, north_m] = [place[0] - site.position[0], place[1] - site.position[1]];
        let distance_m = (east_m * east_m + north_m * north_m).sqrt().max(radar.cell_m);
        let above_antenna_m = terrain.height_m(place) - site.antenna_altitude_m;
        // the ray touches the ground at an angle, or passes over it
        let at = Distance::new(radar, distance_m, GATHERED_WIDTH * radar.beam_width_deg.to_radians());
        if -above_antenna_m < at.drop_m {
            return Level::default();
        }
        let bearing_deg = bearing_of(east_m, north_m).to_degrees();
        self.mean(site.pulse_level_db, Surface::at(terrain, place), bearing_deg, &at, above_antenna_m - at.drop_m, 0.0).level
    }

    /// Of a patch one range cell long. `above_m`: from the horizontal of the antenna up to the ground; `seen_db`: the part that nothing hides.
    fn mean(&self, pulse_level_db: f64, surface: Surface, bearing_deg: f64, at: &Distance, above_m: f64, seen_db: f64) -> Mean {
        let elevation_rad = atan(above_m / at.distance_m);
        let slant_m2 = at.distance_m * at.distance_m + above_m * above_m;
        // the ground has turned with the Earth
        let grazing_deg = (-elevation_rad - 2.0 * at.distance_m / TWICE_BENT_RADIUS_M).to_degrees();
        let (strength_db, spread) = match surface {
            Surface::Sea => {
                let wind_db = self.wind_from_deg.map_or(0.0, |from_deg| UPWIND_DB * sin_cos((bearing_deg - from_deg).to_radians()).1);
                (self.sea.strength_db(grazing_deg) + wind_db, Sea::SPREAD)
            }
            Surface::Land { slope_deg } => {
                let relief = Land::relief(slope_deg);
                (self.land.strength_db(relief, grazing_deg), Land::spread(relief, grazing_deg, at.area_db))
            }
        };
        let level_db = pulse_level_db + 2.0 * self.radar.pattern_db(elevation_rad.to_degrees()) + strength_db;
        let level = from_db(level_db + at.area_db + seen_db) * at.near_gain / (slant_m2 * slant_m2);
        let level = if surface == Surface::Sea { Level { land: 0.0, sea: level } } else { Level { land: level, sea: 0.0 } };
        Mean { level, spread }
    }
}

/// What depends on the distance alone.
#[derive(Clone, Copy, Debug)]
struct Distance {
    distance_m: f64,
    /// One over it.
    by_metre: f64,
    drop_m: f64,
    /// Of the patch, in decibels over 1 m².
    area_db: f64,
    near_gain: f64,
}

impl Distance {
    fn new(radar: &Radar, distance_m: f64, width_rad: f64) -> Distance {
        Distance { distance_m, by_metre: 1.0 / distance_m, drop_m: drop_m(distance_m), area_db: to_db(distance_m * width_rad * radar.cell_m), near_gain: near_gain(radar, distance_m) }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Surface {
    Land { slope_deg: f64 },
    Sea,
}

impl Surface {
    fn at(terrain: &(impl Terrain + ?Sized), place: Flat) -> Surface {
        if terrain.is_sea(place) { Surface::Sea } else { Surface::Land { slope_deg: terrain.slope_deg(place) } }
    }
}

/// Clockwise from north, 0 to 2π.
fn bearing_of(east_m: f64, north_m: f64) -> f64 {
    let half_turn = std::f64::consts::PI;
    let bearing = if north_m == 0.0 { (half_turn / 2.0).copysign(east_m) } else { atan(east_m / north_m) + if north_m < 0.0 { half_turn } else { 0.0 } };
    if bearing < 0.0 { bearing + 2.0 * half_turn } else { bearing }
}

/// The strong points of the ground: always the same for one patch.
fn texture_db_at(key_of_azimuth: u64, cell: usize, spread: u8) -> f64 {
    texture_db(exponential(key_of_azimuth ^ cell as u64), f64::from(spread) / SPREAD_STEPS)
}

/// How the map of one radar is cut.
#[derive(Clone, Debug)]
pub struct Plan {
    reflectivity: Reflectivity,
    site: Site,
    key: u64,
    /// Around the circle, a third of a beam each.
    azimuths: usize,
    /// Range cells of the receiver.
    cells: usize,
    /// Range cells that share their mean.
    cells_a_step: usize,
}

/// One part of the map, made apart from the others.
#[derive(Clone, Debug)]
pub struct Sector {
    land: Vec<u8>,
    sea: Vec<u8>,
    spread: Vec<u8>,
    /// Of each cell, when there is room for all: `texture_of`.
    texture: Vec<u8>,
    /// What is left of each patch once filtered, cell by cell.
    residue: Vec<f32>,
}

/// Bytes a half decibel apart, from `LOWEST_DB`; 0 is nothing.
const LOWEST_DB: f64 = -30.0;

fn to_byte(level: f64) -> u8 {
    if level <= 0.0 {
        return 0;
    }
    let steps = 2.0 * (to_db(level) - LOWEST_DB);
    if steps < 0.0 { 0 } else { 1 + steps.round().min(254.0) as u8 }
}

fn of_byte(byte: u8) -> f64 {
    static LEVELS: OnceLock<[f64; 256]> = OnceLock::new();
    LEVELS.get_or_init(|| std::array::from_fn(|byte| if byte == 0 { 0.0 } else { from_db(LOWEST_DB + (byte as f64 - 1.0) / 2.0) }))[usize::from(byte)]
}

const SPREAD_STEPS: f64 = 32.0;
/// A byte for each cell of the circle: to draw the strong points again for each pulse would cost more than all the rest of a look.
const TEXTURE_BYTES: usize = 8_000_000;
/// Half decibels again.
const LOWEST_TEXTURE_DB: f64 = -90.0;

fn texture_byte(texture_db: f64) -> u8 {
    (2.0 * (texture_db - LOWEST_TEXTURE_DB)).round().clamp(0.0, 255.0) as u8
}

fn textures_by_byte() -> &'static [f64; 256] {
    static TEXTURES: OnceLock<[f64; 256]> = OnceLock::new();
    TEXTURES.get_or_init(|| std::array::from_fn(|byte| from_db(LOWEST_TEXTURE_DB + byte as f64 / 2.0)))
}

fn texture_of(byte: u8) -> f64 {
    textures_by_byte()[usize::from(byte)]
}

impl Plan {
    /// `key` is that of the radar: its ground is the same at each turn, and each time it is asked.
    pub fn new(radar: &Radar, site: Site, wind: Wind, key: u64) -> Plan {
        let beams_a_sector = (360.0 / radar.beam_width_deg / SECTORS as f64).round().max(1.0) as usize;
        let azimuths = SECTORS * beams_a_sector * PATCHES_A_BEAM;
        let cells = ((radar.instrumented_range_nm * METRES_PER_NM / radar.cell_m) as usize).max(1);
        let cells_a_step = (azimuths * cells * 3).div_ceil(MAP_BYTES).max((SHORTEST_STEP_M / radar.cell_m).round() as usize);
        Plan { reflectivity: Reflectivity::new(radar, wind), site, key, azimuths, cells, cells_a_step }
    }

    fn steps(&self) -> usize {
        self.cells.div_ceil(self.cells_a_step)
    }

    fn keeps_texture(&self) -> bool {
        self.azimuths * self.cells <= TEXTURE_BYTES
    }

    fn azimuths_a_sector(&self) -> usize {
        self.azimuths / SECTORS
    }

    fn azimuth_deg(&self) -> f64 {
        360.0 / self.azimuths as f64
    }

    fn key_of(&self, azimuth: usize) -> u64 {
        key(&[self.key, azimuth as u64])
    }

    /// Walks the rays of one of the `SECTORS`. Any thread may do any of them.
    pub fn sector(&self, terrain: &(impl Terrain + ?Sized), sector: usize) -> Sector {
        let steps = self.steps();
        let azimuths = self.azimuths_a_sector();
        let improvement = improvement(&self.reflectivity.radar);
        let (land_left, sea_left) = (from_db(-improvement.land_db), from_db(-improvement.sea_db));
        let mut made = Sector { land: Vec::with_capacity(azimuths * steps), sea: Vec::new(), spread: Vec::new(), texture: Vec::new(), residue: vec![0.0; azimuths * self.cells] };
        if self.keeps_texture() {
            made.texture = vec![0; azimuths * self.cells];
        }
        let mut line = vec![Mean::default(); steps];
        let walks = (self.step_m() / LONGEST_STEP_M).ceil();
        let distances: Vec<Distance> = (0..steps * walks as usize)
            .map(|walked| Distance::new(&self.reflectivity.radar, (walked as f64 + 0.5) * self.step_m() / walks, self.azimuth_deg().to_radians()))
            .collect();
        for (index, residue) in made.residue.chunks_exact_mut(self.cells).enumerate() {
            let azimuth = sector * azimuths + index;
            let mut bytes = made.texture.chunks_exact_mut(self.cells).nth(index);
            line.fill(Mean::default());
            self.walk(terrain, azimuth, &distances, &mut line);
            let key_of_azimuth = self.key_of(azimuth);
            for (step, mean) in line.iter().enumerate() {
                let (land, sea) = (to_byte(mean.level.land), to_byte(mean.level.sea));
                let spread = (mean.spread * SPREAD_STEPS).round() as u8;
                made.land.push(land);
                made.sea.push(sea);
                made.spread.push(spread);
                let left = of_byte(land) * land_left + of_byte(sea) * sea_left;
                if left > 0.0 {
                    let first = step * self.cells_a_step;
                    for (cell, residue) in residue.iter_mut().enumerate().skip(first).take(self.cells_a_step) {
                        let byte = texture_byte(texture_db_at(key_of_azimuth, cell, spread));
                        *residue = (left * texture_of(byte)) as f32;
                        if let Some(bytes) = &mut bytes {
                            bytes[cell] = byte;
                        }
                    }
                }
            }
        }
        made
    }

    /// Mean of each step along one azimuth, over the rays that share it.
    fn walk(&self, terrain: &(impl Terrain + ?Sized), azimuth: usize, distances: &[Distance], line: &mut [Mean]) {
        let Site { position, antenna_altitude_m, pulse_level_db } = self.site;
        let rays = (self.azimuth_deg() / WIDEST_RAY_DEG).ceil();
        let walks = distances.len() / line.len();
        let part_db = -to_db(rays * walks as f64);
        for ray in 0..rays as usize {
            let bearing_deg = (azimuth as f64 + (ray as f64 + 0.5) / rays) * self.azimuth_deg();
            let (sine, cosine) = sin_cos(bearing_deg.to_radians());
            let mut skyline = f64::NEG_INFINITY;
            for (walked, at) in distances.iter().enumerate() {
                let distance_m = at.distance_m;
                let place = [position[0] + sine * distance_m, position[1] + cosine * distance_m];
                let above_m = terrain.height_m(place) - at.drop_m - antenna_altitude_m;
                let slope = above_m * at.by_metre;
                let hidden_m = ((skyline - slope) * distance_m).max(0.0);
                skyline = skyline.max(slope);
                if hidden_m >= HIGHEST_TOPS * TOPS_OF_LAND_M {
                    continue;
                }
                let surface = Surface::at(terrain, place);
                let tops_m = if surface == Surface::Sea { TOPS_OF_SEA_M } else { TOPS_OF_LAND_M };
                if hidden_m >= HIGHEST_TOPS * tops_m {
                    continue;
                }
                let found = self.reflectivity.mean(pulse_level_db, surface, bearing_deg, at, above_m, part_db - 2.0 * DB_BY_E * hidden_m / tops_m);
                let mean = &mut line[walked / walks];
                // the stronger of them sets how uneven the patch is
                let (before, added) = (mean.level.land + mean.level.sea, found.level.land + found.level.sea);
                if added > 0.0 {
                    mean.spread = (mean.spread * before + found.spread * added) / (before + added);
                }
                mean.level.land += found.level.land;
                mean.level.sea += found.level.sea;
            }
        }
    }
}

/// The ground around a radar that stands still.
#[derive(Clone, Debug)]
pub struct Ground {
    plan: Plan,
    /// Means of the patches, azimuth by azimuth, each from the antenna outwards.
    land: Vec<u8>,
    sea: Vec<u8>,
    spread: Vec<u8>,
    texture: Vec<u8>,
    chances: Chances,
    improvement: Improvement,
    noticed: Vec<Sums>,
    /// False plots a turn for each square metre, by tiles of two beams and `TILE_M`.
    densities: Vec<f32>,
    expected: f64,
    /// What the beam gathers of the patches around, and of a ground that is everywhere the same.
    weights: [(isize, f64); 9],
    whole_beam: f64,
}

const BEAMS_A_TILE: usize = 2;

impl Ground {
    /// `sectors`: all of them, in order, as `Plan::sector` gave them.
    pub fn new(plan: Plan, sectors: Vec<Sector>) -> Ground {
        assert_eq!(sectors.len(), SECTORS, "the whole circle is needed");
        let cells = plan.cells;
        let beams = plan.azimuths / PATCHES_A_BEAM;
        let of_azimuth = |azimuth: usize| {
            let a_sector = plan.azimuths_a_sector();
            &sectors[azimuth / a_sector].residue[azimuth % a_sector * cells..][..cells]
        };

        // what the beam gathers in each cell, once filtered
        let weights = plan.beam_weights();
        let mut classes = vec![0u8; beams * cells];
        let mut count = [0u64; CLASSES];
        let mut gathered = vec![0f64; cells];
        for (beam, classes) in classes.chunks_exact_mut(cells).enumerate() {
            gathered.fill(0.0);
            for (offset, weight) in &weights {
                let azimuth = plan.beside(beam * PATCHES_A_BEAM + PATCHES_A_BEAM / 2, *offset);
                gathered.iter_mut().zip(of_azimuth(azimuth)).for_each(|(sum, &residue)| *sum += weight * f64::from(residue));
            }
            for (class, &residue) in classes.iter_mut().zip(&gathered) {
                // weaker than the first class, whose logarithm is not worth its price
                *class = if residue > 1e-3 { class_of(to_db(residue)) } else { 0 };
                count[usize::from(*class)] += 1;
            }
        }
        let most = MOST_FALSE_PLOTS * (plan.reflectivity.radar.turn_s / QUIET_TURN_S).min(1.0);
        let chances = Chances::new(&count, MAP_ERROR_DB, most);

        let steps = plan.steps();
        let tiles = plan.tiles();
        let mut noticed = vec![Sums::default(); SECTORS];
        let mut densities = vec![0f64; tiles.0 * tiles.1];
        let mut expected = 0.0;
        for (beam, classes) in classes.chunks_exact(cells).enumerate() {
            let sums = &mut noticed[beam * SECTORS / beams];
            for (step, classes) in classes.chunks(plan.cells_a_step).enumerate() {
                let of_step: f64 = classes.iter().filter(|&&class| chances.is_noticed(class)).map(|&class| chances.of(class)).sum();
                if of_step > 0.0 {
                    sums.push((beam * steps + step) as u32, of_step);
                }
                let whole = of_step + chances.of_noise() * classes.iter().filter(|&&class| !chances.is_noticed(class)).count() as f64;
                expected += whole;
                densities[beam / BEAMS_A_TILE * tiles.1 + plan.tile_at((step as f64 + 0.5) * plan.step_m())] += whole;
            }
        }
        for (index, density) in densities.iter_mut().enumerate() {
            let near_m = (index % tiles.1) as f64 * TILE_M;
            let far_m = (near_m + TILE_M).min(cells as f64 * plan.reflectivity.radar.cell_m);
            *density /= std::f64::consts::PI * (far_m * far_m - near_m * near_m) / tiles.0 as f64;
        }

        let mut whole = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for sector in sectors {
            for (all, part) in whole.iter_mut().zip([sector.land, sector.sea, sector.spread, sector.texture]) {
                all.extend(part);
            }
        }
        let [land, sea, spread, texture] = whole;
        let improvement = improvement(&plan.reflectivity.radar);
        let whole_beam = weights.iter().map(|(_, weight)| weight).sum();
        Ground { weights, whole_beam, land, sea, spread, texture, chances, improvement, noticed, densities: densities.into_iter().map(|density| density as f32).collect(), expected, plan }
    }

    /// Patches around the circle, the first one just after north: a third of a beam each.
    pub fn azimuths(&self) -> usize {
        self.plan.azimuths
    }

    /// Of the receiver, from the antenna outwards.
    pub fn cells(&self) -> usize {
        self.plan.cells
    }

    /// What one patch sends back when the middle of the beam is on it, its strong points included: the same at each turn.
    pub fn patch(&self, azimuth: usize, cell: usize) -> Level {
        let place = azimuth * self.plan.steps() + cell / self.plan.cells_a_step;
        let (land, sea) = (self.land[place], self.sea[place]);
        if land == 0 && sea == 0 {
            return Level::default();
        }
        let texture = match self.texture.get(azimuth * self.plan.cells + cell) {
            Some(&byte) => texture_of(byte),
            None => self.texture_by_chance(azimuth, cell),
        };
        Level { land: of_byte(land) * texture, sea: of_byte(sea) * texture }
    }

    /// What the beam receives from the ground at that place, unfiltered: the level that the radar's own map of the ground holds, give or take
    /// `MAP_ERROR_DB`.
    pub fn level(&self, bearing_deg: f64, range_m: f64) -> Level {
        let cell = (range_m / self.plan.reflectivity.radar.cell_m) as usize;
        if cell >= self.plan.cells {
            return Level::default();
        }
        let middle = (bearing_deg.rem_euclid(360.0) / self.plan.azimuth_deg()) as usize % self.plan.azimuths;
        self.weights.iter().fold(Level::default(), |sum, (offset, weight)| {
            let patch = self.patch(self.plan.beside(middle, *offset), cell);
            Level { land: sum.land + weight * patch.land, sea: sum.sea + weight * patch.sea }
        })
    }

    /// What the receiver asks along a bearing, from a cell on: the strength that there would be if all that the beam sees was like the patch
    /// there. Before the first cell and after the last, zero.
    pub fn fill(&self, bearing_deg: f64, first_cell: i64, land: &mut [f32], sea: &mut [f32]) {
        let azimuth = (bearing_deg.rem_euclid(360.0) / self.plan.azimuth_deg()) as usize % self.plan.azimuths;
        land.fill(0.0);
        sea.fill(0.0);
        let Plan { cells, cells_a_step, .. } = self.plan;
        let last = (first_cell + land.len().min(sea.len()) as i64).min(cells as i64);
        let mut cell = first_cell.max(0);
        if cell >= last {
            return;
        }
        let (steps, table) = (self.plan.steps(), textures_by_byte());
        let first_step = cell as usize / cells_a_step;
        let of_steps = azimuth * steps + first_step..(azimuth + 1) * steps;
        let textures = self.texture.get(azimuth * cells..(azimuth + 1) * cells);
        let mut end = ((first_step + 1) * cells_a_step) as i64;
        // the cells of one step share their mean, and nothing is worked out where there is none
        for (&of_land, &of_sea) in self.land[of_steps.clone()].iter().zip(&self.sea[of_steps]) {
            end = end.min(last);
            if of_land > 0 || of_sea > 0 {
                let (mean_land, mean_sea) = (of_byte(of_land), of_byte(of_sea));
                let first = (cell - first_cell) as usize;
                let lanes = first..first + (end - cell) as usize;
                for ((land, sea), cell) in land[lanes.clone()].iter_mut().zip(&mut sea[lanes]).zip(cell as usize..) {
                    let texture = match textures {
                        Some(textures) => table[usize::from(textures[cell])],
                        None => self.texture_by_chance(azimuth, cell),
                    };
                    (*land, *sea) = ((mean_land * texture * self.whole_beam) as f32, (mean_sea * texture * self.whole_beam) as f32);
                }
            }
            if end == last {
                break;
            }
            (cell, end) = (end, end + cells_a_step as i64);
        }
    }

    fn texture_by_chance(&self, azimuth: usize, cell: usize) -> f64 {
        let spread = self.spread[azimuth * self.plan.steps() + cell / self.plan.cells_a_step];
        texture_of(texture_byte(texture_db_at(self.plan.key_of(azimuth), cell, spread)))
    }

    /// The same as `level`, by the place on the map.
    pub fn level_at(&self, place: Flat) -> Level {
        let position = self.plan.site.position;
        let [east_m, north_m] = [place[0] - position[0], place[1] - position[1]];
        self.level(bearing_of(east_m, north_m).to_degrees(), (east_m * east_m + north_m * north_m).sqrt())
    }

    pub fn improvement(&self) -> Improvement {
        self.improvement
    }

    /// How many times higher the threshold is set where the ground is far over the noise, so that the radar does not drown in false plots.
    pub fn threshold_rise(&self) -> f64 {
        self.chances.rise
    }

    /// Mean number of false plots in a turn.
    pub fn expected_false_plots(&self) -> f64 {
        self.expected
    }

    /// Mean number of false plots in a turn for each square metre around that place: a tracker needs more proof where it is high.
    pub fn false_plots_per_m2(&self, place: Flat) -> f64 {
        let position = self.plan.site.position;
        let [east_m, north_m] = [place[0] - position[0], place[1] - position[1]];
        let range_m = (east_m * east_m + north_m * north_m).sqrt();
        if range_m >= self.plan.cells as f64 * self.plan.reflectivity.radar.cell_m {
            return 0.0;
        }
        let tiles = self.plan.tiles();
        let around = (bearing_of(east_m, north_m) / std::f64::consts::TAU * tiles.0 as f64) as usize % tiles.0;
        f64::from(self.densities[around * tiles.1 + self.plan.tile_at(range_m)])
    }

    /// Adds the false plots of one sector of one turn, in the order in which the beam meets them. The same for the same turn, whatever was
    /// asked before.
    pub fn false_plots(&self, turn: u64, sector: usize, plots: &mut Vec<FalsePlot>) {
        let plan = &self.plan;
        let steps = plan.steps();
        let beams_a_sector = plan.azimuths_a_sector() / PATCHES_A_BEAM;
        let mut draws = Draws::new(key(&[plan.key, turn, sector as u64, FALSE_PLOTS]));
        let first = plots.len();
        let mut add = |draws: &mut Draws, cell: usize, strength: f64| {
            let bearing_deg = ((cell / steps) as f64 + draws.part()) * plan.azimuth_deg() * PATCHES_A_BEAM as f64;
            let range_m = ((cell % steps) as f64 + draws.part()) * plan.step_m();
            let (sine, cosine) = sin_cos(bearing_deg.to_radians());
            let position = [plan.site.position[0] + sine * range_m, plan.site.position[1] + cosine * range_m];
            plots.push(FalsePlot { position, range_m, bearing_deg, strength_db: to_db(strength) });
        };
        let mut places = Draws::new(key(&[plan.key, turn, sector as u64, PLACES]));
        self.noticed[sector].draw(&mut draws, |cell, strength| add(&mut places, cell as usize, strength));
        // noise alone, everywhere
        let of_noise = self.chances.of_noise() * (beams_a_sector * plan.cells) as f64;
        let mut at = draws.wait();
        while at < of_noise {
            let cell = sector * beams_a_sector * steps + ((draws.part() * (beams_a_sector * steps) as f64) as usize).min(beams_a_sector * steps - 1);
            let strength = strength_over_floor(draws.wait());
            add(&mut places, cell, strength);
            at += draws.wait();
        }
        plots[first..].sort_by(|a, b| a.bearing_deg.total_cmp(&b.bearing_deg));
    }

    pub fn bytes(&self) -> usize {
        self.land.len() * 3 + self.texture.len() + self.densities.len() * 4 + self.noticed.iter().map(Sums::bytes).sum::<usize>()
    }
}

/// What a key is for.
const FALSE_PLOTS: u64 = 1;
const PLACES: u64 = 2;

impl Plan {
    fn step_m(&self) -> f64 {
        self.reflectivity.radar.cell_m * self.cells_a_step as f64
    }

    /// Around the circle, and outwards.
    fn tiles(&self) -> (usize, usize) {
        let beams = self.azimuths / PATCHES_A_BEAM;
        (beams / BEAMS_A_TILE, (self.cells as f64 * self.reflectivity.radar.cell_m / TILE_M).ceil() as usize)
    }

    fn tile_at(&self, range_m: f64) -> usize {
        ((range_m / TILE_M) as usize).min(self.tiles().1 - 1)
    }

    fn beside(&self, azimuth: usize, offset: isize) -> usize {
        (azimuth as isize + offset).rem_euclid(self.azimuths as isize) as usize
    }

    /// Patches on each side of the middle of the beam, and what it takes of them, both ways.
    fn beam_weights(&self) -> [(isize, f64); 9] {
        let a_patch = self.azimuth_deg() / self.reflectivity.radar.beam_width_deg;
        std::array::from_fn(|index| {
            let offset = index as isize - 4;
            (offset, exp(-8.0 * std::f64::consts::LN_2 * (offset as f64 * a_patch).powi(2)))
        })
    }
}
