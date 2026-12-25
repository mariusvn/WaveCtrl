//! Makes tracks of plots, without any help from the truth: a plot belongs to the track that says the same code, or to the one that is
//! expected there. Everything it knows came through `Plot`.

use crate::filter::{Climb, Movement};
use crate::model::RadarModel;
use crate::plot::Plot;
use picture::geometry::{METRES_PER_NM, distance_m};
use picture::{Flat, HISTORY_LENGTH, Source, Track};

const FIRST_NUMBER: u32 = 4001;
/// Squared standard deviations within which a plot may belong to a track: four of them.
const GATE: f64 = 16.0;
/// Two aircraft with one code are rarely so close: within this, the code decides.
const SAME_CODE_M: f64 = 3.0 * METRES_PER_NM;
/// A code not heard for this long may be used by another track.
const CODE_LIFE_S: f64 = 30.0;
/// A track is lost once nobody saw it for this long.
const TRACK_LIFE_S: f64 = 60.0;
/// Turns of the fastest radar of a track without a plot, after which it coasts: two, and a little for the movement of the aircraft.
const MISSED_TURNS: f64 = 2.2;
/// The beam comes back a little later on an aircraft that flees before it, and plots wait for their cell to be complete.
const LAST_TURN_TURNS: f64 = 1.1;
const LAST_TURN_MARGIN_S: f64 = 0.8;
/// Errors, in standard deviations, that may carry a plot out of the resolution cell of its aircraft.
const CELL_ERRORS: f64 = 3.0;
/// Velocity is shown once known this well.
const VELOCITY_ERROR_MPS: f64 = 25.0;
/// Two tracks are one aircraft only if both speeds are known this well and agree.
const TWIN_SPEED_ERROR_MPS: f64 = 20.0;
const TWIN_SPEED_GAP_MPS: f64 = 40.0;
const TWIN_DISTANCE_M: f64 = 3000.0;

/// Last plot that one radar gave to a track.
#[derive(Clone, Copy, Debug)]
struct Refresh {
    radar: usize,
    time_s: f64,
    has_echo: bool,
    has_answer: bool,
}

#[derive(Clone, Debug)]
struct Live {
    number: u32,
    movement: Movement,
    climb: Option<Climb>,
    code: Option<u16>,
    code_heard_s: f64,
    is_friend: bool,
    plot_count: u32,
    last_plot_s: f64,
    /// One for each radar that ever saw it.
    refreshes: Vec<Refresh>,
    /// The newest first.
    history: Vec<Flat>,
}

#[derive(Clone, Debug)]
pub(crate) struct Tracker {
    /// In the order of their numbers.
    tracks: Vec<Live>,
    next_number: u32,
}

/// A track that a plot may refresh; the best candidates are taken first.
struct Candidate {
    has_same_code: bool,
    distance: f64,
    plot: usize,
    track: usize,
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker { tracks: Vec::new(), next_number: FIRST_NUMBER }
    }

    /// `plots` are in time order, then by radar and position; `models` are the radars of the side.
    pub fn receive(&mut self, plots: &[Plot], models: &[&RadarModel]) {
        let mut candidates = Vec::new();
        for (plot_index, plot) in plots.iter().enumerate() {
            for (track_index, track) in self.tracks.iter().enumerate() {
                if let Some((has_same_code, distance)) = track.affinity(plot, plots, models[plot.radar]) {
                    candidates.push(Candidate { has_same_code, distance, plot: plot_index, track: track_index });
                }
            }
        }
        candidates.sort_by(|a, b| {
            b.has_same_code.cmp(&a.has_same_code).then(a.distance.total_cmp(&b.distance)).then((a.plot, a.track).cmp(&(b.plot, b.track)))
        });
        let mut is_placed = vec![false; plots.len()];
        let mut served: Vec<(usize, usize)> = Vec::new();
        for candidate in candidates {
            let plot = &plots[candidate.plot];
            if !is_placed[candidate.plot] && !served.contains(&(plot.radar, candidate.track)) {
                is_placed[candidate.plot] = true;
                served.push((plot.radar, candidate.track));
                self.refresh(candidate.track, plot);
            }
        }

        let first_new = self.tracks.len();
        for (plot, _) in plots.iter().zip(&is_placed).filter(|(_, is_placed)| !**is_placed) {
            if self.tracks.iter().any(|track| track.is_repeated_by(plot, models[plot.radar])) {
                continue;
            }
            // two radars may discover one aircraft at the same moment
            let same = (first_new..self.tracks.len()).find(|&index| self.tracks[index].may_be_discovery_of(plot));
            match same {
                Some(index) => self.refresh(index, plot),
                None => self.start(plot),
            }
        }
    }

    fn start(&mut self, plot: &Plot) {
        self.free_code(plot.code, plot.time_s, None);
        self.tracks.push(Live {
            number: self.next_number,
            movement: Movement::new(plot.time_s, plot.position, &plot.spread),
            climb: plot.height.map(|height| Climb::new(plot.time_s, height)),
            code: plot.code,
            code_heard_s: plot.time_s,
            is_friend: plot.is_friend,
            plot_count: 1,
            last_plot_s: plot.time_s,
            refreshes: vec![Refresh::from(plot)],
            history: Vec::new(),
        });
        self.next_number += 1;
    }

    fn refresh(&mut self, index: usize, plot: &Plot) {
        self.free_code(plot.code, plot.time_s, Some(index));
        self.tracks[index].refresh(plot);
    }

    /// A code just heard is taken from the tracks that have not said it for long.
    fn free_code(&mut self, code: Option<u16>, time_s: f64, keeper: Option<usize>) {
        if code.is_none() {
            return;
        }
        for (index, track) in self.tracks.iter_mut().enumerate() {
            if track.code == code && Some(index) != keeper && time_s - track.code_heard_s > CODE_LIFE_S {
                track.code = None;
            }
        }
    }

    pub fn drop_lost(&mut self, time_s: f64) {
        self.tracks.retain(|track| time_s - track.last_plot_s <= TRACK_LIFE_S);
    }

    /// Two radars may have kept two tracks of one aircraft, after a sharp turn for instance: the older one goes on.
    pub fn join_twins(&mut self, time_s: f64, models: &[&RadarModel]) {
        let positions: Vec<Flat> = self.tracks.iter().map(|track| track.movement.position_at(time_s)).collect();
        let mut twins: Vec<(usize, usize)> = Vec::new();
        for younger in 1..self.tracks.len() {
            let is_twin = |&older: &usize| {
                (positions[older][0] - positions[younger][0]).abs() < TWIN_DISTANCE_M
                    && self.tracks[older].is_twin_of(&self.tracks[younger], time_s, models)
            };
            if let Some(older) = (0..younger).find(is_twin) {
                twins.push((older, younger));
            }
        }
        for (older, younger) in twins.into_iter().rev() {
            let gone = self.tracks.remove(younger);
            self.tracks[older].take_over(gone);
        }
    }

    pub fn remember_positions(&mut self, time_s: f64) {
        for track in &mut self.tracks {
            track.history.truncate(HISTORY_LENGTH - 1);
            let position = track.position_at(time_s);
            track.history.insert(0, position);
        }
    }

    /// `shown_radars` gives the place in the picture of each radar that is shown.
    pub fn tracks_at(&self, time_s: f64, models: &[&RadarModel], shown_radars: &[Option<usize>]) -> Vec<Track> {
        self.tracks.iter().map(|track| track.shown_at(time_s, models, shown_radars)).collect()
    }
}

impl From<&Plot> for Refresh {
    fn from(plot: &Plot) -> Refresh {
        Refresh { radar: plot.radar, time_s: plot.time_s, has_echo: plot.has_echo, has_answer: plot.code.is_some() }
    }
}

impl Live {
    fn refresh_by(&self, radar: usize) -> Option<&Refresh> {
        self.refreshes.iter().find(|refresh| refresh.radar == radar)
    }

    /// That radar gave it a plot in this very turn.
    fn was_just_refreshed(&self, plot: &Plot, model: &RadarModel) -> bool {
        self.refresh_by(plot.radar).is_some_and(|refresh| plot.time_s - refresh.time_s < model.turn_s / 2.0)
    }

    /// Whether the plot may belong to this track: does it say the same code, and how far is it from where the track is expected.
    fn affinity(&self, plot: &Plot, plots: &[Plot], model: &RadarModel) -> Option<(bool, f64)> {
        if self.was_just_refreshed(plot, model) {
            return None;
        }
        let has_same_code = plot.code.is_some() && plot.code == self.code;
        if !has_same_code && plot.code.is_some() && self.code.is_some() {
            // a pilot may change code: then the old one is not heard any more
            let is_still_heard = plot.time_s - self.code_heard_s < 0.9 * model.turn_s || plots.iter().any(|other| other.code == self.code);
            if is_still_heard {
                return None;
            }
        }
        let (distance, distance_m) = self.movement.distance_to(plot.time_s, plot.position, &plot.spread)?;
        (distance <= GATE || has_same_code && distance_m < SAME_CODE_M).then_some((has_same_code, distance))
    }

    /// A second plot of the same turn of the same radar, inside its resolution: the same aircraft again, not a new one.
    fn is_repeated_by(&self, plot: &Plot, model: &RadarModel) -> bool {
        if !self.was_just_refreshed(plot, model) || plot.code.is_some() && plot.code != self.code {
            return false;
        }
        let expected = self.movement.position_at(plot.time_s);
        let offset = [plot.position[0] - expected[0], plot.position[1] - expected[1]];
        let along_m = offset[0] * plot.outwards[0] + offset[1] * plot.outwards[1];
        let across_m = offset[0] * plot.outwards[1] - offset[1] * plot.outwards[0];
        let width_m = plot.range_m * (model.resolution_deg + CELL_ERRORS * model.error_bearing_deg).to_radians();
        along_m.abs() < model.resolution_m + CELL_ERRORS * model.error_range_m && across_m.abs() < width_m
    }

    fn may_be_discovery_of(&self, plot: &Plot) -> bool {
        self.refresh_by(plot.radar).is_none()
            && (plot.code.is_none() || self.code.is_none() || plot.code == self.code)
            && self.movement.distance_to(plot.time_s, plot.position, &plot.spread).is_some_and(|(distance, _)| distance <= GATE)
    }

    fn refresh(&mut self, plot: &Plot) {
        self.movement.update(plot.time_s, plot.position, &plot.spread);
        if let Some(height) = plot.height {
            match &mut self.climb {
                Some(climb) => climb.update(plot.time_s, height),
                None => self.climb = Some(Climb::new(plot.time_s, height)),
            }
        }
        if plot.code.is_some() {
            // not every radar asks mode 4
            self.is_friend = plot.is_friend || self.is_friend && plot.code == self.code;
            self.code = plot.code;
            self.code_heard_s = plot.time_s;
        }
        self.plot_count += 1;
        self.last_plot_s = self.last_plot_s.max(plot.time_s);
        self.note(Refresh::from(plot));
    }

    fn note(&mut self, refresh: Refresh) {
        match self.refreshes.iter_mut().find(|known| known.radar == refresh.radar) {
            Some(known) if known.time_s <= refresh.time_s => *known = refresh,
            Some(_) => {}
            None => self.refreshes.push(refresh),
        }
    }

    fn is_twin_of(&self, younger: &Live, time_s: f64, models: &[&RadarModel]) -> bool {
        let are_codes_compatible = self.code.is_none() || younger.code.is_none() || self.code == younger.code;
        let is_steady = |track: &Live| track.movement.speed_error_mps() < TWIN_SPEED_ERROR_MPS;
        if !are_codes_compatible || !is_steady(self) || !is_steady(younger) {
            return false;
        }
        if distance_m(self.movement.velocity_mps(), younger.movement.velocity_mps()) > TWIN_SPEED_GAP_MPS {
            return false;
        }
        // a radar that sees both parts them: they are two
        let is_parted = self.refreshes.iter().any(|refresh| {
            let recent_s = time_s - MISSED_TURNS * models[refresh.radar].turn_s;
            refresh.time_s > recent_s && younger.refresh_by(refresh.radar).is_some_and(|other| other.time_s > recent_s)
        });
        !is_parted && self.movement.distance_to_track(&younger.movement, time_s) <= GATE
    }

    fn take_over(&mut self, younger: Live) {
        if younger.code.is_some() && (self.code.is_none() || younger.code_heard_s > self.code_heard_s) {
            (self.code, self.code_heard_s, self.is_friend) = (younger.code, younger.code_heard_s, younger.is_friend);
        }
        self.climb = self.climb.or(younger.climb);
        self.plot_count += younger.plot_count;
        if younger.last_plot_s > self.last_plot_s {
            self.last_plot_s = younger.last_plot_s;
            self.movement = younger.movement;
        }
        younger.refreshes.into_iter().for_each(|refresh| self.note(refresh));
    }

    fn has_velocity(&self) -> bool {
        self.plot_count > 1 && self.movement.speed_error_mps() < VELOCITY_ERROR_MPS
    }

    /// A speed that is not known yet does not carry it anywhere.
    fn position_at(&self, time_s: f64) -> Flat {
        self.movement.position_at(if self.has_velocity() { time_s } else { self.movement.time_s })
    }

    fn shown_at(&self, time_s: f64, models: &[&RadarModel], shown_radars: &[Option<usize>]) -> Track {
        let is_of_last_turn =
            |refresh: &&Refresh| time_s - refresh.time_s <= LAST_TURN_TURNS * models[refresh.radar].turn_s + LAST_TURN_MARGIN_S;
        let current: Vec<&Refresh> = self.refreshes.iter().filter(is_of_last_turn).collect();
        let mut seen_by: Vec<usize> = current.iter().filter_map(|refresh| shown_radars[refresh.radar]).collect();
        seen_by.sort_unstable();

        // the radars that were still refreshing it when the last plot came
        let was_refreshing = |refresh: &&Refresh| self.last_plot_s - refresh.time_s <= MISSED_TURNS * models[refresh.radar].turn_s;
        let turns_s = self.refreshes.iter().filter(was_refreshing).map(|refresh| models[refresh.radar].turn_s);
        let fastest_turn_s = turns_s.fold(f64::INFINITY, f64::min);
        let since_last_plot_s = time_s - self.last_plot_s;
        let is_coasting = current.is_empty() && since_last_plot_s > MISSED_TURNS * fastest_turn_s;

        // once nobody sees it, the symbol stays that of the last plot
        let sources: Vec<&Refresh> =
            if current.is_empty() { self.refreshes.iter().filter(|refresh| refresh.time_s >= self.last_plot_s).collect() } else { current };
        let has_echo = sources.iter().any(|refresh| refresh.has_echo);
        let has_answer = sources.iter().any(|refresh| refresh.has_answer);
        let has_velocity = self.has_velocity();
        Track {
            number: self.number,
            position: self.position_at(time_s),
            velocity_mps: if has_velocity { self.movement.velocity_mps() } else { [0.0, 0.0] },
            has_velocity,
            altitude_ft: self.climb.and_then(|climb| climb.altitude_ft_at(time_s)),
            climb_fpm: self.climb.and_then(|climb| climb.climb_fpm_at(time_s)),
            code: self.code,
            is_friend: self.is_friend,
            source: match (has_echo, has_answer) {
                (true, true) => Source::Both,
                (false, true) => Source::Transponder,
                _ => Source::Echo,
            },
            seen_by,
            coasting_s: is_coasting.then_some(since_last_plot_s),
            history: self.history.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::radar_model;
    use crate::plot::Spread;

    const SPREAD: Spread = Spread { east: 2500.0, both: 0.0, north: 2500.0 };

    fn plot(time_s: f64, radar: usize, position: Flat, code: Option<u16>) -> Plot {
        let range_m = position[0].hypot(position[1]);
        let outwards = position.map(|part| part / range_m);
        Plot { time_s, radar, position, spread: SPREAD, range_m, outwards, height: None, code, is_friend: false, has_echo: true }
    }

    fn numbers_and_codes(tracker: &Tracker) -> Vec<(u32, Option<u16>)> {
        tracker.tracks.iter().map(|track| (track.number, track.code)).collect()
    }

    #[test]
    fn a_pilot_who_changes_code_keeps_the_track() {
        let models = [radar_model("Approach").unwrap()];
        let mut tracker = Tracker::new();
        for turn in 0..10 {
            let time_s = turn as f64 * 4.8;
            let code = if turn < 6 { 1200 } else { 4201 };
            tracker.receive(&[plot(time_s, 0, [200.0 * time_s, 30_000.0], Some(code))], &models);
        }
        assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201))]);
    }

    #[test]
    fn close_aircraft_with_two_codes_do_not_exchange_them() {
        let models = [radar_model("Approach").unwrap()];
        let mut tracker = Tracker::new();
        for turn in 0..10 {
            let time_s = turn as f64 * 4.8;
            // they cross
            let gap_m = 400.0 - 80.0 * turn as f64;
            let east_m = 200.0 * time_s;
            tracker.receive(&[plot(time_s, 0, [east_m, 30_000.0], Some(4201)), plot(time_s, 0, [east_m, 30_000.0 + gap_m], Some(4212))], &models);
        }
        assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201)), (4002, Some(4212))]);
        assert!(tracker.tracks[1].movement.position_at(43.2)[1] < 29_800.0);
    }

    #[test]
    fn two_radars_that_discover_one_aircraft_make_one_track() {
        let models = [radar_model("Approach").unwrap(); 2];
        let mut tracker = Tracker::new();
        tracker.receive(&[plot(1.0, 0, [0.0, 30_000.0], None), plot(1.1, 1, [90.0, 30_000.0], Some(4201))], &models);
        assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201))]);
        assert!(!tracker.tracks[0].has_velocity(), "two plots a tenth of a second apart say nothing of its speed");
    }
}
