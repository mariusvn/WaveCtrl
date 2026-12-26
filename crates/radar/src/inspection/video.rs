//! What a radar receives while it turns: the same pulses, over the same ground and with the same noise as those from which plots are made.

use super::site::{Passage, Post};
use super::{Beam, FOUND_FROM, SignalLine, TwoTurns, Video};
use crate::detection::Antenna;
use crate::engine::{Received, machine, with_returns};
use crate::stand::{Stand, in_parallel};
use picture::geometry::offset;
use std::cell::RefCell;
use std::ops::Range;
use wave::from_db;
use wave::ground::{FalsePlot, SECTORS};
use wave::receiver::{self, GroundLevel, Return, Workspace};
use world::Terrain;

/// Most distance cells and bearings kept: about what a screen shows.
const MOST_CELLS: usize = 1500;
const MOST_BEARINGS: usize = 1024;
/// A wide beam is drawn on more bearings than it has lines, or its echoes would be blocks.
const LEAST_BEARINGS: usize = 720;
/// Of what the radar did not find, up to `HIGHEST_OF_THE_REST`: raw, over the noise.
const RAW_SCALE_DB: [f32; 2] = [0.0, 56.0];
const HIGHEST_OF_THE_REST: u8 = 200;
/// Once filtered, the noise is all but black: only what almost passed the threshold is there, from so far under it.
const ALMOST_DB: f32 = 3.0;
const HIGHEST_OF_ALMOST: u8 = 40;
/// What passes the threshold by so much is as bright as can be.
const PLAIN_DB: f32 = 12.0;
/// Lines that one thread works out at a time.
const LINES_AT_ONCE: usize = 24;
const THREADS: usize = 4;

/// What one turn received, in bytes.
#[derive(PartialEq)]
pub struct TurnOfVideo {
    antenna: Antenna,
    cells: usize,
    bearings: usize,
    raw: Vec<u8>,
    filtered: Vec<u8>,
}

/// The ground as the receiver asks for it: cell by cell from its map, or in the mean around a radar that moves.
pub(super) struct Ground<'a> {
    stand: &'a Stand,
    mean: Option<Mean>,
}

/// Mean strengths around a radar that moves, bearing after bearing.
struct Mean {
    place_m: f64,
    levels: Vec<[f32; 2]>,
}

const MEAN_BEARINGS: usize = 72;
const MEAN_PLACES: usize = 160;

impl<'a> Ground<'a> {
    pub fn new(stand: &'a Stand, antenna: Antenna, terrain: &Terrain) -> Ground<'a> {
        if stand.has_map() || terrain.is_flat() {
            return Ground { stand, mean: None };
        }
        let place_m = stand.radar.instrumented_range_nm * picture::geometry::METRES_PER_NM / MEAN_PLACES as f64;
        let level = |index: usize| {
            let (bearing, place) = (index / MEAN_PLACES, index % MEAN_PLACES);
            let level = stand.level(antenna, offset(antenna.position, (bearing as f64 + 0.5) * 360.0 / MEAN_BEARINGS as f64, (place as f64 + 0.5) * place_m));
            [level.land as f32, level.sea as f32]
        };
        Ground { stand, mean: Some(Mean { place_m, levels: (0..MEAN_BEARINGS * MEAN_PLACES).map(level).collect() }) }
    }

    pub fn fill(&self, bearing_deg: f64, first_cell: i64, land: &mut [f32], sea: &mut [f32]) {
        let Some(mean) = &self.mean else {
            self.stand.fill(bearing_deg, first_cell, land, sea);
            return;
        };
        let bearing = (bearing_deg.rem_euclid(360.0) / 360.0 * MEAN_BEARINGS as f64) as usize % MEAN_BEARINGS;
        for (cell, (land, sea)) in (first_cell..).zip(land.iter_mut().zip(sea)) {
            let place = (cell as f64 * self.stand.radar.cell_m / mean.place_m) as usize;
            if cell >= 0 && place < MEAN_PLACES {
                [*land, *sea] = mean.levels[bearing * MEAN_PLACES + place];
            }
        }
    }
}

/// The echoes of a turn as the receiver gets them, with those of the ground that will make false plots.
fn with_echoes<T>(post: &Post, terrain: &Terrain, turn: i64, passages: &[Passage], use_them: impl FnOnce(Received) -> T) -> T {
    let looks: Vec<_> = passages.iter().map(|passage| passage.look(terrain)).collect();
    with_returns(&looks, |received| {
        let mut found: Vec<FalsePlot> = Vec::new();
        let width_deg = 360.0 / SECTORS as f64;
        for sector in 0..SECTORS {
            // the antenna may begin its turn within a sector: each side is then of another turn
            let [first, last] = [0.0, 1.0 - 1e-9].map(|part| post.beams.turn_at_bearing(turn, (sector as f64 + part) * width_deg));
            for of_radar in (first.min(last)..=last.max(first)).filter(|of_radar| *of_radar >= 0) {
                let mut drawn = Vec::new();
                post.stand.false_plots(of_radar as u64, sector, &mut drawn);
                let is_kept = |plot: &FalsePlot| post.beams.turn_at_bearing(turn, plot.bearing_deg) == of_radar && post.beams.covers(plot.bearing_deg, post.antenna.facing_deg);
                found.extend(drawn.into_iter().filter(is_kept));
            }
        }
        let of_ground: Vec<Return> = found.iter().map(|found| as_return(post, found)).collect();
        let [all, left] = [received.all, received.left].map(|returns| [returns, &of_ground].concat());
        use_them(Received { all: &all, left: &left, ..received })
    })
}

/// An echo of the ground, just as strong as what it is said to have been over what surrounds it.
fn as_return(post: &Post, found: &FalsePlot) -> Return<'static> {
    let receiver = &machine(post.model.radar).receiver;
    let level = post.stand.level(post.antenna, found.position);
    let ground = GroundLevel { land: level.land, sea: level.sea };
    let strength = from_db(found.strength_db - receiver.filtered_db(1.0, ground, None));
    Return { range_m: found.range_m, bearing_deg: found.bearing_deg, amplitude: strength.sqrt(), phase_turns: 0.0, radial_speed_mps: receiver.usual_speed_mps(), modulation: None }
}

/// What the radar received in one turn, counted from north to north.
pub fn turn_of_video(terrain: &Terrain, post: &Post, turn: i64, passages: &[Passage]) -> TurnOfVideo {
    let receiver = &machine(post.model.radar).receiver;
    let lines = receiver.lines_per_turn();
    let cells = (post.model.echo_range_m() / receiver.cell_m()).ceil() as usize;
    let cells_together = cells.div_ceil(MOST_CELLS);
    let kept_cells = cells.div_ceil(cells_together);
    let ground = Ground::new(&post.stand, post.antenna, terrain);
    let fill = |bearing_deg: f64, first_cell: i64, land: &mut [f32], sea: &mut [f32]| ground.fill(bearing_deg, first_cell, land, sea);
    let has_ground = !terrain.is_flat();

    let threshold_db = receiver.video_threshold_db();
    let threshold = from_db(threshold_db.into()) as f32;
    let raw_scale = Scale::new(RAW_SCALE_DB, [0, HIGHEST_OF_THE_REST]);
    let almost_scale = Scale::new([threshold_db - ALMOST_DB, threshold_db], [0, HIGHEST_OF_ALMOST]);
    let found_scale = Scale::new([threshold_db, threshold_db + PLAIN_DB], [FOUND_FROM, u8::MAX]);

    let turn_of_line = |line: usize| post.beams.turn_at_bearing(turn, receiver.line_bearing_deg(line));
    let looks_there = |line: usize| post.beams.covers(receiver.line_bearing_deg(line), post.antenna.facing_deg);
    let bytes = with_echoes(post, terrain, turn, passages, |Received { all, left, still_deg }| {
        in_parallel(lines.div_ceil(LINES_AT_ONCE), THREADS, |batch| {
            let of_batch = batch * LINES_AT_ONCE..((batch + 1) * LINES_AT_ONCE).min(lines);
            let mut bytes = [vec![0u8; of_batch.len() * kept_cells], vec![0u8; of_batch.len() * kept_cells]];
            // the lines of one turn of the antenna together
            let change = of_batch.clone().find(|&line| turn_of_line(line) != turn_of_line(of_batch.start)).unwrap_or(of_batch.end);
            for part in [of_batch.start..change, change..of_batch.end] {
                let of_radar = if part.is_empty() { -1 } else { turn_of_line(part.start) };
                if of_radar < 0 || !part.clone().any(looks_there) {
                    continue;
                }
                let first = (part.start - of_batch.start) * kept_cells;
                // so many beams from an aircraft that does not move, filters have nothing of it
                let is_beside = |line: usize| still_deg.iter().any(|deg| ((receiver.line_bearing_deg(line) - deg + 180.0).rem_euclid(360.0) - 180.0).abs() < 4.0 * post.model.radar.beam_width_deg);
                let has_still_one = part.clone().any(is_beside);
                with_memory(|workspace, video| {
                    receiver.video(post.stand.key, of_radar, part.clone(), cells, all, has_ground.then_some(&fill), workspace, video);
                    if has_still_one {
                        let raw = video.raw.clone();
                        receiver.video(post.stand.key, of_radar, part.clone(), cells, left, has_ground.then_some(&fill), workspace, video);
                        video.raw = raw;
                    }
                    let [raw_bytes, filtered_bytes] = &mut bytes;
                    for line in (0..part.len()).filter(|line| looks_there(part.start + line)) {
                        let of_line = |strengths: &[f32], kept: usize| strengths[line * cells..(line + 1) * cells][kept * cells_together..((kept + 1) * cells_together).min(cells)].iter().copied().fold(0.0, f32::max);
                        for kept in 0..kept_cells {
                            let (raw, filtered) = (of_line(&video.raw, kept), of_line(&video.filtered, kept));
                            // the radar found something there: that is what one looks for, even over a stronger ground
                            let found = (filtered >= threshold).then(|| found_scale.byte(filtered));
                            let place = first + line * kept_cells + kept;
                            raw_bytes[place] = found.unwrap_or_else(|| raw_scale.byte(raw));
                            filtered_bytes[place] = found.unwrap_or_else(|| almost_scale.byte(filtered));
                        }
                    }
                });
            }
            bytes
        })
    });
    let [raw, filtered] = [0, 1].map(|which| bytes.iter().flat_map(|batch| &batch[which]).copied().collect::<Vec<u8>>());
    let bearings = lines.clamp(LEAST_BEARINGS, MOST_BEARINGS);
    let lines_deg: Vec<f64> = (0..lines).map(|line| receiver.line_bearing_deg(line)).collect();
    let round = |bytes: &[u8]| on_even_bearings(bytes, kept_cells, &lines_deg, bearings);
    TurnOfVideo { antenna: post.antenna, cells: kept_cells, bearings, raw: round(&raw), filtered: round(&filtered) }
}

thread_local! {
    static MEMORY: RefCell<(Workspace, receiver::Video)> = RefCell::default();
}

fn with_memory<T>(work: impl FnOnce(&mut Workspace, &mut receiver::Video) -> T) -> T {
    MEMORY.with_borrow_mut(|(workspace, video)| work(workspace, video))
}

/// From a strength to a byte, evenly in decibels.
struct Scale {
    low_db: f32,
    by_db: f32,
    bytes: [f32; 2],
}

impl Scale {
    fn new([low_db, high_db]: [f32; 2], bytes: [u8; 2]) -> Scale {
        let bytes = bytes.map(f32::from);
        Scale { low_db, by_db: (bytes[1] - bytes[0]) / (high_db - low_db), bytes }
    }

    fn byte(&self, strength: f32) -> u8 {
        let decibels = wave::chance::ln_f32(strength.max(1e-6)) * (10.0 / std::f32::consts::LN_10);
        (self.bytes[0] + (decibels - self.low_db) * self.by_db).clamp(self.bytes[0], self.bytes[1]) as u8
    }
}

/// Between two lines. What was found on one of them only stays what it is: half of it would be neither.
fn between(before: u8, after: u8, part: u32) -> u8 {
    if (before >= FOUND_FROM) != (after >= FOUND_FROM) {
        return if part < 128 { before } else { after };
    }
    ((u32::from(before) * (256 - part) + u32::from(after) * part) >> 8) as u8
}

/// The lines of a radar do not follow one another evenly, and there may be fewer or more of them than bearings to draw. Each bearing takes
/// from the two lines around it, or the strongest of those that it holds, so that no echo is lost.
fn on_even_bearings(bytes: &[u8], cells: usize, lines_deg: &[f64], bearings: usize) -> Vec<u8> {
    let lines = lines_deg.len();
    let line = |line: usize| &bytes[line % lines * cells..][..cells];
    let mut even = Vec::with_capacity(bearings * cells);
    let step_deg = 360.0 / bearings as f64;
    for bearing in 0..bearings {
        let from_deg = bearing as f64 * step_deg;
        let held: Range<usize> = lines_deg.partition_point(|deg| *deg < from_deg)..lines_deg.partition_point(|deg| *deg < from_deg + step_deg);
        if lines > bearings && !held.is_empty() {
            let strongest = |cell: usize| held.clone().map(|held| line(held)[cell]).max().unwrap_or(0);
            even.extend((0..cells).map(strongest));
            continue;
        }
        let middle_deg = from_deg + step_deg / 2.0;
        let after = lines_deg.partition_point(|deg| *deg < middle_deg);
        let before = (after + lines - 1) % lines;
        let gap_deg = (lines_deg[after % lines] - lines_deg[before]).rem_euclid(360.0).max(1e-9);
        let part = ((middle_deg - lines_deg[before]).rem_euclid(360.0) / gap_deg * 256.0) as u32;
        even.extend(line(before).iter().zip(line(after)).map(|(&before, &after)| between(before, after, part)));
    }
    even
}

/// `radar`: its index in the picture. `north_s`: when the beam passed north for `now`.
pub fn video(post: &Post, radar: usize, north_s: f64, now: &TurnOfVideo, before: &TurnOfVideo) -> Video {
    Video {
        radar,
        centre: now.antenna.position,
        range_m: post.model.echo_range_m(),
        cells: now.cells,
        bearings: now.bearings,
        north_s,
        turn_s: post.model.turn_s,
        raw: TwoTurns { now: now.raw.clone(), before: before.raw.clone() },
        filtered: TwoTurns { now: now.filtered.clone(), before: before.filtered.clone() },
    }
}

/// What came back along one bearing in a turn, whose passages are given.
pub fn beam(terrain: &Terrain, post: &Post, radar: usize, turn: i64, time_s: f64, bearing_deg: f64, passages: &[Passage]) -> Beam {
    let receiver = &machine(post.model.radar).receiver;
    let cells = (post.model.echo_range_m() / receiver.cell_m()).ceil() as usize;
    let ground = Ground::new(&post.stand, post.antenna, terrain);
    let fill = |bearing_deg: f64, first_cell: i64, land: &mut [f32], sea: &mut [f32]| ground.fill(bearing_deg, first_cell, land, sea);
    let of_radar = post.beams.turn_at_bearing(turn, bearing_deg);
    let [received, points] = with_echoes(post, terrain, turn, passages, |Received { all, left, .. }| {
        [all, left].map(|returns| with_memory(|workspace, _| receiver.line(post.stand.key, of_radar, bearing_deg, cells, returns, (!terrain.is_flat()).then_some(&fill), workspace)))
    });
    let signal = SignalLine {
        cell_m: receiver.cell_m(),
        raw_db: received.iter().map(|point| point.raw_db).collect(),
        filtered_db: points.iter().map(|point| point.signal_db).collect(),
        threshold_db: points.iter().map(|point| point.threshold_db).collect(),
    };
    Beam { radar, time_s, bearing_deg, signal }
}
