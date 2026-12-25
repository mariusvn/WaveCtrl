//! Plays a recording through the radars of one side. Time goes by fixed ticks, so that the picture of a moment is the same whether it
//! was played or jumped to; copies of the engine kept on the way make jumps short.

use crate::detection::{Antenna, Detector, Look, OurModel};
use crate::model::{Echo, RadarModel, Reason, echo_of, radar_model};
use crate::plot::{Heard, Plot, measure, take_complete};
use crate::sites::carried_antenna;
use crate::tracker::Tracker;
use picture::geometry::{METRES_PER_FOOT, MPS_PER_KNOT, bearing_deg};
use picture::{HISTORY_STEP_S, Picture, RadarState, RadarStatus};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::{Flat, Mount, Object, Side, State, Station, World};

/// Beams advance by this much at a time. `HISTORY_STEP_S` is a whole number of ticks.
pub(crate) const TICK_S: f64 = 0.4;
const HISTORY_TICKS: u64 = (HISTORY_STEP_S / TICK_S + 0.5) as u64;
/// Looking for two tracks of one aircraft compares them all: often enough every 4 s.
const TWINS_TICKS: u64 = 10;
/// A jump plays at most this much: 30 s.
const CHECKPOINT_TICKS: u64 = 75;
const SEED: u64 = 0x5761_7665_4374_726c;
/// Radars do not turn together: the golden angle spreads their beams, however many they are.
const PHASE_STEP_DEG: f64 = 137.507_764;
/// On its wheels, an aircraft is not hidden: it is parked.
const PARKED_HEIGHT_M: f64 = 10.0;
const PARKED_SPEED_KT: f64 = 5.0;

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
    /// Of a radar that never moves.
    fixed_antenna: Option<Antenna>,
    phase_deg: f64,
}

struct Flyer {
    /// Index in the recording.
    object: usize,
    echo: Echo,
}

/// What never changes during a replay.
struct Stage {
    world: Arc<World>,
    side: Side,
    sites: Vec<Site>,
    models: Vec<&'static RadarModel>,
    flyers: Vec<Flyer>,
}

/// Everything that changes from tick to tick: its copy is enough to go on from there.
#[derive(Clone)]
struct Engine {
    /// Ticks already played.
    tick: u64,
    /// One for each flyer, at the time of the last tick.
    states: Vec<Option<State>>,
    /// Plots of each radar whose resolution cell the beam may still be crossing.
    pending: Vec<Vec<Plot>>,
    tracker: Tracker,
    /// One for each flyer, for Debrief: the tracker never reads it.
    last_seen_s: Vec<Option<f64>>,
}

pub struct Replay {
    stage: Stage,
    detector: Box<dyn Detector>,
    engine: Engine,
    /// At every `CHECKPOINT_TICKS`, from the first tick.
    checkpoints: Vec<Engine>,
    asked_time_s: f64,
}

impl Replay {
    pub fn new(world: Arc<World>, side: Side) -> Replay {
        Replay::with_detector(world, side, Box::new(OurModel))
    }

    /// With another way to decide what a radar detects.
    pub fn with_detector(world: Arc<World>, side: Side, detector: Box<dyn Detector>) -> Replay {
        let stage = Stage::new(world, side);
        let engine = Engine::new(&stage);
        Replay { stage, detector, checkpoints: vec![engine.clone()], engine, asked_time_s: 0.0 }
    }

    pub fn world(&self) -> &Arc<World> {
        &self.stage.world
    }

    /// The picture of a moment, before or after the last one asked. It stays inside the recording.
    pub fn picture_at(&mut self, time_s: f64) -> Arc<Picture> {
        let duration_s = self.stage.world.recording.duration_s.max(0.0);
        // `max` also turns a time that is not a number into zero
        let time_s = time_s.max(0.0).min(duration_s);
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
        let tracks = self.engine.tracker.tracks_at(time_s, &self.stage.models, &shown_radars);
        for &radar in tracks.iter().flat_map(|track| &track.seen_by) {
            radars[radar].contacts += 1;
        }
        Arc::new(Picture { time_s, tracks, radars })
    }

    /// Plays ahead for about `budget`, to make later jumps short; true once the whole recording was played.
    pub fn prepare(&mut self, budget: Duration) -> bool {
        let start = Instant::now();
        let last_tick = tick_at(self.stage.world.recording.duration_s);
        loop {
            let next_tick = self.checkpoints.len() as u64 * CHECKPOINT_TICKS;
            if next_tick > last_tick {
                return true;
            }
            let mut engine = self.checkpoints[self.checkpoints.len() - 1].clone();
            while engine.tick < next_tick {
                engine.play(&self.stage, self.detector.as_ref());
            }
            self.checkpoints.push(engine);
            if start.elapsed() >= budget {
                return next_tick + CHECKPOINT_TICKS > last_tick;
            }
        }
    }

    fn go_to(&mut self, tick: u64) {
        let nearest = ((tick / CHECKPOINT_TICKS) as usize).min(self.checkpoints.len() - 1);
        let is_checkpoint_nearer = self.checkpoints[nearest].tick > self.engine.tick;
        if tick < self.engine.tick || is_checkpoint_nearer {
            self.engine = self.checkpoints[nearest].clone();
        }
        while self.engine.tick < tick {
            self.engine.play(&self.stage, self.detector.as_ref());
            if self.engine.tick == self.checkpoints.len() as u64 * CHECKPOINT_TICKS {
                self.checkpoints.push(self.engine.clone());
            }
        }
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
            hidden.push(Hidden {
                kind: aircraft.kind.clone(),
                position: state.position,
                velocity_mps: state.velocity_mps,
                altitude_ft: state.altitude_m / METRES_PER_FOOT,
                ground_ft: ground_m / METRES_PER_FOOT,
                unseen_for_s: (time_s - self.engine.last_seen_s[index].unwrap_or(first_s)).max(0.0),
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
            let (carrier, fixed_antenna) = match station.mount {
                Mount::Fixed { .. } => (None, crate::sites::antenna_at(&world, station, 0.0)),
                Mount::Object { id, .. } => match objects.iter().position(|object| object.id == id) {
                    Some(index) => (Some(index), None),
                    None => continue,
                },
            };
            let phase_deg = sites.len() as f64 * PHASE_STEP_DEG;
            sites.push(Site { station: station.clone(), model, carrier, fixed_antenna, phase_deg });
        }
        let is_flyer = |object: &Object| object.is_aircraft() && !object.has_tag("Parachutist");
        let flyers = objects.iter().enumerate().filter(|(_, object)| is_flyer(object));
        let flyers = flyers.map(|(index, object)| Flyer { object: index, echo: echo_of(object) }).collect();
        let models = sites.iter().map(|site| site.model).collect();
        Stage { side, sites, models, flyers, world }
    }

    fn carrier(&self, site: &Site) -> Option<&Object> {
        site.carrier.map(|index| &self.world.recording.objects[index])
    }

    fn antenna_at(&self, site: &Site, time_s: f64) -> Option<Antenna> {
        let Some(carrier) = self.carrier(site) else { return site.fixed_antenna };
        let Mount::Object { mast_m, .. } = site.station.mount else { return None };
        Some(carried_antenna(&self.world.terrain, site.model, mast_m, &carrier.state_at(time_s)?))
    }

    /// A radar that will only appear later is not known yet.
    fn exists(&self, site: &Site, time_s: f64) -> bool {
        self.carrier(site).is_none_or(|carrier| carrier.samples.first().is_some_and(|first| first.time_s <= time_s))
    }

    fn antenna_or_reason(&self, site: &Site, time_s: f64) -> Result<Antenna, Reason> {
        self.antenna_at(site, time_s).ok_or_else(|| {
            let carrier = self.carrier(site);
            match carrier.and_then(|carrier| carrier.destroyed_s) {
                Some(since_s) => Reason::Destroyed { since_s },
                None => Reason::Off { since_s: carrier.and_then(|carrier| carrier.removed_s).unwrap_or(0.0) },
            }
        })
    }

    fn status_at(&self, site: &Site, time_s: f64) -> Option<RadarStatus> {
        if !self.exists(site, time_s) {
            return None;
        }
        let (antenna, state) = match self.antenna_or_reason(site, time_s) {
            Ok(antenna) => (antenna, RadarState::Working),
            Err(Reason::Destroyed { since_s } | Reason::Off { since_s }) => {
                let last = self.carrier(site)?.samples.last()?;
                (Antenna { position: last.position, altitude_m: last.altitude_m }, RadarState::Lost { since_s })
            }
            Err(_) => return None,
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

/// Degrees from the beam to a bearing, in -180..180: positive while the beam has not reached it.
fn ahead_of_beam_deg(bearing_deg: f64, beam_deg: f64) -> f64 {
    (bearing_deg - beam_deg + 180.0).rem_euclid(360.0) - 180.0
}

impl Engine {
    fn new(stage: &Stage) -> Engine {
        Engine {
            tick: 0,
            states: stage.states_at(0.0),
            pending: vec![Vec::new(); stage.sites.len()],
            tracker: Tracker::new(),
            last_seen_s: vec![None; stage.flyers.len()],
        }
    }

    /// One tick: the beams turn, what they meet becomes plots, and plots refresh the tracks.
    fn play(&mut self, stage: &Stage, detector: &dyn Detector) {
        let (start_s, end_s) = (self.tick as f64 * TICK_S, (self.tick + 1) as f64 * TICK_S);
        let states_after = stage.states_at(end_s);
        let mut plots = Vec::new();
        for (radar, site) in stage.sites.iter().enumerate() {
            let antennas = [start_s, end_s].map(|time_s| stage.antenna_at(site, time_s));
            if let [Some(before), Some(after)] = antennas {
                self.sweep(stage, detector, radar, [before, after], &states_after);
            }
            take_complete(&mut self.pending[radar], site.model, start_s, &mut plots);
        }
        // nothing may depend on the order of the recording, which is that of the simulator's identifiers
        plots.sort_by(plot_order);
        self.tracker.receive(&plots, &stage.models);
        self.tracker.drop_lost(end_s);
        self.states = states_after;
        self.tick += 1;
        if self.tick.is_multiple_of(TWINS_TICKS) {
            self.tracker.join_twins(end_s, &stage.models);
        }
        if self.tick.is_multiple_of(HISTORY_TICKS) {
            self.tracker.remember_positions(end_s);
        }
    }

    /// Examines every aircraft that the beam of one radar passes during this tick.
    fn sweep(&mut self, stage: &Stage, detector: &dyn Detector, radar: usize, antennas: [Antenna; 2], states_after: &[Option<State>]) {
        let site = &stage.sites[radar];
        let start_s = self.tick as f64 * TICK_S;
        let beams_deg = [self.tick, self.tick + 1].map(|tick| site.phase_deg + 360.0 * (tick as f64 * TICK_S / site.model.turn_s).fract());
        let already_pending = self.pending[radar].len();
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
            let answer = detector.examine(&stage.look(site, antenna, flyer, &state, time_s));
            if !answer.is_detected() {
                continue;
            }
            self.last_seen_s[index] = Some(time_s);
            let code = aircraft.squawk.filter(|_| answer.has_answered);
            let is_friend = code.is_some() && site.model.has_mode_4 && aircraft.side == Some(stage.side);
            let heard = Heard { has_echo: answer.echo.is_ok(), code, is_friend };
            self.pending[radar].push(measure(SEED, time_s, radar, site.model, antenna, &state, heard));
        }
        self.pending[radar][already_pending..].sort_by(plot_order);
    }
}

fn plot_order(a: &Plot, b: &Plot) -> std::cmp::Ordering {
    let by_position = || a.position[0].total_cmp(&b.position[0]).then(a.position[1].total_cmp(&b.position[1]));
    a.time_s.total_cmp(&b.time_s).then(a.radar.cmp(&b.radar)).then_with(by_position).then_with(|| a.code.cmp(&b.code))
}
