//! Makes tracks of plots, without any help from the truth: a plot belongs to the track that says the same code, or to the one that is
//! expected there. Everything it knows came through `Plot`.
//!
//! An echo is first a seed, that nobody is told of: only once what the radar makes out of nothing around there no longer explains it does
//! it become a track, with a number. A valid answer of a transponder is one at once: nothing else answers.

use crate::assignment::{Edge, cheapest};
use crate::filter::{Climb, Fit, GATE, Movement};
use crate::model::RadarModel;
use crate::plot::{Plot, Reply};
use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, distance_m};
use picture::{Flat, HISTORY_LENGTH, Source, Track};

const FIRST_NUMBER: u32 = 4001;
/// Two aircraft with one code are rarely so close: within this, the code decides.
const SAME_CODE_M: f64 = 3.0 * METRES_PER_NM;
/// A code not heard for this long may be used by another track. A valid answer in mode 4 as old says no more that this one is a friend.
const CODE_LIFE_S: f64 = 30.0;
/// A track is lost once nobody saw it for this long.
const TRACK_LIFE_S: f64 = 60.0;
/// Turns of the fastest radar of a track without a plot, after which it coasts: two, and a little for the movement of the aircraft.
const MISSED_TURNS: f64 = 2.2;
/// Same, for an echo so weak that it is often missed: as many turns as leave this chance of having been missed at each, up to a limit.
const CHANCE_OF_MISSING_ALL: f64 = 0.02;
const MOST_MISSED_TURNS: f64 = 4.2;
/// Weight of the last turn in the share of turns at which a track is seen.
const LAST_TURN_WEIGHT: f32 = 0.2;
/// The beam comes back a little later on an aircraft that flees before it, and plots wait for their cell to be complete.
const LAST_TURN_TURNS: f64 = 1.1;
const LAST_TURN_MARGIN_S: f64 = 0.8;
/// Errors, in standard deviations, that may carry a plot out of the resolution cell of its aircraft.
const CELL_ERRORS: f64 = 3.0;
/// Velocity is shown once known this well, and from then on: in a hard turn it is less sure, but better than a track that stops.
const VELOCITY_ERROR_MPS: f64 = 25.0;
const ROUGH_VELOCITY_ERROR_MPS: f64 = 100.0;
/// Two tracks are one aircraft only if both speeds are known this well and agree.
const TWIN_SPEED_ERROR_MPS: f64 = 20.0;
const TWIN_SPEED_GAP_MPS: f64 = 40.0;
const TWIN_DISTANCE_M: f64 = 3000.0;
/// A radar that saw both in one turn says that they are two for so many turns, and so many plots before the last are remembered for it.
const PARTED_TURNS: f64 = 4.2;
const FORMER_PLOTS: usize = 3;

/// An aircraft hides its own antenna for a moment: a flight goes on with this many echoes that should have come with an answer and did not.
/// The next one is somebody else.
const SILENCES_ALLOWED: f32 = 2.0;
/// In a steep turn, with its belly to one side, it hides it for longer: a silence then counts for this.
const SILENCE_IN_A_TURN: f32 = 0.25;
/// A bank of 14 degrees, told by a filter that sees turns late, and smaller than they are: the aircraft banks more.
const STEEP_TURN_G: f64 = 0.25;
/// Whatever the turn, no flight goes on longer than this with echoes alone from radars that ask.
const LONGEST_SILENCE_S: f64 = 40.0;
/// Twice the logarithm of the odds that a flight that answers keeps silent, once in twenty turns.
const COST_OF_SILENCE: f64 = 6.0;

/// Aircraft that a radar discovers in a turn, for each square metre: ten or so within its reach.
const NEW_PER_M2: f64 = 2.3e-11;
/// No radar is free of false plots, even one that says so.
const LEAST_FALSE_PER_M2: f64 = 1e-13;
/// A seed is a track once its score, the logarithm of the odds that it is an aircraft, reaches this: some hundreds of new aircraft are
/// expected in an hour by the density above, and less than one false track is wanted.
const SURE_SCORE: f64 = 9.5;
/// A track keeps a score too, no higher than this. A plot that would bring it under zero, all the turns missed before it counted, is not
/// believed: where the ground sends back false plots, a lost track would live on them.
const MOST_FAITH: f64 = 12.0;
/// A plot whose own part of the score is over this is not false, and belongs to the nearest track however it flies.
const SURE_GAIN: f64 = 6.0;
/// Of an aircraft that is still there to be seen at each turn, whatever the track knows of its own.
const FAITHFUL_CHANCE: f64 = 0.7;
/// Of one that no radar sees any more, or that should be too slow along the beam for that one, to be seen just now.
const CHANCE_OF_COMING_BACK: f64 = 0.1;
/// A seed is dropped once its score fell this far below what it began with, or after that many turns without a plot.
const HOPELESS_LOSS: f64 = 4.7;
const MOST_MISSED_BY_A_SEED: f64 = 3.3;
/// How far a radar may trust that it sees again what it saw once.
const SEED_CHANCES: [f64; 2] = [0.3, 0.9];
/// Until then, a seed of one plot is still about where it was.
const SEED_WITHOUT_SPEED_S: f64 = 2.0;
/// Seeds kept for each radar, the best ones: far more than a clear sky needs.
const MOST_SEEDS_OF_A_RADAR: usize = 200;

/// Aircraft nearer to one another than this fly together, and are looked at together.
const FORMATION_M: f64 = 5000.0;
/// So near to a silent track, an echo may be its own, badly placed: it takes that many plots to be somebody else.
const CROWD_M: f64 = 5000.0;
const PLOTS_IN_A_CROWD: u32 = 4;
/// A silent track whose plots are on average that many squared standard deviations from where it was expected goes from one aircraft to
/// another, if there are some so near. The last plot has this weight, and one plot counts for no more than this.
const MIXED_M: f64 = 15_000.0;
const MOST_STRAIN: f32 = 8.0;
const LAST_STRAIN_WEIGHT: f32 = 0.3;
const MOST_STRAIN_OF_A_PLOT: f64 = 30.0;
/// The speed of an aircraft is known after three plots or so: past this, the plots are those of several.
const MOST_PLOTS_WITHOUT_SPEED: u8 = 6;
/// Squared standard deviations from which a plot is so far aside that it may not be of that aircraft. A hard turn is not likelier than these
/// odds, twice their logarithm, even where nothing else would explain the plot. Beyond the next, no doubt is left, nor after so many plots.
const FAR_ASIDE: f64 = 6.0;
const MOST_ODDS_OF_A_TURN: f64 = 3.0;
const SURE_ODDS: f64 = 12.0;
const MOST_PLOTS_IN_DOUBT: u32 = 4;
/// Twice the logarithm of the odds that an aircraft is seen at a turn.
const COST_OF_A_MISS: f64 = 3.0;
const MOST_WAIT_S: f64 = 0.2;
/// Difference of cost under which another plot, or another seed, might as well have been the right one.
const DISPUTE_COST: f64 = 12.0;
/// With so many plots, no other way to put them together is left.
const PLOTS_IN_DISPUTE: u32 = 4;

/// Last plot that one radar gave to a track.
#[derive(Clone, Copy, Debug)]
struct Refresh {
    time_s: f64,
    radar: u32,
    has_echo: bool,
    has_answer: bool,
    /// Moments of the plots before that one, the newest first.
    former_s: [f64; FORMER_PLOTS],
}

#[derive(Clone, Debug)]
struct Live {
    /// 0 for a seed.
    number: u32,
    movement: Movement,
    /// Where it went if it is not where its last plots say.
    otherwise: Option<Box<Otherwise>>,
    climb: Option<Climb>,
    code: Option<u16>,
    code_heard_s: f64,
    /// What it answered before an emergency code.
    code_before_emergency: Option<u16>,
    /// Turn of the radar that heard it last.
    code_turn_s: f64,
    /// Since then, one echo came where it and another track were: it may follow the other aircraft.
    is_code_doubtful: bool,
    /// Echoes without a code since the last one that came with it, from radars that would have heard it, each counted for what it proves.
    silences: f32,
    /// The last of them.
    silent_s: f64,
    /// Its last valid answer in mode 4, or the last time that it said again the code that came with it.
    friend_heard_s: Option<f64>,
    /// Same as `silences`, for the question in mode 4.
    mode_4_silences: f32,
    is_velocity_known: bool,
    /// How much its last plot bent its way.
    load_g: f32,
    /// Share of the turns at which it is seen, of late.
    chance: f32,
    /// See `MOST_FAITH`.
    faith: f32,
    /// Its last plot was an echo without a code, from beside a silent track: it may be of that one.
    is_beside_silent: bool,
    /// See `MOST_STRAIN`.
    strain: f32,
    /// Those it had since its speed is not known.
    plots_without_speed: u8,
    former_numbers: Vec<u32>,
    first_plot_s: f64,
    last_plot_s: f64,
    /// One for each radar that ever saw it.
    refreshes: Vec<Refresh>,
    /// The newest first; to some centimetres.
    history: [[f32; 2]; HISTORY_LENGTH],
    history_length: u8,
}

/// A track that goes well and whose plot comes from far aside has turned hard, or the plot is not its own. The next ones tell: until then
/// both are followed, and the likelier is shown.
#[derive(Clone, Debug)]
struct Otherwise {
    movement: Movement,
    strain: f32,
    /// Twice the logarithm of the odds of it against the other: under zero, or it would be the one shown.
    odds: f64,
    plot_count: u32,
}

/// What may become a track.
#[derive(Clone, Debug)]
struct Seed {
    live: Live,
    /// Logarithm of the odds that it is an aircraft.
    score: f64,
    first_score: f64,
    plot_count: u32,
    /// Its last plot might as well have been that of a neighbour, or its neighbour's its own: its speed is not to be believed yet.
    is_disputed: bool,
    /// Until then, nothing but a plot changes what it is worth: it need not be looked at to be dropped.
    settled_until_s: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct Tracker {
    /// In the order of their numbers.
    tracks: Vec<Live>,
    /// In the order they were found.
    seeds: Vec<Seed>,
    /// Plots that wait for those of their neighbours, which the beam has not all passed yet.
    held: Vec<Plot>,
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
    belief: Belief,
}

/// What a plot is worth to a track.
#[derive(Clone, Copy)]
struct Belief {
    /// Score of the track once it has it.
    faith: f32,
    /// Nothing else explains the plot, wherever it is.
    is_sure: bool,
}

/// Where a plot is, whatever the height of the aircraft: quick to compare with where tracks may be.
struct Whereabouts {
    middle: Flat,
    radius_m: f64,
}

impl Whereabouts {
    fn of(plot: &Plot) -> Whereabouts {
        const HIGHEST_M: f64 = 25_000.0;
        let (low, _) = plot.place_at(0.0);
        let (high, _) = plot.place_at(HIGHEST_M);
        let error_m = GATE.sqrt() * (plot.error_along_m + plot.error_across_m);
        Whereabouts { middle: [0, 1].map(|axis| (low[axis] + high[axis]) / 2.0), radius_m: distance_m(low, high) / 2.0 + error_m }
    }
}

/// How long the beam takes from an aircraft to one that flies with it.
fn neighbours_s(plot: &Plot, models: &[&RadarModel]) -> f64 {
    let angle = (FORMATION_M / plot.slant_range_m.max(1.0)).min(1.0);
    (angle / std::f64::consts::TAU * models[plot.radar].turn_s).min(MOST_WAIT_S)
}

fn are_neighbours(one: &Plot, later: &Plot, near_s: f64) -> bool {
    one.radar == later.radar && later.time_s - one.time_s < near_s && (one.slant_range_m - later.slant_range_m).abs() < FORMATION_M
}

/// Whether the radar that made a plot could tell two places apart, about where that plot is.
fn is_same_cell(one: Flat, other: Flat, plot: &Plot, model: &RadarModel, error_count: f64) -> bool {
    let offset = [one[0] - other[0], one[1] - other[1]];
    let along_m = offset[0] * plot.outwards[0] + offset[1] * plot.outwards[1];
    let across_m = offset[0] * plot.outwards[1] - offset[1] * plot.outwards[0];
    let width_m = plot.slant_range_m * model.resolution_deg.to_radians() + error_count * plot.error_across_m;
    along_m.abs() < model.resolution_m + error_count * plot.error_along_m && across_m.abs() < width_m
}

/// Around the last plot of a track: quick to compare with where a plot is.
struct Reach {
    middle: Flat,
    radius_m: f64,
}

impl Reach {
    fn touches(&self, plot: &Whereabouts, margin_m: f64) -> bool {
        distance_squared(self.middle, plot.middle) <= (self.radius_m + plot.radius_m + margin_m).powi(2)
    }
}

fn distance_squared(one: Flat, other: Flat) -> f64 {
    (one[0] - other[0]).powi(2) + (one[1] - other[1]).powi(2)
}

/// More than the size of its resolution cell there, errors included: to look no farther.
fn cell_m(plot: &Plot, model: &RadarModel) -> f64 {
    model.resolution_m + plot.slant_range_m * model.resolution_deg.to_radians() + CELL_ERRORS * (plot.error_along_m + plot.error_across_m)
}

/// Minus twice the logarithm of the density of what is not a known track: false plots, and aircraft just discovered.
fn alone_cost(plot: &Plot) -> f64 {
    -2.0 * (f64::from(plot.false_per_m2) + NEW_PER_M2).ln()
}

fn log_of_false(plot: &Plot) -> f64 {
    (f64::from(plot.false_per_m2) + LEAST_FALSE_PER_M2).ln()
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker { tracks: Vec::new(), seeds: Vec::new(), held: Vec::new(), next_number: FIRST_NUMBER }
    }

    /// Takes what came until that moment, in order of time, then by radar and position. Aircraft in formation must be looked at together:
    /// those whose neighbours may still come wait for the next time.
    pub fn receive_until(&mut self, time_s: f64, plots: &[Plot], models: &[&RadarModel]) {
        let former = std::mem::take(&mut self.held);
        let mut waits = vec![false; plots.len()];
        // the last ones first: whoever is near one that waits waits too
        for index in (0..plots.len()).rev() {
            let near_s = neighbours_s(&plots[index], models);
            let is_near_one_that_waits = |later: usize| waits[later] && are_neighbours(&plots[index], &plots[later], near_s);
            waits[index] = time_s - plots[index].time_s < near_s || (index + 1..plots.len()).any(is_near_one_that_waits);
        }
        let which = |has_to_wait: bool| plots.iter().zip(&waits).filter(move |(_, waits)| **waits == has_to_wait).map(|(plot, _)| plot.clone());
        self.held = which(true).collect();
        let now: Vec<Plot> = former.into_iter().chain(which(false)).collect();
        self.receive(&now, models);
    }

    /// `plots` are in time order, then by radar and position; `models` are the radars of the side.
    pub fn receive(&mut self, plots: &[Plot], models: &[&RadarModel]) {
        if plots.is_empty() {
            return;
        }
        let last_s = plots[plots.len() - 1].time_s;
        let reaches: Vec<Reach> = self.tracks.iter().map(|track| track.reach_at(last_s)).collect();
        let (mut pairs, ambiguous) = self.pairs(plots, &reaches, models);
        // in time order
        pairs.sort_unstable_by_key(|&(plot, track, _)| (plot, track));
        for (plot, track) in ambiguous {
            self.tracks[track].count_silence(&plots[plot], models[plots[plot].radar]);
        }
        let mut is_placed = vec![false; plots.len()];
        let mut back = Vec::new();
        for &(plot, track, Belief { faith, is_sure }) in &pairs {
            let lost_s = self.tracks[track].last_plot_s;
            is_placed[plot] = self.refresh(track, &plots[plot], models, is_sure);
            if !is_placed[plot] {
                continue;
            }
            self.tracks[track].faith = faith;
            if plots[plot].code().is_some() && plots[plot].time_s - lost_s > models[plots[plot].radar].turn_s {
                back.push((plot, self.tracks[track].number, lost_s));
            }
        }
        for &(plot, track, _) in pairs.iter().filter(|(plot, ..)| is_placed[*plot]) {
            self.doubt_codes(track, &plots[plot], &reaches, models[plots[plot].radar]);
        }
        back.into_iter().for_each(|(plot, number, lost_s)| self.take_back(number, lost_s, &plots[plot], models[plots[plot].radar]));
        self.feed_seeds(plots, &mut is_placed, models);

        let (first_new, first_new_seed) = (self.tracks.len(), self.seeds.len());
        for (plot, _) in plots.iter().zip(&is_placed).filter(|(_, is_placed)| !**is_placed) {
            let model = models[plot.radar];
            if self.tracks.iter().chain(self.seeds.iter().map(|seed| &seed.live)).any(|live| live.is_repeated_by(plot, model)) {
                continue;
            }
            // two radars may discover one aircraft at the same moment
            let same = (first_new..self.tracks.len()).find(|&index| self.tracks[index].may_be_discovery_of(plot, model).is_some());
            let same_seed = || (first_new_seed..self.seeds.len()).find_map(|index| Some((index, self.seeds[index].live.may_be_discovery_of(plot, model)?)));
            if let Some(index) = same {
                self.refresh(index, plot, models, false);
            } else if let Some((index, fit)) = same_seed() {
                self.seeds[index].grow(plot, &fit, model);
            } else {
                self.start(plot, model);
            }
        }
        self.promote_seeds(plots[plots.len() - 1].time_s, models);
    }

    /// Which plot refreshes which track, and what the track is then worth: at most one of each radar for a track. Then the silent echoes that
    /// may be of a flight or of who flies beside it, and go to neither for that.
    fn pairs(&self, plots: &[Plot], reaches: &[Reach], models: &[&RadarModel]) -> (Vec<(usize, usize, Belief)>, Vec<(usize, usize)>) {
        let (mut candidates, mut ambiguous) = (Vec::new(), Vec::new());
        for (plot_index, plot) in plots.iter().enumerate() {
            let whereabouts = Whereabouts::of(plot);
            for (track_index, (track, reach)) in self.tracks.iter().zip(reaches).enumerate() {
                if !reach.touches(&whereabouts, 0.0) && (plot.code().is_none() || plot.code() != track.code) {
                    continue;
                }
                let Some((has_same_code, fit)) = track.affinity(plot, plots, models) else { continue };
                let is_unanswered = track.is_unanswered_by(plot, models[plot.radar]);
                if is_unanswered && self.is_beside_a_silent_one(track_index, plot, models[plot.radar]) {
                    ambiguous.push((plot_index, track_index));
                    continue;
                }
                let belief = track.belief_in(plot, &fit, models[plot.radar]);
                if belief.faith < 0.0 {
                    continue;
                }
                let is_coasting = track.is_coasting(plot.time_s, models);
                // of two tracks, the one that is missed more often is the less likely to be this plot
                let seen = if is_coasting { 0.0 } else { track.part_seen_by(plot, models[plot.radar]) };
                let chance = CHANCE_OF_COMING_BACK + seen * (f64::from(track.chance).clamp(0.3, 0.95) - CHANCE_OF_COMING_BACK);
                let cost = fit.cost - 2.0 * (chance / (1.0 - chance)).ln() - alone_cost(plot) + if is_unanswered { COST_OF_SILENCE } else { 0.0 };
                let edge = Edge { plot: plot_index, track: track_index, cost };
                candidates.push(Candidate { has_same_code, is_coasting, radar: plot.radar, edge, belief });
            }
        }
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        if candidates.is_empty() {
            return (Vec::new(), ambiguous);
        }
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
                pairs.extend(cheapest(&edges));
            }
        }
        let is_of = |candidate: &&Candidate, pair: &(usize, usize)| (candidate.edge.plot, candidate.edge.track) == *pair;
        let belief_of = |pair: &(usize, usize)| candidates.iter().find(|candidate| is_of(candidate, pair)).map(|candidate| candidate.belief);
        (pairs.into_iter().filter_map(|pair| Some((pair.0, pair.1, belief_of(&pair)?))).collect(), ambiguous)
    }

    /// Whether another track, known to be silent, stands where that echo came from, or where this flight is expected. An echo of the flight
    /// whose answer is missing cannot be told from one of the other: it takes none at all until they part.
    fn is_beside_a_silent_one(&self, index: usize, plot: &Plot, model: &RadarModel) -> bool {
        let is_silent = |track: &Live| track.code.is_none() && track.friend_heard_s.is_none() && (track.silences > 0.0 || track.mode_4_silences > 0.0);
        let expected = self.tracks[index].movement.position_at(plot.time_s);
        let (whereabouts, cell_m) = (Whereabouts::of(plot), cell_m(plot, model));
        let is_near = |track: &Live| {
            track.may_be_within(plot.time_s, whereabouts.middle, whereabouts.radius_m + cell_m) || track.may_be_within(plot.time_s, expected, cell_m)
        };
        self.tracks.iter().enumerate().filter(|(other, track)| *other != index && is_silent(track) && is_near(track)).any(|(_, track)| {
            let of_silent = track.movement.position_at(plot.time_s);
            is_same_cell(track.movement.place_of(plot), of_silent, plot, model, CELL_ERRORS) || is_same_cell(expected, of_silent, plot, model, CELL_ERRORS)
        })
    }

    /// One echo came back where two tracks are: once they part, nothing tells which of them had the code.
    fn doubt_codes(&mut self, refreshed: usize, plot: &Plot, reaches: &[Reach], model: &RadarModel) {
        if plot.code().is_some() {
            return;
        }
        let has_code = self.tracks[refreshed].code.is_some();
        let (whereabouts, cell_m) = (Whereabouts::of(plot), cell_m(plot, model));
        // one that this radar saw apart in the same turn is not in that echo
        let is_mixed = |track: &Live| (has_code || track.code.is_some()) && !track.was_just_refreshed(plot, model) && track.is_in_cell(plot, model, 0.0);
        let is_near = |index: &usize| *index != refreshed && reaches[*index].touches(&whereabouts, cell_m);
        let mixed: Vec<usize> = (0..self.tracks.len()).filter(is_near).filter(|&index| is_mixed(&self.tracks[index])).collect();
        if !mixed.is_empty() {
            mixed.into_iter().chain([refreshed]).for_each(|index| self.tracks[index].is_code_doubtful = true);
        }
    }

    /// A flight that kept silent for too long was given another number. Its code comes back, from where the echo that began after it was lost
    /// now is, and that echo is not seen beside it: they were one.
    fn take_back(&mut self, number: u32, lost_s: f64, plot: &Plot, model: &RadarModel) {
        let is_itself = |track: &Live| {
            track.code.is_none()
                && track.first_plot_s > lost_s
                && !track.was_just_refreshed(plot, model)
                && track.friend_heard_s.is_none()
                && track.movement.fit(plot).is_some_and(|fit| fit.squared <= GATE)
        };
        let Some(silent) = self.tracks.iter().position(is_itself) else { return };
        let gone = self.tracks.remove(silent);
        if let Some(flight) = self.tracks.iter_mut().find(|track| track.number == number) {
            // where it went meanwhile is known by what followed it
            (flight.movement, flight.is_velocity_known, flight.otherwise) = (gone.movement.clone(), gone.is_velocity_known, None);
            flight.follow(plot, true);
            flight.take_over(Live { silences: 0.0, mode_4_silences: 0.0, ..gone });
        }
    }

    /// The plots that no track wants go to the seeds that expect them.
    fn feed_seeds(&mut self, plots: &[Plot], is_placed: &mut [bool], models: &[&RadarModel]) {
        if self.seeds.is_empty() || is_placed.iter().all(|is_placed| *is_placed) {
            return;
        }
        let last_s = plots[plots.len() - 1].time_s;
        let reaches: Vec<Reach> = self.seeds.iter().map(|seed| seed.live.reach_at(last_s)).collect();
        let mut fits: Vec<(Edge, Fit)> = Vec::new();
        for (plot_index, plot) in plots.iter().enumerate().filter(|(index, _)| !is_placed[*index]) {
            let whereabouts = Whereabouts::of(plot);
            for (seed_index, (seed, reach)) in self.seeds.iter().zip(&reaches).enumerate() {
                // who answers begins a track well enough alone: a seed that may be nothing, or elsewhere, would only lead it astray
                let has_answered = matches!(plot.reply, Reply::Valid { .. });
                if has_answered && seed.is_vague_at(plot.time_s) {
                    continue;
                }
                if reach.touches(&whereabouts, 0.0) && let Some((_, fit)) = seed.live.affinity(plot, plots, models) {
                    let doubt = if has_answered { seed.cost_of_doubt(plot.time_s, models) } else { 0.0 };
                    fits.push((Edge { plot: plot_index, track: seed_index, cost: fit.cost + doubt - alone_cost(plot) }, fit));
                }
            }
        }
        for radar in 0..models.len() {
            let edges: Vec<Edge> = fits.iter().map(|(edge, _)| *edge).filter(|edge| plots[edge.plot].radar == radar).collect();
            let mut pairs = cheapest(&edges);
            pairs.sort_unstable();
            for (plot, seed) in pairs {
                let fit = fits.iter().find(|(edge, _)| (edge.plot, edge.track) == (plot, seed)).map(|(_, fit)| *fit);
                // another radar may have given it one meanwhile: it is then a little better known, and no worse a fit
                if let Some(fit) = fit {
                    let is_rival = |(edge, other): &(Edge, Fit)| {
                        let shares_one = (edge.plot == plot) != (edge.track == seed);
                        shares_one && plots[edge.plot].radar == radar && other.cost < fit.cost + DISPUTE_COST
                    };
                    self.seeds[seed].is_disputed = fits.iter().any(is_rival);
                    is_placed[plot] = self.seeds[seed].grow(&plots[plot], &fit, models[radar]);
                }
            }
        }
    }

    fn start(&mut self, plot: &Plot, model: &RadarModel) {
        let (middle, has_code) = (Whereabouts::of(plot).middle, plot.code().is_some());
        match plot.reply {
            Reply::Valid { code, .. } if has_code || !self.is_beside_a_silent_track(middle, plot.time_s) => {
                self.free_code(code, plot.time_s, None);
                self.add(Live::new(plot, model));
            }
            // what cannot be read says that somebody is there, but not enough to begin with
            _ if plot.has_echo || plot.is_friend() => {
                let score = NEW_PER_M2.ln() - log_of_false(plot);
                let live = Live::new(plot, model);
                self.seeds.push(Seed { live, score, first_score: score, plot_count: 1, is_disputed: false, settled_until_s: f64::NEG_INFINITY });
            }
            _ => {}
        }
    }

    fn add(&mut self, live: Live) {
        self.tracks.push(Live { number: self.next_number, ..live });
        self.next_number += 1;
    }

    /// Those that are sure enough become tracks.
    fn promote_seeds(&mut self, time_s: f64, models: &[&RadarModel]) {
        let mut index = 0;
        while index < self.seeds.len() {
            let seed = &self.seeds[index];
            let has_answered = seed.live.code.is_some() || seed.live.friend_heard_s.is_some();
            let is_clear = !seed.is_disputed || seed.plot_count >= PLOTS_IN_DISPUTE;
            // the score only falls until the next plot
            let is_sure = || seed.score >= SURE_SCORE && !seed.stands_like_ground(models) && seed.score_at(time_s, models) >= SURE_SCORE;
            let is_known = seed.live.code.is_some() || seed.plot_count >= PLOTS_IN_A_CROWD;
            let is_somebody_else = || is_known || !self.is_beside_a_silent_track(seed.live.movement.last_position(), time_s);
            if (has_answered || is_clear && is_sure()) && is_somebody_else() {
                let seed = self.seeds.remove(index);
                self.free_code(seed.live.code, seed.live.code_heard_s, None);
                self.add(seed.live);
            } else {
                index += 1;
            }
        }
    }

    /// False when it does not take the plot.
    fn refresh(&mut self, index: usize, plot: &Plot, models: &[&RadarModel], is_sure: bool) -> bool {
        self.free_code(plot.code(), plot.time_s, Some(index));
        // a name is not led away by an echo that may be of the silent one beside it
        let middle = Whereabouts::of(plot).middle;
        let is_unnamed_echo = self.tracks[index].code.is_some() && plot.code().is_none();
        self.tracks[index].is_beside_silent = is_unnamed_echo && self.is_beside_a_silent_track(middle, plot.time_s);
        self.tracks[index].refresh(plot, models[plot.radar], is_sure)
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

    pub fn drop_lost(&mut self, time_s: f64, models: &[&RadarModel]) {
        let is_ghost = |track: &Live| {
            // one that goes nobody knows where is of no use once it is missed, or when plot after plot does not tell
            let is_erratic = track.plots_without_speed > MOST_PLOTS_WITHOUT_SPEED;
            let is_nowhere = !track.is_velocity_known && (is_erratic || track.is_coasting(time_s, models));
            track.code.is_none() && (is_nowhere || track.strain > MOST_STRAIN && self.is_among_silent_ones(track, time_s, models))
        };
        let is_kept: Vec<bool> = self.tracks.iter().map(|track| time_s - track.last_plot_s <= TRACK_LIFE_S && !is_ghost(track)).collect();
        let mut is_kept = is_kept.into_iter();
        self.tracks.retain(|_| is_kept.next() != Some(false));
        for track in &mut self.tracks {
            if track.is_code_doubtful && time_s - track.code_heard_s > CODE_LIFE_S {
                (track.code, track.friend_heard_s, track.is_code_doubtful) = (None, None, false);
                track.code_before_emergency = None;
            }
        }
        self.seeds.retain_mut(|seed| {
            if time_s < seed.settled_until_s {
                return true;
            }
            seed.settled_until_s = seed.next_loss_s(time_s, models);
            !seed.is_hopeless(time_s, models)
        });
        if self.seeds.len() > MOST_SEEDS_OF_A_RADAR {
            self.drop_worst_seeds(time_s, models);
        }
    }

    /// Whether its plots may be those of others: alone, it can only be one that turns hard. Beside a flight with a code it stays, whatever
    /// it is: without it, its echoes would pass for those of the flight.
    fn is_among_silent_ones(&self, track: &Live, time_s: f64, models: &[&RadarModel]) -> bool {
        let place = track.movement.position_at(time_s);
        let is_near = |other: &&Live| other.number != track.number && distance_m(place, other.movement.position_at(time_s)) < MIXED_M;
        let mut has_silent_one = self.seeds.iter().any(|seed| is_near(&&seed.live) && seed.score_at(time_s, models) >= SURE_SCORE);
        for other in self.tracks.iter().filter(is_near) {
            if other.code.is_some() {
                return false;
            }
            has_silent_one = true;
        }
        has_silent_one
    }

    fn is_beside_a_silent_track(&self, place: Flat, time_s: f64) -> bool {
        self.tracks.iter().any(|track| track.code.is_none() && distance_m(track.movement.position_at(time_s), place) < CROWD_M)
    }

    /// Those that missed their last turns lost some of their score, and go before those just seen. Over quiet ground all begin with the
    /// same score: the first ones found stay then.
    fn drop_worst_seeds(&mut self, time_s: f64, models: &[&RadarModel]) {
        for radar in 0..models.len() as u32 {
            let of_radar = self.seeds.iter().enumerate().filter(|(_, seed)| seed.live.refreshes[0].radar == radar);
            if of_radar.clone().count() <= MOST_SEEDS_OF_A_RADAR {
                continue;
            }
            let mut ranked: Vec<(f64, usize)> = of_radar.map(|(index, seed)| (seed.score_at(time_s, models), index)).collect();
            ranked.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            let mut worst: Vec<usize> = ranked[MOST_SEEDS_OF_A_RADAR..].iter().map(|(_, index)| *index).collect();
            worst.sort_unstable();
            // the last ones first: the others keep their place, and all of them their order
            worst.into_iter().rev().for_each(|index| drop(self.seeds.remove(index)));
        }
    }

    /// Two radars may have kept two tracks of one aircraft, after a sharp turn for instance: the older one goes on.
    pub fn join_twins(&mut self, time_s: f64, models: &[&RadarModel]) {
        let positions: Vec<Flat> = self.tracks.iter().map(|track| track.movement.position_at(time_s)).collect();
        let mut twins: Vec<(usize, usize)> = Vec::new();
        for younger in 1..self.tracks.len() {
            let is_twin = |&older: &usize| {
                (positions[older][0] - positions[younger][0]).abs() < TWIN_DISTANCE_M
                    && (positions[older][1] - positions[younger][1]).abs() < TWIN_DISTANCE_M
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
            let position = track.position_at(time_s);
            track.history.rotate_right(1);
            track.history[0] = position.map(|part| part as f32);
            track.history_length = (track.history_length + 1).min(HISTORY_LENGTH as u8);
        }
    }

    /// `shown_radars` gives the place in the picture of each radar that is shown. Seeds stay here.
    pub fn tracks_at(&self, time_s: f64, models: &[&RadarModel], shown_radars: &[Option<usize>]) -> Vec<Track> {
        self.tracks.iter().map(|track| track.shown_at(time_s, models, shown_radars)).collect()
    }
}

impl Refresh {
    fn times_s(&self) -> impl Iterator<Item = f64> {
        std::iter::once(self.time_s).chain(self.former_s)
    }

    /// Whether that radar gave a plot to each of them in one turn, not long ago. When it only went from one to the other, they may be one.
    fn has_parted(&self, other: &Refresh, time_s: f64, turn_s: f64) -> bool {
        let is_recent = |plot_s: &f64| time_s - plot_s < PARTED_TURNS * turn_s;
        self.times_s().filter(is_recent).any(|one_s| other.times_s().any(|other_s| (one_s - other_s).abs() < turn_s / 2.0))
    }
}

impl From<&Plot> for Refresh {
    fn from(plot: &Plot) -> Refresh {
        Refresh {
            radar: plot.radar as u32,
            time_s: plot.time_s,
            has_echo: plot.has_echo,
            has_answer: matches!(plot.reply, Reply::Valid { .. }),
            former_s: [f64::NEG_INFINITY; FORMER_PLOTS],
        }
    }
}

impl Seed {
    /// False when it does not take the plot.
    fn grow(&mut self, plot: &Plot, fit: &Fit, model: &RadarModel) -> bool {
        let former = self.live.refresh_by(plot.radar).copied();
        let chance = self.chance();
        let loss_of_a_turn = self.loss_of_a_turn();
        if !self.live.refresh(plot, model, false) {
            return false;
        }
        let missed = former.map_or(0.0, |refresh| ((plot.time_s - refresh.time_s) / model.turn_s).round() - 1.0);
        self.plot_count += 1;
        self.settled_until_s = f64::NEG_INFINITY;
        self.score += chance.ln() - missed.max(0.0) * loss_of_a_turn - fit.cost / 2.0 - log_of_false(plot);
        true
    }

    /// Of an aircraft there to be seen at each turn.
    fn chance(&self) -> f64 {
        f64::from(self.live.chance).clamp(SEED_CHANCES[0], SEED_CHANCES[1])
    }

    fn loss_of_a_turn(&self) -> f64 {
        -(1.0 - self.chance()).ln()
    }

    /// Of each radar that saw it, without a plot since.
    fn missed_turns(&self, time_s: f64, models: &[&RadarModel]) -> impl Iterator<Item = f64> {
        self.live.refreshes.iter().map(move |refresh| (time_s - refresh.time_s - LAST_TURN_MARGIN_S) / (LAST_TURN_TURNS * models[refresh.radar as usize].turn_s))
    }

    fn score_at(&self, time_s: f64, models: &[&RadarModel]) -> f64 {
        self.score - self.loss_of_a_turn() * self.missed_turns(time_s, models).map(|turns| turns.floor().max(0.0)).sum::<f64>()
    }

    /// Without a speed, it is soon nowhere.
    fn is_vague_at(&self, time_s: f64) -> bool {
        !self.live.is_velocity_known && time_s - self.live.last_plot_s > SEED_WITHOUT_SPEED_S
    }

    /// Echoes that come back from one spot, where false ones are usual, slower than what the radar would let through: a hill, not an aircraft.
    fn stands_like_ground(&self, models: &[&RadarModel]) -> bool {
        let [east_mps, north_mps] = self.live.movement.velocity_mps();
        let fastest_mps = east_mps.hypot(north_mps) + 2.0 * self.live.movement.speed_error_mps();
        let slowest_kt = self.live.refreshes.iter().map(|refresh| models[refresh.radar as usize].slowest_kt).fold(f64::INFINITY, f64::min);
        self.first_score < 0.0 && fastest_mps < slowest_kt * MPS_PER_KNOT
    }

    /// Minus twice the logarithm of the chance that it is an aircraft, and one that answers.
    fn cost_of_doubt(&self, time_s: f64, models: &[&RadarModel]) -> f64 {
        2.0 * (-self.score_at(time_s, models)).exp().ln_1p() + if self.live.silences > 0.0 { COST_OF_SILENCE } else { 0.0 }
    }

    /// When the next of its missed turns is complete, or when it is forgotten: a moment before, for the errors of the sum.
    fn next_loss_s(&self, time_s: f64, models: &[&RadarModel]) -> f64 {
        const MARGIN_S: f64 = 1e-6;
        let missed_s = |refresh: &Refresh, turns: f64| {
            refresh.time_s + LAST_TURN_MARGIN_S + turns * LAST_TURN_TURNS * models[refresh.radar as usize].turn_s
        };
        let next_s = |(refresh, turns): (&Refresh, f64)| missed_s(refresh, turns.floor().max(0.0) + 1.0);
        let next_turn_s = self.live.refreshes.iter().zip(self.missed_turns(time_s, models)).map(next_s).fold(f64::INFINITY, f64::min);
        let forgotten_s = self.live.refreshes.iter().map(|refresh| missed_s(refresh, MOST_MISSED_BY_A_SEED)).fold(f64::NEG_INFINITY, f64::max);
        next_turn_s.min(forgotten_s) - MARGIN_S
    }

    /// Nothing came where and when it was expected.
    fn is_hopeless(&self, time_s: f64, models: &[&RadarModel]) -> bool {
        let is_forgotten = self.missed_turns(time_s, models).all(|turns| turns > MOST_MISSED_BY_A_SEED);
        is_forgotten || self.score_at(time_s, models) < self.first_score.min(0.0) - HOPELESS_LOSS
    }
}

impl Live {
    fn new(plot: &Plot, model: &RadarModel) -> Live {
        Live {
            number: 0,
            movement: Movement::new(plot, model),
            otherwise: None,
            climb: plot.height.map(|height| Climb::new(plot.time_s, height)),
            code: plot.code(),
            code_heard_s: plot.time_s,
            code_before_emergency: None,
            code_turn_s: model.turn_s,
            is_code_doubtful: false,
            silences: if plot.has_kept_its_code() { 1.0 } else { 0.0 },
            silent_s: plot.time_s,
            friend_heard_s: plot.is_friend().then_some(plot.time_s),
            mode_4_silences: if plot.has_failed_mode_4(model) { 1.0 } else { 0.0 },
            is_velocity_known: false,
            load_g: 0.0,
            chance: plot.chance,
            faith: MOST_FAITH as f32,
            is_beside_silent: false,
            strain: 0.0,
            plots_without_speed: 0,
            former_numbers: Vec::new(),
            first_plot_s: plot.time_s,
            last_plot_s: plot.time_s,
            refreshes: vec![Refresh::from(plot)],
            history: [[0.0; 2]; HISTORY_LENGTH],
            history_length: 0,
        }
    }

    fn refresh_by(&self, radar: usize) -> Option<&Refresh> {
        self.refreshes.iter().find(|refresh| refresh.radar as usize == radar)
    }

    /// That radar gave it a plot in this very turn.
    fn was_just_refreshed(&self, plot: &Plot, model: &RadarModel) -> bool {
        self.refresh_by(plot.radar).is_some_and(|refresh| plot.time_s - refresh.time_s < model.turn_s / 2.0)
    }

    /// Where its next plot may be.
    fn reach_at(&self, time_s: f64) -> Reach {
        let [east_mps, north_mps] = self.movement.velocity_mps();
        let drift_m = (east_mps.abs() + north_mps.abs()) * (time_s - self.movement.time_s).max(0.0);
        let radius_m = self.movement.reach_m(time_s) + drift_m;
        let middle = self.movement.last_position();
        let other_m = self.otherwise.as_ref().map_or(0.0, |otherwise| {
            let [east_mps, north_mps] = otherwise.movement.velocity_mps();
            let drift_m = (east_mps.abs() + north_mps.abs()) * (time_s - otherwise.movement.time_s).max(0.0);
            distance_m(middle, otherwise.movement.last_position()) + otherwise.movement.reach_m(time_s) + drift_m
        });
        Reach { middle, radius_m: radius_m.max(other_m) }
    }

    /// Quick to know, and never false for one that is there.
    fn may_be_within(&self, time_s: f64, place: Flat, radius_m: f64) -> bool {
        let last = self.movement.last_position();
        let [east_mps, north_mps] = self.movement.velocity_mps();
        distance_squared(last, place) <= (radius_m + (east_mps.abs() + north_mps.abs()) * (time_s - self.movement.time_s).max(0.0)).powi(2)
    }

    /// Whether the plot may belong to this track: does it say the same code, and how well it goes with where the track is expected.
    fn affinity(&self, plot: &Plot, plots: &[Plot], models: &[&RadarModel]) -> Option<(bool, Fit)> {
        let model = models[plot.radar];
        let has_same_code = plot.code().is_some() && plot.code() == self.code;
        // an echo that said nothing may have taken the place of its own a moment ago
        let has_answered = |refresh: &Refresh| refresh.has_answer;
        if self.was_just_refreshed(plot, model) && (!has_same_code || self.refresh_by(plot.radar).is_some_and(has_answered)) {
            return None;
        }
        if !has_same_code && plot.code().is_some() && self.code.is_some() {
            // a pilot may change code: then the old one is not heard any more
            let is_still_heard = plot.time_s - self.code_heard_s < 0.9 * model.turn_s.max(self.code_turn_s) || plots.iter().any(|other| other.code() == self.code);
            if is_still_heard {
                return None;
            }
        }
        let fit = self.fit(plot)?;
        let is_near = fit.squared <= GATE || has_same_code && fit.distance_m < SAME_CODE_M;
        // known to be silent, it does not answer from far aside: somebody else does
        let is_known_silent = self.code.is_none() && self.silences >= SILENCES_ALLOWED;
        let is_other_answer = plot.code().is_some() && is_known_silent && fit.strain > FAR_ASIDE;
        (is_near && !is_other_answer && !self.is_someone_else(plot, fit.strain, models)).then_some((has_same_code, fit))
    }

    /// How a plot goes with it, wherever it may be.
    fn fit(&self, plot: &Plot) -> Option<Fit> {
        let shown = self.movement.fit(plot);
        let Some(otherwise) = &self.otherwise else { return shown };
        let other = otherwise.movement.fit(plot).map(|fit| Fit { cost: fit.cost - otherwise.odds, ..fit });
        match (shown, other) {
            (Some(shown), Some(other)) => Some(if other.cost < shown.cost { other } else { shown }),
            (shown, other) => shown.or(other),
        }
    }

    /// From 0 when the filters of that radar should take it for the ground, as an echo there is then more likely to be another's or nobody's,
    /// to 1. Little by little: neither its speed nor theirs is known to the knot, and of two side by side neither is to be preferred for that.
    fn part_seen_by(&self, plot: &Plot, model: &RadarModel) -> f64 {
        if !self.is_velocity_known || matches!(plot.reply, Reply::Valid { .. }) {
            return 1.0;
        }
        let [east_mps, north_mps] = self.movement.velocity_mps();
        let away_mps = east_mps * plot.outwards[0] + north_mps * plot.outwards[1];
        let of_slowest = away_mps.abs() / (model.slowest_kt * MPS_PER_KNOT).max(1.0);
        ((of_slowest - 0.6) / 0.8).clamp(0.0, 1.0)
    }

    /// What that plot would be worth to it.
    fn belief_in(&self, plot: &Plot, fit: &Fit, model: &RadarModel) -> Belief {
        if plot.code().is_some() {
            return Belief { faith: MOST_FAITH as f32, is_sure: true };
        }
        let missed = self.missed_before(plot, model) * -(1.0 - FAITHFUL_CHANCE).ln();
        let gain = FAITHFUL_CHANCE.ln() - fit.cost / 2.0 - log_of_false(plot);
        Belief { faith: (f64::from(self.faith) - missed + gain).min(MOST_FAITH) as f32, is_sure: gain > SURE_GAIN && !self.has_said_who_it_is() }
    }

    /// Rule 1: what it said is not given to an echo that nothing but its place ties to it, so it never leaps to one.
    fn has_said_who_it_is(&self) -> bool {
        self.code.is_some() || self.friend_heard_s.is_some()
    }

    /// Turns of the radar of that plot since its last one.
    fn missed_before(&self, plot: &Plot, model: &RadarModel) -> f64 {
        let turns = self.refresh_by(plot.radar).map_or(1.0, |refresh| ((plot.time_s - refresh.time_s) / model.turn_s).round());
        (turns - 1.0).clamp(0.0, MOST_MISSED_TURNS)
    }

    /// Rule 1: a name is never given to an echo by its place alone. A flight goes on for a turn or two with an echo that kept silent when it
    /// should have answered, as aircraft hide their antenna when they bank; not longer, and not once it was lost. And what is known to be
    /// silent, once lost, does not come back with a code.
    fn is_someone_else(&self, plot: &Plot, strain: f64, models: &[&RadarModel]) -> bool {
        let model = models[plot.radar];
        let is_coasting = || self.is_coasting(plot.time_s, models);
        // where it goes is not known yet: every echo around would do
        let is_vague = !self.is_velocity_known && plot.reply == Reply::Silence;
        // the echo itself shows a turn that the filter had not seen yet: it hid its antenna. A code is too much to give away for that
        let mode_4_silences = if strain > FAR_ASIDE { self.mode_4_silences.min(SILENCE_IN_A_TURN) } else { self.mode_4_silences };
        match (self.code, plot.code()) {
            (Some(_), None) => plot.has_kept_its_code() && self.has_been_silent(plot.time_s, self.silences, self.code_heard_s) || is_vague || is_coasting(),
            (None, Some(_)) => self.silences > 0.0 && is_coasting(),
            (None, None) if plot.is_friend() => self.mode_4_silences > 0.0 && (self.friend_heard_s.is_none() || self.mode_4_silences > SILENCES_ALLOWED),
            (None, None) => self.friend_heard_s.is_some_and(|heard_s| {
                plot.has_failed_mode_4(model) && self.has_been_silent(plot.time_s, mode_4_silences, heard_s) || is_vague || is_coasting()
            }),
            _ => false,
        }
    }

    /// Too long for a flight that hides its antenna.
    fn has_been_silent(&self, time_s: f64, silences: f32, heard_s: f64) -> bool {
        silences >= SILENCES_ALLOWED || time_s - heard_s > LONGEST_SILENCE_S
    }

    /// The echo of a flight known by its answers, that came without one: from a radar that asks, or from another since such a radar heard
    /// nothing.
    fn is_unanswered_by(&self, plot: &Plot, model: &RadarModel) -> bool {
        if plot.reply == Reply::Doubtful || plot.code().is_some() || plot.is_friend() {
            return false;
        }
        let lacks_code = self.code.is_some() && (plot.has_kept_its_code() || self.silences > 0.0);
        let is_known_friend = self.code.is_none() && self.friend_heard_s.is_some();
        lacks_code || is_known_friend && (plot.has_failed_mode_4(model) || self.mode_4_silences > 0.0)
    }

    /// A second plot of the same turn of the same radar, inside its resolution: the same aircraft again, not a new one.
    fn is_repeated_by(&self, plot: &Plot, model: &RadarModel) -> bool {
        self.was_just_refreshed(plot, model) && (plot.code().is_none() || plot.code() == self.code) && self.is_in_cell(plot, model, CELL_ERRORS)
    }

    /// Whether that radar could not tell the plot from an aircraft where the track is expected. `error_count` leaves room for errors, in
    /// standard deviations.
    fn is_in_cell(&self, plot: &Plot, model: &RadarModel, error_count: f64) -> bool {
        is_same_cell(self.movement.place_of(plot), self.movement.position_at(plot.time_s), plot, model, error_count)
    }

    fn may_be_discovery_of(&self, plot: &Plot, model: &RadarModel) -> Option<Fit> {
        let is_contradicted = if plot.is_friend() { self.mode_4_silences > 0.0 } else { self.friend_heard_s.is_some() && plot.has_failed_mode_4(model) };
        let is_other_in_mode_4 = self.code.is_none() && is_contradicted;
        let is_possible = self.refresh_by(plot.radar).is_none()
            && (plot.code().is_some() || !is_other_in_mode_4)
            && (plot.code().is_none() || self.code.is_none() || plot.code() == self.code);
        self.movement.fit(plot).filter(|fit| is_possible && fit.squared <= GATE)
    }

    /// False when it does not take the plot: nothing flies so, unless the plot is surely its own.
    fn refresh(&mut self, plot: &Plot, model: &RadarModel, is_sure: bool) -> bool {
        if !self.follow(plot, is_sure || plot.code().is_some()) {
            return false;
        }
        if let Some(height) = plot.height {
            match &mut self.climb {
                Some(climb) => climb.update(plot.time_s, height),
                None => self.climb = Some(Climb::new(plot.time_s, height)),
            }
        }
        if plot.code().is_some() {
            if !is_emergency(plot.code()) {
                self.code_before_emergency = None;
            } else if !is_emergency(self.code) {
                // a code that may be another aircraft's, or not heard for long, is not remembered (rule 1)
                let is_sure = !self.is_code_doubtful && plot.time_s - self.code_heard_s <= CODE_LIFE_S;
                self.code_before_emergency = self.code.filter(|_| is_sure);
            }
            // not every radar asks mode 4
            self.friend_heard_s = self.friend_heard_s.filter(|_| plot.code() == self.code).map(|_| plot.time_s);
            self.code = plot.code();
            self.code_heard_s = plot.time_s;
            self.code_turn_s = model.turn_s;
            self.is_code_doubtful = false;
            self.silences = 0.0;
        }
        if plot.is_friend() {
            (self.friend_heard_s, self.mode_4_silences) = (Some(plot.time_s), 0.0);
        }
        self.count_silence(plot, model);
        // two plots of nearly the same moment leave the error of the speed as it was
        self.is_velocity_known |= self.movement.speed_error_mps() < VELOCITY_ERROR_MPS;
        self.plots_without_speed = if self.is_velocity_known { 0 } else { self.plots_without_speed.saturating_add(1) };
        self.last_plot_s = self.last_plot_s.max(plot.time_s);
        self.count_turns(plot, model);
        self.note(Refresh::from(plot));
        true
    }

    /// Goes where the plot is, if an aircraft can; whatever its way when the plot is surely its own.
    fn follow(&mut self, plot: &Plot, is_sure: bool) -> bool {
        let (before_mps, elapsed_s) = (self.movement.velocity_mps(), plot.time_s - self.movement.time_s);
        if self.update(plot) {
            // radars that look at nearly the same moment tell nothing of a turn
            if self.is_velocity_known && elapsed_s > 1.0 {
                self.load_g = (distance_m(before_mps, self.movement.velocity_mps()) / elapsed_s / 9.81) as f32;
            }
            return true;
        }
        if !is_sure {
            return false;
        }
        self.movement.restart(plot);
        self.otherwise = None;
        self.strain = 0.0;
        self.is_velocity_known = false;
        true
    }

    /// False when neither way that it may have gone leads there.
    fn update(&mut self, plot: &Plot) -> bool {
        // no plot of its own, at that turn
        let missed_cost = alone_cost(plot) + COST_OF_A_MISS;
        let cost_of = |fit: &Option<Fit>| fit.as_ref().map_or(missed_cost, |fit| fit.cost.min(missed_cost));
        let fit = self.movement.fit(plot);
        let cost = cost_of(&fit);
        let strain_of = |fit: &Fit| fit.strain.min(MOST_STRAIN_OF_A_PLOT) as f32;
        let strained = |strain: f32, fit: &Option<Fit>| strain + LAST_STRAIN_WEIGHT * (fit.as_ref().map_or(strain, strain_of) - strain);
        let Some(mut otherwise) = self.otherwise.take() else {
            let before = self.movement.clone();
            if !self.movement.update(plot) {
                return false;
            }
            if self.is_velocity_known {
                let is_surprising = fit.as_ref().is_some_and(|fit| fit.strain > FAR_ASIDE);
                if is_surprising && (self.is_beside_silent || self.code.is_none()) && plot.code().is_none() {
                    let odds = (cost - missed_cost).clamp(-MOST_ODDS_OF_A_TURN, 0.0);
                    self.otherwise = Some(Box::new(Otherwise { movement: before, strain: self.strain, odds, plot_count: 0 }));
                }
                self.strain = strained(self.strain, &fit);
                // it goes on as it did until the next plots say that it turned
                if self.is_beside_silent && let Some(otherwise) = &mut self.otherwise {
                    std::mem::swap(&mut self.movement, &mut otherwise.movement);
                    std::mem::swap(&mut self.strain, &mut otherwise.strain);
                    otherwise.odds = -1.0;
                }
            }
            return true;
        };
        let other_fit = otherwise.movement.fit(plot);
        otherwise.odds += cost - cost_of(&other_fit);
        otherwise.plot_count += 1;
        let is_followed = [cost, cost_of(&other_fit)].map(|cost| cost < missed_cost);
        let has_moved = is_followed[0] && self.movement.update(plot);
        let has_other_moved = is_followed[1] && otherwise.movement.update(plot);
        if !has_moved && !has_other_moved {
            self.otherwise = Some(otherwise);
            return false;
        }
        (self.strain, otherwise.strain) = (strained(self.strain, &fit), strained(otherwise.strain, &other_fit));
        let is_likelier = otherwise.odds > 0.0;
        let is_shown = if plot.code().is_some() { has_other_moved && (is_likelier || !has_moved) } else { is_likelier };
        if is_shown {
            std::mem::swap(&mut self.movement, &mut otherwise.movement);
            std::mem::swap(&mut self.strain, &mut otherwise.strain);
            otherwise.odds = -otherwise.odds;
        }
        // who says the code is where that plot is
        if plot.code().is_some() {
            return true;
        }
        let is_doubtful = otherwise.odds > -SURE_ODDS && otherwise.plot_count < MOST_PLOTS_IN_DOUBT;
        self.otherwise = Some(otherwise).filter(|_| is_doubtful);
        true
    }

    /// An echo came without the answer that it should have had.
    fn count_silence(&mut self, plot: &Plot, model: &RadarModel) {
        if !plot.has_kept_its_code() && !plot.has_failed_mode_4(model) {
            return;
        }
        // several radars that look at the same moment tell one silence
        let part_of_turn = |heard_s: f64| ((plot.time_s - self.silent_s.max(heard_s)) / model.turn_s).clamp(0.0, 1.0) as f32;
        let without_code = part_of_turn(if self.code.is_some() { self.code_heard_s } else { f64::NEG_INFINITY });
        let without_mode_4 = part_of_turn(self.friend_heard_s.unwrap_or(f64::NEG_INFINITY));
        self.silent_s = plot.time_s;
        let is_turning = f64::from(self.load_g) > STEEP_TURN_G;
        // a turn is noticed after it began: the echo before was in it too
        let counted = |silences: f32, one: f32| if is_turning { silences.min(SILENCE_IN_A_TURN) + one * SILENCE_IN_A_TURN } else { silences + one };
        if plot.has_kept_its_code() {
            self.silences = counted(self.silences, without_code);
        }
        if plot.has_failed_mode_4(model) {
            self.mode_4_silences = counted(self.mode_4_silences, without_mode_4);
        }
    }

    /// Seen at this turn, and missed at those that went by since the last plot of that radar.
    fn count_turns(&mut self, plot: &Plot, model: &RadarModel) {
        let missed = self.missed_before(plot, model) as i32;
        self.chance *= (1.0 - LAST_TURN_WEIGHT).powi(missed);
        self.chance += LAST_TURN_WEIGHT * (plot.chance - self.chance);
    }

    fn note(&mut self, refresh: Refresh) {
        match self.refreshes.iter_mut().find(|known| known.radar == refresh.radar) {
            Some(known) if known.time_s <= refresh.time_s => {
                let mut former_s = known.former_s;
                former_s.rotate_right(1);
                former_s[0] = known.time_s;
                *known = Refresh { former_s, ..refresh };
            }
            Some(_) => {}
            None => self.refreshes.push(refresh),
        }
    }

    fn is_twin_of(&self, younger: &Live, time_s: f64, models: &[&RadarModel]) -> bool {
        let are_codes_compatible = self.code.is_none() || younger.code.is_none() || self.code == younger.code;
        let is_steady = |track: &Live| track.movement.speed_error_mps() < TWIN_SPEED_ERROR_MPS;
        let is_silent_beside = |silent: &Live, coded: &Live| silent.code.is_none() && silent.silences > 0.0 && coded.code.is_some();
        if is_silent_beside(self, younger) || is_silent_beside(younger, self) {
            return false;
        }
        let is_foreign_beside = |foreign: &Live, friend: &Live| foreign.mode_4_silences > 0.0 && friend.friend_heard_s.is_some();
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
            let other = younger.refresh_by(refresh.radar as usize);
            other.is_some_and(|other| refresh.has_parted(other, time_s, models[refresh.radar as usize].turn_s))
        });
        !is_parted && self.movement.distance_to_track(&younger.movement, time_s) <= GATE
    }

    fn take_over(&mut self, younger: Live) {
        if younger.code.is_some() && (self.code.is_none() || younger.code_heard_s > self.code_heard_s) {
            (self.code, self.code_heard_s, self.friend_heard_s) = (younger.code, younger.code_heard_s, younger.friend_heard_s);
            self.code_before_emergency = younger.code_before_emergency.or(self.code_before_emergency).filter(|_| is_emergency(self.code));
            (self.code_turn_s, self.is_code_doubtful, self.silences) = (younger.code_turn_s, younger.is_code_doubtful, younger.silences);
        } else if self.code.is_none() {
            self.silences = self.silences.max(younger.silences);
        }
        if self.code.is_none() {
            self.friend_heard_s = self.friend_heard_s.into_iter().chain(younger.friend_heard_s).reduce(f64::max);
        }
        self.mode_4_silences = if self.friend_heard_s.is_none() { self.mode_4_silences.max(younger.mode_4_silences) } else { 0.0 };
        self.is_velocity_known |= younger.is_velocity_known;
        self.former_numbers.push(younger.number);
        self.former_numbers.extend(younger.former_numbers);
        self.climb = self.climb.or(younger.climb);
        if younger.last_plot_s > self.last_plot_s {
            (self.last_plot_s, self.movement, self.chance) = (younger.last_plot_s, younger.movement, younger.chance);
            self.otherwise = younger.otherwise;
        }
        younger.refreshes.into_iter().for_each(|refresh| self.note(refresh));
    }

    /// A speed that is not known at all does not carry it anywhere; one that is too rough to be shown is still better than none.
    fn position_at(&self, time_s: f64) -> Flat {
        let is_known = self.is_velocity_known || self.movement.speed_error_mps() < ROUGH_VELOCITY_ERROR_MPS;
        self.movement.position_at(if is_known { time_s } else { self.movement.time_s })
    }

    /// The radars that refreshed it in their last turn.
    fn current(&self, time_s: f64, models: &[&RadarModel]) -> impl Iterator<Item = &Refresh> {
        let is_of_last_turn =
            move |refresh: &&Refresh| time_s - refresh.time_s <= LAST_TURN_TURNS * models[refresh.radar as usize].turn_s + LAST_TURN_MARGIN_S;
        self.refreshes.iter().filter(is_of_last_turn)
    }

    /// Turns without a plot that chance explains.
    fn missed_turns(&self) -> f64 {
        let turns_of_bad_luck = CHANCE_OF_MISSING_ALL.ln() / (1.0 - f64::from(self.chance).clamp(0.0, 0.99)).ln();
        (turns_of_bad_luck + 0.2).clamp(MISSED_TURNS, MOST_MISSED_TURNS)
    }

    /// No radar refreshes it any more.
    fn is_coasting(&self, time_s: f64, models: &[&RadarModel]) -> bool {
        let missed_turns = self.missed_turns();
        // the radars that were still refreshing it when the last plot came
        let was_refreshing = |refresh: &&Refresh| self.last_plot_s - refresh.time_s <= missed_turns * models[refresh.radar as usize].turn_s;
        let turns_s = self.refreshes.iter().filter(was_refreshing).map(|refresh| models[refresh.radar as usize].turn_s);
        let fastest_turn_s = turns_s.fold(f64::INFINITY, f64::min);
        time_s - self.last_plot_s > missed_turns * fastest_turn_s && self.current(time_s, models).next().is_none()
    }

    fn shown_at(&self, time_s: f64, models: &[&RadarModel], shown_radars: &[Option<usize>]) -> Track {
        let current: Vec<&Refresh> = self.current(time_s, models).collect();
        let mut seen_by: Vec<usize> = current.iter().filter_map(|refresh| shown_radars[refresh.radar as usize]).collect();
        seen_by.sort_unstable();

        // once nobody sees it, the symbol stays that of the last plot
        let sources: Vec<&Refresh> =
            if current.is_empty() { self.refreshes.iter().filter(|refresh| refresh.time_s >= self.last_plot_s).collect() } else { current };
        let has_echo = sources.iter().any(|refresh| refresh.has_echo);
        let has_answer = sources.iter().any(|refresh| refresh.has_answer);
        let has_velocity = self.is_velocity_known;
        let code_age_s = if self.code.is_some() { (time_s - self.code_heard_s).max(0.0) } else { 0.0 };
        let history = &self.history[..usize::from(self.history_length)];
        Track {
            number: self.number,
            former_numbers: self.former_numbers.clone(),
            position: self.position_at(time_s),
            plotted_position: Some(self.movement.last_position()),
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
            history: history.iter().map(|place| place.map(f64::from)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::radar_model;
    use crate::detection::Antenna;
    use crate::plot::Height;

    /// Seen from the origin at the level of its antenna, or known to be there.
    fn plot(time_s: f64, radar: usize, position: Flat, code: Option<u16>) -> Plot {
        let slant_range_m = position[0].hypot(position[1]);
        let altitude_ft = crate::sight::drop_m(slant_range_m) / picture::geometry::METRES_PER_FOOT;
        Plot {
            time_s,
            radar,
            antenna: Antenna { position: [0.0, 0.0], altitude_m: 0.0, facing_deg: 0.0 },
            slant_range_m,
            outwards: position.map(|part| part / slant_range_m),
            error_along_m: 50.0,
            error_across_m: 50.0,
            height: Some(Height { altitude_ft, error_ft: 40.0, is_mode_c: true }),
            away: None,
            reply: if code.is_some() { Reply::Valid { code, is_friend: false } } else { Reply::Silence },
            has_echo: true,
            chance: 1.0,
            false_per_m2: 0.0,
        }
    }

    /// Of a radar that does not ask.
    fn echo(time_s: f64, radar: usize, position: Flat) -> Plot {
        Plot { reply: Reply::NotExpected, ..plot(time_s, radar, position, None) }
    }

    /// The same with a valid answer in mode 4.
    fn friendly(plot: Plot) -> Plot {
        Plot { reply: Reply::Valid { code: plot.code(), is_friend: true }, ..plot }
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
        let answer = |time_s: f64, position: Flat| friendly(plot(time_s, 0, position, Some(4201)));
        for turn in 0..4 {
            let time_s = turn as f64 * 4.8;
            tracker.receive(&[answer(time_s, [200.0 * time_s, 30_000.0])], &models);
        }
        // then only a radar that asks nothing sees it
        for turn in 2..8 {
            let time_s = turn as f64 * 10.0;
            tracker.receive(&[echo(time_s, 1, [200.0 * time_s, 30_000.0])], &models);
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
        let friend = |time_s: f64| friendly(plot(time_s, 0, place(time_s, 1.0), None));
        let tracker = one_for_each_turn(12, |time_s| vec![friend(time_s), plot(time_s, 0, place(time_s, -1.0), None)]);
        assert_eq!(friends(&tracker, 52.8), [(4001, true), (4002, false)]);
        assert!(tracker.tracks[0].movement.velocity_mps()[1] < 0.0 && tracker.tracks[1].movement.velocity_mps()[1] > 0.0);
    }

    #[test]
    fn a_foe_where_a_friend_was_lost_is_somebody_else() {
        let flight = |time_s: f64| [150.0 * time_s, 30_000.0];
        let tracker = one_for_each_turn(12, |time_s| {
            let echo = plot(time_s, 0, flight(time_s), None);
            vec![if time_s < 28.0 { friendly(echo) } else { echo }]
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
            tracker.drop_lost(time_s, &models);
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
            for rank in 0..4 {
                // those that others are beside get their number later
                let is_there = |track: &&Live| distance_m(track.position_at(24.0), place(24.0, rank as f64)) < 50.0;
                let track = tracker.tracks.iter().find(is_there).unwrap_or_else(|| panic!("{spacing_m} m apart, number {rank}"));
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
            let echoes = if turn == 6 { vec![echo(time_s + 0.4, 0, flight)] } else { vec![echo(time_s + 0.4, 0, flight), echo(time_s + 0.4, 0, other)] };
            tracker.receive(&echoes, &models);
            tracker.drop_lost(time_s + 0.8, &models);
        }
        assert_eq!(numbers_and_codes(&tracker), [(4001, None), (4002, None)]);
    }

    #[test]
    fn a_number_comes_with_the_second_echo_and_the_first_answer() {
        let models = [radar_model("Approach").unwrap()];
        let mut tracker = Tracker::new();
        let place = |time_s: f64| [150.0 * time_s, 30_000.0];
        // lone echoes that nothing follows leave no gap in the numbers
        tracker.receive(&[plot(0.0, 0, [-40_000.0, 5_000.0], None), plot(0.1, 0, place(0.1), None)], &models);
        assert_eq!((numbers_and_codes(&tracker), tracker.seeds.len()), (vec![], 2));
        tracker.receive(&[plot(4.9, 0, place(4.9), None)], &models);
        tracker.receive(&[plot(5.5, 0, [50_000.0, 0.0], Some(4201))], &models);
        assert_eq!(numbers_and_codes(&tracker), [(4001, None), (4002, Some(4201))]);
        tracker.drop_lost(30.0, &models);
        assert!(tracker.seeds.is_empty());
    }

    #[test]
    fn a_crowded_sky_keeps_the_first_seeds_and_those_just_seen() {
        let models = [radar_model("Approach").unwrap()];
        let mut tracker = Tracker::new();
        // far from one another, over quiet ground: all are worth the same
        let place = |rank: usize| [-60_000.0 + 5000.0 * (rank % 25) as f64, 5000.0 + 5000.0 * (rank / 25) as f64];
        let many: Vec<Plot> = (0..250).map(|rank| plot(rank as f64 * 0.001, 0, place(rank), None)).collect();
        tracker.receive(&many, &models);
        tracker.drop_lost(1.0, &models);
        assert_eq!(tracker.seeds.len(), MOST_SEEDS_OF_A_RADAR);
        assert_eq!(tracker.seeds.last().unwrap().live.first_plot_s, 199.0 * 0.001, "the first ones found");
        // others come far from there, once these were missed twice
        let far = |rank: usize| [place(rank)[0], place(rank)[1] - 70_000.0];
        let late: Vec<Plot> = (0..50).map(|rank| plot(12.0 + rank as f64 * 0.001, 0, far(rank), None)).collect();
        tracker.receive(&late, &models);
        tracker.drop_lost(12.5, &models);
        assert_eq!(tracker.seeds.len(), MOST_SEEDS_OF_A_RADAR);
        assert_eq!(tracker.seeds.iter().filter(|seed| seed.live.first_plot_s >= 12.0).count(), 50);
    }

    #[test]
    fn a_seed_is_dropped_at_the_very_tick_it_is_hopeless() {
        let models = [radar_model("Approach").unwrap(), radar_model("55G6 EWR").unwrap()];
        for (rank, chance) in [0.2, 0.5, 0.7, 1.0].into_iter().enumerate() {
            let mut tracker = Tracker::new();
            // on its way it is seen by one radar, then by the other
            let found = |time_s: f64, radar: usize| Plot { chance, false_per_m2: 1e-8, ..plot(time_s, radar, [150.0 * time_s, 30_000.0], None) };
            tracker.receive(&[found(0.0, 0)], &models);
            assert_eq!(tracker.seeds.len(), 1);
            for tick in 1..200 {
                let time_s = tick as f64 * 0.4;
                if tick == 5 + rank {
                    tracker.receive(&[found(time_s, 1)], &models);
                }
                let was_hopeless = tracker.seeds.iter().filter(|seed| seed.is_hopeless(time_s, &models)).count();
                let count = tracker.seeds.len();
                tracker.drop_lost(time_s, &models);
                assert_eq!(tracker.seeds.len(), count - was_hopeless, "chance {chance}, at {time_s} s");
            }
            assert!(tracker.seeds.is_empty());
        }
    }

    #[test]
    fn a_flight_may_miss_an_answer_or_two_but_not_three() {
        let flight = |time_s: f64| [150.0 * time_s, 30_000.0];
        let after = |silent: std::ops::Range<u32>, count: usize| {
            one_for_each_turn(count, |time_s| vec![plot(time_s, 0, flight(time_s), (!silent.contains(&((time_s / 4.8).round() as u32))).then_some(4201))])
        };
        for silent in [6..7, 6..8] {
            let tracker = after(silent, 12);
            assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201))]);
        }
        // the third one is somebody else, who gets a number at the next turn
        assert_eq!(numbers_and_codes(&after(6..20, 9)), [(4001, Some(4201))]);
        assert_eq!(numbers_and_codes(&after(6..20, 10)), [(4001, Some(4201)), (4002, None)]);
        // unless the code comes back from the very same place
        let back = after(6..12, 14);
        assert_eq!((numbers_and_codes(&back), &back.tracks[0].former_numbers), (vec![(4001, Some(4201))], &vec![4002]));
    }

    /// Rule 1: with a silent aircraft beside, one missing answer is enough to doubt.
    #[test]
    fn beside_a_silent_aircraft_an_echo_without_an_answer_is_nobodys() {
        let place = |time_s: f64, side_m: f64| [150.0 * time_s, 30_000.0 + side_m];
        let tracker = one_for_each_turn(12, |time_s| {
            let turn = (time_s / 4.8).round() as u32;
            let flight = plot(time_s, 0, place(time_s, 0.0), (turn < 10).then_some(4201));
            // it comes nearer, then only one echo is left
            let silent = plot(time_s, 0, place(time_s, 3000.0 - 300.0 * turn as f64), None);
            if turn < 10 { vec![flight, silent] } else { vec![flight] }
        });
        assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201)), (4002, None)]);
        assert_eq!(tracker.tracks[0].code_heard_s, tracker.tracks[0].last_plot_s, "the last echoes did not go to the flight");
        assert!(tracker.tracks[1].last_plot_s > tracker.tracks[0].last_plot_s);
    }

    #[test]
    fn an_answer_that_nobody_can_read_starts_nothing_and_changes_no_name() {
        let doubtful = |time_s: f64, has_echo: bool| Plot { reply: Reply::Doubtful, has_echo, ..plot(time_s, 0, [150.0 * time_s, 30_000.0], None) };
        assert!(one_for_each_turn(10, |time_s| vec![doubtful(time_s, false)]).tracks.is_empty());
        let tracker = one_for_each_turn(20, |time_s| vec![if time_s < 12.0 { plot(time_s, 0, [150.0 * time_s, 30_000.0], Some(4201)) } else { doubtful(time_s, false) }]);
        assert_eq!(numbers_and_codes(&tracker), [(4001, Some(4201))]);
        assert_eq!((tracker.tracks[0].last_plot_s, tracker.tracks[0].code_heard_s), (19.0 * 4.8, 2.0 * 4.8));
    }

    #[test]
    fn an_echo_that_is_often_missed_coasts_later() {
        let models = [radar_model("Approach").unwrap()];
        let coasts_after_s = |is_seen: fn(u32) -> bool, chance: f32| {
            let mut tracker = Tracker::new();
            for turn in (0..31).filter(|&turn| is_seen(turn)) {
                let time_s = turn as f64 * 4.8;
                tracker.receive(&[Plot { chance, ..plot(time_s, 0, [150.0 * time_s, 30_000.0], None) }], &models);
            }
            let last_s = tracker.tracks[0].last_plot_s;
            (0..100).map(|tenth| tenth as f64 / 2.0).find(|&after_s| tracker.tracks[0].is_coasting(last_s + after_s, &models)).unwrap()
        };
        assert!((10.0..12.0).contains(&coasts_after_s(|_| true, 1.0)));
        // two turns out of three, or an echo said to be weak
        assert!(coasts_after_s(|turn| turn % 3 != 1, 1.0) > 14.0);
        assert!(coasts_after_s(|_| true, 0.6) > 18.0);
    }

    #[test]
    fn echoes_that_stay_on_a_hill_are_no_track() {
        let on_a_hill = |time_s: f64| {
            let turn = (time_s / 4.8).round();
            vec![Plot { false_per_m2: 3e-8, chance: 0.5, ..plot(time_s, 0, [20_000.0 + 60.0 * (turn * 1.7).sin(), 30_000.0 + 60.0 * (turn * 2.9).cos()], None) }]
        };
        assert!(one_for_each_turn(60, on_a_hill).tracks.is_empty());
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
    fn two_tracks_that_radars_feed_in_turn_are_one_aircraft() {
        let models = [radar_model("Approach").unwrap(); 2];
        let place = |time_s: f64| [150.0 * time_s, 30_000.0];
        // each radar has one plot a turn for them, and gives it to one, then to the other
        let track_of = |first: usize| {
            let mut track = Live::new(&plot(0.0, first, place(0.0), None), models[0]);
            for turn in 1..12 {
                let radar = (first + turn) % 2;
                let time_s = turn as f64 * 4.8 + radar as f64;
                assert!(track.refresh(&plot(time_s, radar, place(time_s), None), models[radar], false));
            }
            track
        };
        let (mut one, other) = (track_of(0), track_of(1));
        assert!(one.is_twin_of(&other, 54.0, &models));
        // both in one turn of the same radar
        let last_s = other.refresh_by(0).unwrap().time_s;
        assert!(one.refresh(&plot(last_s + 0.1, 0, place(one.last_plot_s), None), models[0], false));
        assert!(!one.is_twin_of(&other, 54.0, &models));
    }

    #[test]
    fn one_plot_far_aside_does_not_lead_a_track_away() {
        let place = |time_s: f64| [30_000.0, 40_000.0 - 185.0 * time_s];
        // at the eleventh turn something else comes back from behind it, and nothing from the aircraft
        let is_false = |time_s: f64| (time_s / 4.8).round() as u32 == 10;
        for gap_m in [800.0, 1200.0, 1600.0] {
            let found = |time_s: f64| if is_false(time_s) { [place(time_s)[0] - 300.0, place(time_s)[1] + gap_m] } else { place(time_s) };
            for count in 12..16 {
                let tracker = one_for_each_turn(count, |time_s| vec![Plot { false_per_m2: 3e-8, ..plot(time_s, 0, found(time_s), None) }]);
                let time_s = (count - 1) as f64 * 4.8;
                assert_eq!(numbers_and_codes(&tracker), [(4001, None)], "{gap_m} m, {count} turns");
                let away_m = distance_m(tracker.tracks[0].position_at(time_s), place(time_s));
                assert!(away_m < 200.0, "{gap_m} m, {count} turns: {away_m:.0} m");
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
