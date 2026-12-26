//! Echoes, looks and counts, for the tests of the receiver.
#![allow(dead_code)]

use wave::Radar;
use wave::chance::{key, uniform};
use wave::radar::radars_of;
use wave::receiver::{Ground, Look, Receiver, Return, Workspace};

/// The radar of an airfield: filters.
pub fn approach() -> &'static Radar {
    radars_of("Approach").next().expect("in the table")
}

/// Metric waves: a canceller.
pub fn metric() -> &'static Radar {
    radars_of("1L13 EWR").next().expect("in the table")
}

/// Without the errors that are drawn whatever the strength, to see those of the signal.
pub fn exact(radar: &Radar) -> Radar {
    Radar { error_range_m: 0.0, error_bearing_deg: 0.0, ..radar.clone() }
}

pub fn draw(words: &[u64]) -> f64 {
    uniform(key(words))
}

/// An echo somewhere in the turn, in a cell and between two pulses; other places for each index.
pub fn echo(receiver: &Receiver, index: u64, strength: f64, radial_speed_mps: f64) -> Return<'static> {
    Return {
        range_m: (200.0 + draw(&[index, 1])) * receiver.cell_m(),
        bearing_deg: 360.0 * draw(&[index, 2]),
        amplitude: strength.sqrt(),
        phase_turns: draw(&[index, 3]),
        radial_speed_mps,
        modulation: None,
    }
}

/// Between 60 and 300 m/s, one way or the other.
pub fn usual_speed_mps(index: u64) -> f64 {
    (60.0 + 240.0 * draw(&[index, 4])) * if index.is_multiple_of(2) { 1.0 } else { -1.0 }
}

pub fn look(receiver: &Receiver, turn: u64, returns: &[Return], ground: Option<Ground>, workspace: &mut Workspace) {
    let places: Vec<(f64, f64)> = returns.iter().map(|one| (one.range_m, one.bearing_deg)).collect();
    receiver.look(&Look { radar: 5, patch: receiver.patch(turn as i64, &places), returns, ground }, workspace);
}

pub fn apart_deg(one_deg: f64, other_deg: f64) -> f64 {
    (one_deg - other_deg + 180.0).rem_euclid(360.0) - 180.0
}

/// Whether one of the detections of the last look is that echo.
pub fn is_seen(receiver: &Receiver, radar: &Radar, echo: &Return, workspace: &Workspace) -> bool {
    workspace.detections().iter().any(|found| {
        (found.range_m - echo.range_m).abs() < 1.6 * receiver.cell_m()
            && apart_deg(found.bearing_deg, echo.bearing_deg).abs() < 0.8 * radar.beam_width_deg
    })
}
