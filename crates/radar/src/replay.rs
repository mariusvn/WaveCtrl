//! Plays a recording through the radars of one side. Time goes by fixed ticks, so that the picture of a moment is the same whether it
//! was played or jumped to; copies of the engine kept on the way make jumps short.
//!
//! The recording may still be growing, when a mission is followed: `Replay::grow` takes in what came. The picture of a moment is then
//! that of the whole recording, as long as nothing about that moment comes after it was settled.

use crate::detection::{Antenna, Detector, Look, OurModel};
use crate::model::{Echo, RadarModel, Reason, echo_of, radar_model};
use crate::plot::{Heard, Plot, measure, take_complete};
use crate::sites::{carried_antenna, is_during, station_on, working_periods};
use crate::tracker::Tracker;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, MPS_PER_KNOT, bearing_deg, distance_m};
use picture::{HISTORY_STEP_S, Picture, RadarState, RadarStatus, Track};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::{Flat, Mount, Object, ObjectId, Recording, Side, State, Station, World};

/// Beams advance by this much at a time. `HISTORY_STEP_S` is a whole number of ticks.
pub(crate) const TICK_S: f64 = 0.4;
const HISTORY_TICKS: u64 = (HISTORY_STEP_S / TICK_S + 0.5) as u64;
/// Looking for two tracks of one aircraft compares them all: often enough every 4 s.
const TWINS_TICKS: u64 = 10;
/// A jump plays at most this much: 30 s, and as much again for each four hours of the recording, whose copies would otherwise fill the
/// memory.
const CHECKPOINT_TICKS: u64 = 75;
const LONG_TICKS: u64 = 36_000;
/// Nobody knows how long a mission will last: past this many copies, every other one is dropped and the next are twice as far apart.
/// That is what `LONG_TICKS` leaves to a recording, so this only happens to missions.
const MOST_CHECKPOINTS: usize = (LONG_TICKS / CHECKPOINT_TICKS) as usize + 1;
/// A mission keeps every sample of the last quarter of an hour, then about one a second (`Recording::thin`).
const FULL_DETAIL_S: f64 = 900.0;
const THIN_EVERY_S: f64 = 60.0;
const SEED: u64 = 0x5761_7665_4374_726c;
/// Radars do not turn together: the golden angle spreads their beams, however many they are.
const PHASE_STEP_DEG: f64 = 137.507_764;
/// On its wheels, an aircraft is not hidden: it is parked. The ground that we know may be some metres under that of the simulator.
const PARKED_HEIGHT_M: f64 = 20.0;
const PARKED_SPEED_KT: f64 = 5.0;
/// The slowest radar turns in 12 s.
const SEEN_LATELY_S: f64 = 15.0;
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

struct Site {
    station: Station,
    model: &'static RadarModel,
    /// Index of the object that carries it; none for a radar declared by the program.
    carrier: Option<usize>,
    /// When it works: from a second to another.
    periods: Vec<(f64, f64)>,
    /// Of a radar that never moves.
    fixed_antenna: Option<Antenna>,
    phase_deg: f64,
}

struct Flyer {
    id: ObjectId,
    /// Index in the recording.
    object: usize,
    echo: Echo,
}

/// What never changes during a replay, but for what a mission adds to it.
struct Stage {
    world: Arc<World>,
    side: Side,
    sites: Vec<Site>,
    models: Vec<&'static RadarModel>,
    flyers: Vec<Flyer>,
}

/// What changes from tick to tick.
struct Engine {
    progress: Progress,
    /// One for each flyer, at the time of the last tick.
    states: Vec<Option<State>>,
}

/// What cannot be found again without playing: its copy is enough to go on from there.
#[derive(Clone)]
struct Progress {
    /// Ticks already played.
    tick: u64,
    /// Plots of each radar whose resolution cell the beam may still be crossing.
    pending: Vec<Vec<Plot>>,
    tracker: Tracker,
    /// One for each flyer, for Debrief: the tracker never reads it. Copied often, for every aircraft of the recording.
    last_seen_s: Vec<Option<f32>>,
}

pub struct Replay {
    stage: Stage,
    detector: Box<dyn Detector>,
    engine: Engine,
    /// At every `checkpoint_ticks`, from the first tick.
    checkpoints: Vec<Progress>,
    checkpoint_ticks: u64,
    asked_time_s: f64,
    /// Nothing is played beyond: the end of the recording, or what is settled of a mission.
    end_s: f64,
    thinned_until_s: f64,
}

impl Replay {
    pub fn new(world: Arc<World>, side: Side) -> Replay {
        Replay::with_detector(world, side, Box::new(OurModel))
    }

    /// With another way to decide what a radar detects.
    pub fn with_detector(world: Arc<World>, side: Side, detector: Box<dyn Detector>) -> Replay {
        let stage = Stage::new(world, side);
        let engine = Engine::new(&stage);
        let end_s = stage.world.recording.duration_s.max(0.0);
        let checkpoint_ticks = CHECKPOINT_TICKS * (1 + tick_at(end_s) / LONG_TICKS);
        Replay { stage, detector, checkpoints: vec![engine.progress.clone()], checkpoint_ticks, engine, asked_time_s: 0.0, end_s, thinned_until_s: 0.0 }
    }

    /// Of a mission that goes on: `world` holds what is known of it, which is settled until `settled_s`.
    pub fn of_mission(world: Arc<World>, side: Side, settled_s: f64) -> Replay {
        Replay { end_s: settled_s.max(0.0), checkpoint_ticks: CHECKPOINT_TICKS, ..Replay::new(world, side) }
    }

    /// Takes in what came of the mission. The world is not shared while it grows: it would be copied whole.
    pub fn grow(&mut self, piece: Recording, settled_s: f64) {
        self.stage.grow(piece);
        self.engine.fit(&self.stage);
        // `max` also leaves out what is not a number
        self.end_s = self.end_s.max(settled_s);
        let old_s = self.end_s - FULL_DETAIL_S;
        if old_s - self.thinned_until_s >= THIN_EVERY_S {
            Arc::make_mut(&mut self.stage.world).recording.thin(self.thinned_until_s, old_s);
            self.thinned_until_s = old_s;
        }
    }

    /// The mission is over: what is known of it is a recording, to its very end.
    pub fn finish(&mut self) {
        self.end_s = self.stage.world.recording.duration_s.max(self.end_s);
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
        let tracks = self.engine.progress.tracker.tracks_at(time_s, &self.stage.models, &shown_radars);
        for &radar in tracks.iter().flat_map(|track| &track.seen_by) {
            radars[radar].contacts += 1;
        }
        let aircraft: Vec<&Object> = self.stage.flyers.iter().map(|flyer| &self.stage.world.recording.objects[flyer.object]).collect();
        let surface = crate::surface::targets(&self.stage.world, self.stage.side, &aircraft, time_s);
        Arc::new(Picture { time_s, tracks, radars, surface })
    }

    /// Plays ahead for about `budget`, to make later jumps short; true once the whole recording was played.
    pub fn prepare(&mut self, budget: Duration) -> bool {
        let start = Instant::now();
        let last_tick = tick_at(self.end_s);
        loop {
            let next_tick = self.checkpoints.len() as u64 * self.checkpoint_ticks;
            if next_tick > last_tick {
                return true;
            }
            let mut engine = Engine::resume(&self.stage, &self.checkpoints[self.checkpoints.len() - 1]);
            while engine.progress.tick < next_tick {
                engine.play(&self.stage, self.detector.as_ref());
            }
            self.remember(engine.progress);
            if start.elapsed() >= budget {
                return self.checkpoints.len() as u64 * self.checkpoint_ticks > last_tick;
            }
        }
    }

    fn remember(&mut self, progress: Progress) {
        self.checkpoints.push(progress);
        if self.checkpoints.len() > MOST_CHECKPOINTS {
            self.checkpoint_ticks *= 2;
            let checkpoint_ticks = self.checkpoint_ticks;
            self.checkpoints.retain(|progress| progress.tick.is_multiple_of(checkpoint_ticks));
        }
    }

    fn go_to(&mut self, tick: u64) {
        let nearest = ((tick / self.checkpoint_ticks) as usize).min(self.checkpoints.len() - 1);
        let is_checkpoint_nearer = self.checkpoints[nearest].tick > self.engine.progress.tick;
        if tick < self.engine.progress.tick || is_checkpoint_nearer {
            self.engine = Engine::resume(&self.stage, &self.checkpoints[nearest]);
        }
        while self.engine.progress.tick < tick {
            self.engine.play(&self.stage, self.detector.as_ref());
            if self.engine.progress.tick == self.checkpoints.len() as u64 * self.checkpoint_ticks {
                self.remember(self.engine.progress.clone());
            }
        }
    }

    /// The track of an aircraft in the last picture, for a direction finder that hears its pilot. Only if the radars of the side see that very
    /// aircraft now: a pilot parked beside the runway is not the one who lands.
    pub fn track_of(&self, id: ObjectId, picture: &Picture) -> Option<u32> {
        let index = self.stage.flyers.iter().position(|flyer| flyer.id == id)?;
        let last_seen_s = f64::from(self.engine.progress.last_seen_s[index]?);
        let aircraft = &self.stage.world.recording.objects[self.stage.flyers[index].object];
        let place = aircraft.state_at(picture.time_s)?.position;
        if picture.time_s - last_seen_s > SEEN_LATELY_S {
            return None;
        }
        let code = aircraft.squawk_at(picture.time_s);
        // the track may not have heard its code yet, but never says another one
        let is_possible = |track: &&Track| track.coasting_s.is_none() && (track.code.is_none() || track.code == code);
        let gap_m = |track: &Track| distance_m(track.position, place);
        let nearest = picture.tracks.iter().filter(is_possible).min_by(|a, b| gap_m(a).total_cmp(&gap_m(b)))?;
        (gap_m(nearest) < SAME_PLACE_M).then_some(nearest.number)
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
        let watching: Vec<(&Site, Result<Antenna, Reason>)> =
            stage.sites.iter().filter(|site| stage.exists(site, time_s)).map(|site| (site, stage.antenna_or_reason(site, time_s))).collect();
        let mut hidden = Vec::new();
        for (index, flyer) in stage.flyers.iter().enumerate() {
            let aircraft = &stage.world.recording.objects[flyer.object];
            let Some(state) = aircraft.state_at(time_s) else { continue };
            let ground_m = stage.world.terrain.height_m(state.position);
            let speed_kt = state.velocity_mps[0].hypot(state.velocity_mps[1]) / MPS_PER_KNOT;
            let is_parked = state.altitude_m - ground_m < PARKED_HEIGHT_M && speed_kt < PARKED_SPEED_KT;
            // everybody on the side knows where their radar aircraft is
            let is_radar = watching.iter().any(|(site, antenna)| site.carrier == Some(flyer.object) && antenna.is_ok());
            if is_parked || is_radar {
                continue;
            }
            let by_radar: Vec<(String, Reason)> = watching
                .iter()
                .map_while(|(site, antenna)| {
                    let reason = match antenna {
                        Ok(antenna) => {
                            let answer = self.detector.examine(&stage.look(site, *antenna, flyer, &state, time_s));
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
            let last_seen_s = self.engine.progress.last_seen_s[index].map_or(first_s, f64::from);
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

impl Stage {
    fn new(world: Arc<World>, side: Side) -> Stage {
        let objects = &world.recording.objects;
        let mut sites = Vec::new();
        for station in world.stations.iter().filter(|station| station.side == side) {
            let Some(model) = radar_model(&station.kind) else { continue };
            let (carrier, periods, fixed_antenna) = match station.mount {
                Mount::Fixed { .. } => (None, vec![(f64::NEG_INFINITY, f64::INFINITY)], crate::sites::antenna_at(&world, station, 0.0)),
                Mount::Object { id, .. } => match objects.iter().position(|object| object.id == id) {
                    Some(index) => (Some(index), working_periods(model, &objects[index]), None),
                    None => continue,
                },
            };
            let phase_deg = sites.len() as f64 * PHASE_STEP_DEG;
            sites.push(Site { station: station.clone(), model, carrier, periods, fixed_antenna, phase_deg });
        }
        let flyers = objects.iter().enumerate().filter(|(_, object)| is_flyer(object));
        let flyers = flyers.map(|(index, object)| Flyer { id: object.id, object: index, echo: echo_of(object) }).collect();
        let models = sites.iter().map(|site| site.model).collect();
        Stage { side, sites, models, flyers, world }
    }

    /// Aircraft and radars keep their places, which the engine and its copies count by; new ones come after them.
    fn grow(&mut self, piece: Recording) {
        let world = Arc::make_mut(&mut self.world);
        let former_count = world.recording.objects.len();
        let described = world.recording.add(piece);
        let objects = &world.recording.objects;
        let index_of = |id: ObjectId| objects.binary_search_by_key(&id, |object| object.id).expect("a recording forgets no object");
        if objects.len() != former_count {
            for flyer in &mut self.flyers {
                flyer.object = index_of(flyer.id);
            }
            for site in &mut self.sites {
                if let Mount::Object { id, .. } = site.station.mount {
                    site.carrier = Some(index_of(id));
                }
            }
        }
        for id in described {
            let index = index_of(id);
            let object = &objects[index];
            if is_flyer(object) {
                let echo = echo_of(object);
                match self.flyers.iter_mut().find(|flyer| flyer.id == id) {
                    Some(flyer) => flyer.echo = echo,
                    None => self.flyers.push(Flyer { id, object: index, echo }),
                }
            }
            let is_known_site = || self.sites.iter().any(|site| site.carrier == Some(index));
            if object.side == Some(self.side) && let Some(model) = radar_model(&object.kind) && !is_known_site() {
                let phase_deg = self.sites.len() as f64 * PHASE_STEP_DEG;
                let station = station_on(object, model, self.side);
                world.stations.push(station.clone());
                self.models.push(model);
                self.sites.push(Site { station, model, carrier: Some(index), periods: Vec::new(), fixed_antenna: None, phase_deg });
            }
        }
        // those of a radar aircraft change as it flies, and a destroyed radar stops
        for site in &mut self.sites {
            if let Some(carrier) = site.carrier {
                site.periods = working_periods(site.model, &objects[carrier]);
            }
        }
    }

    fn carrier(&self, site: &Site) -> Option<&Object> {
        site.carrier.map(|index| &self.world.recording.objects[index])
    }

    fn antenna_at(&self, site: &Site, time_s: f64) -> Option<Antenna> {
        let Some(carrier) = self.carrier(site) else { return site.fixed_antenna };
        if !is_during(&site.periods, time_s) {
            return None;
        }
        let Mount::Object { mast_m, .. } = site.station.mount else { return None };
        Some(carried_antenna(&self.world.terrain, site.model, mast_m, &carrier.state_at(time_s)?))
    }

    /// A radar that will only appear later is not known yet, nor is a radar aircraft that did not take off.
    fn exists(&self, site: &Site, time_s: f64) -> bool {
        site.periods.first().is_some_and(|&(from_s, _)| from_s <= time_s)
    }

    /// When it last stopped working.
    fn stopped_s(&self, site: &Site, time_s: f64) -> Option<f64> {
        site.periods.iter().rev().map(|&(_, to_s)| to_s).find(|&to_s| to_s <= time_s)
    }

    fn antenna_or_reason(&self, site: &Site, time_s: f64) -> Result<Antenna, Reason> {
        self.antenna_at(site, time_s).ok_or_else(|| {
            let destroyed_s = self.carrier(site).and_then(|carrier| carrier.destroyed_s);
            match destroyed_s.filter(|&destroyed_s| destroyed_s <= time_s) {
                Some(since_s) => Reason::Destroyed { since_s },
                None => Reason::Off { since_s: self.stopped_s(site, time_s).unwrap_or(0.0) },
            }
        })
    }

    fn status_at(&self, site: &Site, time_s: f64) -> Option<RadarStatus> {
        if !self.exists(site, time_s) {
            return None;
        }
        let (antenna, state) = match self.antenna_at(site, time_s) {
            Some(antenna) => (antenna, RadarState::Working),
            None => {
                // what became of it since is not known: neither that it was destroyed on the ground, nor where its wreck fell
                let since_s = self.stopped_s(site, time_s)?;
                let samples = &self.carrier(site)?.samples;
                let last = samples.get(samples.partition_point(|sample| sample.time_s <= since_s).checked_sub(1)?)?;
                (Antenna { position: last.position, altitude_m: last.altitude_m }, RadarState::Lost { since_s })
            }
        };
        let model = site.model;
        Some(RadarStatus {
            name: site.station.name.clone(),
            kind: model.shown_as.clone(),
            position: antenna.position,
            antenna_altitude_m: antenna.altitude_m,
            state,
            contacts: 0,
            turn_s: model.turn_s,
            echo_range_m: model.echo_range_m(),
            ceiling_m: model.ceiling_m(),
            transponder_range_m: model.transponder_range_m(),
            measures_altitude: model.measures_altitude,
            blind_cone_deg: model.highest_elevation_deg,
            lowest_elevation_deg: model.lowest_elevation_deg,
        })
    }

    fn look<'a>(&'a self, site: &'a Site, antenna: Antenna, flyer: &Flyer, state: &'a State, time_s: f64) -> Look<'a> {
        Look {
            time_s,
            station: &site.station,
            model: site.model,
            antenna,
            aircraft: &self.world.recording.objects[flyer.object],
            state,
            echo: flyer.echo,
            terrain: &self.world.terrain,
        }
    }

    fn states_at(&self, time_s: f64) -> Vec<Option<State>> {
        self.flyers.iter().map(|flyer| self.world.recording.objects[flyer.object].state_at(time_s)).collect()
    }
}

fn is_flyer(object: &Object) -> bool {
    object.is_aircraft() && !object.has_tag("Parachutist")
}

/// Degrees from the beam to a bearing, in -180..180: positive while the beam has not reached it.
fn ahead_of_beam_deg(bearing_deg: f64, beam_deg: f64) -> f64 {
    (bearing_deg - beam_deg + 180.0).rem_euclid(360.0) - 180.0
}

impl Progress {
    /// Makes room for the aircraft and the radars that came since.
    fn fit(&mut self, stage: &Stage) {
        self.pending.resize_with(stage.sites.len(), Vec::new);
        self.last_seen_s.resize(stage.flyers.len(), None);
    }
}

impl Engine {
    fn new(stage: &Stage) -> Engine {
        let progress =
            Progress { tick: 0, pending: vec![Vec::new(); stage.sites.len()], tracker: Tracker::new(), last_seen_s: vec![None; stage.flyers.len()] };
        Engine { progress, states: stage.states_at(0.0) }
    }

    fn resume(stage: &Stage, progress: &Progress) -> Engine {
        let mut progress = progress.clone();
        progress.fit(stage);
        let states = stage.states_at(progress.tick as f64 * TICK_S);
        Engine { progress, states }
    }

    fn fit(&mut self, stage: &Stage) {
        self.progress.fit(stage);
        let time_s = self.progress.tick as f64 * TICK_S;
        let newcomers = stage.flyers.iter().skip(self.states.len());
        self.states.extend(newcomers.map(|flyer| stage.world.recording.objects[flyer.object].state_at(time_s)));
    }

    /// One tick: the beams turn, what they meet becomes plots, and plots refresh the tracks.
    fn play(&mut self, stage: &Stage, detector: &dyn Detector) {
        let tick = self.progress.tick;
        let (start_s, end_s) = (tick as f64 * TICK_S, (tick + 1) as f64 * TICK_S);
        let states_after = stage.states_at(end_s);
        let mut plots = Vec::new();
        for (radar, site) in stage.sites.iter().enumerate() {
            let antennas = [start_s, end_s].map(|time_s| stage.antenna_at(site, time_s));
            if let [Some(before), Some(after)] = antennas {
                self.sweep(stage, detector, radar, [before, after], &states_after);
            }
            take_complete(&mut self.progress.pending[radar], site.model, start_s, &mut plots);
        }
        // nothing may depend on the order of the recording, which is that of the simulator's identifiers
        plots.sort_by(plot_order);
        let tracker = &mut self.progress.tracker;
        tracker.receive(&plots, &stage.models);
        tracker.drop_lost(end_s);
        if (tick + 1).is_multiple_of(TWINS_TICKS) {
            tracker.join_twins(end_s, &stage.models);
        }
        if (tick + 1).is_multiple_of(HISTORY_TICKS) {
            tracker.remember_positions(end_s);
        }
        self.states = states_after;
        self.progress.tick = tick + 1;
    }

    /// Examines every aircraft that the beam of one radar passes during this tick.
    fn sweep(&mut self, stage: &Stage, detector: &dyn Detector, radar: usize, antennas: [Antenna; 2], states_after: &[Option<State>]) {
        let site = &stage.sites[radar];
        let start_tick = self.progress.tick;
        let start_s = start_tick as f64 * TICK_S;
        let beams_deg = [start_tick, start_tick + 1].map(|tick| site.phase_deg + 360.0 * (tick as f64 * TICK_S / site.model.turn_s).fract());
        let already_pending = self.progress.pending[radar].len();
        for (index, flyer) in stage.flyers.iter().enumerate() {
            // a radar aircraft does not see itself
            let (Some(before), Some(after)) = (&self.states[index], &states_after[index]) else { continue };
            if site.carrier == Some(flyer.object) {
                continue;
            }
            let ahead_deg = ahead_of_beam_deg(bearing_deg(antennas[0].position, before.position), beams_deg[0]);
            if !(0.0..90.0).contains(&ahead_deg) {
                continue;
            }
            // judged at both ends of the tick, so that an aircraft is met once and only once whatever its movement
            let left_deg = ahead_of_beam_deg(bearing_deg(antennas[1].position, after.position), beams_deg[1]);
            if left_deg >= 0.0 {
                continue;
            }
            let time_s = start_s + TICK_S * ahead_deg / (ahead_deg - left_deg);
            let aircraft = &stage.world.recording.objects[flyer.object];
            let (Some(state), Some(antenna)) = (aircraft.state_at(time_s), stage.antenna_at(site, time_s)) else { continue };
            let look = stage.look(site, antenna, flyer, &state, time_s);
            let answer = detector.examine(&look);
            if !answer.is_detected() {
                continue;
            }
            self.progress.last_seen_s[index] = Some(time_s as f32);
            let code = look.squawk().filter(|_| answer.has_answered);
            let is_friend = answer.has_answered && look.is_friend_in_mode_4();
            let heard = Heard { has_echo: answer.echo.is_ok(), code, is_friend };
            self.progress.pending[radar].push(measure(SEED, time_s, radar, site.model, antenna, &state, heard));
        }
        self.progress.pending[radar][already_pending..].sort_by(plot_order);
    }
}

fn plot_order(a: &Plot, b: &Plot) -> std::cmp::Ordering {
    let by_position = || a.position[0].total_cmp(&b.position[0]).then(a.position[1].total_cmp(&b.position[1]));
    a.time_s.total_cmp(&b.time_s).then(a.radar.cmp(&b.radar)).then_with(by_position).then_with(|| a.code.cmp(&b.code))
}
