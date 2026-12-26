//! Our model: what each radar receives when its beam passes over aircraft, worked out by the crate `wave` from the way of the wave to the
//! decision of the receiver (docs/RADAR_ENGINE.md). The truth stops here: what comes out is made of the measures of the radar.

use crate::detection::{Answer, Antenna, Detector, Findings, Look, Neighbourhood, Sweep};
use crate::model::{RadarModel, Reason};
use crate::plot::{Height, NEAREST_M, Plot, RadialSpeed, Reply};
use crate::sight::{drop_m, lowest_visible};
use picture::geometry::{METRES_PER_FOOT, MPS_PER_KNOT, bearing_deg, distance_m};
use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use wave::answer::{self, Asked, Reading, Reflection};
use wave::body::{self, Body, View};
use wave::chance;
use wave::ground::{FalsePlot, SECTORS, near_gain};
use wave::path::{FLOOR_DB, Grid, Path, Walk, Wave};
use wave::radar::{Chain, Polarisation};
use wave::receiver::{self, Evidence, GroundLevel, Receiver, Return, Workspace};
use wave::{from_db, to_db};
use world::{Flat, Terrain};

/// Slower and lower than both, an aircraft rolls on its wheels, or flies between the houses. Our ground is not exactly that of the simulator.
const ROLLING_KT: f64 = 50.0;
const ROLLING_M: f64 = 20.0;
/// Under this speed over the ground an aircraft is said to hover.
const HOVERING_KT: f64 = 20.0;
/// A ridge no higher than this over the ground of the aircraft is no ridge: it is the Earth that hides it.
const PLAIN_M: f64 = 60.0;
/// An echo with less chance than this to be seen is not worth playing its pulses.
const SURELY_NOT: f64 = 1e-3;
/// Seen from there, an aircraft is seen more often than not.
pub(crate) const EVEN_CHANCE: f64 = 0.5;
/// `Met::missing_db` is less than this from the truth, which takes a hundred times longer to work out: 2.7 dB at worst, found over many speeds
/// and grounds.
const ROUGH_DB: f64 = 5.0;
/// What an echo that is not seen lacks at least, when that is too little to be told.
const LEAST_MISSING_DB: f64 = 0.1;
/// A detection farther than this from any aircraft, in cells and in beams, is not made by one: see `is_without_aircraft`.
const FARTHEST_CELLS: f64 = 3.0;
const FARTHEST_BEAMS: f64 = 1.0;
/// Noise alone passes the threshold by more than this once in millions of looks.
const FAR_OVER_DB: f64 = 6.0;
/// A detection so much stronger than the mean of the ground around it is not made of that ground, be it `LEAST_ADDED_DB` weaker without the
/// aircraft: noise and ground follow the law of a waiting time, whose chance to pass 12 dB is e^-16. The strong points of the ground are in
/// that mean already.
const FAR_OVER_GROUND_DB: f64 = 15.0;
/// Under this part of the noise, the ground adds nothing: sixteen pulses together still leave it far under.
const FAINTEST_GROUND: f32 = 0.01;
/// An aircraft that adds less than this to what is there without it has not made the detection.
const LEAST_ADDED_DB: f64 = 3.0;
/// Faster than this along the beam, a speed was read on the wrong turn of the dial.
const FASTEST_MPS: f64 = 550.0;
/// An answer and an echo closer than this are one aircraft for the station.
const SAME_PLACE_M: f64 = 200.0;
/// Answers mix while the slant ranges differ by less than a train of pulses, and the beam that asks is this wide.
const MIXED_ANSWERS_M: f64 = 3100.0;
const ASKING_BEAM_DEG: f64 = 2.4;
/// Slower than this along the beam, what turns on an aircraft may be all that a radar sees of it.
const SLOW_MPS: f64 = 35.0;
/// The ground before a station, for the lobes of its answers: assumed.
const REFLECTION_ROUGHNESS_M: f64 = 0.8;
const REFLECTION_PART: f64 = 0.6;
/// Errors, in standard deviations, by which an echo at the edge of the range of the answers may be inside in truth.
const EDGE_ERRORS: f64 = 3.0;
const MODE_C_STEP_FT: f64 = 100.0;
/// Error of a height rounded to a hundred feet, with a little more for its smoothing.
const MODE_C_ERROR_FT: f64 = 40.0;
const FALSE_HEIGHT: u64 = 7;
const MEASURED_HEIGHT: u64 = 8;

/// One kind of radar, ready to look.
pub(crate) struct Machine {
    pub receiver: Receiver,
    pub wave: Wave,
    /// Strength of a pulse sent back by 1 m² at 1 m: see `wave::ground::Site`.
    pub pulse_level_db: f64,
    /// Under this strength of one pulse, nothing is worth playing.
    least_strength: f64,
    /// Strength of one pulse, in decibels, seen every other turn at a usual speed over quiet ground.
    even_db: f64,
    /// Speed along the beam under which the filters take an aircraft for the ground.
    pub needed_kt: f64,
}

/// Made at the first look of a radar of that kind.
pub(crate) fn machine(radar: &'static wave::Radar) -> &'static Machine {
    static MACHINES: OnceLock<Vec<OnceLock<Machine>>> = OnceLock::new();
    let all = wave::Radar::all();
    let machines = MACHINES.get_or_init(|| all.iter().map(|_| OnceLock::new()).collect());
    let index = all.iter().position(|known| std::ptr::eq(known, radar)).expect("a radar of the table");
    machines[index].get_or_init(|| Machine::new(radar))
}

impl Machine {
    fn new(radar: &wave::Radar) -> Machine {
        const FAR_M: f64 = 100_000.0;
        let receiver = Receiver::new(radar);
        let pulse_level_db = to_db(receiver.strength(1.0, FAR_M)) + 4.0 * to_db(FAR_M);
        let strength_db_for = |chance: f64| {
            let (mut least_db, mut most_db) = (-40.0, 40.0);
            for _ in 0..30 {
                let middle_db = (least_db + most_db) / 2.0;
                if receiver.chance_in_clear(middle_db) < chance { least_db = middle_db } else { most_db = middle_db }
            }
            (least_db, most_db)
        };
        let ((least_db, _), (_, even_db)) = (strength_db_for(SURELY_NOT), strength_db_for(EVEN_CHANCE));
        const STEP_KT: f64 = 2.0;
        const HALF_LOST_DB: f64 = 6.0;
        let ground = GroundLevel { land: from_db(30.0), sea: 0.0 };
        let is_enough = |speed_kt: &f64| receiver.filter_loss_db(ground, speed_kt * MPS_PER_KNOT) < HALF_LOST_DB;
        let needed_kt = (1..60).map(|step| f64::from(step) * STEP_KT).find(is_enough).unwrap_or(60.0 * STEP_KT);
        let wave = Wave { length_m: radar.wavelength_m(), polarisation: radar.polarisation };
        Machine { receiver, wave, pulse_level_db, least_strength: from_db(least_db), even_db, needed_kt }
    }
}

/// One aircraft as the beam meets it.
pub(crate) struct Met {
    pub slant_m: f64,
    pub bearing_deg: f64,
    pub elevation_deg: f64,
    /// Of the radar's own wave.
    pub path: Path,
    /// Along the ray, away from the radar, over the ground: an airborne radar takes its own movement away.
    pub away_mps: f64,
    pub view: View,
    pub body: Body,
    /// What the beam receives from the ground beside it.
    pub ground: GroundLevel,
    /// It stood there long enough for the map of the ground to have taken it in: only what turns on it is left.
    pub is_in_map: bool,
    /// Among the houses, where only surface radars look.
    is_rolling: bool,
    /// Nothing but the strength of its echo keeps it from being seen.
    volume: Result<(), Reason>,
}

pub(crate) fn grid(terrain: &Terrain) -> Grid<'_> {
    if terrain.is_flat() {
        return Grid::SEA;
    }
    let (heights, columns, rows) = (terrain.heights(), terrain.columns(), terrain.rows());
    Grid { heights, columns, rows, west_m: terrain.west_m(), south_m: terrain.south_m(), cell_m: terrain.cell_m() }
}

/// The ground whose echoes come back together with that of an aircraft: as far along the ray, hence farther than under it.
fn beside(antenna: Antenna, slant_m: f64, bearing_deg: f64) -> Flat {
    let (sine, cosine) = chance::sin_cos(bearing_deg.to_radians());
    [antenna.position[0] + sine * slant_m, antenna.position[1] + cosine * slant_m]
}

/// That of the radar's own wave to the aircraft where `walk` goes.
fn path(look: &Look, machine: &Machine, walk: &mut Walk) -> Path {
    walk.strength(look.state.altitude_m, machine.wave, |elevation_deg| look.model.radar.pattern_db(elevation_deg))
}

impl Met {
    /// Everything but the echo itself. `walk` is left on the way to the aircraft.
    pub fn new(look: &Look, machine: &Machine, walk: &mut Walk) -> Met {
        let mut met = Met::before_the_way(look);
        walk.go(&grid(look.terrain), look.antenna.position, look.antenna.altitude_m, look.state.position);
        met.path = path(look, machine, walk);
        if met.volume.is_ok() {
            let level = look.stand.level(look.antenna, beside(look.antenna, met.slant_m, met.bearing_deg));
            met.ground = GroundLevel { land: level.land, sea: level.sea };
        }
        met
    }

    /// What is told without reading the ground on the way there, which takes the longest: the path and the ground beside are to come.
    fn before_the_way(look: &Look) -> Met {
        let Look { model, antenna, state, .. } = *look;
        let radar = model.radar;
        let ground_m = distance_m(antenna.position, state.position).max(1.0);
        let above_m = state.altitude_m - antenna.altitude_m - drop_m(ground_m);
        let slant_m = ground_m.hypot(above_m);
        let elevation_deg = above_m.atan2(ground_m).to_degrees();
        let bearing_deg = bearing_deg(antenna.position, state.position);
        let range_m = model.echo_range_m();
        let volume = if slant_m > range_m {
            Err(Reason::OutOfRange { distance_m: slant_m, range_m })
        } else if elevation_deg > model.highest_elevation_deg {
            Err(Reason::AboveBeam)
        } else if elevation_deg < model.lowest_elevation_deg {
            Err(Reason::BelowBeam)
        } else if state.altitude_m > model.ceiling_m() {
            Err(Reason::AboveCeiling { ceiling_m: model.ceiling_m() })
        } else {
            Ok(())
        };
        let is_in_map = matches!(radar.chain, Chain::Filters) && !radar.is_airborne && has_stood(look, slant_m);
        let height_m = state.altitude_m - look.terrain.height_m(state.position);
        let is_rolling = height_m < ROLLING_M && state.velocity_mps[0].hypot(state.velocity_mps[1]) < ROLLING_KT * MPS_PER_KNOT;
        let along = [0, 1].map(|axis| (state.position[axis] - antenna.position[axis]) / slant_m);
        let away_mps = state.velocity_mps[0] * along[0] + state.velocity_mps[1] * along[1] + state.climb_mps * above_m / slant_m;
        let sway = body::sway_deg(look.entropy, look.time_s);
        // from the aircraft the radar is on the other side, and the Earth has turned a little under both
        let back_deg = -elevation_deg - 2.0 * drop_m(ground_m).atan2(ground_m).to_degrees();
        let view = View::new(state.heading_deg + sway[0], state.roll_deg + sway[1], state.pitch_deg + sway[2], bearing_deg + 180.0, back_deg);
        const UNKNOWN: Path = Path { strength_db: FLOOR_DB, pattern_db: 0.0, shadow_db: FLOOR_DB, mirror_db: 0.0, clearance: 0.0 };
        let ground = GroundLevel::default();
        Met { slant_m, bearing_deg, elevation_deg, path: UNKNOWN, away_mps, view, body: look.body, ground, is_in_map, is_rolling, volume }
    }

    /// Whether the receiver listens to what it sends back, be it strong enough.
    fn may_be_heard(&self, radar: &wave::Radar) -> bool {
        self.volume.is_ok() && !self.is_rejected(radar) && !self.is_rolling
    }

    /// Of one pulse over the noise, beam right on it, for an echo of that size.
    pub fn strength(&self, machine: &Machine, radar: &wave::Radar, echo_m2: f64) -> f64 {
        machine.receiver.strength(echo_m2, self.slant_m) * from_db(2.0 * self.path.strength_db) * near_gain(radar, self.slant_m)
    }

    pub fn mean_strength(&self, machine: &Machine, radar: &wave::Radar) -> f64 {
        self.strength(machine, radar, f64::from(self.body.mean_m2(&self.view, machine.wave.length_m)))
    }

    /// Still for the filters, and taken in by the map of the ground.
    fn is_still(&self, machine: &Machine) -> bool {
        self.is_in_map && self.away_mps.abs() < machine.needed_kt * MPS_PER_KNOT
    }

    /// Left out for being slow, whatever its echo.
    pub fn is_rejected(&self, radar: &wave::Radar) -> bool {
        self.away_mps.abs() < radar.rejected_below_kt * MPS_PER_KNOT
    }

    /// Taken away for not moving, however strong its echo is.
    pub fn is_taken_as_still(&self, machine: &Machine, radar: &wave::Radar) -> bool {
        self.is_still(machine) || self.is_rejected(radar)
    }

    /// Where the radar does not look, or listens no more.
    pub fn is_outside(&self) -> bool {
        self.volume.is_err()
    }

    /// On its wheels or among the houses: left to surface radars.
    pub fn is_rolling(&self) -> bool {
        self.is_rolling
    }

    /// Of being seen in one turn, whatever it does from turn to turn.
    pub fn chance(&self, machine: &Machine, radar: &wave::Radar) -> f64 {
        if self.volume.is_err() || self.is_rolling || self.is_still(machine) || self.is_rejected(radar) {
            return 0.0;
        }
        machine.receiver.chance_to_see(self.mean_strength(machine, radar), self.ground, Some(self.away_mps))
    }

    /// More often than not: the same as `chance` says, and nearly always faster.
    fn is_seen(&self, machine: &Machine, radar: &wave::Radar) -> bool {
        if self.volume.is_err() || self.is_rolling || self.is_still(machine) || self.is_rejected(radar) {
            return false;
        }
        let missing_db = self.missing_db(machine, radar);
        if missing_db.abs() > ROUGH_DB { missing_db < 0.0 } else { self.chance(machine, radar) >= EVEN_CHANCE }
    }

    /// About how many decibels more its echo would need to be seen every other turn; under zero, it has them.
    pub fn missing_db(&self, machine: &Machine, radar: &wave::Radar) -> f64 {
        const FARTHEST_DB: f64 = 120.0;
        let needed_db = machine.even_db + machine.receiver.filter_loss_db(self.ground, self.away_mps);
        (needed_db - to_db(self.mean_strength(machine, radar))).clamp(-FARTHEST_DB, FARTHEST_DB)
    }
}

/// The map of the ground that a radar keeps gives each turn an eighth of its weight (docs/radar/clutter_and_transponders.md): what stays in
/// one place for so many turns becomes ground.
pub(crate) const TURNS_TO_BE_GROUND: f64 = 12.0;

fn has_stood(look: &Look, slant_m: f64) -> bool {
    let Look { model, state, .. } = *look;
    if state.velocity_mps[0].hypot(state.velocity_mps[1]) > HOVERING_KT * MPS_PER_KNOT {
        return false;
    }
    let radar = model.radar;
    let within_m = radar.cell_m.max(radar.beam_width_deg.to_radians() * slant_m / 2.0);
    // what a recording begins with was there before
    const BEGINNING_S: f64 = 1.0;
    let first_s = look.aircraft.samples.first().map_or(0.0, |first| first.time_s);
    let since_s = look.time_s - TURNS_TO_BE_GROUND * model.turn_s;
    let before = look.aircraft.state_at(if first_s < BEGINNING_S { since_s.max(first_s) } else { since_s });
    before.is_some_and(|before| distance_m(before.position, state.position) < within_m)
}

/// Memory of one thread, from one look to the next.
#[derive(Default)]
struct Work {
    walk: Option<Walk>,
    workspace: Workspace,
    asked: Vec<Asked>,
    answers: Vec<answer::Answer>,
    false_plots: Vec<FalsePlot>,
}

thread_local! {
    static WORK: RefCell<Work> = RefCell::default();
}

fn walk_in<'a>(walk: &'a mut Option<Walk>, look: &Look) -> &'a mut Walk {
    walk.get_or_insert_with(|| Walk::new(&grid(look.terrain), look.antenna.position, look.antenna.altitude_m, look.state.position))
}

/// The echo of an aircraft in one passage.
struct Echoing {
    /// Index of the look.
    look: usize,
    range_m: f64,
    bearing_deg: f64,
    strength: f64,
    phase_turns: f64,
    away_mps: f64,
    is_turning: bool,
    /// Complex amplitude, in metres, that what turns on the aircraft is set against.
    amplitude: [f32; 2],
}

/// What turns on it, if that matters.
type Turning<'a> = Option<Box<dyn Fn(f64) -> [f32; 2] + Sync + 'a>>;

impl Echoing {
    fn as_return<'a>(&self, turning: &'a Turning) -> Return<'a> {
        Return {
            range_m: self.range_m,
            bearing_deg: self.bearing_deg,
            amplitude: self.strength.sqrt(),
            phase_turns: self.phase_turns,
            radial_speed_mps: self.away_mps,
            modulation: turning.as_deref(),
        }
    }
}

/// PLAN.md, section 4.
#[derive(Clone, Copy, Debug, Default)]
pub struct OurModel;

impl Detector for OurModel {
    /// More often than not, and if not, why.
    fn examine(&self, look: &Look) -> Answer {
        let (radar, machine) = (look.model.radar, machine(look.model.radar));
        WORK.with_borrow_mut(|work| {
            let met = Met::new(look, machine, walk_in(&mut work.walk, look));
            let echo = if met.is_seen(machine, radar) { Ok(()) } else { Err(why(look, machine, &met)) };
            let asked = is_asked(look, &met).then(|| asked(look, machine, work.walk.as_mut().expect("just made"), &met));
            let has_answered = asked.is_some_and(|asked| answer::margins(radar, Some(reflection(look)), &asked).chance >= EVEN_CHANCE);
            Answer { echo, has_answered }
        })
    }

    fn neighbourhood(&self, model: &RadarModel) -> Neighbourhood {
        // the echoes that the receiver mixes, and the trains of the answers
        let (along_m, across_deg) = machine(model.radar).receiver.reach();
        let asking = if model.radar.transponder.is_some() { (ASKING_BEAM_DEG, MIXED_ANSWERS_M) } else { (0.0, 0.0) };
        Neighbourhood { across_deg: asking.0.max(across_deg), along_m: asking.1.max(along_m) }
    }

    fn observe(&self, looks: &[Look], findings: &mut Findings) {
        for Seen { look, neighbour, plot } in seen_by_all(looks, None).0 {
            findings.detected.push(look);
            findings.detected.extend(neighbour);
            findings.plots.push(plot);
        }
        findings.detected.sort_unstable();
        findings.detected.dedup();
    }

    fn false_plots(&self, sweep: &Sweep, plots: &mut Vec<Plot>) {
        let (model, stand) = (sweep.model, sweep.stand);
        let width_deg = 360.0 / SECTORS as f64;
        let span_deg = sweep.to_deg - sweep.from_deg;
        if span_deg <= 0.0 {
            return;
        }
        WORK.with_borrow_mut(|work| {
            let (first, last) = ((sweep.from_deg / width_deg).floor() as i64, (sweep.to_deg / width_deg).floor() as i64);
            for sector in first..=last {
                work.false_plots.clear();
                stand.false_plots(sweep.turn, sector.rem_euclid(SECTORS as i64) as usize, &mut work.false_plots);
                let start_deg = sector.div_euclid(SECTORS as i64) as f64 * 360.0;
                for (index, found) in work.false_plots.iter().enumerate() {
                    let walked_deg = start_deg + found.bearing_deg - sweep.from_deg;
                    if !(0.0..span_deg).contains(&walked_deg) {
                        continue;
                    }
                    let time_s = sweep.from_s + (sweep.to_s - sweep.from_s) * walked_deg / span_deg;
                    let draw = chance::key(&[stand.key, sweep.turn, sector as u64, index as u64, FALSE_HEIGHT]);
                    let (sine, cosine) = found.bearing_deg.to_radians().sin_cos();
                    // an echo of the ground says any height that the beam holds there
                    let height = model.measures_altitude.then(|| {
                        let elevation = (chance::uniform(draw) * model.radar.beam_height_deg).to_radians();
                        let altitude_m = sweep.antenna.altitude_m + drop_m(found.range_m) + found.range_m * elevation.sin();
                        let error_ft = height_error_ft(model, found.range_m, found.strength_db);
                        Height { altitude_ft: altitude_m / METRES_PER_FOOT, error_ft, is_mode_c: false }
                    });
                    plots.push(Plot {
                        time_s,
                        radar: sweep.radar,
                        antenna: sweep.antenna,
                        slant_range_m: found.range_m,
                        outwards: [sine, cosine],
                        error_along_m: model.error_range_m.max(model.radar.cell_m / 4.0),
                        error_across_m: model.radar.beam_width_deg.to_radians() / 8.0 * found.range_m,
                        height,
                        away: None,
                        reply: silence(model, found.range_m),
                        has_echo: true,
                        chance: 0.3,
                        false_per_m2: 0.0,
                    });
                }
            }
        });
    }

    fn false_plots_per_m2(&self, radar: &Sweep, slant_range_m: f64, outwards: Flat) -> f64 {
        let place = [0, 1].map(|axis| radar.antenna.position[axis] + outwards[axis] * slant_range_m);
        radar.stand.false_plots_per_m2(place)
    }
}

/// The plots of aircraft that are neighbours, the answers first; and what the receiver has at the place of the one that is followed, if its
/// pulses were played.
fn seen_by_all(looks: &[Look], followed: Option<usize>) -> (Vec<Seen>, Option<Heard>) {
    let Some(first) = looks.first() else { return Default::default() };
    let machine = machine(first.model.radar);
    WORK.with_borrow_mut(|work| {
        work.asked.clear();
        // which look each question belongs to
        let mut askers = Vec::with_capacity(looks.len());
        let mut echoing = Vec::with_capacity(looks.len());
        for (index, look) in looks.iter().enumerate() {
            let mut met = Met::before_the_way(look);
            let (may_be_heard, is_asked) = (met.may_be_heard(look.model.radar), is_asked(look, &met));
            if !may_be_heard && !is_asked {
                continue;
            }
            let walk = walk_in(&mut work.walk, look);
            walk.go(&grid(look.terrain), look.antenna.position, look.antenna.altitude_m, look.state.position);
            if may_be_heard || machine.wave == QUESTION {
                met.path = path(look, machine, walk);
            }
            if is_asked {
                work.asked.push(asked(look, machine, walk, &met));
                askers.push(index);
            }
            echoing.extend(echo(look, index, machine, &met, false));
        }
        answer::answers(first.model.radar, Some(reflection(first)), &work.asked, &mut work.answers);
        let mut probe = Probe { look: followed, heard: None };
        let mut seen = play(looks, machine, &echoing, &mut work.workspace, &mut probe);
        let mut all = Vec::with_capacity(seen.len() + work.answers.len());
        for (answer, (asked, &look)) in work.answers.iter().zip(work.asked.iter().zip(&askers)) {
            if answer.is_heard {
                all.push(join(looks, look, asked, answer, &mut seen));
            }
        }
        all.append(&mut seen);
        (all, probe.heard)
    })
}

/// One passage over an aircraft, for whoever studies it.
pub(crate) struct Passing {
    pub met: Met,
    /// None when its pulses were not worth playing.
    pub heard: Option<Heard>,
    /// What was reported of it, or of the echo in which it melts with its neighbours.
    pub plot: Option<Plot>,
}

/// What the receiver has at the place of an echo.
pub(crate) struct Heard {
    pub evidence: Evidence,
    /// A plot was made there.
    pub is_seen: bool,
}

/// The very passage that `OurModel` observes: `looks` are those of the aircraft `own` and of its neighbours.
pub(crate) fn pass(looks: &[Look], own: usize) -> Passing {
    let look = &looks[own];
    let machine = machine(look.model.radar);
    let met = WORK.with_borrow_mut(|work| Met::new(look, machine, walk_in(&mut work.walk, look)));
    let (seen, heard) = seen_by_all(looks, Some(own));
    let is_there = |plot: &Plot| {
        let (sine, cosine) = met.bearing_deg.to_radians().sin_cos();
        let aside_m = ((plot.outwards[0] * cosine - plot.outwards[1] * sine) * met.slant_m).abs();
        let is_beside = aside_m < look.model.radar.beam_width_deg.to_radians() * met.slant_m;
        plot.has_echo && is_beside && (plot.slant_range_m - met.slant_m).abs() < FARTHEST_CELLS * look.model.radar.cell_m
    };
    let is_own = |seen: &&Seen| seen.look == own;
    let is_melted = heard.as_ref().is_some_and(|heard| heard.is_seen);
    let plot = seen.iter().find(is_own).or_else(|| seen.iter().find(|seen| is_melted && is_there(&seen.plot))).map(|seen| seen.plot.clone());
    Passing { met, heard, plot }
}

/// What comes back from the aircraft of a turn, for a picture of it, as the receiver wants it.
pub(crate) struct Received<'a> {
    /// By the antenna: raw.
    pub all: &'a [Return<'a>],
    /// Once the radar has taken away the aircraft that do not move, which its map or its filters hold for the ground.
    pub left: &'a [Return<'a>],
    /// Where those are.
    pub still_deg: &'a [f64],
}

pub(crate) fn with_returns<T>(looks: &[Look], use_them: impl FnOnce(Received) -> T) -> T {
    let Some(first) = looks.first() else { return use_them(Received { all: &[], left: &[], still_deg: &[] }) };
    let machine = machine(first.model.radar);
    let (mut all, mut left, mut still_deg) = (Vec::new(), Vec::new(), Vec::new());
    WORK.with_borrow_mut(|work| {
        for (index, look) in looks.iter().enumerate() {
            let met = Met::new(look, machine, walk_in(&mut work.walk, look));
            all.extend(echo(look, index, machine, &met, true));
            left.extend(echo(look, index, machine, &met, false));
            if met.is_taken_as_still(machine, look.model.radar) || met.is_in_map {
                still_deg.push(met.bearing_deg);
            }
        }
    });
    let turnings = [&all, &left].map(|echoing: &Vec<Echoing>| echoing.iter().map(|echoing| turning(&looks[echoing.look], machine, echoing)).collect::<Vec<Turning>>());
    let [all, left] = [(&all, &turnings[0]), (&left, &turnings[1])].map(|(echoing, turnings)| echoing.iter().zip(turnings).map(|(echoing, turning)| echoing.as_return(turning)).collect::<Vec<Return>>());
    use_them(Received { all: &all, left: &left, still_deg: &still_deg })
}

fn reflection(look: &Look) -> Reflection {
    let height_m = (look.antenna.altitude_m - look.terrain.height_m(look.antenna.position)).max(1.0);
    let part = if look.model.is_airborne { 0.0 } else { REFLECTION_PART };
    Reflection { height_m, roughness_m: REFLECTION_ROUGHNESS_M, part }
}

/// That of the questions of all secondary radars.
const QUESTION: Wave = Wave { length_m: wave::LIGHT_MPS / 1030e6, polarisation: Polarisation::Vertical };

/// Whether it has a transponder that is on, and the radar asks there.
fn is_asked(look: &Look, met: &Met) -> bool {
    let Some(range_m) = look.model.transponder_range_m() else { return false };
    let is_in_beam = met.elevation_deg <= look.model.highest_elevation_deg && met.elevation_deg >= look.model.lowest_elevation_deg;
    met.slant_m <= range_m && is_in_beam && (look.squawk().is_some() || look.is_friend_in_mode_4()) && !look.is_on_ground()
}

/// The question put to its transponder. `walk` goes to the aircraft.
fn asked(look: &Look, machine: &Machine, walk: &mut Walk, met: &Met) -> Asked {
    let (code, is_friend) = (look.squawk(), look.is_friend_in_mode_4());
    let is_same_wave = machine.wave == QUESTION;
    let path = if is_same_wave { met.path } else { walk.strength(look.state.altitude_m, QUESTION, |_| 0.0) };
    Asked {
        key: chance::key(&[look.stand.key, look.turn, look.entropy]),
        slant_range_m: met.slant_m,
        bearing_deg: met.bearing_deg,
        elevation_deg: met.elevation_deg,
        heading_deg: look.state.heading_deg,
        pitch_deg: look.state.pitch_deg,
        roll_deg: look.state.roll_deg,
        path_db: path.shadow_db,
        code,
        altitude_ft: code.map(|_| look.state.altitude_m / METRES_PER_FOOT),
        is_friend,
        has_top_antenna: false,
        delay_us: answer::transponder_delay_us(look.entropy),
    }
}

/// What an aircraft sends back this time, unless nobody could see it. `is_for_picture`: everything that the antenna receives, before any
/// filter has taken away what does not move.
fn echo(look: &Look, index: usize, machine: &Machine, met: &Met, is_for_picture: bool) -> Option<Echoing> {
    if met.volume.is_err() || (!is_for_picture && !met.may_be_heard(look.model.radar)) || met.is_rolling {
        return None;
    }
    let is_in_map = met.is_in_map && !is_for_picture;
    let echo = met.body.echo(&met.view, machine.wave.length_m, look.entropy);
    let mut strength = met.strength(machine, look.model.radar, f64::from(echo.m2()));
    if is_in_map {
        // the filter of what does not move is set above it; to the others it gives as little as the ground does
        strength *= from_db(-look.model.radar.best_improvement_db);
    }
    // what turns on it may be stronger than itself, for a moment
    let hope = if !is_worth_turning(look, met) { 1.0 } else if is_in_map { from_db(look.model.radar.best_improvement_db) } else { 10.0 };
    if strength * hope < machine.least_strength {
        return None;
    }
    Some(Echoing {
        look: index,
        range_m: met.slant_m + f64::from(echo.beyond_m),
        bearing_deg: met.bearing_deg + (f64::from(echo.across_m) / met.slant_m).to_degrees(),
        strength,
        phase_turns: f64::from(echo.amplitude[1]).atan2(f64::from(echo.amplitude[0])) / std::f64::consts::TAU,
        away_mps: met.away_mps,
        is_turning: is_worth_turning(look, met),
        // what turns is set against what is left of the rest
        amplitude: if is_in_map { echo.amplitude.map(|part| part * from_db(-look.model.radar.best_improvement_db / 2.0) as f32) } else { echo.amplitude },
    })
}

/// Metres a second at three quarters of a blade: a flash lasts as long as it takes to turn by the width of its own beam.
const BLADE_MPS: f64 = 160.0;

/// Rotors matter where the filters take the aircraft itself away; elsewhere they cost more than they tell. A bank of filters comes with a guard
/// against the pulses of other radars, strong in one pulse and absent from the next: it leaves the flashes of the blades out in the same way
/// (ASR-9, Lincoln Laboratory). An old canceller has none, and sees them.
fn is_worth_turning(look: &Look, met: &Met) -> bool {
    let radar = look.model.radar;
    let flash_s = radar.wavelength_m() / (2.0 * BLADE_MPS);
    let is_guarded = |interval: &wave::radar::Interval| matches!(radar.chain, Chain::Filters) && flash_s * interval.rate_hz < 2.0;
    look.aircraft.is_rotorcraft() && met.away_mps.abs() < SLOW_MPS && met.body.has_moving_parts() && !radar.intervals.iter().any(is_guarded)
}

/// Of one look among others: what the receiver has there.
#[derive(Default)]
struct Probe {
    look: Option<usize>,
    heard: Option<Heard>,
}

/// A plot, and the look of the aircraft it is of.
struct Seen {
    look: usize,
    /// The look whose echo went with the answer: that of the same aircraft, or of its neighbour, which is detected too.
    neighbour: Option<usize>,
    plot: Plot,
}

/// Plays the pulses over each group of echoes that the receiver mixes, and gives what it reports.
fn play(looks: &[Look], machine: &Machine, echoing: &[Echoing], workspace: &mut Workspace, probe: &mut Probe) -> Vec<Seen> {
    let mut seen = Vec::new();
    let mut is_done = vec![false; echoing.len()];
    for start in 0..echoing.len() {
        if is_done[start] {
            continue;
        }
        is_done[start] = true;
        let mut group = vec![start];
        let mut next = 0;
        while next < group.len() {
            let here = (echoing[group[next]].range_m, echoing[group[next]].bearing_deg);
            for other in start + 1..echoing.len() {
                if !is_done[other] && machine.receiver.are_together(here, (echoing[other].range_m, echoing[other].bearing_deg)) {
                    is_done[other] = true;
                    group.push(other);
                }
            }
            next += 1;
        }
        group.sort_unstable();
        play_group(looks, machine, echoing, &group, workspace, &mut seen, probe);
    }
    seen
}

fn play_group(looks: &[Look], machine: &Machine, echoing: &[Echoing], group: &[usize], workspace: &mut Workspace, seen: &mut Vec<Seen>, probe: &mut Probe) {
    let first = &looks[echoing[group[0]].look];
    let (model, radar) = (first.model, first.model.radar);
    let turning: Vec<Turning> = group.iter().map(|&index| turning(&looks[echoing[index].look], machine, &echoing[index])).collect();
    let returns: Vec<Return> = group
        .iter()
        .zip(&turning)
        .map(|(&index, turning)| echoing[index].as_return(turning))
        .collect();
    let places: Vec<(f64, f64)> = returns.iter().map(|one| (one.range_m, one.bearing_deg)).collect();
    let middle = beside(first.antenna, echoing[group[0]].range_m, echoing[group[0]].bearing_deg);
    let has_map = first.stand.has_map();
    let mean = if has_map { Default::default() } else { first.stand.level(first.antenna, middle) };
    let is_ground_there = AtomicBool::new(false);
    let ground = |bearing_deg: f64, first_cell: i64, land: &mut [f32], sea: &mut [f32]| {
        if !(has_map && first.stand.fill(bearing_deg, first_cell, land, sea)) {
            land.fill(mean.land as f32);
            sea.fill(mean.sea as f32);
        }
        if land.iter().chain(sea.iter()).any(|level| *level > FAINTEST_GROUND) {
            is_ground_there.store(true, Ordering::Relaxed);
        }
    };
    let has_ground = has_map || mean.land + mean.sea > 0.0;
    let patch = machine.receiver.patch(first.turn as i64, &places);
    let look = receiver::Look { radar: first.stand.key, patch, returns: &returns, ground: has_ground.then_some(&ground) };
    machine.receiver.look(&look, workspace);
    let detections = workspace.detections().to_vec();
    let own = group.iter().map(|&index| &echoing[index]).find(|echoing| Some(echoing.look) == probe.look);
    let evidence = own.and_then(|own| machine.receiver.evidence(&look, workspace, own.range_m, own.bearing_deg));
    // The false plots are drawn apart, over all the ground alike: those that a look finds would tell where a hidden aircraft flies. The same
    // pulses without any aircraft show them
    let may_be_ground = |detection: &receiver::Detection| {
        is_ground_there.load(Ordering::Relaxed) && detection.strength_db < ground_around_db(first, detection) + FAR_OVER_GROUND_DB
    };
    // one that is of no aircraft is left out below in any case
    let is_of_some = |detection: &receiver::Detection| group.iter().any(|&index| is_near_enough(apart_of(&echoing[index], detection, radar), detection, radar));
    let is_doubtful = |detection: &receiver::Detection| is_of_some(detection) && (detection.over_threshold_db < FAR_OVER_DB || may_be_ground(detection));
    let without: &[receiver::Detection] = if detections.iter().any(is_doubtful) {
        machine.receiver.look_again_without_returns(&look, workspace);
        workspace.detections()
    } else {
        &[]
    };
    let detections = || detections.iter().filter(|detection| !is_without_aircraft(detection, without, radar));
    if let (Some(own), Some(evidence)) = (own, evidence) {
        let is_seen = detections().any(|detection| {
            let aside_deg = (own.bearing_deg - detection.bearing_deg + 180.0).rem_euclid(360.0) - 180.0;
            let is_near = (own.range_m - detection.range_m).abs() < 1.5 * radar.cell_m + 3.0 * detection.range_error_m;
            is_near && aside_deg.abs() < 0.75 * radar.beam_width_deg + 3.0 * detection.bearing_error_deg
        });
        probe.heard = Some(Heard { evidence, is_seen });
    }
    for detection in detections() {
        let apart = |&index: &usize| apart_of(&echoing[index], detection, radar);
        let distance = |index: &usize| apart(index).0 / FARTHEST_CELLS + apart(index).1 / FARTHEST_BEAMS;
        let Some(&nearest) = group.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))) else { continue };
        if !is_near_enough(apart(&nearest), detection, radar) {
            continue;
        }
        let look = &looks[echoing[nearest].look];
        // all the echoes of one cell have one height, that of their middle by strength
        let height = model.measures_altitude.then(|| {
            let in_cell = |index: &&usize| (echoing[**index].range_m - detection.range_m).abs() < 1.5 * radar.cell_m && apart(index).1 < 0.7;
            let (mut sum, mut weight) = (0.0, 0.0);
            // the nearest may be out of that cell, when its echo is lost in another
            let nearest = Some(&nearest).filter(|index| !in_cell(index));
            for index in group.iter().filter(in_cell).chain(nearest) {
                sum += looks[echoing[*index].look].state.altitude_m * echoing[*index].strength;
                weight += echoing[*index].strength;
            }
            let error_ft = height_error_ft(model, detection.range_m, detection.strength_db);
            let draw = chance::key(&[look.stand.key, look.turn, look.entropy, MEASURED_HEIGHT]);
            Height { altitude_ft: sum / weight / METRES_PER_FOOT + bell(draw) * error_ft, error_ft, is_mode_c: false }
        });
        let (sine, cosine) = detection.bearing_deg.to_radians().sin_cos();
        // the rates of the pulses sometimes agree on a speed that nobody flies at
        let away = detection.radial_speed_mps.filter(|away_mps| away_mps.abs() < FASTEST_MPS).map(|away_mps| RadialSpeed { away_mps, error_mps: speed_error_mps(radar), fold_mps: None });
        seen.push(Seen {
            neighbour: None,
            look: echoing[nearest].look,
            plot: Plot {
                time_s: look.time_s,
                radar: look.radar,
                antenna: look.antenna,
                slant_range_m: detection.range_m.max(NEAREST_M),
                outwards: [sine, cosine],
                error_along_m: detection.range_error_m,
                error_across_m: detection.bearing_error_deg.to_radians() * detection.range_m,
                height,
                away,
                reply: silence(model, detection.range_m),
                has_echo: true,
                chance: machine.receiver.chance_to_see(from_db(detection.strength_db), GroundLevel::default(), None) as f32,
                false_per_m2: 0.0,
            },
        });
    }
}

/// Between an echo and a detection, in cells and in beams.
fn apart_of(echoing: &Echoing, detection: &receiver::Detection, radar: &wave::Radar) -> (f64, f64) {
    let aside_deg = (echoing.bearing_deg - detection.bearing_deg + 180.0).rem_euclid(360.0) - 180.0;
    ((echoing.range_m - detection.range_m).abs() / radar.cell_m, aside_deg.abs() / radar.beam_width_deg)
}

/// Whether the detection may be of an echo that far from it.
fn is_near_enough((cells, beams): (f64, f64), detection: &receiver::Detection, radar: &wave::Radar) -> bool {
    let (range_errors, bearing_errors) = (detection.range_error_m / radar.cell_m, detection.bearing_error_deg / radar.beam_width_deg);
    cells <= FARTHEST_CELLS + 4.0 * range_errors && beams <= FARTHEST_BEAMS + 4.0 * bearing_errors
}

/// The strongest mean that the ground gives as far around a detection as `is_without_aircraft` looks, in decibels over the noise.
fn ground_around_db(look: &Look, detection: &receiver::Detection) -> f64 {
    let radar = look.model.radar;
    let mut strongest = 0f64;
    for beams in [-0.5, 0.0, 0.5] {
        for cells in [-2.0, -1.0, 0.0, 1.0, 2.0] {
            let place = beside(look.antenna, detection.range_m + cells * radar.cell_m, detection.bearing_deg + beams * radar.beam_width_deg);
            let level = look.stand.level(look.antenna, place);
            strongest = strongest.max(level.land + level.sea);
        }
    }
    to_db(strongest)
}

/// Whether the same pulses give that detection, or nearly, when no aircraft is there.
fn is_without_aircraft(detection: &receiver::Detection, without: &[receiver::Detection], radar: &wave::Radar) -> bool {
    without.iter().any(|other| {
        let aside_deg = (detection.bearing_deg - other.bearing_deg + 180.0).rem_euclid(360.0) - 180.0;
        let is_there = (detection.range_m - other.range_m).abs() < radar.cell_m && aside_deg.abs() < radar.beam_width_deg / 2.0;
        is_there && detection.strength_db < other.strength_db + LEAST_ADDED_DB
    })
}

/// What rotors add to the echo of the aircraft itself, pulse by pulse.
fn turning<'a>(look: &'a Look, machine: &'a Machine, echoing: &'a Echoing) -> Turning<'a> {
    if !echoing.is_turning {
        return None;
    }
    let sway = body::sway_deg(look.entropy, look.time_s);
    let Look { state, antenna, .. } = *look;
    let ground_m = distance_m(antenna.position, state.position).max(1.0);
    let elevation_deg = (state.altitude_m - antenna.altitude_m - drop_m(ground_m)).atan2(ground_m).to_degrees();
    let back_deg = -elevation_deg - 2.0 * drop_m(ground_m).atan2(ground_m).to_degrees();
    let view = View::new(state.heading_deg + sway[0], state.roll_deg + sway[1], state.pitch_deg + sway[2], bearing_deg(state.position, antenna.position), back_deg);
    let (Wave { length_m, polarisation }, body, seed, met_s) = (machine.wave, look.body, look.entropy, look.time_s);
    let [real, imaginary] = echoing.amplitude;
    let m2 = (real * real + imaginary * imaginary).max(1e-12);
    Some(Box::new(move |since_s| {
        let mut added = [[0f32; 2]];
        body.add_moving(&view, length_m, polarisation, seed, &[met_s + since_s], &mut added);
        let [[more_real, more_imaginary]] = added;
        [1.0 + (more_real * real + more_imaginary * imaginary) / m2, (more_imaginary * real - more_real * imaginary) / m2]
    }))
}

/// An answer goes with the echo of the same place, or makes a plot by itself.
fn join(looks: &[Look], index: usize, asked: &Asked, answer: &answer::Answer, seen: &mut Vec<Seen>) -> Seen {
    let look = &looks[index];
    let radar = look.model.radar;
    let (range_m, bearing_deg) = ((asked.slant_range_m + answer.range_error_m).max(NEAREST_M), asked.bearing_deg + answer.bearing_error_deg);
    let (sine, cosine) = bearing_deg.to_radians().sin_cos();
    let reply = match answer.code {
        Reading::Valid(code) => Reply::Valid { code: Some(code), is_friend: answer.is_friend },
        _ if answer.is_friend => Reply::Valid { code: None, is_friend: true },
        _ => Reply::Doubtful,
    };
    let altitude_ft = look.state.altitude_m / METRES_PER_FOOT;
    let said = matches!((answer.code, answer.altitude), (Reading::Valid(_), Reading::Valid(_)));
    let said = said.then(|| Height { altitude_ft: (altitude_ft / MODE_C_STEP_FT).round() * MODE_C_STEP_FT, error_ft: MODE_C_ERROR_FT, is_mode_c: true });
    let near_m = |plot: &Plot| {
        let aside_m = (plot.outwards[0] * cosine - plot.outwards[1] * sine) * range_m;
        let (along_m, across_m) = ((plot.slant_range_m - range_m).abs(), aside_m.abs());
        let is_near = along_m < SAME_PLACE_M + 2.0 * radar.cell_m && across_m < radar.beam_width_deg.to_radians() * range_m;
        is_near.then_some(along_m + across_m)
    };
    let nearest = (0..seen.len()).filter_map(|index| Some((index, near_m(&seen[index].plot)?))).min_by(|a, b| a.1.total_cmp(&b.1));
    let (neighbour, echo) = match nearest {
        Some((index, _)) => {
            let echo = seen.remove(index);
            (Some(echo.look), Some(echo.plot))
        }
        None => (None, None),
    };
    let plot = Plot {
        time_s: look.time_s,
        radar: look.radar,
        antenna: look.antenna,
        slant_range_m: range_m,
        outwards: [sine, cosine],
        error_along_m: ANSWER_ERROR_M,
        error_across_m: ANSWER_ERROR_DEG.to_radians() * range_m,
        height: said.or(echo.as_ref().and_then(|echo| echo.height)),
        away: echo.as_ref().and_then(|echo| echo.away),
        reply,
        has_echo: echo.is_some(),
        chance: 0.99,
        false_per_m2: 0.0,
    };
    Seen { look: index, neighbour, plot }
}

/// Of a plot made by an answer: the clock of the station and the delay of the transponder, and its monopulse (Thales RSM 970 S).
const ANSWER_ERROR_M: f64 = 55.0;
const ANSWER_ERROR_DEG: f64 = 0.08;

/// What the absence of an answer says there.
fn silence(model: &RadarModel, range_m: f64) -> Reply {
    let is_well_inside = model.transponder_range_m().is_some_and(|most_m| range_m + EDGE_ERRORS * model.error_range_m < most_m);
    if is_well_inside { Reply::Silence } else { Reply::NotExpected }
}

/// The table gives it at the reference range: the angle is what is measured, and it is the worse as the echo is weak.
fn height_error_ft(model: &RadarModel, range_m: f64, strength_db: f64) -> f64 {
    let radar = model.radar;
    let best_ft = radar.error_altitude_ft * (range_m / (radar.reference.range_nm * picture::geometry::METRES_PER_NM)).clamp(0.15, 1.5);
    let pulses: u32 = radar.intervals.iter().map(|interval| interval.pulses).sum();
    let noise = from_db(strength_db.max(0.0)) * f64::from(pulses);
    let blurred_m = radar.beam_height_deg.min(6.0).to_radians() * range_m / (1.6 * (2.0 * noise).sqrt());
    best_ft.hypot(blurred_m / METRES_PER_FOOT)
}

/// Half a filter of a bank.
fn speed_error_mps(radar: &wave::Radar) -> f64 {
    let finest_hz = radar.intervals.iter().map(|interval| interval.rate_hz / f64::from(interval.pulses)).fold(f64::INFINITY, f64::min);
    (radar.wavelength_m() / 2.0 * finest_hz / 2.0).clamp(1.0, 30.0)
}

/// Mean 0 and standard deviation 1; a triangle rather than a bell, so that no plot ever lands absurdly far.
fn bell(key: u64) -> f64 {
    (chance::uniform(key) + chance::uniform(chance::mix(key)) - 1.0) * 6f64.sqrt()
}

/// Of an echo that is not seen every other turn: the first of these that would be enough to lose it.
pub(crate) fn why(look: &Look, machine: &Machine, met: &Met) -> Reason {
    if let Err(reason) = met.volume {
        return reason;
    }
    let (state, antenna) = (look.state, look.antenna);
    let missing_db = met.missing_db(machine, look.model.radar);
    let sight = lowest_visible(look.terrain, antenna.position, antenna.altitude_m, state.position);
    if state.altitude_m <= sight.lowest_visible_m {
        return Reason::Hidden {
            ridge_distance_m: sight.ridge.map_or(sight.distance_m, |ridge| ridge.distance_m),
            lowest_visible_m: sight.lowest_visible_m,
            too_low_m: sight.lowest_visible_m - state.altitude_m,
            // over a plain, what hides it is hardly higher than the ground below it
            is_horizon: sight.ridge.as_ref().is_some_and(|ridge| ridge.is_horizon() || ridge.ground_m <= look.terrain.height_m(state.position) + PLAIN_M),
            missing_db,
        };
    }
    if met.is_rolling {
        return Reason::InGround { missing_db: missing_db.max(0.0) };
    }
    // from here on its strength is what it lacks
    let missing_db = missing_db.max(LEAST_MISSING_DB);
    let strength_db = to_db(met.mean_strength(machine, look.model.radar));
    if strength_db >= machine.even_db {
        // the echo is strong enough: something else hides it
        let radial_kt = met.away_mps.abs() / MPS_PER_KNOT;
        let speed_kt = state.velocity_mps[0].hypot(state.velocity_mps[1]) / MPS_PER_KNOT;
        let needed_kt = machine.needed_kt.max(look.model.radar.rejected_below_kt);
        if radial_kt < needed_kt {
            let (is_hovering, is_crossing) = (speed_kt < HOVERING_KT, speed_kt >= needed_kt);
            return Reason::TooSlow { radial_kt, needed_kt, is_hovering, is_crossing };
        }
        if strength_db < machine.even_db + machine.receiver.filter_loss_db(GroundLevel::default(), met.away_mps) {
            return Reason::BlindSpeed { radial_kt, missing_db };
        }
        return Reason::InGround { missing_db };
    }
    if met.path.is_in_null() && strength_db - 2.0 * met.path.mirror_db >= machine.even_db {
        return Reason::BetweenLobes { missing_db };
    }
    Reason::WeakEcho { missing_db }
}


#[cfg(test)]
mod tests;
