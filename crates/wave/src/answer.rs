//! The secondary radar: whether a transponder hears the question, is heard, and can be read.
//!
//! `answers` takes together all the aircraft that one passage of the beam asks, for their answers overlap. What it says depends on the keys and
//! the places alone, never on the order of the aircraft.

mod trains;

use crate::chance::{exp, key, sin_cos};
use crate::elementary::{Draws, asin, sin_deg};
use crate::radar::Radar;
use crate::{LIGHT_MPS, to_db};
use trains::{TRAIN_US, code_of, code_of_altitude, overlapped, train_of};

/// One aircraft whose transponder is on, as the beam passes over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Asked {
    /// Of what is drawn for this aircraft at this turn. Two aircraft of one passage need two keys.
    pub key: u64,
    pub slant_range_m: f64,
    /// From the radar, clockwise from north.
    pub bearing_deg: f64,
    /// Of the aircraft seen from the radar.
    pub elevation_deg: f64,
    pub heading_deg: f64,
    /// Nose up is positive.
    pub pitch_deg: f64,
    /// Right wing down is positive.
    pub roll_deg: f64,
    /// Strength of the wave on its way, once, against empty space: what relief takes; the same for the question and the answer.
    pub path_db: f64,
    /// Mode 3/A, in octal digits; none when it only answers in mode 4.
    pub code: Option<u16>,
    /// Mode C.
    pub altitude_ft: Option<f64>,
    /// It has the code of the day of this radar's side.
    pub is_friend: bool,
    /// One antenna on its back besides the one under its belly.
    pub has_top_antenna: bool,
    /// Between the question and its answer, more or less than the 3 µs of the rule: `transponder_delay_us`.
    pub delay_us: f64,
}

/// The ground before a station, which sends part of the wave back. None when `Asked::path_db` holds it already, or in flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reflection {
    /// Of the antenna over the ground or the sea around.
    pub height_m: f64,
    /// Standard deviation of the heights of that ground.
    pub roughness_m: f64,
    /// Part of the wave that smooth ground would send back, in amplitude.
    pub part: f64,
}

/// What was read of a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// It has none, or no answer came with it.
    Missing,
    /// Several answers agreed on it.
    Valid(u16),
    /// Mixed with another answer, or heard too few times: not to be trusted.
    Doubtful(u16),
}

/// How far each way was from failing, for whoever wants to know why.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    /// Over what the transponder needs.
    pub up_db: f64,
    /// Over what the station needs.
    pub down_db: f64,
    /// Part of them: what the ground gives or takes, on the way up.
    pub lobes_db: f64,
    /// Part of them: what the aircraft hides of its own antenna.
    pub body_db: f64,
    /// That one question gets an answer.
    pub chance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Answer {
    /// The station makes a plot of it.
    pub is_heard: bool,
    pub code: Reading,
    pub altitude: Reading,
    /// A valid answer in mode 4.
    pub is_friend: bool,
    /// To add to the true ones; that of the range holds the delay of the transponder.
    pub range_error_m: f64,
    pub bearing_error_deg: f64,
    pub margins: Margins,
}

const METRES_PER_NM: f64 = 1852.0;
const QUESTION_M: f64 = LIGHT_MPS / 1030e6;
const ANSWER_M: f64 = LIGHT_MPS / 1090e6;

/// Station: 2 kW, 27 dBi, 2.4° (Thales RSM 970 S); 3 dB lost in its cables and a receiver that needs -85 dBm: assumed.
const STATION_POWER_DBM: f64 = 63.0;
const STATION_GAIN_DB: f64 = 27.0;
const STATION_LOSS_DB: f64 = 3.0;
const STATION_NEEDS_DBM: f64 = -85.0;
const STATION_BEAM_DEG: f64 = 2.4;
/// Its large vertical antenna: 5 dB under the peak at the horizon, where 4 to 10 are published, and 1.3 dB lost by degree there.
const PEAK_DEG: f64 = 8.0;
const LOSS_AT_HORIZON_DB: f64 = 5.0;
/// ICAO, Annex 10, volume IV: a transponder of 21 to 27 dBW, that hears -71 dBm nine times in ten.
const TRANSPONDER_POWER_DBM: f64 = 54.0;
const TRANSPONDER_NEEDS_DBM: f64 = -71.0;
/// How fast the chance grows with the margin, in logarithms by decibel: assumed.
const STEEPNESS: f64 = 1.5;
const LN_OF_NINE_TO_ONE: f64 = 2.197_224_577_336_219_6;
/// Questions of other radars keep a transponder busy: assumed.
const FREE_PART: f64 = 0.93;
/// Questions in a second, in modes A and C by turns, and in mode 4: assumed.
const QUESTIONS_HZ: f64 = 250.0;
/// Answers to make a plot.
const PLOT_NEEDS: u32 = 3;

/// Belly antenna: nothing lost while the radar is less than 5° over the plane of the wings, then 0.6 dB by degree. No measure was found: assumed.
const SHADOW_FROM_DEG: f64 = 5.0;
const SHADOW_DB_BY_DEG: f64 = 0.6;
const DEEPEST_SHADOW_DB: f64 = 21.0;

/// An answer this much weaker does not disturb another: assumed.
const CAPTURE_DB: f64 = 12.0;
/// Chance that monopulse parts two mixed answers: `LEAST_PARTED` side by side, all of them well apart. Set on the figures of the RSM 970 S:
/// closer than 0.6°, over 90 % of valid codes from 0.05 to 2 NM, over 30 % under 0.05 NM.
const PARTED_DEG: f64 = 0.25;
const LEAST_PARTED: f64 = 0.6;
/// Under this difference the pulses are one on the other, and their direction is that of neither.
const SAME_PULSE_US: f64 = 0.45;
const LEAST_PARTED_IN_ONE_PULSE: f64 = 0.3;

/// Delay of the transponder of an aircraft, the same for all its life and all the radars: within the ±0.5 µs of the rule, which is 75 m.
pub fn transponder_delay_us(key: u64) -> f64 {
    let mut draws = Draws::new(key);
    (draws.part() + draws.part() - 1.0) * 0.5
}

/// What a secondary radar gets from all that one passage of its beam asks. `answers` is emptied first, and follows the order of `asked`.
/// None of them is heard by a radar without a secondary one.
pub fn answers(radar: &Radar, reflection: Option<Reflection>, asked: &[Asked], answers: &mut Vec<Answer>) {
    answers.clear();
    let questions = ((STATION_BEAM_DEG / radar.scan_rate_deg() * QUESTIONS_HZ) as u32).clamp(6, 40);
    answers.extend(asked.iter().map(|aircraft| {
        let margins = margins(radar, reflection, aircraft);
        alone(radar, aircraft, margins, questions)
    }));
    for index in 0..asked.len() {
        if answers[index].is_heard {
            mix_with_others(radar, asked, answers, index);
        }
    }
    // only now: whoever is lost behind another has mixed its answers with the rest all the same
    for index in 0..asked.len() {
        answers[index].is_heard &= !is_lost_behind(asked, answers, index);
        if !answers[index].is_heard {
            (answers[index].code, answers[index].altitude, answers[index].is_friend) = (Reading::Missing, Reading::Missing, false);
        }
    }
}

/// Of both ways, for one aircraft.
pub fn margins(radar: &Radar, reflection: Option<Reflection>, aircraft: &Asked) -> Margins {
    let body_db = body_db(aircraft);
    let direct_db = station_pattern_db(radar, aircraft.elevation_deg);
    let lobes_at = |wavelength_m| reflection.map_or(0.0, |ground| lobes_db(radar, ground, aircraft.elevation_deg, wavelength_m));
    let way_db = |wavelength_m: f64| {
        let spread = 4.0 * std::f64::consts::PI * aircraft.slant_range_m.max(1.0) / wavelength_m;
        STATION_GAIN_DB - STATION_LOSS_DB + direct_db + body_db + aircraft.path_db - 2.0 * to_db(spread)
    };
    let lobes_db = lobes_at(QUESTION_M);
    let up_db = STATION_POWER_DBM + way_db(QUESTION_M) + lobes_db - TRANSPONDER_NEEDS_DBM;
    let down_db = TRANSPONDER_POWER_DBM + way_db(ANSWER_M) + lobes_at(ANSWER_M) - STATION_NEEDS_DBM;
    let passes = |margin_db: f64| 1.0 / (1.0 + exp(-(STEEPNESS * margin_db + LN_OF_NINE_TO_ONE)));
    Margins { up_db, down_db, lobes_db, body_db, chance: FREE_PART * passes(up_db) * passes(down_db) }
}

/// Strength of the station's antenna in elevation, against its peak. In flight it looks as far down as up.
fn station_pattern_db(radar: &Radar, elevation_deg: f64) -> f64 {
    if radar.is_airborne {
        return 0.0;
    }
    if elevation_deg < PEAK_DEG {
        let part = (PEAK_DEG - elevation_deg) / PEAK_DEG;
        (-LOSS_AT_HORIZON_DB * part * part).max(-35.0)
    } else {
        let highest_deg = radar.highest_elevation_deg.max(PEAK_DEG);
        let inside_deg = elevation_deg.min(highest_deg);
        (2.0 * to_db(sin_deg(PEAK_DEG) / sin_deg(inside_deg)) - 12.0 * ((elevation_deg - inside_deg) / 5.0).powi(2)).max(-35.0)
    }
}

/// What the wave that the ground sends back adds to the direct one, or takes from it.
fn lobes_db(radar: &Radar, ground: Reflection, elevation_deg: f64, wavelength_m: f64) -> f64 {
    if elevation_deg <= 0.0 {
        return 0.0;
    }
    let sine = sin_deg(elevation_deg);
    let turn = 4.0 * std::f64::consts::PI * sine / wavelength_m;
    let roughness = turn * ground.roughness_m;
    let below_db = station_pattern_db(radar, -elevation_deg) - station_pattern_db(radar, elevation_deg);
    let part = ground.part * exp(-0.5 * roughness * roughness) * exp(below_db / 20.0 * std::f64::consts::LN_10);
    to_db((1.0 + part * part - 2.0 * part * sin_cos(turn * ground.height_m).1).max(1e-3))
}

/// What the aircraft hides of its antennas from the radar, with the better one of them.
fn body_db(aircraft: &Asked) -> f64 {
    let sin_cos_deg = |degrees: f64| sin_cos(degrees.to_radians());
    // from the aircraft to the radar: east, north, up
    let (sine, cosine) = sin_cos_deg(aircraft.bearing_deg);
    let (elevation_sine, elevation_cosine) = sin_cos_deg(aircraft.elevation_deg);
    let to_radar = [-sine * elevation_cosine, -cosine * elevation_cosine, -elevation_sine];
    let ((east, north), (climb, level), (tilt, upright)) =
        (sin_cos_deg(aircraft.heading_deg), sin_cos_deg(aircraft.pitch_deg), sin_cos_deg(aircraft.roll_deg));
    // the way its back looks: over the nose and the right wing, then leaning towards the right wing
    let back = [-climb * east * upright + north * tilt, -climb * north * upright - east * tilt, level * upright];
    let over_wings_deg = asin(to_radar.iter().zip(back).map(|(a, b)| a * b).sum()).to_degrees();
    let shadow_db = |over_deg: f64| ((over_deg - SHADOW_FROM_DEG).max(0.0) * SHADOW_DB_BY_DEG).min(DEEPEST_SHADOW_DB);
    let belly_db = shadow_db(over_wings_deg);
    -if aircraft.has_top_antenna { belly_db.min(shadow_db(-over_wings_deg)) } else { belly_db }
}

/// What a key is for.
const HEARD: u64 = 1;
const MODE_A: u64 = 2;
const MODE_C: u64 = 3;
const MODE_4: u64 = 4;
const PLACE: u64 = 5;
const PARTED: u64 = 6;

/// As if no other aircraft answered.
fn alone(radar: &Radar, aircraft: &Asked, margins: Margins, questions: u32) -> Answer {
    let draws = |purpose: u64| Draws::new(key(&[aircraft.key, purpose]));
    let station = radar.transponder.filter(|station| aircraft.slant_range_m <= station.range_nm * METRES_PER_NM);
    let answers_4 = aircraft.is_friend && station.is_some_and(|station| station.has_mode_4);
    let has_something_to_say = aircraft.code.is_some() || answers_4;
    let is_heard = station.is_some() && has_something_to_say && draws(HEARD).part() < chance_of_at_least(PLOT_NEEDS, questions, margins.chance);
    // two answers that agree make a code; one alone may be anything
    let read = |purpose: u64, code: Option<u16>| match code {
        Some(code) if is_heard => {
            let part = draws(purpose).part();
            if part < chance_of_at_least(2, questions / 2, margins.chance) {
                Reading::Valid(code)
            } else if part < chance_of_at_least(1, questions / 2, margins.chance) {
                Reading::Doubtful(code)
            } else {
                Reading::Missing
            }
        }
        _ => Reading::Missing,
    };
    // without mode A nothing gives the altitude either
    let altitude = aircraft.code.and(aircraft.altitude_ft).map(code_of_altitude);
    let is_friend = is_heard && answers_4 && draws(MODE_4).part() < chance_of_at_least(2, questions / 2, margins.chance);
    let mut place = draws(PLACE);
    let is_monopulse = station.is_some_and(|station| station.is_monopulse);
    // the RSM 970 S and radars of its kind; without monopulse, the middle of a train of answers
    let bearing_error_deg = if is_monopulse { 0.07 } else { STATION_BEAM_DEG / 10.0 };
    Answer {
        is_heard,
        code: read(MODE_A, aircraft.code),
        altitude: read(MODE_C, altitude),
        is_friend,
        range_error_m: place.error() * 30.0 + aircraft.delay_us * METRES_BY_US,
        bearing_error_deg: place.error() * bearing_error_deg,
        margins,
    }
}

/// There and back.
const METRES_BY_US: f64 = LIGHT_MPS / 2e6;

/// Reads the codes of one again, with the pulses of the others among its own.
fn mix_with_others(radar: &Radar, asked: &[Asked], answers: &mut [Answer], index: usize) {
    let ours = &asked[index];
    let is_monopulse = radar.transponder.is_some_and(|station| station.is_monopulse);
    let altitude_of = |aircraft: &Asked| aircraft.altitude_ft.map_or(0, code_of_altitude);
    let clean = [ours.code.unwrap_or(0), altitude_of(ours)].map(train_of);
    let mut mixed = clean;
    let mut least_parted = 1f64;
    for (other_index, other) in asked.iter().enumerate() {
        let is_strong = answers[other_index].margins.down_db > answers[index].margins.down_db - CAPTURE_DB && answers[other_index].margins.chance > 0.1;
        let Some(late_us) = lateness_us(ours, other).filter(|_| other_index != index && other.code.is_some() && is_strong) else {
            continue;
        };
        let with = [other.code.unwrap_or(0), altitude_of(other)].map(train_of);
        let mut has_mixed = false;
        for ((mixed, clean), other) in mixed.iter_mut().zip(clean).zip(with) {
            let read = overlapped(clean, other, late_us);
            has_mixed |= read != clean;
            *mixed |= read;
        }
        if has_mixed {
            let parted = if is_monopulse { parted(late_us, between_deg(ours.bearing_deg, other.bearing_deg)) } else { 0.0 };
            least_parted = least_parted.min(parted);
        }
    }
    if Draws::new(key(&[ours.key, PARTED])).part() < least_parted {
        return;
    }
    let doubt = |reading: Reading, mixed: u32, clean: u32| match reading {
        Reading::Valid(_) | Reading::Doubtful(_) if mixed != clean => Reading::Doubtful(code_of(mixed)),
        reading => reading,
    };
    answers[index].code = doubt(answers[index].code, mixed[0], clean[0]);
    answers[index].altitude = doubt(answers[index].altitude, mixed[1], clean[1]);
}

/// How long after the answer of one that of another begins, when they overlap in one beam.
fn lateness_us(ours: &Asked, other: &Asked) -> Option<f64> {
    let late_us = (other.slant_range_m - ours.slant_range_m) / METRES_BY_US + other.delay_us - ours.delay_us;
    (late_us.abs() < TRAIN_US + SAME_PULSE_US && between_deg(ours.bearing_deg, other.bearing_deg) < STATION_BEAM_DEG).then_some(late_us)
}

fn between_deg(one_deg: f64, other_deg: f64) -> f64 {
    let turn_deg = (one_deg - other_deg).rem_euclid(360.0);
    turn_deg.min(360.0 - turn_deg)
}

fn parted(late_us: f64, apart_deg: f64) -> f64 {
    let least = if late_us.abs() < SAME_PULSE_US { LEAST_PARTED_IN_ONE_PULSE } else { LEAST_PARTED };
    1.0 - (1.0 - least) * exp(-(apart_deg / PARTED_DEG) * (apart_deg / PARTED_DEG))
}

/// Two answers pulse on pulse from one direction are one plot: that of the stronger, half of the times at least.
fn is_lost_behind(asked: &[Asked], answers: &[Answer], index: usize) -> bool {
    let ours = &asked[index];
    // the first of two equal ones by its key, whatever their order here
    let rank = |index: usize| (answers[index].margins.down_db, asked[index].key);
    let is_behind = |(other_index, other): (usize, &Asked)| {
        other_index != index
            && answers[other_index].margins.chance > 0.1
            && rank(other_index) > rank(index)
            && lateness_us(ours, other).is_some_and(|late_us| {
                let merged = 0.7 * exp(-(between_deg(ours.bearing_deg, other.bearing_deg) / PARTED_DEG).powi(2));
                late_us.abs() < SAME_PULSE_US && Draws::new(key(&[ours.key, other.key, HEARD])).part() < merged
            })
    };
    asked.iter().enumerate().any(is_behind)
}

/// Of `tries` tries that succeed with this chance.
fn chance_of_at_least(needed: u32, tries: u32, chance: f64) -> f64 {
    let fails = 1.0 - chance;
    let mut power = (0..tries).fold(1.0, |power, _| power * fails);
    if power == 0.0 {
        return 1.0;
    }
    let mut fewer = 0.0;
    for count in 0..needed.min(tries + 1) {
        fewer += power;
        power *= f64::from(tries - count) / f64::from(count + 1) * chance / fails;
    }
    if tries < needed { 0.0 } else { (1.0 - fewer).clamp(0.0, 1.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_answers_of_eight_come_almost_always() {
        assert!((1.0 - chance_of_at_least(3, 8, 0.93) - 2.911e-6).abs() < 1e-8);
        assert!((chance_of_at_least(1, 2, 0.5) - 0.75).abs() < 1e-15);
        assert_eq!((chance_of_at_least(3, 2, 0.9), chance_of_at_least(3, 8, 0.0), chance_of_at_least(3, 8, 1.0)), (0.0, 0.0, 1.0));
    }
}
