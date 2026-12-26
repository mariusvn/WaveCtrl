//! From the aircraft to the plots: which beam passes over which aircraft, and what comes back.
//!
//! Plots never depend on tracks. Those of one radar during one block of ticks are a pure function of the stage: blocks are computed in any
//! order, by several threads, ahead of the tracker, and those of late are kept.

use crate::detection::{Antenna, Detector, Findings, Look, Sweep};
use crate::plot::{Plot, plot_order};
use crate::scan::{Beams, TICK_S};
use crate::sight::drop_m;
use crate::stage::Stage;
use picture::geometry::{bearing_deg, distance_m};
use std::collections::BTreeMap;
use std::ops::{Range, RangeInclusive};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;
use world::{Flat, Object, Sample, State};

/// 30 s.
pub(crate) const BLOCK_TICKS: u64 = 75;
/// A block begins this much earlier, without telling: some aircraft of its first tick may belong with others met just before.
const LEAD_TICKS: u64 = 2;
/// Blocks kept, and the plots that they may hold together: some 20 MB. The newest ones and those at work stay in any case.
const KEPT_BLOCKS: usize = 24;
const KEPT_PLOTS: usize = 120_000;
/// Aircraft looked for by a radar during a tick, under which another thread costs more than it brings.
const LEAST_SEARCHES_FOR_A_THREAD: u64 = 1000;
/// Rough sieve on the side of the beam where an aircraft is, in parts of its distance: far more than the error of the calculation.
const SIEVE: f64 = 1e-6;

/// A beam over an aircraft.
struct Pass {
    time_s: f64,
    /// Index in `Stage::flyers`.
    flyer: usize,
    antenna: Antenna,
    state: State,
    /// Along the ray.
    range_m: f64,
    bearing_deg: f64,
}

/// That radar detected that aircraft. The truth: for Debrief, and for who speaks on the radio.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sighting {
    pub flyer: usize,
    pub time_s: f64,
}

/// A straight line between two samples of an aircraft, to follow it from tick to tick without searching among them.
#[derive(Clone, Copy, Default)]
struct Course {
    from_s: f64,
    until_s: f64,
    from: Flat,
    velocity_mps: Flat,
    /// There is no aircraft until `until_s`.
    is_absent: bool,
}

impl Course {
    /// The one that holds at that moment.
    fn of(object: &Object, time_s: f64) -> Course {
        let end_s = object.removed_s.unwrap_or(f64::INFINITY);
        if time_s >= end_s {
            return Course { from_s: end_s, until_s: f64::INFINITY, is_absent: true, ..Course::default() };
        }
        let next = object.samples.partition_point(|sample| sample.time_s <= time_s);
        let Some(before) = next.checked_sub(1).map(|index| object.samples[index]) else {
            let until_s = object.samples.first().map_or(f64::INFINITY, |first| first.time_s).min(end_s);
            return Course { from_s: f64::NEG_INFINITY, until_s, is_absent: true, ..Course::default() };
        };
        let still = Course { from_s: before.time_s, until_s: end_s, from: before.position, ..Course::default() };
        object.samples.get(next).map_or(still, |after: &Sample| {
            let velocity_mps = [0, 1].map(|axis| (after.position[axis] - before.position[axis]) / (after.time_s - before.time_s));
            Course { until_s: after.time_s.min(end_s), velocity_mps, ..still }
        })
    }

    fn holds_at(&self, time_s: f64) -> bool {
        (self.from_s..self.until_s).contains(&time_s)
    }

    fn position_at(&self, time_s: f64) -> Flat {
        [0, 1].map(|axis| self.from[axis] + self.velocity_mps[axis] * (time_s - self.from_s))
    }
}

/// Finds the aircraft that one radar passes, step after step.
struct Lookout<'a> {
    stage: &'a Stage,
    radar: usize,
    beams: Beams,
    courses: Vec<Course>,
    /// Aircraft that the beam was about to pass at the end of the last step.
    is_ahead: Vec<bool>,
    antenna: Option<Antenna>,
}

impl<'a> Lookout<'a> {
    fn new(stage: &'a Stage, radar: usize, time_s: f64) -> Lookout<'a> {
        let site = &stage.sites[radar];
        let courses = stage.flyers.iter().map(|flyer| Course::of(&stage.world.recording.objects[flyer.object], time_s)).collect();
        let mut lookout = Lookout { stage, radar, beams: site.beams, courses, is_ahead: vec![false; stage.flyers.len()], antenna: None };
        lookout.turn_to(time_s, |_| {});
        lookout
    }

    /// Turns the beam to that moment. `passed` is told which aircraft it may have gone over since the last one.
    fn turn_to(&mut self, time_s: f64, mut passed: impl FnMut(usize)) {
        let site = &self.stage.sites[self.radar];
        self.antenna = self.stage.antenna_at(site, time_s);
        let Some(antenna) = self.antenna else {
            self.is_ahead.fill(false);
            return;
        };
        let objects = &self.stage.world.recording.objects;
        let beam_deg = self.beams.beam_deg(time_s);
        let (beam_east, beam_north) = beam_deg.to_radians().sin_cos();
        for (index, course) in self.courses.iter_mut().enumerate() {
            if !course.holds_at(time_s) {
                *course = Course::of(&objects[self.stage.flyers[index].object], time_s);
            }
            if course.is_absent {
                self.is_ahead[index] = false;
                continue;
            }
            let place = course.position_at(time_s);
            let offset = [place[0] - antenna.position[0], place[1] - antenna.position[1]];
            let margin_m = SIEVE * (offset[0].abs() + offset[1].abs() + 1.0);
            // metres clockwise of the beam, and along it
            let (aside_m, along_m) = if self.beams.is_single() {
                (offset[0] * beam_north - offset[1] * beam_east, offset[0] * beam_east + offset[1] * beam_north)
            } else {
                let bearing_deg = bearing_deg([0.0, 0.0], offset) - self.beams.origin_deg(antenna.facing_deg);
                let ahead_deg = self.beams.ahead_deg(bearing_deg, beam_deg);
                (ahead_deg.to_radians() * offset[0].hypot(offset[1]), self.beams.spacing_deg / 4.0 - ahead_deg)
            };
            if self.is_ahead[index] && aside_m < margin_m {
                passed(index);
            }
            self.is_ahead[index] = aside_m > -margin_m && along_m > -margin_m;
        }
    }

    /// `beam_deg`: where the first beam is at `from_s`; `beam`: which one of them.
    fn sweep(&self, antenna: Antenna, (from_s, to_s, beam_deg): (f64, f64, f64), beam: u32) -> Sweep<'a> {
        let site = &self.stage.sites[self.radar];
        let from_deg = beam_deg + self.beams.origin_deg(antenna.facing_deg) + self.beams.spacing_deg * beam as f64;
        Sweep {
            from_s,
            to_s,
            turn: self.beams.turn(from_s),
            from_deg,
            to_deg: from_deg + (to_s - from_s) / self.beams.turn_s * self.beams.spacing_deg,
            radar: self.radar,
            station: &site.station,
            model: site.model,
            antenna,
            stand: site.stand_at(from_s),
            terrain: &self.stage.world.terrain,
        }
    }

    /// Those of all its beams until `to_s`; before turning them there.
    fn false_plots(&self, from_s: f64, to_s: f64, detector: &dyn Detector, plots: &mut Vec<Plot>) {
        let Some(antenna) = self.antenna else { return };
        for stroke in self.beams.strokes(from_s, to_s) {
            for beam in 0..self.beams.count() {
                let sweep = self.sweep(antenna, stroke, beam);
                let known = plots.len();
                detector.false_plots(&sweep, plots);
                plots[known..].iter_mut().for_each(|plot| plot.false_per_m2 = detector.false_plots_per_m2(&sweep, plot.slant_range_m, plot.outwards) as f32);
            }
        }
    }

    /// Exactly when the beam went over an aircraft between two moments, if it did. Judged at both ends, so that an aircraft is met once and
    /// only once whatever its movement.
    fn pass(&self, index: usize, from_s: f64, step_s: f64, to_s: f64) -> Option<Pass> {
        let site = &self.stage.sites[self.radar];
        let object = self.stage.flyers[index].object;
        // a radar aircraft does not see itself
        if site.carrier == Some(object) {
            return None;
        }
        let aircraft = &self.stage.world.recording.objects[object];
        let ahead_deg = |time_s: f64| {
            let (antenna, state) = (self.stage.antenna_at(site, time_s)?, aircraft.state_at(time_s)?);
            let bearing_deg = bearing_deg(antenna.position, state.position) - self.beams.origin_deg(antenna.facing_deg);
            Some(self.beams.ahead_deg(bearing_deg, self.beams.beam_deg(time_s)))
        };
        let (before_deg, after_deg) = (ahead_deg(from_s)?, ahead_deg(to_s)?);
        if !(0.0..self.beams.spacing_deg / 4.0).contains(&before_deg) || after_deg >= 0.0 {
            return None;
        }
        let time_s = from_s + step_s * before_deg / (before_deg - after_deg);
        let (antenna, state) = (self.stage.antenna_at(site, time_s)?, aircraft.state_at(time_s)?);
        let bearing_deg = bearing_deg(antenna.position, state.position);
        if !self.beams.covers(bearing_deg, antenna.facing_deg) {
            return None;
        }
        let ground_m = distance_m(antenna.position, state.position);
        let range_m = ground_m.hypot(state.altitude_m - antenna.altitude_m - drop_m(ground_m));
        Some(Pass { time_s, flyer: index, range_m, antenna, state, bearing_deg })
    }
}

/// What one radar finds during one block, as far as it was computed.
pub(crate) struct Stream {
    /// Of the block.
    first_tick: u64,
    next_tick: u64,
    /// In time order: the beam may not have left their neighbourhood yet.
    waiting: Vec<Pass>,
    /// Each with the tick at which the tracker gets it: the one after it was made. In the order of ticks.
    plots: Vec<(u64, Plot)>,
    /// Plots for the next tick, found with neighbours that were met in the tick before.
    early: Vec<Plot>,
    sightings: Vec<(u64, Sighting)>,
}

impl Stream {
    fn new(block: u64) -> Stream {
        let first_tick = block * BLOCK_TICKS;
        Stream { first_tick, next_tick: first_tick.saturating_sub(LEAD_TICKS), waiting: Vec::new(), plots: Vec::new(), early: Vec::new(), sightings: Vec::new() }
    }

    /// Goes on until that tick, not included, or until the deadline. False when it was cut short.
    fn advance(&mut self, stage: &Stage, detector: &dyn Detector, radar: usize, until_tick: u64, deadline: Option<Instant>) -> bool {
        let until_tick = until_tick.min(self.first_tick + BLOCK_TICKS);
        if self.next_tick >= until_tick {
            return true;
        }
        let mut lookout = Lookout::new(stage, radar, self.next_tick as f64 * TICK_S);
        while self.next_tick < until_tick {
            self.play(&mut lookout, detector);
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return self.next_tick >= until_tick;
            }
        }
        true
    }

    fn play(&mut self, lookout: &mut Lookout, detector: &dyn Detector) {
        let tick = self.next_tick;
        let step_count = lookout.beams.steps_in_a_tick();
        let step_s = TICK_S / step_count as f64;
        let already_waiting = self.waiting.len();
        let start_s = tick as f64 * TICK_S;
        let is_of_block = tick >= self.first_tick;
        self.plots.extend(self.early.drain(..).filter(|_| is_of_block).map(|plot| (tick, plot)));
        let mut passed = Vec::new();
        for step in 0..step_count {
            let [from_s, to_s] = [step, step + 1].map(|step| (tick as f64 + step as f64 / step_count as f64) * TICK_S);
            lookout.false_plots(from_s, to_s, detector, &mut self.early);
            lookout.turn_to(to_s, |index| passed.push(index));
            self.waiting.extend(passed.drain(..).filter_map(|index| lookout.pass(index, from_s, step_s, to_s)));
        }
        // nothing may depend on the order of the recording, which is that of the simulator's identifiers
        self.waiting[already_waiting..].sort_by(pass_order);

        let mut is_taken = vec![false; self.waiting.len()];
        while let Some(first) = (0..self.waiting.len()).find(|&index| !is_taken[index]).filter(|&first| self.waiting[first].time_s < start_s) {
            let neighbours = neighbours_of(first, &self.waiting, &mut is_taken, lookout, detector);
            let findings = look(lookout, detector, &neighbours);
            let (due, early): (Vec<Plot>, Vec<Plot>) = findings.plots.into_iter().partition(|plot| plot.time_s < start_s);
            self.early.extend(early);
            // those of the lead belong to the block before
            if is_of_block {
                self.plots.extend(due.into_iter().map(|plot| (tick, plot)));
                let sighting = |&index: &usize| (tick, Sighting { flyer: neighbours[index].flyer, time_s: neighbours[index].time_s });
                self.sightings.extend(findings.detected.iter().map(sighting));
            }
        }
        let mut taken = is_taken.into_iter();
        self.waiting.retain(|_| !taken.next().unwrap_or(false));
        self.next_tick = tick + 1;
    }

    fn of_tick<T>(items: &[(u64, T)], tick: u64) -> &[(u64, T)] {
        let bounds: Range<usize> = items.partition_point(|(known, _)| *known < tick)..items.partition_point(|(known, _)| *known <= tick);
        &items[bounds]
    }
}

/// Of those that wait, one with whoever is near it, near them, and so on; no later than a tick after it, or a whole sky of aircraft would
/// hold together.
fn neighbours_of<'a>(first: usize, waiting: &'a [Pass], is_taken: &mut [bool], lookout: &Lookout, detector: &dyn Detector) -> Vec<&'a Pass> {
    let near = detector.neighbourhood(lookout.stage.sites[lookout.radar].model);
    let (near_s, near_deg) = (lookout.beams.crossing_s(near.across_deg), lookout.beams.spacing_deg / 2.0);
    let are_near = |one: &Pass, other: &Pass| {
        (other.time_s - one.time_s).abs() <= near_s
            && (other.range_m - one.range_m).abs() <= near.along_m
            // another fixed array looks elsewhere at the same moment
            && ((other.bearing_deg - one.bearing_deg + 180.0).rem_euclid(360.0) - 180.0).abs() <= near_deg
    };
    let end = waiting.partition_point(|pass| pass.time_s <= waiting[first].time_s + TICK_S);
    is_taken[first] = true;
    let mut neighbours = vec![&waiting[first]];
    let mut done = 0;
    while let Some(centre) = neighbours.get(done).copied() {
        for index in first..end {
            if !is_taken[index] && are_near(centre, &waiting[index]) {
                is_taken[index] = true;
                neighbours.push(&waiting[index]);
            }
        }
        done += 1;
    }
    neighbours.sort_by(|a, b| pass_order(a, b));
    neighbours
}

fn look(lookout: &Lookout, detector: &dyn Detector, passes: &[&Pass]) -> Findings {
    let stage = lookout.stage;
    let looks: Vec<Look> = passes.iter().map(|pass| stage.look(lookout.radar, pass.antenna, &stage.flyers[pass.flyer], &pass.state, pass.time_s)).collect();
    let mut findings = Findings::default();
    detector.observe(&looks, &mut findings);
    if let Some(first) = passes.first() {
        let sweep = lookout.sweep(first.antenna, (first.time_s, first.time_s, lookout.beams.beam_deg(first.time_s)), 0);
        findings.plots.iter_mut().for_each(|plot| plot.false_per_m2 = detector.false_plots_per_m2(&sweep, plot.slant_range_m, plot.outwards) as f32);
    }
    findings
}

fn pass_order(a: &Pass, b: &Pass) -> std::cmp::Ordering {
    let values = |pass: &Pass| [pass.time_s, pass.state.position[0], pass.state.position[1], pass.state.altitude_m, pass.state.heading_deg];
    let pairs = values(a).into_iter().zip(values(b));
    pairs.map(|(a, b)| a.total_cmp(&b)).find(|order| order.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
}

/// One for each radar.
struct Block {
    streams: Vec<Mutex<Stream>>,
    used: u64,
    /// The recording changed since: fit for whoever only goes on from where it stopped, not for who begins it again.
    is_stale: bool,
}

/// Blocks of late, and the threads that compute them.
pub(crate) struct FrontEnd {
    blocks: BTreeMap<u64, Block>,
    thread_count: usize,
    uses: u64,
}

fn locked(stream: &Mutex<Stream>) -> MutexGuard<'_, Stream> {
    stream.lock().expect("a detector does not panic")
}

impl FrontEnd {
    pub fn new(thread_count: usize) -> FrontEnd {
        FrontEnd { blocks: BTreeMap::new(), thread_count: thread_count.max(1), uses: 0 }
    }

    /// Makes room for the blocks of these ticks, and drops others. `ticks.start` is the first tick that will be read: what came before was
    /// read already. `kept` are read by somebody else.
    pub fn open(&mut self, stage: &Stage, ticks: Range<u64>, kept: Range<u64>) {
        let blocks = ticks.start / BLOCK_TICKS..ticks.end.div_ceil(BLOCK_TICKS);
        self.uses += 1;
        for number in blocks {
            if let Some(block) = self.blocks.get_mut(&number)
                && block.is_stale
                && block.streams.iter_mut().any(|stream| stream.get_mut().expect("a detector does not panic").next_tick > ticks.start)
            {
                self.blocks.remove(&number);
            }
            let block = self.blocks.entry(number).or_insert_with(|| Block { streams: Vec::new(), used: 0, is_stale: false });
            // a radar may have come since
            block.streams.resize_with(stage.sites.len(), || Mutex::new(Stream::new(number)));
            block.used = self.uses;
        }
        self.forget_oldest(kept.start / BLOCK_TICKS..=kept.end / BLOCK_TICKS);
    }

    fn forget_oldest(&mut self, kept: RangeInclusive<u64>) {
        let plot_count = |block: &mut Block| block.streams.iter_mut().map(|stream| stream.get_mut().expect("a detector does not panic").plots.len()).sum::<usize>();
        let mut total: usize = self.blocks.values_mut().map(plot_count).sum();
        while self.blocks.len() > KEPT_BLOCKS || total > KEPT_PLOTS {
            let idle = self.blocks.iter().filter(|(number, block)| !kept.contains(number) && block.used < self.uses);
            let Some(oldest) = idle.min_by_key(|(_, block)| block.used).map(|(number, _)| *number) else { return };
            total -= self.blocks.remove(&oldest).as_mut().map_or(0, plot_count);
        }
    }

    /// The recording changed from that second on: what was computed of it must be computed again for who goes back to it.
    pub fn doubt(&mut self, changed_s: f64) {
        for (number, block) in &mut self.blocks {
            block.is_stale |= ((number + 1) * BLOCK_TICKS) as f64 * TICK_S > changed_s;
        }
    }

    /// How many ticks may be computed ahead of the tracker: more for a small sky, whose blocks are short to compute.
    pub fn window_ticks(&self, stage: &Stage) -> u64 {
        let searches = (stage.sites.len() * stage.flyers.len()).max(1);
        BLOCK_TICKS * (6000 / searches).clamp(2, 12) as u64
    }

    /// Work that computes the plots of these ticks, which must be open.
    pub fn work<'a>(&'a self, stage: &'a Stage, detector: &'a dyn Detector, ticks: Range<u64>, deadline: Option<Instant>) -> Work<'a> {
        let blocks = self.blocks.range(ticks.start / BLOCK_TICKS..ticks.end.div_ceil(BLOCK_TICKS));
        let units: Vec<Unit> = blocks.flat_map(|(_, block)| block.streams.iter().enumerate()).collect();
        let searches = (ticks.end - ticks.start) * (stage.sites.len() * stage.flyers.len()) as u64;
        let useful_threads = 1 + (searches / LEAST_SEARCHES_FOR_A_THREAD) as usize;
        Work { stage, detector, until_tick: ticks.end, deadline, next: AtomicUsize::new(0), thread_count: self.thread_count.min(useful_threads).min(units.len()), units }
    }

    /// Whether all the plots of these ticks are there, as they are now known to be.
    pub fn holds(&self, ticks: Range<u64>) -> bool {
        let is_ready = |block: u64| self.blocks.get(&block).is_some_and(|known| !known.is_stale) && self.is_ready(block, ticks.end.min((block + 1) * BLOCK_TICKS));
        ticks.is_empty() || (ticks.start / BLOCK_TICKS..ticks.end.div_ceil(BLOCK_TICKS)).all(is_ready)
    }

    /// Whether every radar was computed until that tick, not included.
    pub fn is_ready(&self, block: u64, until_tick: u64) -> bool {
        let is_done = |stream: &Mutex<Stream>| stream.try_lock().is_ok_and(|stream| stream.next_tick >= until_tick);
        self.blocks.get(&block).is_some_and(|block| block.streams.iter().all(is_done))
    }

    /// What the tracker gets at that tick, in an order that does not depend on the recording's.
    pub fn read(&self, tick: u64, plots: &mut Vec<Plot>, mut seen: impl FnMut(usize, Sighting)) {
        plots.clear();
        for (radar, stream) in self.blocks[&(tick / BLOCK_TICKS)].streams.iter().enumerate() {
            let stream = locked(stream);
            debug_assert!(stream.next_tick > tick);
            plots.extend(Stream::of_tick(&stream.plots, tick).iter().map(|(_, plot)| plot.clone()));
            Stream::of_tick(&stream.sightings, tick).iter().for_each(|(_, sighting)| seen(radar, *sighting));
        }
        plots.sort_by(plot_order);
    }
}

/// A radar during a block.
type Unit<'a> = (usize, &'a Mutex<Stream>);

/// Streams to be computed, which any number of threads take one after the other.
pub(crate) struct Work<'a> {
    stage: &'a Stage,
    detector: &'a dyn Detector,
    until_tick: u64,
    deadline: Option<Instant>,
    units: Vec<Unit<'a>>,
    next: AtomicUsize,
    thread_count: usize,
}

impl Work<'_> {
    /// Computes one of them; false when none is left, or no time.
    pub fn take_one(&self) -> bool {
        let Some((radar, stream)) = self.units.get(self.next.fetch_add(1, Ordering::Relaxed)) else { return false };
        locked(stream).advance(self.stage, self.detector, *radar, self.until_tick, self.deadline)
    }

    /// Computes all of them, on as many threads as they are worth, while `follow` runs on this one. It is given the time to end.
    pub fn while_following(&self, follow: impl FnOnce(&Self)) {
        std::thread::scope(|scope| {
            for _ in 1..self.thread_count {
                scope.spawn(|| while self.take_one() {});
            }
            follow(self);
        });
    }

    pub fn complete(&self) {
        self.while_following(|work| while work.take_one() {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::OurModel;
    use crate::model::{RadarModel, radar_model};
    use crate::scan::Scan;
    use picture::geometry::offset;
    use std::sync::Arc;
    use world::{Mount, ObjectId, Recording, Side, Station, Terrain, World};

    /// One radar at the origin, and aircraft that fly past all around it.
    fn stage(scan: Scan, turn_s: f64) -> Stage {
        let model = RadarModel { scan, turn_s, slowest_kt: 0.0, ..radar_model("Approach").unwrap().clone() };
        let aircraft = |index: u64| {
            let from = offset([0.0, 0.0], index as f64 * 37.0, 20_000.0 + index as f64 * 1000.0);
            let sample = |step: u32| Sample::new(step as f64 * 10.0, [from[0] + 1500.0 * step as f64, from[1]], 4000.0, 90.0);
            Object { id: ObjectId(index), kind: "Su-27".into(), tags: vec!["Air".into()], samples: (0..7).map(sample).collect(), ..Object::default() }
        };
        let station = Station { name: "Test".into(), kind: "Approach".into(), mount: Mount::Fixed { position: [0.0, 0.0], mast_m: 25.0 }, side: Side::Blue };
        let recording = Recording { duration_s: 60.0, objects: (0..10).map(aircraft).collect(), ..Recording::default() };
        let mut stage = Stage::new(Arc::new(World { recording, terrain: Terrain::flat(), stations: vec![station], airports: Vec::new() }), Side::Blue);
        // a test is the only place where a radar is not of the table
        let model: &'static RadarModel = Box::leak(Box::new(model));
        stage.sites[0].model = model;
        stage.sites[0].beams = Beams::new(scan, turn_s, 77.0);
        stage
    }

    /// A radar that misses nothing.
    struct Certain;

    impl Detector for Certain {
        fn examine(&self, _look: &Look) -> crate::detection::Answer {
            crate::detection::Answer { echo: Ok(()), has_answered: false }
        }
    }

    fn streams(stage: &Stage, detector: &dyn Detector, until_tick: u64) -> Vec<Stream> {
        let blocks = 0..until_tick.div_ceil(BLOCK_TICKS);
        let mut streams: Vec<Stream> = blocks.map(Stream::new).collect();
        streams.iter_mut().for_each(|stream| assert!(stream.advance(stage, detector, 0, until_tick, None)));
        streams
    }

    #[test]
    fn every_kind_of_radar_meets_each_aircraft_once_a_turn() {
        for (scan, turn_s) in [(Scan::Turning, 4.8), (Scan::Turning, 1.0), (Scan::AllAround, 2.0), (Scan::AllAround, 0.5)] {
            let stage = stage(scan, turn_s);
            let streams = streams(&stage, &Certain, 150);
            for flyer in 0..stage.flyers.len() {
                let met_s: Vec<f64> = streams.iter().flat_map(|stream| &stream.sightings).filter(|(_, sighting)| sighting.flyer == flyer).map(|(_, sighting)| sighting.time_s).collect();
                let turns = 60.0 / turn_s;
                assert!((met_s.len() as f64 - turns).abs() <= 2.0, "{scan:?} in {turn_s} s: aircraft {flyer} met {} times", met_s.len());
                assert!(met_s.windows(2).all(|pair| (pair[1] - pair[0] - turn_s).abs() < turn_s / 4.0), "{scan:?} in {turn_s} s: {met_s:?}");
            }
        }
    }

    #[test]
    fn a_fixed_array_sees_nothing_behind_it() {
        let stage = stage(Scan::Sector { width_deg: 120.0 }, 2.0);
        let streams = streams(&stage, &Certain, 150);
        let bearings_deg: Vec<f64> = streams.iter().flat_map(|stream| &stream.plots).map(|(_, plot)| bearing_deg([0.0, 0.0], plot.outwards)).collect();
        assert!(bearings_deg.len() > 50 && bearings_deg.iter().all(|&bearing_deg| !(61.0..299.0).contains(&bearing_deg)), "{bearings_deg:?}");
    }

    /// Tells how many aircraft are given together, and makes a false plot at each sweep.
    struct Counting;

    impl Detector for Counting {
        fn examine(&self, look: &Look) -> crate::detection::Answer {
            OurModel.examine(look)
        }

        fn neighbourhood(&self, _model: &RadarModel) -> crate::detection::Neighbourhood {
            crate::detection::Neighbourhood { across_deg: 40.0, along_m: 1500.0 }
        }

        fn observe(&self, looks: &[Look], findings: &mut Findings) {
            OurModel.observe(looks, findings);
            findings.plots.iter_mut().for_each(|plot| plot.chance = looks.len() as f32);
        }

        fn false_plots(&self, sweep: &Sweep, plots: &mut Vec<Plot>) {
            let (east, north) = sweep.from_deg.to_radians().sin_cos();
            let any = Look {
                time_s: sweep.from_s,
                turn: sweep.turn,
                entropy: 0,
                radar: sweep.radar,
                station: sweep.station,
                model: sweep.model,
                antenna: sweep.antenna,
                aircraft: &Object::default(),
                state: &State { position: [east * 9000.0, north * 9000.0], ..State::default() },
                body: wave::body::body_of("Su-27", &[]),
                stand: sweep.stand,
                terrain: sweep.terrain,
            };
            plots.push(Plot { chance: 0.0, ..crate::plot::measure(&any, &crate::detection::Answer { echo: Ok(()), has_answered: false }) });
        }

        fn false_plots_per_m2(&self, _radar: &Sweep, slant_range_m: f64, _outwards: Flat) -> f64 {
            if slant_range_m < 10_000.0 { 0.5 } else { 0.0 }
        }
    }

    #[test]
    fn neighbours_are_given_together_and_false_plots_come_with_their_density() {
        let stage = stage(Scan::Turning, 4.8);
        let streams = streams(&stage, &Counting, 150);
        let plots: Vec<&Plot> = streams.iter().flat_map(|stream| &stream.plots).map(|(_, plot)| plot).collect();
        let (made_up, true_ones): (Vec<&Plot>, Vec<&Plot>) = plots.into_iter().partition(|plot| plot.chance == 0.0);
        // one at each tick, whichever block it is in; those of the last one are not given yet
        assert_eq!(made_up.len(), 149);
        assert!(made_up.iter().all(|plot| plot.false_per_m2 == 0.5) && true_ones.iter().all(|plot| plot.false_per_m2 == 0.0));
        // 37 degrees and a kilometre apart, each with the next
        assert!(true_ones.iter().any(|plot| plot.chance > 1.0));
    }

    /// The ground of the sample, seen by the second radar of a side: its beam starts anywhere.
    #[test]
    fn the_false_plots_of_a_sector_come_from_where_it_looks() {
        let trailer = |id: u64| Object { id: ObjectId(id), kind: "Patriot str".into(), side: Some(Side::Blue), samples: vec![Sample::new(0.0, [0.0, 0.0], 0.0, 20.0)], ..Object::default() };
        let recording = Recording { duration_s: 60.0, objects: vec![trailer(1), trailer(2)], ..Recording::default() };
        let stations = crate::sites::stations(&recording, &[], Side::Blue);
        let terrain = Terrain::parse(include_bytes!("../../../samples/senaki.terrain")).unwrap();
        let stage = Stage::new(Arc::new(World { recording, terrain, stations, airports: Vec::new() }), Side::Blue);
        for radar in 0..2 {
            let mut plots = Vec::new();
            for number in 0..14 {
                let mut stream = Stream::new(number);
                stream.advance(&stage, &OurModel, radar, u64::MAX, None);
                plots.extend(stream.plots.into_iter().map(|(_, plot)| (plot.outwards[0].atan2(plot.outwards[1]).to_degrees() - 20.0 + 180.0).rem_euclid(360.0) - 180.0));
            }
            let (left, right) = plots.iter().fold((0.0f64, 0.0f64), |(left, right), &aside_deg| (left.min(aside_deg), right.max(aside_deg)));
            assert!(plots.len() > 100 && left >= -45.0 && right <= 45.0 && left < -30.0 && right > 30.0, "radar {radar}: {} from {left} to {right}", plots.len());
        }
    }

    /// Computed in one go, or tick after tick as a mission does.
    #[test]
    fn a_block_is_the_same_in_pieces() {
        let stage = stage(Scan::Turning, 4.8);
        let whole = streams(&stage, &Counting, 150);
        for (number, whole) in whole.iter().enumerate() {
            let mut pieces = Stream::new(number as u64);
            for tick in (number as u64 * BLOCK_TICKS..).take(BLOCK_TICKS as usize) {
                pieces.advance(&stage, &Counting, 0, tick + 1, None);
            }
            assert_eq!((&pieces.plots, pieces.sightings.len()), (&whole.plots, whole.sightings.len()));
        }
    }
}
