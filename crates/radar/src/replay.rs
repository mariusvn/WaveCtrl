//! Plays a recording through the radars of one side. Time goes by fixed ticks, so that the picture of a moment is the same whether it
//! was played or jumped to; copies of the tracker kept on the way make jumps short. The plots come ready from `front`.
//!
//! The recording may still be growing, when a mission is followed: `Replay::grow` takes in what came. The picture of a moment is then
//! that of the whole recording, as long as nothing about that moment comes after it was settled.

use crate::detection::{Antenna, Detector};
use crate::engine::OurModel;
use crate::front::{BLOCK_TICKS, FrontEnd};
use crate::model::Reason;
use crate::plot::Plot;
use crate::scan::TICK_S;
use crate::stage::{Site, Stage};
use crate::tracker::Tracker;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, MPS_PER_KNOT, distance_m};
use picture::{HISTORY_STEP_S, Picture, Track};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::{Flat, Object, ObjectId, Recording, Side, World};

const HISTORY_TICKS: u64 = (HISTORY_STEP_S / TICK_S + 0.5) as u64;
/// Looking for two tracks of one aircraft compares them all: often enough every 4 s.
const TWINS_TICKS: u64 = 10;
/// A jump plays at most this much: 30 s, and as much again for each four hours of the recording, whose copies would otherwise fill the
/// memory.
const CHECKPOINT_TICKS: u64 = BLOCK_TICKS;
const LONG_TICKS: u64 = 36_000;
/// Nobody knows how long a mission will last: past this many copies, every other one is dropped and the next are twice as far apart.
/// That is what `LONG_TICKS` leaves to a recording, so this only happens to missions.
const MOST_CHECKPOINTS: usize = (LONG_TICKS / CHECKPOINT_TICKS) as usize + 1;
/// The plots of the next 10 s are made before those of a jump that may never come: a picture that follows the last one then only tracks.
const NEAR_TICKS: u64 = 25;
/// What came last of a mission may still make plots change, those of its last blocks are not made ahead.
const UNSURE_S: f64 = 5.0;
/// A mission keeps every sample of the last quarter of an hour, then about one a second (`Recording::thin`).
const FULL_DETAIL_S: f64 = 900.0;
const THIN_EVERY_S: f64 = 60.0;
/// Threads that compute plots; more would wait for the tracker.
const MOST_THREADS: usize = 8;
/// Of the tracker, for plots that other threads are about to finish.
const WAIT: Duration = Duration::from_micros(50);
/// On its wheels, an aircraft is not hidden: it is parked. The ground that we know may be some metres under that of the simulator.
const PARKED_HEIGHT_M: f64 = 20.0;
const PARKED_SPEED_KT: f64 = 5.0;
/// Turns of a radar after which it does not see an aircraft any more, and the time for a plot to reach the tracker.
const SEEN_LATELY_TURNS: f64 = 2.2;
const SEEN_LATELY_MARGIN_S: f64 = 1.0;
/// How far a track may be from its aircraft, in a turn.
const SAME_PLACE_M: f64 = 1.5 * METRES_PER_NM;

/// An aircraft that no radar of the side detects. This is the truth: it is for Debrief alone, and goes in no `Picture`.
#[derive(Clone, PartialEq, Debug)]
pub struct Hidden {
    /// Its type: "Mi-24P".
    pub kind: String,
    pub position: Flat,
    /// True velocity over the map.
    pub velocity_mps: Flat,
    pub altitude_ft: f64,
    pub ground_ft: f64,
    /// Since a beam last found it, or since it exists if none ever did.
    pub unseen_for_s: f64,
    /// That of the radar which came nearest to seeing it.
    pub reason: Reason,
    /// Name of that radar.
    pub reason_radar: String,
    pub by_radar: Vec<(String, Reason)>,
}

/// What changes from tick to tick, and cannot be found again without playing: its copy is enough to go on from there.
#[derive(Clone)]
struct Progress {
    /// Ticks already played.
    tick: u64,
    tracker: Tracker,
    /// For Debrief, and never read by the tracker: one list for each radar, with one value for each flyer. Copied often, for every aircraft
    /// of the recording.
    last_seen_s: Vec<Vec<f32>>,
}

/// Of who was never seen.
const NEVER_S: f32 = f32::NEG_INFINITY;

pub struct Replay {
    stage: Stage,
    detector: Box<dyn Detector>,
    front: FrontEnd,
    now: Progress,
    /// Plays ahead of `now`, to make the next checkpoints.
    ahead: Option<Progress>,
    /// At every `checkpoint_ticks`, from the first tick.
    checkpoints: Vec<Progress>,
    checkpoint_ticks: u64,
    asked_time_s: f64,
    /// Nothing is played beyond: the end of the recording, or what is settled of a mission.
    end_s: f64,
    /// Of a mission that goes on.
    is_growing: bool,
    thinned_until_s: f64,
}

impl Replay {
    pub fn new(world: Arc<World>, side: Side) -> Replay {
        Replay::with_detector(world, side, Box::new(OurModel))
    }

    /// With another way to decide what a radar detects.
    pub fn with_detector(world: Arc<World>, side: Side, detector: Box<dyn Detector>) -> Replay {
        let stage = Stage::new(world, side);
        let now = Progress::new(&stage);
        let end_s = stage.world.recording.duration_s.max(0.0);
        let checkpoint_ticks = CHECKPOINT_TICKS * (1 + tick_at(end_s) / LONG_TICKS);
        // one is left to the window
        let thread_count = std::thread::available_parallelism().map_or(1, |count| count.get().saturating_sub(1)).clamp(1, MOST_THREADS);
        Replay {
            stage,
            detector,
            front: FrontEnd::new(thread_count),
            checkpoints: vec![now.clone()],
            checkpoint_ticks,
            now,
            ahead: None,
            asked_time_s: 0.0,
            end_s,
            is_growing: false,
            thinned_until_s: 0.0,
        }
    }

    /// On how many threads it computes at most. The pictures are the same.
    pub fn on_threads(self, thread_count: usize) -> Replay {
        Replay { front: FrontEnd::new(thread_count), ..self }
    }

    /// Of a mission that goes on: `world` holds what is known of it, which is settled until `settled_s`.
    pub fn of_mission(world: Arc<World>, side: Side, settled_s: f64) -> Replay {
        Replay { end_s: settled_s.max(0.0), is_growing: true, checkpoint_ticks: CHECKPOINT_TICKS, ..Replay::new(world, side) }
    }

    /// Takes in what came of the mission. The world is not shared while it grows: it would be copied whole.
    pub fn grow(&mut self, piece: Recording, settled_s: f64) {
        let changed_s = self.stage.grow(piece);
        self.front.doubt(changed_s);
        self.now.fit(&self.stage);
        // `max` also leaves out what is not a number
        self.end_s = self.end_s.max(settled_s);
        let old_s = self.end_s - FULL_DETAIL_S;
        if old_s - self.thinned_until_s >= THIN_EVERY_S {
            self.stage.thin(self.thinned_until_s, old_s);
            // a line between two samples begins before
            self.front.doubt(self.thinned_until_s - THIN_EVERY_S);
            self.thinned_until_s = old_s;
        }
    }

    /// The mission is over: what is known of it is a recording, to its very end.
    pub fn finish(&mut self) {
        self.end_s = self.stage.world.recording.duration_s.max(self.end_s);
        self.is_growing = false;
    }

    /// The last moment there is a picture of.
    pub fn end_s(&self) -> f64 {
        self.end_s
    }

    pub fn world(&self) -> &Arc<World> {
        &self.stage.world
    }

    /// The picture of a moment, before or after the last one asked. It stays inside the recording.
    pub fn picture_at(&mut self, time_s: f64) -> Arc<Picture> {
        // `max` also turns a time that is not a number into zero
        let time_s = time_s.max(0.0).min(self.end_s);
        self.asked_time_s = time_s;
        self.go_to(tick_at(time_s));

        let mut shown_radars = vec![None; self.stage.sites.len()];
        let mut radars = Vec::with_capacity(self.stage.sites.len());
        for (index, site) in self.stage.sites.iter().enumerate() {
            if let Some(status) = self.stage.status_at(site, time_s) {
                shown_radars[index] = Some(radars.len());
                radars.push(status);
            }
        }
        let tracks = self.now.tracker.tracks_at(time_s, &self.stage.models, &shown_radars);
        for &radar in tracks.iter().flat_map(|track| &track.seen_by) {
            radars[radar].contacts += 1;
        }
        let aircraft: Vec<&Object> = self.stage.flyers.iter().map(|flyer| &self.stage.world.recording.objects[flyer.object]).collect();
        let surface = crate::surface::targets(&self.stage.world, self.stage.side, &aircraft, time_s);
        Arc::new(Picture { time_s, tracks, radars, surface })
    }

    /// Whether the picture of that moment is a short way from what was played. If not, `prepare` leads there, a little at a time, and
    /// `picture_at` in one go.
    pub fn is_near(&self, time_s: f64) -> bool {
        let tick = tick_at(time_s.max(0.0).min(self.end_s));
        let nearest = self.checkpoints[((tick / self.checkpoint_ticks) as usize).min(self.checkpoints.len() - 1)].tick;
        let start = if self.now.tick <= tick { nearest.max(self.now.tick) } else { nearest };
        tick - start <= self.checkpoint_ticks
    }

    /// The last moment that a copy was made of.
    pub fn prepared_s(&self) -> f64 {
        ((self.checkpoints.len() as u64 - 1) * self.checkpoint_ticks) as f64 * TICK_S
    }

    /// What will be read next if the pictures follow each other.
    fn near_ticks(&self) -> Range<u64> {
        let last_tick = if self.is_growing { tick_at(self.end_s - UNSURE_S) / BLOCK_TICKS * BLOCK_TICKS } else { tick_at(self.end_s) };
        self.now.tick..last_tick.min(self.now.tick + NEAR_TICKS).max(self.now.tick)
    }

    /// Works ahead for about `budget`: on what follows the last picture, then on what makes later jumps short. True when nothing is left to do
    /// until another picture is asked.
    pub fn prepare(&mut self, budget: Duration) -> bool {
        let deadline = Instant::now() + budget;
        let near = self.near_ticks();
        if !self.front.holds(near.clone()) {
            self.front.open(&self.stage, near.clone(), near.clone());
            self.front.work(&self.stage, self.detector.as_ref(), near.clone(), Some(deadline)).complete();
            if Instant::now() >= deadline {
                return false;
            }
        }
        loop {
            // the last moment that a copy will be made of
            let last_tick = tick_at(self.end_s) / self.checkpoint_ticks * self.checkpoint_ticks;
            let played_tick = (self.checkpoints.len() as u64 - 1) * self.checkpoint_ticks;
            if played_tick >= last_tick {
                self.ahead = None;
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            let ahead = self.ahead.take().filter(|ahead| ahead.tick >= played_tick);
            let mut ahead = ahead.unwrap_or_else(|| self.checkpoints[self.checkpoints.len() - 1].clone());
            ahead.fit(&self.stage);
            let ticks = ahead.tick..last_tick.min((ahead.tick / BLOCK_TICKS * BLOCK_TICKS) + self.front.window_ticks(&self.stage));
            self.front.open(&self.stage, ticks.clone(), near.clone());
            let (front, stage, checkpoints, checkpoint_ticks) = (&self.front, &self.stage, &mut self.checkpoints, &mut self.checkpoint_ticks);
            // other threads make plots, and this one tracks as soon as a block is there
            front.work(stage, self.detector.as_ref(), ticks.clone(), Some(deadline)).while_following(|work| {
                let mut plots = Vec::new();
                while ahead.tick < ticks.end {
                    let block = ahead.tick / BLOCK_TICKS;
                    let block_end = ((block + 1) * BLOCK_TICKS).min(ticks.end);
                    if front.is_ready(block, block_end) {
                        while ahead.tick < block_end {
                            ahead.play(front, stage, &mut plots);
                            if ahead.tick == checkpoints.len() as u64 * *checkpoint_ticks {
                                remember(checkpoints, checkpoint_ticks, ahead.clone());
                            }
                            if Instant::now() >= deadline {
                                return;
                            }
                        }
                    } else if !work.take_one() {
                        if Instant::now() >= deadline {
                            return;
                        }
                        std::thread::sleep(WAIT);
                    }
                }
            });
            self.ahead = Some(ahead);
        }
    }

    fn go_to(&mut self, tick: u64) {
        let nearest = ((tick / self.checkpoint_ticks) as usize).min(self.checkpoints.len() - 1);
        let is_checkpoint_nearer = self.checkpoints[nearest].tick > self.now.tick;
        if tick < self.now.tick || is_checkpoint_nearer {
            self.now = self.checkpoints[nearest].clone();
            self.now.fit(&self.stage);
        }
        let mut plots = Vec::new();
        while self.now.tick < tick {
            // a few blocks at a time, or a long way would fill the memory
            let ticks = self.now.tick..tick.min((self.now.tick / BLOCK_TICKS * BLOCK_TICKS) + self.front.window_ticks(&self.stage));
            self.front.open(&self.stage, ticks.clone(), ticks.clone());
            self.front.work(&self.stage, self.detector.as_ref(), ticks.clone(), None).complete();
            while self.now.tick < ticks.end {
                self.now.play(&self.front, &self.stage, &mut plots);
                if self.now.tick == self.checkpoints.len() as u64 * self.checkpoint_ticks {
                    remember(&mut self.checkpoints, &mut self.checkpoint_ticks, self.now.clone());
                }
            }
        }
    }

    /// The track of an aircraft in the last picture, for a direction finder that hears its pilot. Only if the radars of the side see that very
    /// aircraft now: a pilot parked beside the runway is not the one who lands.
    pub fn track_of(&self, id: ObjectId, picture: &Picture) -> Option<u32> {
        let index = self.stage.flyers.iter().position(|flyer| flyer.id == id)?;
        let aircraft = &self.stage.world.recording.objects[self.stage.flyers[index].object];
        let place = aircraft.state_at(picture.time_s)?.position;
        if !self.is_seen_lately(index, picture.time_s) {
            return None;
        }
        let code = aircraft.squawk_at(picture.time_s);
        // the track may not have heard its code yet, but never says another one
        let is_possible = |track: &&Track| track.coasting_s.is_none() && (track.code.is_none() || track.code == code);
        let gap_m = |track: &Track| distance_m(track.position, place);
        let nearest = picture.tracks.iter().filter(is_possible).min_by(|a, b| gap_m(a).total_cmp(&gap_m(b)))?;
        (gap_m(nearest) < SAME_PLACE_M).then_some(nearest.number)
    }

    /// A beam found that aircraft within the last turns of its radar.
    fn is_seen_lately(&self, flyer: usize, time_s: f64) -> bool {
        self.stage.sites.iter().zip(&self.now.last_seen_s).any(|(site, last_seen_s)| {
            time_s - f64::from(last_seen_s[flyer]) <= SEEN_LATELY_TURNS * site.model.turn_s + SEEN_LATELY_MARGIN_S
        })
    }

    /// Where an aircraft is on the ground of an airport, if the last picture shows it there.
    pub fn place_on_ground(&self, id: ObjectId, picture: &Picture) -> Option<Flat> {
        let place = self.stage.world.recording.object(id)?.state_at(picture.time_s)?.position;
        picture.surface.iter().any(|target| target.position == place).then_some(place)
    }

    /// The aircraft in flight at the last moment asked that no radar of the side detects there. Debrief only.
    pub fn hidden(&self) -> Vec<Hidden> {
        let time_s = self.asked_time_s;
        let stage = &self.stage;
        let sites = stage.sites.iter().enumerate().filter(|(_, site)| stage.exists(site, time_s));
        let watching: Vec<(usize, &Site, Result<Antenna, Reason>)> = sites.map(|(radar, site)| (radar, site, stage.antenna_or_reason(site, time_s))).collect();
        let mut hidden = Vec::new();
        for (index, flyer) in stage.flyers.iter().enumerate() {
            let aircraft = &stage.world.recording.objects[flyer.object];
            let Some(state) = aircraft.state_at(time_s) else { continue };
            let ground_m = stage.world.terrain.height_m(state.position);
            let speed_kt = state.velocity_mps[0].hypot(state.velocity_mps[1]) / MPS_PER_KNOT;
            let is_parked = state.altitude_m - ground_m < PARKED_HEIGHT_M && speed_kt < PARKED_SPEED_KT;
            // everybody on the side knows where their radar aircraft is
            let is_radar = watching.iter().any(|(_, site, antenna)| site.carrier == Some(flyer.object) && antenna.is_ok());
            if is_parked || is_radar || self.is_seen_lately(index, time_s) {
                continue;
            }
            let by_radar: Vec<(String, Reason)> = watching
                .iter()
                .map_while(|(radar, site, antenna)| {
                    let reason = match antenna {
                        Ok(antenna) => {
                            let answer = self.detector.examine(&stage.look(*radar, *antenna, flyer, &state, time_s));
                            // a detection ends the search: the aircraft is not hidden
                            if answer.is_detected() {
                                return None;
                            }
                            answer.echo.err()?
                        }
                        Err(reason) => *reason,
                    };
                    Some((site.station.name.clone(), reason))
                })
                .collect();
            if by_radar.len() < watching.len() {
                continue;
            }
            let nearest = by_radar.iter().min_by(|(_, a), (_, b)| b.rank().cmp(&a.rank()).then(a.shortfall().total_cmp(&b.shortfall())));
            let (reason_radar, reason) = nearest.cloned().unwrap_or((String::new(), Reason::Off { since_s: 0.0 }));
            let first_s = aircraft.samples.first().map_or(0.0, |sample| sample.time_s);
            let last_seen_s = self.now.last_seen_s(index).unwrap_or(first_s);
            hidden.push(Hidden {
                kind: aircraft.kind.clone(),
                position: state.position,
                velocity_mps: state.velocity_mps,
                altitude_ft: state.altitude_m / METRES_PER_FOOT,
                ground_ft: ground_m / METRES_PER_FOOT,
                unseen_for_s: (time_s - last_seen_s).max(0.0),
                reason,
                reason_radar,
                by_radar,
            });
        }
        hidden
    }
}

/// Number of whole ticks at that time; the margin keeps 12 s from being just under 30 ticks.
fn tick_at(time_s: f64) -> u64 {
    (time_s.max(0.0) / TICK_S + 1e-6) as u64
}

/// Past a number of copies, every other one is dropped.
fn remember(checkpoints: &mut Vec<Progress>, checkpoint_ticks: &mut u64, progress: Progress) {
    checkpoints.push(progress);
    if checkpoints.len() > MOST_CHECKPOINTS {
        *checkpoint_ticks *= 2;
        checkpoints.retain(|progress| progress.tick.is_multiple_of(*checkpoint_ticks));
    }
}

impl Progress {
    fn new(stage: &Stage) -> Progress {
        let mut progress = Progress { tick: 0, tracker: Tracker::new(), last_seen_s: Vec::new() };
        progress.fit(stage);
        progress
    }

    /// Makes room for the aircraft and the radars that came since.
    fn fit(&mut self, stage: &Stage) {
        self.last_seen_s.resize_with(stage.sites.len(), Vec::new);
        self.last_seen_s.iter_mut().for_each(|of_radar| of_radar.resize(stage.flyers.len(), NEVER_S));
    }

    /// By any radar.
    fn last_seen_s(&self, flyer: usize) -> Option<f64> {
        let last_s = self.last_seen_s.iter().map(|of_radar| of_radar[flyer]).fold(NEVER_S, f32::max);
        (last_s > NEVER_S).then_some(f64::from(last_s))
    }

    /// One tick: the plots that the radars finished refresh the tracks. `plots` is only room for them.
    fn play(&mut self, front: &FrontEnd, stage: &Stage, plots: &mut Vec<Plot>) {
        let end_s = (self.tick + 1) as f64 * TICK_S;
        front.read(self.tick, plots, |radar, sighting| self.last_seen_s[radar][sighting.flyer] = sighting.time_s as f32);
        // `front` gives at each tick what was seen before it began
        self.tracker.receive_until(self.tick as f64 * TICK_S, plots, &stage.models);
        self.tracker.drop_lost(end_s, &stage.models);
        if (self.tick + 1).is_multiple_of(TWINS_TICKS) {
            self.tracker.join_twins(end_s, &stage.models);
        }
        if (self.tick + 1).is_multiple_of(HISTORY_TICKS) {
            self.tracker.remember_positions(end_s);
        }
        self.tick += 1;
    }
}
