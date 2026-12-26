//! Short-term conflict alert: two tracks that will be too close if nobody changes anything. Computed from what the radars gave,
//! never from the truth: an aircraft whose altitude is unknown raises none.

use crate::chart::Airfield;
use crate::geometry::METRES_PER_NM;
use crate::pattern::{Landing, is_companion, landing};
use crate::{Contact, ControlState, Flat, Subject};

pub const LOOK_AHEAD_S: f64 = 120.0;
/// Between two aircraft that follow one another to the same runway: their spacing is watched on the final, not here.
const MINIMUM_ON_FINAL_NM: f64 = 2.5;
const MINIMUM_FT: f64 = 1000.0;
/// Two flights to one runway, one at least in its overhead pattern.
const PATTERN_MINIMUM_NM: f64 = 1.5;
const PATTERN_MINIMUM_FT: f64 = 500.0;
/// They turn: farther ahead, a straight line would ring at each turn.
const PATTERN_LOOK_AHEAD_S: f64 = 10.0;
/// Altitudes come by hundreds of feet, and the vertical speed is an estimate.
const ALTITUDE_TOLERANCE_FT: f64 = 100.0;

/// Closer than both, two flights are in conflict; on a final or in a pattern they have others.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Minima {
    pub distance_nm: f64,
    pub height_ft: f64,
}

impl Default for Minima {
    fn default() -> Minima {
        Minima { distance_nm: 5.0, height_ft: MINIMUM_FT }
    }
}

impl Minima {
    /// The greatest of both: a plugin may ask for more room, never for less. Beyond, everybody would be in conflict with everybody.
    pub fn tightened(self, distance_nm: f64, height_ft: f64) -> Minima {
        Minima { distance_nm: self.distance_nm.max(distance_nm.min(50.0)), height_ft: self.height_ft.max(height_ft.min(10_000.0)) }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Conflict {
    pub between: [Subject; 2],
    /// Until the closest point, from now.
    pub in_s: f64,
    pub closest_nm: f64,
    /// At that moment.
    pub vertical_ft: f64,
    /// Already closer than the minimum.
    pub is_now: bool,
}

impl Conflict {
    pub fn concerns(&self, subject: &Subject) -> bool {
        self.between.contains(subject)
    }
}

/// The soonest first. `airfields`: those whose overhead patterns are known.
pub fn find(contacts: &[Contact], airfields: &[Airfield], minima: Minima) -> Vec<Conflict> {
    // only flights somebody works on: two unknown echoes crossing are nobody's conflict
    let is_ours = |contact: &Contact| contact.work.state == ControlState::Assumed;
    let is_watched = |contact: &&Contact| contact.track.altitude_ft.is_some() && contact.track.has_velocity && contact.track.coasting_s.is_none();
    let watched: Vec<(&Contact, Option<Landing>)> = contacts.iter().filter(is_watched).map(|contact| (contact, landing(airfields, contact))).collect();
    let mut conflicts = Vec::new();
    for (i, (one, one_landing)) in watched.iter().enumerate() {
        for (other, other_landing) in &watched[i + 1..] {
            // cleared on the same range, they separate themselves
            if (is_ours(one) || is_ours(other)) && !one.work.handover.shares_area_with(&other.work.handover) {
                let is_same_pattern = one_landing.zip(*other_landing).is_some_and(|(a, b)| a.airfield == b.airfield && (a.is_in_pattern || b.is_in_pattern));
                // the aircraft of one flight break a few seconds apart: they see one another
                let is_led_by = |leader: &Contact, landing: &Option<Landing>, echo: &Contact| landing.is_some_and(|landing| landing.is_in_pattern && is_companion(&airfields[landing.airfield], leader, echo));
                conflicts.extend(between(one, other, is_same_pattern, minima).filter(|_| !is_led_by(one, one_landing, other) && !is_led_by(other, other_landing, one)));
            }
        }
    }
    conflicts.sort_by(|a, b| a.in_s.total_cmp(&b.in_s));
    conflicts
}

/// How one aircraft moves, seen from another, if neither turns.
struct Relative {
    position: Flat,
    velocity_mps: Flat,
}

impl Relative {
    fn of(one: &Contact, other: &Contact) -> Relative {
        let between = |one: Flat, other: Flat| [other[0] - one[0], other[1] - one[1]];
        Relative { position: between(one.track.position, other.track.position), velocity_mps: between(one.track.velocity_mps, other.track.velocity_mps) }
    }

    fn distance_nm_in(&self, time_s: f64) -> f64 {
        (self.position[0] + self.velocity_mps[0] * time_s).hypot(self.position[1] + self.velocity_mps[1] * time_s) / METRES_PER_NM
    }

    /// In how many seconds they are closest, from now to `within_s`.
    fn closest_in_s(&self, within_s: f64) -> f64 {
        let [east_mps, north_mps] = self.velocity_mps;
        let speed_squared = east_mps * east_mps + north_mps * north_mps;
        if speed_squared < 1.0 { 0.0 } else { (-(self.position[0] * east_mps + self.position[1] * north_mps) / speed_squared).clamp(0.0, within_s) }
    }
}

fn between(one: &Contact, other: &Contact, is_same_pattern: bool, minima: Minima) -> Option<Conflict> {
    let relative = Relative::of(one, other);
    let is_same_final = one.next_point().is_some_and(|point| point.starts_with("ILS") && other.next_point() == Some(point));
    let (minimum_nm, minimum_ft, look_ahead_s) = match (is_same_pattern, is_same_final) {
        (true, _) => (PATTERN_MINIMUM_NM, PATTERN_MINIMUM_FT, PATTERN_LOOK_AHEAD_S),
        (false, true) => (MINIMUM_ON_FINAL_NM, MINIMUM_FT, LOOK_AHEAD_S),
        (false, false) => (minima.distance_nm, minima.height_ft, LOOK_AHEAD_S),
    };
    let closest_in_s = relative.closest_in_s(look_ahead_s);
    // nearly every pair of a busy sky ends here
    if relative.distance_nm_in(closest_in_s) >= minimum_nm {
        return None;
    }
    let altitude_ft_in = |contact: &Contact, time_s: f64| {
        let altitude_ft = contact.track.altitude_ft.unwrap_or_default();
        let after = altitude_ft + contact.track.climb_fpm.unwrap_or(0.0) * time_s / 60.0;
        // an aircraft stops at the level it was cleared to
        match contact.work.cleared_level.map(|level| level as f64 * 100.0) {
            Some(cleared_ft) if (cleared_ft - altitude_ft) * (after - cleared_ft) > 0.0 => cleared_ft,
            _ => after,
        }
    };
    let vertical_ft_in = |time_s: f64| (altitude_ft_in(other, time_s) - altitude_ft_in(one, time_s)).abs();
    let is_too_close = |time_s: f64| relative.distance_nm_in(time_s) < minimum_nm && vertical_ft_in(time_s) < minimum_ft - ALTITUDE_TOLERANCE_FT;
    // the vertical separation may be lost before or after the closest point
    let too_close = (0..=(look_ahead_s / 5.0) as u32).map(|step| step as f64 * 5.0).any(is_too_close);
    too_close.then(|| Conflict {
        between: [one.subject(), other.subject()],
        in_s: closest_in_s,
        closest_nm: relative.distance_nm_in(closest_in_s),
        vertical_ft: vertical_ft_in(closest_in_s),
        is_now: is_too_close(0.0),
    })
}

/// How far ahead a level is examined before it is given.
const PROBE_S: f64 = 300.0;
/// Climb or descent expected from an aircraft that is given a level.
const EXPECTED_CLIMB_FPM: f64 = 2000.0;

/// What a flight would meet closer than the minima if it were cleared to a level now, and how near in NM.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Near<'a> {
    /// No radar gives the altitude of the flight itself: nothing can be said.
    NotKnown,
    Nobody,
    /// At its level, or too near of it.
    Flight(&'a Contact, f64),
    /// It comes that near, and no radar says at which level.
    UnknownLevel(&'a Contact, f64),
}

/// Examines the levels one could give to a flight.
pub struct LevelProbe<'a> {
    start_ft: Option<f64>,
    minima: Minima,
    /// Those that will come near, whatever the level: a few among hundreds.
    passing: Vec<(&'a Contact, Relative)>,
}

/// An altitude that a track without a plot extrapolates is not one that a radar gives.
fn measured_altitude_ft(contact: &Contact) -> Option<f64> {
    contact.track.altitude_ft.filter(|_| contact.track.coasting_s.is_none())
}

/// Altitude in `time_s` on the way from one to another.
fn altitude_on_the_way_ft(start_ft: f64, target_ft: f64, time_s: f64) -> f64 {
    let change_ft = EXPECTED_CLIMB_FPM * time_s / 60.0;
    if (target_ft - start_ft).abs() <= change_ft { target_ft } else { start_ft + change_ft.copysign(target_ft - start_ft) }
}

impl<'a> LevelProbe<'a> {
    pub fn new(contact: &Contact, contacts: &'a [Contact], minima: Minima) -> LevelProbe<'a> {
        let others = contacts.iter().filter(|other| other.track.number != contact.track.number);
        let passing = others.map(|other| (other, Relative::of(contact, other))).filter(|(_, relative)| relative.distance_nm_in(relative.closest_in_s(PROBE_S)) < minima.distance_nm);
        LevelProbe { start_ft: measured_altitude_ft(contact), minima, passing: passing.collect() }
    }

    pub fn at(&self, level: u16) -> Near<'a> {
        let Some(start_ft) = self.start_ft else { return Near::NotKnown };
        let target_ft = f64::from(level) * 100.0;
        let (mut nearest, mut nearest_unknown): (Option<(&Contact, f64)>, Option<(&Contact, f64)>) = (None, None);
        for (other, relative) in &self.passing {
            let Some(other_ft) = measured_altitude_ft(other) else {
                let distance_nm = relative.distance_nm_in(relative.closest_in_s(PROBE_S));
                if nearest_unknown.is_none_or(|(_, least_nm)| distance_nm < least_nm) {
                    nearest_unknown = Some((*other, distance_nm));
                }
                continue;
            };
            // it is expected to go to its own cleared level
            let other_target_ft = other.work.cleared_level.map_or(other_ft, |level| f64::from(level) * 100.0);
            let is_level_close = |time_s: f64| {
                let apart_ft = altitude_on_the_way_ft(start_ft, target_ft, time_s) - altitude_on_the_way_ft(other_ft, other_target_ft, time_s);
                apart_ft.abs() < self.minima.height_ft - ALTITUDE_TOLERANCE_FT
            };
            let times = (0..=(PROBE_S / 5.0) as u32).map(|step| f64::from(step) * 5.0).filter(|&time_s| is_level_close(time_s));
            let distance_nm = times.map(|time_s| relative.distance_nm_in(time_s)).fold(f64::INFINITY, f64::min);
            if distance_nm < self.minima.distance_nm && nearest.is_none_or(|(_, least_nm)| distance_nm < least_nm) {
                nearest = Some((*other, distance_nm));
            }
        }
        match (nearest, nearest_unknown) {
            (Some((other, distance_nm)), _) => Near::Flight(other, distance_nm),
            (None, Some((other, distance_nm))) => Near::UnknownLevel(other, distance_nm),
            (None, None) => Near::Nobody,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{MPS_PER_KNOT, offset};
    use crate::{Track, Work};

    fn contact(number: u32, position_nm: [f64; 2], course_deg: f64, speed_kt: f64, altitude_ft: f64, climb_fpm: f64) -> Contact {
        let velocity_mps = offset([0.0, 0.0], course_deg, speed_kt * MPS_PER_KNOT);
        let track = Track { number, position: position_nm.map(|nm| nm * METRES_PER_NM), velocity_mps, has_velocity: true, altitude_ft: Some(altitude_ft), climb_fpm: Some(climb_fpm), ..Track::default() };
        Contact { track, work: Work { state: ControlState::Assumed, ..Work::default() }, ..Contact::default() }
    }

    #[test]
    fn head_on_at_the_same_level() {
        let conflicts = find(&[contact(1, [0.0, 0.0], 90.0, 300.0, 14000.0, 0.0), contact(2, [15.0, 1.0], 270.0, 300.0, 14000.0, 0.0)], &[], Minima::default());
        assert_eq!(conflicts.len(), 1);
        assert!((conflicts[0].in_s - 90.0).abs() < 1.0 && (conflicts[0].closest_nm - 1.0).abs() < 0.01 && !conflicts[0].is_now);
    }

    #[test]
    fn minima_are_tightened_and_never_loosened() {
        let pair = [contact(1, [0.0, 0.0], 90.0, 300.0, 14000.0, 0.0), contact(2, [15.0, 7.0], 270.0, 300.0, 14000.0, 0.0)];
        let count = |distance_nm, height_ft| find(&pair, &[], Minima::default().tightened(distance_nm, height_ft)).len();
        assert_eq!((count(0.0, 0.0), count(8.0, 0.0)), (0, 1));
        assert_eq!(Minima::default().tightened(1.0, f64::NEG_INFINITY), Minima::default());
    }

    #[test]
    fn a_thousand_feet_or_a_cleared_level_separates() {
        let level = contact(1, [0.0, 0.0], 90.0, 300.0, 14000.0, 0.0);
        assert!(find(&[level.clone(), contact(2, [15.0, 1.0], 270.0, 300.0, 15000.0, 0.0)], &[], Minima::default()).is_empty());
        let mut descending = contact(2, [15.0, 1.0], 270.0, 300.0, 17000.0, -2000.0);
        assert_eq!(find(&[level.clone(), descending.clone()], &[], Minima::default()).len(), 1);
        descending.work.cleared_level = Some(150);
        assert!(find(&[level, descending], &[], Minima::default()).is_empty());
    }

    #[test]
    fn unknown_altitudes_raise_nothing() {
        let mut echo = contact(2, [15.0, 1.0], 270.0, 300.0, 14000.0, 0.0);
        echo.track.altitude_ft = None;
        assert!(find(&[contact(1, [0.0, 0.0], 90.0, 300.0, 14000.0, 0.0), echo], &[], Minima::default()).is_empty());
    }

    #[test]
    fn a_level_is_examined_before_it_is_given() {
        let contacts = [contact(1, [0.0, 0.0], 90.0, 300.0, 18000.0, 0.0), contact(2, [25.0, 1.0], 270.0, 300.0, 14000.0, 0.0)];
        let probe = LevelProbe::new(&contacts[0], &contacts, Minima::default());
        assert_eq!(probe.at(180), Near::Nobody);
        assert!(matches!(probe.at(140), Near::Flight(other, nearest_nm) if other.track.number == 2 && nearest_nm < 1.5), "{:?}", probe.at(140));
    }

    /// Neither may be called free: nobody knows.
    #[test]
    fn an_unknown_altitude_is_not_a_free_level() {
        let mut contacts = [contact(1, [0.0, 0.0], 90.0, 300.0, 18000.0, 0.0), contact(2, [25.0, 1.0], 270.0, 300.0, 14000.0, 0.0), contact(3, [0.0, 90.0], 0.0, 300.0, 18000.0, 0.0)];
        contacts[1].track.altitude_ft = None;
        contacts[2].track.altitude_ft = None;
        assert!(matches!(LevelProbe::new(&contacts[0], &contacts, Minima::default()).at(180), Near::UnknownLevel(other, _) if other.track.number == 2));
        contacts[0].track.coasting_s = Some(12.0);
        assert_eq!(LevelProbe::new(&contacts[0], &contacts, Minima::default()).at(180), Near::NotKnown);
    }

    #[test]
    fn two_on_the_same_final_may_be_closer() {
        let plan = |exit_point: &str| Some(std::sync::Arc::new(crate::FlightPlan { exit_point: exit_point.into(), ..crate::FlightPlan::default() }));
        let conflicts = |exit_points: [&str; 2]| {
            let mut pair = [contact(1, [0.0, 0.0], 90.0, 160.0, 3000.0, 0.0), contact(2, [4.0, 0.0], 90.0, 160.0, 2000.0 + 200.0, 0.0)];
            pair.iter_mut().zip(exit_points).for_each(|(contact, exit_point)| contact.plan = plan(exit_point));
            find(&pair, &[], Minima::default()).len()
        };
        assert_eq!((conflicts(["ILS07", "ILS07"]), conflicts(["ILS07", "KTS"])), (0, 1));
    }
}
