//! Makes tracks of plots, without any help from the truth: a plot belongs to the track that says the same code, or to the one that is
//! expected there. Everything it knows came through `Plot`.

use crate::assignment::{Edge, cheapest};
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
/// A code not heard for this long may be used by another track. A valid answer in mode 4 as old says no more that this one is a friend.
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
/// Velocity is shown once known this well, and from then on: in a hard turn it is less sure, but better than a track that stops.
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
    /// What it answered before an emergency code.
    code_before_emergency: Option<u16>,
    /// Turn of the radar that heard it last.
    code_turn_s: f64,
    /// Since then, one echo came where it and another track were: it may follow the other aircraft.
    is_code_doubtful: bool,
    /// A radar that would have heard a transponder saw it without any answer, and none came since.
    is_silent: bool,
    /// Its last valid answer in mode 4, or the last time that it said again the code that came with it.
    friend_heard_s: Option<f64>,
    /// A radar asked it in mode 4, and got no valid answer since the last one.
    has_failed_mode_4: bool,
    is_velocity_known: bool,
    former_numbers: Vec<u32>,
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

/// Unlawful interference, radio failure, emergency.
fn is_emergency(code: Option<u16>) -> bool {
    matches!(code, Some(7500 | 7600 | 7700))
}

/// A track that a plot may refresh.
struct Candidate {
    has_same_code: bool,
    is_coasting: bool,
    radar: usize,
    edge: Edge,
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker { tracks: Vec::new(), next_number: FIRST_NUMBER }
    }

    /// `plots` are in time order, then by radar and position; `models` are the radars of the side.
    pub fn receive(&mut self, plots: &[Plot], models: &[&RadarModel]) {
        let mut pairs = self.pairs(plots, models);
        // in time order
        pairs.sort_unstable();
        let mut is_placed = vec![false; plots.len()];
        for &(plot, track) in &pairs {
            is_placed[plot] = true;
            self.refresh(track, &plots[plot], models);
        }
        for &(plot, track) in &pairs {
            self.doubt_codes(track, &plots[plot], models[plots[plot].radar]);
        }

        let first_new = self.tracks.len();
        for (plot, _) in plots.iter().zip(&is_placed).filter(|(_, is_placed)| !**is_placed) {
            if self.tracks.iter().any(|track| track.is_repeated_by(plot, models[plot.radar])) {
                continue;
            }
            // two radars may discover one aircraft at the same moment
            let same = (first_new..self.tracks.len()).find(|&index| self.tracks[index].may_be_discovery_of(plot, models[plot.radar]));
            match same {
                Some(index) => self.refresh(index, plot, models),
                None => self.start(plot, models[plot.radar]),
            }
        }
    }

    /// Which plot refreshes which track: `(plot, track)`, at most one of each radar for a track.
    fn pairs(&self, plots: &[Plot], models: &[&RadarModel]) -> Vec<(usize, usize)> {
        let mut candidates = Vec::new();
        for (plot_index, plot) in plots.iter().enumerate() {
            for (track_index, track) in self.tracks.iter().enumerate() {
                if let Some((has_same_code, distance)) = track.affinity(plot, plots, models) {
                    let edge = Edge { plot: plot_index, track: track_index, cost: distance };
                    candidates.push(Candidate { has_same_code, is_coasting: track.is_coasting(plot.time_s, models), radar: plot.radar, edge });
                }
            }
        }
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        let is_open = |pairs: &[(usize, usize)], radar: usize, edge: &Edge| {
            !pairs.iter().any(|&(plot, track)| plot == edge.plot || track == edge.track && plots[plot].radar == radar)
        };

        // a code says more than a place
        let mut of_same_code: Vec<&Candidate> = candidates.iter().filter(|candidate| candidate.has_same_code).collect();
        of_same_code.sort_by(|a, b| a.edge.cost.total_cmp(&b.edge.cost).then((a.edge.plot, a.edge.track).cmp(&(b.edge.plot, b.edge.track))));
        for candidate in of_same_code {
            if is_open(&pairs, candidate.radar, &candidate.edge) {
                pairs.push((candidate.edge.plot, candidate.edge.track));
            }
        }

        // the tracks that radars still follow come first: where a lost one may be is so vague that every plot seems near it
        for is_coasting in [false, true] {
            for radar in 0..models.len() {
                let is_wanted = |candidate: &&Candidate| !candidate.has_same_code && candidate.is_coasting == is_coasting && candidate.radar == radar;
                let edges = candidates.iter().filter(is_wanted).map(|candidate| candidate.edge);
                let edges: Vec<Edge> = edges.filter(|edge| is_open(&pairs, radar, edge)).collect();
                pairs.extend(cheapest(&edges, GATE));
            }
        }
        pairs
    }

    /// One echo came back where two tracks are: once they part, nothing tells which of them had the code.
    fn doubt_codes(&mut self, refreshed: usize, plot: &Plot, model: &RadarModel) {
        if plot.code.is_some() || model.transponder_range_nm.is_some() {
            return;
        }
        let has_code = self.tracks[refreshed].code.is_some();
        // one that this radar saw apart in the same turn is not in that echo
        let is_mixed = |track: &Live| (has_code || track.code.is_some()) && !track.was_just_refreshed(plot, model) && track.is_in_cell(plot, model, 0.0);
        let mixed: Vec<usize> = (0..self.tracks.len()).filter(|&index| index != refreshed && is_mixed(&self.tracks[index])).collect();
        if !mixed.is_empty() {
            mixed.into_iter().chain([refreshed]).for_each(|index| self.tracks[index].is_code_doubtful = true);
        }
    }

    fn start(&mut self, plot: &Plot, model: &RadarModel) {
        self.free_code(plot.code, plot.time_s, None);
        self.tracks.push(Live {
            number: self.next_number,
            movement: Movement::new(plot.time_s, plot.position, &plot.spread),
            climb: plot.height.map(|height| Climb::new(plot.time_s, height)),
            code: plot.code,
            code_heard_s: plot.time_s,
            code_before_emergency: None,
            code_turn_s: model.turn_s,
            is_code_doubtful: false,
            is_silent: plot.would_have_answered(model),
            friend_heard_s: plot.is_friend.then_some(plot.time_s),
            has_failed_mode_4: plot.has_failed_mode_4(model),
            is_velocity_known: false,
            former_numbers: Vec::new(),
            last_plot_s: plot.time_s,
            refreshes: vec![Refresh::from(plot)],
            history: Vec::new(),
        });
        self.next_number += 1;
    }

    fn refresh(&mut self, index: usize, plot: &Plot, models: &[&RadarModel]) {
        self.free_code(plot.code, plot.time_s, Some(index));
        self.tracks[index].refresh(plot, models[plot.radar]);
    }

    /// A code just heard is taken from the tracks that have not said it for long.
    fn free_code(&mut self, code: Option<u16>, time_s: f64, keeper: Option<usize>) {
        if code.is_none() {
            return;
        }
        for (index, track) in self.tracks.iter_mut().enumerate() {
            if track.code == code && Some(index) != keeper && time_s - track.code_heard_s > CODE_LIFE_S {
                // the friendly answer came with it: without the code its age is not known any more
                (track.code, track.friend_heard_s, track.is_code_doubtful, track.code_before_emergency) = (None, None, false, None);
            }
        }
    }

    pub fn drop_lost(&mut self, time_s: f64) {
        self.tracks.retain(|track| time_s - track.last_plot_s <= TRACK_LIFE_S);
        for track in &mut self.tracks {
            if track.is_code_doubtful && time_s - track.code_heard_s > CODE_LIFE_S {
                (track.code, track.friend_heard_s, track.is_code_doubtful) = (None, None, false);
                track.code_before_emergency = None;
            }
        }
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
        Refresh { radar: plot.radar, time_s: plot.time_s, has_echo: plot.has_echo, has_answer: plot.code.is_some() || plot.is_friend }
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
    fn affinity(&self, plot: &Plot, plots: &[Plot], models: &[&RadarModel]) -> Option<(bool, f64)> {
        let model = models[plot.radar];
        if self.was_just_refreshed(plot, model) {
            return None;
        }
        let has_same_code = plot.code.is_some() && plot.code == self.code;
        if !has_same_code && plot.code.is_some() && self.code.is_some() {
            // a pilot may change code: then the old one is not heard any more
            let is_still_heard = plot.time_s - self.code_heard_s < 0.9 * model.turn_s.max(self.code_turn_s) || plots.iter().any(|other| other.code == self.code);
            if is_still_heard {
                return None;
            }
        }
        let (distance, distance_m) = self.movement.distance_to(plot.time_s, plot.position, &plot.spread)?;
        let is_near = distance <= GATE || has_same_code && distance_m < SAME_CODE_M;
        (is_near && !self.is_someone_else(plot, models)).then_some((has_same_code, distance))
    }

    /// Rule 1: a name is never given to an echo by its place alone. A silent echo does not go on with the track of a flight whose
    /// transponder it would have shown, nor with one that was lost; and what is known to be silent, once lost, does not come back with a
    /// code.
    fn is_someone_else(&self, plot: &Plot, models: &[&RadarModel]) -> bool {
        match (self.code, plot.code) {
            (Some(_), None) => plot.would_have_answered(models[plot.radar]) || self.is_coasting(plot.time_s, models),
            (None, Some(_)) => self.is_silent && self.is_coasting(plot.time_s, models),
            (None, None) => {
                let is_vague = self.friend_heard_s.is_some() && !plot.is_friend && self.is_coasting(plot.time_s, models);
                is_vague || self.is_other_in_mode_4(plot, models[plot.radar])
            }
            _ => false,
        }
    }

    /// Neither says a code, but one is a friend and the other was asked and is not.
    fn is_other_in_mode_4(&self, plot: &Plot, model: &RadarModel) -> bool {
        let has_no_code = self.code.is_none() && plot.code.is_none();
        has_no_code && if plot.is_friend { self.has_failed_mode_4 } else { self.friend_heard_s.is_some() && plot.has_failed_mode_4(model) }
    }

    /// A second plot of the same turn of the same radar, inside its resolution: the same aircraft again, not a new one.
    fn is_repeated_by(&self, plot: &Plot, model: &RadarModel) -> bool {
        self.was_just_refreshed(plot, model) && (plot.code.is_none() || plot.code == self.code) && self.is_in_cell(plot, model, CELL_ERRORS)
    }

    /// Whether that radar could not tell the plot from an aircraft where the track is expected. `error_count` leaves room for errors, in
    /// standard deviations.
    fn is_in_cell(&self, plot: &Plot, model: &RadarModel, error_count: f64) -> bool {
        let expected = self.movement.position_at(plot.time_s);
        let offset = [plot.position[0] - expected[0], plot.position[1] - expected[1]];
        let along_m = offset[0] * plot.outwards[0] + offset[1] * plot.outwards[1];
        let across_m = offset[0] * plot.outwards[1] - offset[1] * plot.outwards[0];
        let width_m = plot.range_m * (model.resolution_deg + error_count * model.error_bearing_deg).to_radians();
        along_m.abs() < model.resolution_m + error_count * model.error_range_m && across_m.abs() < width_m
    }

    fn may_be_discovery_of(&self, plot: &Plot, model: &RadarModel) -> bool {
        self.refresh_by(plot.radar).is_none()
            && !self.is_other_in_mode_4(plot, model)
            && (plot.code.is_none() || self.code.is_none() || plot.code == self.code)
            && self.movement.distance_to(plot.time_s, plot.position, &plot.spread).is_some_and(|(distance, _)| distance <= GATE)
    }

    fn refresh(&mut self, plot: &Plot, model: &RadarModel) {
        self.movement.update(plot.time_s, plot.position, &plot.spread);
        if let Some(height) = plot.height {
            match &mut self.climb {
                Some(climb) => climb.update(plot.time_s, height),
                None => self.climb = Some(Climb::new(plot.time_s, height)),
            }
        }
        if plot.code.is_some() {
            if !is_emergency(plot.code) {
                self.code_before_emergency = None;
            } else if !is_emergency(self.code) {
                // a code that may be another aircraft's, or not heard for long, is not remembered (rule 1)
                let is_sure = !self.is_code_doubtful && plot.time_s - self.code_heard_s <= CODE_LIFE_S;
                self.code_before_emergency = self.code.filter(|_| is_sure);
            }
            // not every radar asks mode 4
            self.friend_heard_s = self.friend_heard_s.filter(|_| plot.code == self.code).map(|_| plot.time_s);
            self.code = plot.code;
            self.code_heard_s = plot.time_s;
            self.code_turn_s = model.turn_s;
            self.is_code_doubtful = false;
            self.is_silent = false;
        } else if plot.would_have_answered(model) {
            self.is_silent = true;
        }
        if plot.is_friend {
            (self.friend_heard_s, self.has_failed_mode_4) = (Some(plot.time_s), false);
        } else if plot.has_failed_mode_4(model) {
            self.has_failed_mode_4 = true;
        }
        // two plots of nearly the same moment leave the error of the speed as it was
        self.is_velocity_known |= self.movement.speed_error_mps() < VELOCITY_ERROR_MPS;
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
        let is_silent_beside = |silent: &Live, coded: &Live| silent.code.is_none() && silent.is_silent && coded.code.is_some();
        if is_silent_beside(self, younger) || is_silent_beside(younger, self) {
            return false;
        }
        let is_foreign_beside = |foreign: &Live, friend: &Live| foreign.has_failed_mode_4 && friend.friend_heard_s.is_some();
        if self.code.is_none() && younger.code.is_none() && (is_foreign_beside(self, younger) || is_foreign_beside(younger, self)) {
            return false;
        }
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
            (self.code, self.code_heard_s, self.friend_heard_s) = (younger.code, younger.code_heard_s, younger.friend_heard_s);
            self.code_before_emergency = younger.code_before_emergency.or(self.code_before_emergency).filter(|_| is_emergency(self.code));
            (self.code_turn_s, self.is_code_doubtful, self.is_silent) = (younger.code_turn_s, younger.is_code_doubtful, false);
        }
        if self.code.is_none() {
            self.friend_heard_s = self.friend_heard_s.into_iter().chain(younger.friend_heard_s).reduce(f64::max);
        }
        self.has_failed_mode_4 = self.friend_heard_s.is_none() && (self.has_failed_mode_4 || younger.has_failed_mode_4);
        self.is_silent |= self.code.is_none() && younger.is_silent;
        self.is_velocity_known |= younger.is_velocity_known;
        self.former_numbers.push(younger.number);
        self.former_numbers.extend(younger.former_numbers);
        self.climb = self.climb.or(younger.climb);
        if younger.last_plot_s > self.last_plot_s {
            self.last_plot_s = younger.last_plot_s;
            self.movement = younger.movement;
        }
        younger.refreshes.into_iter().for_each(|refresh| self.note(refresh));
    }

    /// A speed that is not known yet does not carry it anywhere.
    fn position_at(&self, time_s: f64) -> Flat {
        self.movement.position_at(if self.is_velocity_known { time_s } else { self.movement.time_s })
    }

    /// The radars that refreshed it in their last turn.
    fn current(&self, time_s: f64, models: &[&RadarModel]) -> impl Iterator<Item = &Refresh> {
        let is_of_last_turn =
            move |refresh: &&Refresh| time_s - refresh.time_s <= LAST_TURN_TURNS * models[refresh.radar].turn_s + LAST_TURN_MARGIN_S;
        self.refreshes.iter().filter(is_of_last_turn)
    }

    /// No radar refreshes it any more.
    fn is_coasting(&self, time_s: f64, models: &[&RadarModel]) -> bool {
        // the radars that were still refreshing it when the last plot came
        let was_refreshing = |refresh: &&Refresh| self.last_plot_s - refresh.time_s <= MISSED_TURNS * models[refresh.radar].turn_s;
        let turns_s = self.refreshes.iter().filter(was_refreshing).map(|refresh| models[refresh.radar].turn_s);
        let fastest_turn_s = turns_s.fold(f64::INFINITY, f64::min);
        time_s - self.last_plot_s > MISSED_TURNS * fastest_turn_s && self.current(time_s, models).next().is_none()
    }

    fn shown_at(&self, time_s: f64, models: &[&RadarModel], shown_radars: &[Option<usize>]) -> Track {
        let current: Vec<&Refresh> = self.current(time_s, models).collect();
        let mut seen_by: Vec<usize> = current.iter().filter_map(|refresh| shown_radars[refresh.radar]).collect();
        seen_by.sort_unstable();

        // once nobody sees it, the symbol stays that of the last plot
        let sources: Vec<&Refresh> =
            if current.is_empty() { self.refreshes.iter().filter(|refresh| refresh.time_s >= self.last_plot_s).collect() } else { current };
        let has_echo = sources.iter().any(|refresh| refresh.has_echo);
        let has_answer = sources.iter().any(|refresh| refresh.has_answer);
        let has_velocity = self.is_velocity_known;
        let code_age_s = if self.code.is_some() { (time_s - self.code_heard_s).max(0.0) } else { 0.0 };
        Track {
            number: self.number,
            former_numbers: self.former_numbers.clone(),
            position: self.position_at(time_s),
            plotted_position: Some(self.movement.position_at(self.movement.time_s)),
            velocity_mps: if has_velocity { self.movement.velocity_mps() } else { [0.0, 0.0] },
            has_velocity,
            altitude_ft: self.climb.and_then(|climb| climb.altitude_ft_at(time_s)),
            climb_fpm: self.climb.and_then(|climb| climb.climb_fpm_at(time_s)),
            code: self.code,
            code_age_s,
            code_before_emergency: self.code_before_emergency,
            is_friend: self.friend_heard_s.is_some_and(|heard_s| time_s - heard_s <= CODE_LIFE_S),
            source: match (has_echo, has_answer) {
                (true, true) => Source::Both,
                (false, true) => Source::Transponder,
                _ => Source::Echo,
            },
            seen_by,
            coasting_s: self.is_coasting(time_s, models).then_some(time_s - self.last_plot_s),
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
    fn an_emergency_code_does_not_erase_the_one_before() {
        let models = [radar_model("Approach").unwrap()];
        let mut tracker = Tracker::new();
        let mut before = Vec::new();
        for (turn, code) in [4201, 4201, 7700, 7700, 4212].into_iter().enumerate() {
            let time_s = turn as f64 * 4.8;
            tracker.receive(&[plot(time_s, 0, [200.0 * time_s, 30_000.0], Some(code))], &models);
            before.push(tracker.tracks[0].code_before_emergency);
        }
        assert_eq!(before, [None, None, Some(4201), Some(4201), None]);
        assert_eq!(tracker.tracks.len(), 1);
    }

    /// Rule 1: its answer in mode 4 is old, and stays old when another aircraft says its code.
    #[test]
    fn a_friend_who_loses_its_code_to_another_is_no_friend_again() {
        let models = [radar_model("Approach").unwrap(), radar_model("55G6 EWR").unwrap()];
        let mut tracker = Tracker::new();
        let answer = |time_s: f64, position: Flat| Plot { is_friend: true, ..plot(time_s, 0, position, Some(4201)) };
        for turn in 0..4 {
            let time_s = turn as f64 * 4.8;
            tracker.receive(&[answer(time_s, [200.0 * time_s, 30_000.0])], &models);
        }
        // then only a radar that asks nothing sees it
        for turn in 2..8 {
            let time_s = turn as f64 * 10.0;
            tracker.receive(&[plot(time_s, 1, [200.0 * time_s, 30_000.0], None)], &models);
        }
        tracker.receive(&[answer(72.0, [-60_000.0, -20_000.0])], &models);
        assert_eq!(numbers_and_codes(&tracker), [(4001, None), (4002, Some(4201))]);
        assert_eq!(friends(&tracker, 72.0), [(4001, false), (4002, true)]);
    }

    fn friends(tracker: &Tracker, time_s: f64) -> Vec<(u32, bool)> {
        let models = [radar_model("Approach").unwrap(); 2];
        tracker.tracks_at(time_s, &models, &[None; 2]).iter().map(|track| (track.number, track.is_friend)).collect()
    }

    /// DCS gives no code: mode 4 is then all that tells a friend, and it must not go to who flies beside.
    #[test]
    fn a_friend_without_a_code_does_not_give_its_answer_to_a_foe_that_crosses_it() {
        let place = |time_s: f64, side: f64| [200.0 * time_s, 30_000.0 + side * (1500.0 - 60.0 * time_s)];
        let friend = |time_s: f64| Plot { is_friend: true, ..plot(time_s, 0, place(time_s, 1.0), None) };
        let tracker = one_for_each_turn(12, |time_s| vec![friend(time_s), plot(time_s, 0, place(time_s, -1.0), None)]);
        assert_eq!(friends(&tracker, 52.8), [(4001, true), (4002, false)]);
        assert!(tracker.tracks[0].movement.velocity_mps()[1] < 0.0 && tracker.tracks[1].movement.velocity_mps()[1] > 0.0);
    }

    #[test]
    fn a_foe_where_a_friend_was_lost_is_somebody_else() {
        let flight = |time_s: f64| [150.0 * time_s, 30_000.0];
        let tracker = one_for_each_turn(12, |time_s| {
            let is_friend = time_s < 28.0;
            vec![Plot { is_friend, ..plot(time_s, 0, flight(time_s), None) }]
        });
        assert_eq!(friends(&tracker, 52.8), [(4001, true), (4002, false)]);
        assert_eq!(friends(&tracker, 60.0)[0], (4001, false), "an answer lives half a minute");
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

    fn one_for_each_turn(count: usize, plots_at: impl Fn(f64) -> Vec<Plot>) -> Tracker {
        let models = [radar_model("Approach").unwrap(); 2];
        let mut tracker = Tracker::new();
        for turn in 0..count {
            let time_s = turn as f64 * 4.8;
            tracker.receive(&plots_at(time_s), &models);
            tracker.drop_lost(time_s);
        }
        tracker
    }

    /// At 230 m/s, each is after one turn about where the one before was.
    #[test]
    fn aircraft_in_trail_keep_their_tracks() {
        for spacing_m in [600.0, 1100.0, 1800.0, 2500.0] {
            let place = |time_s: f64, rank: f64| [0.0, 40_000.0 + 230.0 * time_s - rank * spacing_m];
            let tracker = one_for_each_turn(6, |time_s| (0..4).map(|rank| plot(time_s, 0, place(time_s, rank as f64), None)).collect());
            assert_eq!(tracker.tracks.len(), 4, "{spacing_m} m apart");
            for (rank, track) in tracker.tracks.iter().enumerate() {
                assert!(distance_m(track.position_at(24.0), place(24.0, rank as f64)) < 50.0, "{spacing_m} m apart, number {rank}");
                assert!((track.movement.velocity_mps()[1] - 230.0).abs() < 10.0, "{:?}", track.movement.velocity_mps());
            }
        }
    }

    #[test]
    fn a_silent_echo_never_takes_the_name_of_a_lost_flight() {
        // the flight is gone after ten turns; an echo comes 1 km from where it would be, four turns later
        let flight = |time_s: f64| [150.0 * time_s, 30_000.0];
        let tracker = one_for_each_turn(18, |time_s| match (time_s / 4.8).round() as u32 {
            0..10 => vec![plot(time_s, 0, flight(time_s), Some(4201))],
            10..14 => Vec::new(),
            _ => vec![plot(time_s, 0, [flight(time_s)[0], 31_000.0], None)],
        });
        assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201)), (4002, None)]);
        assert!(tracker.tracks[0].is_coasting(17.0 * 4.8, &[radar_model("Approach").unwrap()]));
    }

    #[test]
    fn a_name_is_lost_when_its_echo_was_mixed_with_another() {
        // the early warning radar has no transponder's antenna, and does not part them; the approach radar has lost them
        let models = [radar_model("55G6 EWR").unwrap(), radar_model("Approach").unwrap()];
        let mut tracker = Tracker::new();
        for turn in 0..12 {
            let time_s = turn as f64 * 10.0;
            let flight = [100.0 * time_s, 60_000.0];
            let other = [flight[0], 60_000.0 + (6.0 - turn as f64).abs() * 400.0];
            if turn < 5 {
                tracker.receive(&[plot(time_s, 1, flight, Some(4201)), plot(time_s, 1, other, None)], &models);
            }
            let echoes = if turn == 6 { vec![plot(time_s + 0.4, 0, flight, None)] } else { vec![plot(time_s + 0.4, 0, flight, None), plot(time_s + 0.4, 0, other, None)] };
            tracker.receive(&echoes, &models);
            tracker.drop_lost(time_s + 0.8);
        }
        assert_eq!(numbers_and_codes(&tracker), [(4001, None), (4002, None)]);
    }

    #[test]
    fn a_hard_turn_does_not_stop_a_track() {
        // 3 g at 170 m/s: half a turn in 19 s
        let turn_rate = 9.81 * 8f64.sqrt() / 170.0;
        let place = |time_s: f64| {
            let angle = (time_s - 48.0).max(0.0) * turn_rate;
            let radius_m = 170.0 / turn_rate;
            [170.0 * time_s.min(48.0) + radius_m * angle.sin(), 20_000.0 + radius_m * (1.0 - angle.cos())]
        };
        for code in [None, Some(4256)] {
            for count in 3..15 {
                let tracker = one_for_each_turn(count, |time_s| vec![plot(time_s, 0, place(time_s), code)]);
                assert_eq!(tracker.tracks.len(), 1, "{count} turns, {code:?}");
                assert!(tracker.tracks[0].is_velocity_known);
            }
        }
    }

    #[test]
    fn two_radars_that_discover_one_aircraft_make_one_track() {
        let models = [radar_model("Approach").unwrap(); 2];
        let mut tracker = Tracker::new();
        tracker.receive(&[plot(1.0, 0, [0.0, 30_000.0], None), plot(1.1, 1, [90.0, 30_000.0], Some(4201))], &models);
        assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201))]);
        assert!(!tracker.tracks[0].is_velocity_known, "two plots a tenth of a second apart say nothing of its speed");
    }
}
