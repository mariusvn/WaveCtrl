//! From the aircraft to the plots: which beam passes over which aircraft, and what comes back.
//!
//! Plots never depend on tracks. Those of one radar during one block of ticks are a pure function of the stage: blocks are computed in any
//! order, by several threads, ahead of the tracker, and those of late are kept.

use crate::detection::{Antenna, Detector, Findings, Look};
use crate::plot::{Plot, plot_order};
use crate::scan::{Beams, TICK_S};
use crate::stage::Stage;
use picture::geometry::bearing_deg;
use std::collections::BTreeMap;
use std::ops::Range;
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
const LEAST_SEARCHES_FOR_A_THREAD: u64 = 15_000;
/// Rough sieve on the side of the beam where an aircraft is, in parts of its distance: far more than the error of the calculation.
const SIEVE: f64 = 1e-6;

/// A beam over an aircraft.
struct Pass {
    time_s: f64,
    /// Index in `Stage::flyers`.
    flyer: usize,
    antenna: Antenna,
    state: State,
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
        let ground_m = picture::geometry::distance_m(antenna.position, state.position);
        Some(Pass { time_s, flyer: index, range_m: ground_m, antenna, state, bearing_deg })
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
        let mut passed = Vec::new();
        for step in 0..step_count {
            let [from_s, to_s] = [step, step + 1].map(|step| (tick as f64 + step as f64 / step_count as f64) * TICK_S);
            lookout.turn_to(to_s, |index| passed.push(index));
            self.waiting.extend(passed.drain(..).filter_map(|index| lookout.pass(index, from_s, step_s, to_s)));
        }
        // nothing may depend on the order of the recording, which is that of the simulator's identifiers
        self.waiting[already_waiting..].sort_by(pass_order);

        let start_s = tick as f64 * TICK_S;
        let is_of_block = tick >= self.first_tick;
        self.plots.extend(self.early.drain(..).filter(|_| is_of_block).map(|plot| (tick, plot)));
        while self.waiting.first().is_some_and(|first| first.time_s < start_s) {
            let neighbours = self.take_neighbours(lookout, detector);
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
        self.next_tick = tick + 1;
    }

    /// Takes out the first one that waits, and whoever is near it, near them, and so on; no later than a tick after it, or a whole sky of
    /// aircraft would hold together.
    fn take_neighbours(&mut self, lookout: &Lookout, detector: &dyn Detector) -> Vec<Pass> {
        let near = detector.neighbourhood(lookout.stage.sites[lookout.radar].model);
        let (near_s, near_deg) = (lookout.beams.crossing_s(near.across_deg), lookout.beams.spacing_deg / 2.0);
        let last_s = self.waiting[0].time_s + TICK_S;
        let mut neighbours = vec![self.waiting.remove(0)];
        let mut done = 0;
        while let Some(centre) = neighbours.get(done).map(|pass| (pass.time_s, pass.range_m, pass.bearing_deg)) {
            let (time_s, range_m, bearing_deg) = centre;
            let is_near = |other: &Pass| {
                (other.time_s - time_s).abs() <= near_s
                    && (other.range_m - range_m).abs() <= near.along_m
                    // another fixed array looks elsewhere at the same moment
                    && ((other.bearing_deg - bearing_deg + 180.0).rem_euclid(360.0) - 180.0).abs() <= near_deg
            };
            let mut index = 0;
            while index < self.waiting.len() && self.waiting[index].time_s <= last_s {
                if is_near(&self.waiting[index]) {
                    neighbours.push(self.waiting.remove(index));
                } else {
                    index += 1;
                }
            }
            done += 1;
        }
        neighbours.sort_by(pass_order);
        neighbours
    }

    fn of_tick<T>(items: &[(u64, T)], tick: u64) -> &[(u64, T)] {
        let bounds: Range<usize> = items.partition_point(|(known, _)| *known < tick)..items.partition_point(|(known, _)| *known <= tick);
        &items[bounds]
    }
}

fn look(lookout: &Lookout, detector: &dyn Detector, passes: &[Pass]) -> Findings {
    let stage = lookout.stage;
    let looks: Vec<Look> = passes.iter().map(|pass| stage.look(lookout.radar, pass.antenna, &stage.flyers[pass.flyer], &pass.state, pass.time_s)).collect();
    let mut findings = Findings::default();
    detector.observe(&looks, &mut findings);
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
    /// read already. `kept_tick` is read by somebody else.
    pub fn open(&mut self, stage: &Stage, ticks: Range<u64>, kept_tick: u64) {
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
        self.forget_oldest(kept_tick / BLOCK_TICKS);
    }

    fn forget_oldest(&mut self, kept: u64) {
        let plot_count = |block: &mut Block| block.streams.iter_mut().map(|stream| stream.get_mut().expect("a detector does not panic").plots.len()).sum::<usize>();
        let mut total: usize = self.blocks.values_mut().map(plot_count).sum();
        while self.blocks.len() > KEPT_BLOCKS || total > KEPT_PLOTS {
            let idle = self.blocks.iter().filter(|(number, block)| **number != kept && block.used < self.uses);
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
