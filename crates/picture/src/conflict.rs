//! Short-term conflict alert: two tracks that will be too close if nobody changes anything. Computed from what the radars gave,
//! never from the truth: an aircraft whose altitude is unknown raises none.

use crate::geometry::{METRES_PER_NM, distance_m};
use crate::{Contact, ControlState, Subject};

pub const LOOK_AHEAD_S: f64 = 120.0;
pub const MINIMUM_NM: f64 = 5.0;
/// Between two aircraft that follow one another to the same runway: their spacing is watched on the final, not here.
const MINIMUM_ON_FINAL_NM: f64 = 2.5;
pub const MINIMUM_FT: f64 = 1000.0;
/// Altitudes come by hundreds of feet, and the vertical speed is an estimate.
const ALTITUDE_TOLERANCE_FT: f64 = 100.0;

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

/// The soonest first.
pub fn find(contacts: &[Contact]) -> Vec<Conflict> {
    // only flights somebody works on: two unknown echoes crossing are nobody's conflict
    let is_ours = |contact: &Contact| contact.work.state == ControlState::Assumed;
    let is_watched = |contact: &&Contact| contact.track.altitude_ft.is_some() && contact.track.has_velocity && contact.track.coasting_s.is_none();
    let watched: Vec<&Contact> = contacts.iter().filter(is_watched).collect();
    let mut conflicts = Vec::new();
    for (i, one) in watched.iter().enumerate() {
        for other in &watched[i + 1..] {
            if is_ours(one) || is_ours(other) {
                conflicts.extend(between(one, other));
            }
        }
    }
    conflicts.sort_by(|a, b| a.in_s.total_cmp(&b.in_s));
    conflicts
}

fn between(one: &Contact, other: &Contact) -> Option<Conflict> {
    let relative = [other.track.position[0] - one.track.position[0], other.track.position[1] - one.track.position[1]];
    let closing = [other.track.velocity_mps[0] - one.track.velocity_mps[0], other.track.velocity_mps[1] - one.track.velocity_mps[1]];
    let closing_squared = closing[0] * closing[0] + closing[1] * closing[1];
    let closest_in_s = if closing_squared < 1.0 { 0.0 } else { (-(relative[0] * closing[0] + relative[1] * closing[1]) / closing_squared).clamp(0.0, LOOK_AHEAD_S) };
    let distance_nm_in = |time_s: f64| distance_m([0.0, 0.0], [relative[0] + closing[0] * time_s, relative[1] + closing[1] * time_s]) / METRES_PER_NM;
    let altitude_ft_in = |contact: &Contact, time_s: f64| {
        let altitude_ft = contact.track.altitude_ft.unwrap_or_default();
        let after = altitude_ft + contact.track.climb_fpm.unwrap_or(0.0) * time_s / 60.0;
        // an aircraft stops at the level it was cleared to
        match contact.work.cleared_level.map(|level| level as f64 * 100.0) {
            Some(cleared_ft) if (cleared_ft - altitude_ft) * (after - cleared_ft) > 0.0 => cleared_ft,
            _ => after,
        }
    };
    let is_same_final = one.next_point().is_some_and(|point| point.starts_with("ILS") && other.next_point() == Some(point));
    let minimum_nm = if is_same_final { MINIMUM_ON_FINAL_NM } else { MINIMUM_NM };
    let vertical_ft_in = |time_s: f64| (altitude_ft_in(other, time_s) - altitude_ft_in(one, time_s)).abs();
    let is_too_close = |time_s: f64| distance_nm_in(time_s) < minimum_nm && vertical_ft_in(time_s) < MINIMUM_FT - ALTITUDE_TOLERANCE_FT;
    // the vertical separation may be lost before or after the closest point
    let too_close = (0..=(LOOK_AHEAD_S / 5.0) as u32).map(|step| step as f64 * 5.0).any(is_too_close);
    too_close.then(|| Conflict {
        between: [one.subject(), other.subject()],
        in_s: closest_in_s,
        closest_nm: distance_nm_in(closest_in_s),
        vertical_ft: vertical_ft_in(closest_in_s),
        is_now: is_too_close(0.0),
    })
}

/// How far ahead a level is examined before it is given.
const PROBE_S: f64 = 300.0;
/// Climb or descent expected from an aircraft that is given a level.
const EXPECTED_CLIMB_FPM: f64 = 2000.0;

/// Were `contact` cleared to `level` now, the flight that would come closest while less than 1000 ft apart, and how near in NM.
pub fn closest_if_cleared<'a>(contact: &Contact, level: u16, contacts: &'a [Contact]) -> Option<(&'a Contact, f64)> {
    let start_ft = contact.track.altitude_ft?;
    let target_ft = level as f64 * 100.0;
    let altitude_ft_in = |time_s: f64| {
        let change_ft = EXPECTED_CLIMB_FPM * time_s / 60.0;
        if (target_ft - start_ft).abs() <= change_ft { target_ft } else { start_ft + change_ft.copysign(target_ft - start_ft) }
    };
    let nearest = |other: &Contact| {
        let other_ft = other.track.altitude_ft?;
        // it is expected to go to its own cleared level
        let other_target_ft = other.work.cleared_level.map_or(other_ft, |level| level as f64 * 100.0);
        let other_ft_in = |time_s: f64| {
            let change_ft = EXPECTED_CLIMB_FPM * time_s / 60.0;
            if (other_target_ft - other_ft).abs() <= change_ft { other_target_ft } else { other_ft + change_ft.copysign(other_target_ft - other_ft) }
        };
        let after = |track: &crate::Track, time_s: f64| [track.position[0] + track.velocity_mps[0] * time_s, track.position[1] + track.velocity_mps[1] * time_s];
        let distances = (0..=(PROBE_S / 5.0) as u32).map(|step| step as f64 * 5.0).filter(|&time_s| (altitude_ft_in(time_s) - other_ft_in(time_s)).abs() < MINIMUM_FT - ALTITUDE_TOLERANCE_FT);
        distances.map(|time_s| distance_m(after(&contact.track, time_s), after(&other.track, time_s)) / METRES_PER_NM).min_by(f64::total_cmp)
    };
    let others = contacts.iter().filter(|other| other.track.number != contact.track.number && other.track.coasting_s.is_none());
    others.filter_map(|other| Some((other, nearest(other)?))).min_by(|a, b| a.1.total_cmp(&b.1))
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
        let conflicts = find(&[contact(1, [0.0, 0.0], 90.0, 300.0, 14000.0, 0.0), contact(2, [15.0, 1.0], 270.0, 300.0, 14000.0, 0.0)]);
        assert_eq!(conflicts.len(), 1);
        assert!((conflicts[0].in_s - 90.0).abs() < 1.0 && (conflicts[0].closest_nm - 1.0).abs() < 0.01 && !conflicts[0].is_now);
    }

    #[test]
    fn a_thousand_feet_or_a_cleared_level_separates() {
        let level = contact(1, [0.0, 0.0], 90.0, 300.0, 14000.0, 0.0);
        assert!(find(&[level.clone(), contact(2, [15.0, 1.0], 270.0, 300.0, 15000.0, 0.0)]).is_empty());
        let mut descending = contact(2, [15.0, 1.0], 270.0, 300.0, 17000.0, -2000.0);
        assert_eq!(find(&[level.clone(), descending.clone()]).len(), 1);
        descending.work.cleared_level = Some(150);
        assert!(find(&[level, descending]).is_empty());
    }

    #[test]
    fn unknown_altitudes_raise_nothing() {
        let mut echo = contact(2, [15.0, 1.0], 270.0, 300.0, 14000.0, 0.0);
        echo.track.altitude_ft = None;
        assert!(find(&[contact(1, [0.0, 0.0], 90.0, 300.0, 14000.0, 0.0), echo]).is_empty());
    }

    #[test]
    fn a_level_is_examined_before_it_is_given() {
        let contacts = [contact(1, [0.0, 0.0], 90.0, 300.0, 18000.0, 0.0), contact(2, [25.0, 1.0], 270.0, 300.0, 14000.0, 0.0)];
        assert!(closest_if_cleared(&contacts[0], 180, &contacts).is_none());
        let (other, nearest_nm) = closest_if_cleared(&contacts[0], 140, &contacts).unwrap();
        assert!(other.track.number == 2 && nearest_nm < 1.5, "{nearest_nm}");
    }

    #[test]
    fn two_on_the_same_final_may_be_closer() {
        let plan = |exit_point: &str| Some(std::sync::Arc::new(crate::FlightPlan { exit_point: exit_point.into(), ..crate::FlightPlan::default() }));
        let conflicts = |exit_points: [&str; 2]| {
            let mut pair = [contact(1, [0.0, 0.0], 90.0, 160.0, 3000.0, 0.0), contact(2, [4.0, 0.0], 90.0, 160.0, 2000.0 + 200.0, 0.0)];
            pair.iter_mut().zip(exit_points).for_each(|(contact, exit_point)| contact.plan = plan(exit_point));
            find(&pair).len()
        };
        assert_eq!((conflicts(["ILS07", "ILS07"]), conflicts(["ILS07", "KTS"])), (0, 1));
    }
}
