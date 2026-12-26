//! One aircraft and one radar, turn after turn: the truth, for recordings alone. The passages are played again as the replay plays them, and
//! come to the same.

use super::site::Passage;
use super::video::Ground;
use super::{EchoStudy, Measured, Miss, Pass, RangeDoppler, Term};
use crate::engine::{EVEN_CHANCE, Machine, Passing, Received, machine, pass, why, with_returns};
use crate::plot::Plot;
use picture::geometry::{METRES_PER_FOOT, bearing_deg};
use wave::ground::near_gain;
use wave::to_db;
use world::Terrain;

const SPEEDS_SHOWN: usize = 128;

/// The truth about the aircraft that is studied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Truth {
    pub kind: String,
    /// The track that the radars of the side have of it.
    pub track: Option<u32>,
}

fn played(terrain: &Terrain, passage: &Passage) -> Passing {
    let (looks, own) = passage.looks(terrain);
    pass(&looks, own)
}

fn as_pass(passage: &Passage, passing: &Passing) -> Pass {
    let (radar, met) = (passage.post.model.radar, &passing.met);
    let machine = machine(radar);
    let is_seen = passing.heard.as_ref().is_some_and(|heard| heard.is_seen);
    let is_still = met.is_taken_as_still(machine, radar);
    // too weak to be played, or taken away: what is expected
    let expected_db = || machine.receiver.filtered_db(met.mean_strength(machine, radar), met.ground, Some(met.away_mps));
    let (strength_db, needed_db) = match passing.heard.as_ref().map(|heard| heard.evidence) {
        Some(evidence) if is_seen => (evidence.signal_db.max(evidence.threshold_db), evidence.threshold_db),
        Some(evidence) if !is_still => (evidence.signal_db, evidence.threshold_db),
        Some(evidence) => (expected_db(), evidence.threshold_db),
        None => (expected_db(), f64::from(machine.receiver.video_threshold_db())),
    };
    let miss = if is_seen {
        None
    } else if met.is_outside() {
        Some(Miss::Outside)
    } else if met.is_rolling() {
        Some(Miss::Rolling)
    } else if is_still {
        Some(Miss::Still)
    } else if strength_db < needed_db {
        Some(Miss::Weak)
    } else {
        Some(Miss::NoCrossing)
    };
    Pass { time_s: passage.time_s, strength_db: strength_db as f32, needed_db: needed_db as f32, is_seen, miss }
}

/// Each turn of one radar over an aircraft.
pub fn passes(terrain: &Terrain, passages: &[Passage]) -> Vec<Pass> {
    passages.iter().map(|passage| as_pass(passage, &played(terrain, passage))).collect()
}

/// `passages`: the last ones, the oldest first; none when there is none. `radar_index`: in the picture.
pub fn study(terrain: &Terrain, radar_index: usize, passages: &[Passage], truth: Truth) -> Option<EchoStudy> {
    let (last, before) = passages.split_last()?;
    let passing = played(terrain, last);
    let mut passes = passes(terrain, before);
    passes.push(as_pass(last, &passing));
    let model = last.post.model;
    let machine = machine(model.radar);
    let budget = budget(machine, model.radar, &passing);
    let (met, radar) = (&passing.met, model.radar);
    let chance = met.chance(machine, radar);
    let filters_db = machine.receiver.filter_loss_db(met.ground, met.away_mps).max(0.0);
    let taken_db = if met.is_taken_as_still(machine, radar) { filters_db.max(radar.best_improvement_db) } else { filters_db };
    let received_dbm = budget.iter().map(|(_, decibels)| decibels).sum::<f64>();
    let noise_dbm = machine.receiver.noise_dbm();
    Some(EchoStudy {
        radar: radar_index,
        time_s: last.time_s,
        kind: truth.kind,
        track: truth.track,
        position: last.state.position,
        altitude_ft: last.state.altitude_m / METRES_PER_FOOT,
        bearing_deg: last.bearing_deg,
        distance_m: passing.met.slant_m,
        closing_mps: -passing.met.away_mps,
        budget,
        received_dbm,
        noise_dbm,
        pulse_db: received_dbm - noise_dbm,
        taken_db,
        reason: (chance < EVEN_CHANCE).then(|| why(&last.look(terrain), machine, met)),
        chance,
        passes,
        measured: passing.plot.as_ref().map(measured),
        speeds: Some(speeds(terrain, last)),
    })
}

/// Of one pulse, in the mean of what the aircraft sends back in that attitude: the radar equation, term by term.
fn budget(machine: &Machine, radar: &wave::Radar, passing: &Passing) -> Vec<(Term, f64)> {
    let met = &passing.met;
    let round_db = 2.0 * to_db(radar.wavelength_m()) - 3.0 * to_db(4.0 * std::f64::consts::PI) - 4.0 * to_db(met.slant_m);
    vec![
        (Term::Sent, machine.receiver.pulse_dbm()),
        (Term::Antenna, 2.0 * radar.gain_db),
        (Term::Distance, round_db),
        (Term::Path, 2.0 * (met.path.strength_db - met.path.pattern_db)),
        (Term::Elevation, 2.0 * met.path.pattern_db),
        (Term::Aircraft, to_db(f64::from(met.body.mean_m2(&met.view, machine.wave.length_m)))),
        // what makes the reference hold, and the gain turned down near the antenna
        (Term::Losses, to_db(near_gain(radar, met.slant_m)) - machine.receiver.loss_db()),
    ]
}

fn measured(plot: &Plot) -> Measured {
    Measured {
        distance_m: plot.slant_range_m,
        error_distance_m: plot.error_along_m,
        bearing_deg: bearing_deg([0.0, 0.0], plot.outwards),
        error_bearing_deg: (plot.error_across_m / plot.slant_range_m.max(1.0)).to_degrees(),
        closing_mps: plot.away.map(|away| (-away.away_mps, away.error_mps)),
        altitude_ft: plot.height.map(|height| (height.altitude_ft, height.error_ft)),
        code: plot.code(),
    }
}

/// Distance against speed around the aircraft, while the beam passes over it.
fn speeds(terrain: &Terrain, passage: &Passage) -> RangeDoppler {
    let post = &passage.post;
    let receiver = &machine(post.model.radar).receiver;
    let ground = Ground::new(&post.stand, passage.antenna, terrain);
    let fill = |bearing_deg: f64, first_cell: i64, land: &mut [f32], sea: &mut [f32]| ground.fill(bearing_deg, first_cell, land, sea);
    let (looks, own) = passage.looks(terrain);
    let turn = looks[own].turn as i64;
    let picture = with_returns(&looks, |Received { all: returns, .. }| {
        let ground: Option<wave::receiver::Ground> = if terrain.is_flat() { None } else { Some(&fill) };
        receiver.range_speed(post.stand.key, turn, passage.range_m(), passage.bearing_deg, SPEEDS_SHOWN, returns, ground)
    });
    // from the fastest going away to the fastest coming, distance after distance
    let at = |cell: usize, speed: usize| picture.strengths_db[(SPEEDS_SHOWN - 1 - speed) * picture.cells + cell];
    RangeDoppler {
        pulses: picture.pulses,
        cells: picture.cells,
        speeds: SPEEDS_SHOWN,
        // the middle of a cell is at whole numbers of them
        first_m: picture.first_range_m - picture.cell_m / 2.0,
        cell_m: picture.cell_m,
        fastest_mps: 0.5 * SPEEDS_SHOWN as f64 / (SPEEDS_SHOWN - 1) as f64 * (picture.speeds_mps[SPEEDS_SHOWN - 1] - picture.speeds_mps[0]),
        strength_db: (0..picture.cells).flat_map(|cell| (0..SPEEDS_SHOWN).map(move |speed| (cell, speed))).map(|(cell, speed)| at(cell, speed)).collect(),
    }
}
