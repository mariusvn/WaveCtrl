//! One radar of a side and what its beam passes, turn after turn: the very passages that the replay plays.

use crate::detection::{Antenna, Detector, Look};
use crate::engine::{OurModel, TURNS_TO_BE_GROUND};
use crate::model::RadarModel;
use crate::scan::{Beams, TICK_S};
use crate::sight::drop_m;
use crate::sites::working_periods;
use crate::stage::{Site as StageSite, entropy_of, is_flyer, radars_of};
use crate::stand::Stand;
use picture::geometry::{bearing_deg, distance_m};
use std::cmp::Ordering;
use std::sync::Arc;
use wave::body::{Body, body_of};
use world::{Mount, Object, ObjectId, Side, State, Station, Terrain, World};

/// One radar of a side.
pub struct Site<'a> {
    world: &'a World,
    site: StageSite,
    /// Among those of its side.
    number: usize,
}

/// A radar where it stands at a moment: all that its pictures depend on, without the world.
#[derive(Clone)]
pub struct Post {
    pub(super) number: usize,
    pub(super) model: &'static RadarModel,
    pub(super) station: Station,
    pub(super) stand: Arc<Stand>,
    pub(super) beams: Beams,
    pub(super) antenna: Antenna,
}

impl PartialEq for Post {
    fn eq(&self, other: &Post) -> bool {
        (self.number, self.antenna) == (other.number, other.antenna) && Arc::ptr_eq(&self.stand, &other.stand)
    }
}

/// An aircraft when a beam passed over it. The truth: it only serves to work out what the radar received, but in an `EchoStudy`.
#[derive(Clone)]
pub struct Passage {
    pub time_s: f64,
    pub bearing_deg: f64,
    pub(super) post: Arc<Post>,
    /// Turns of the radar since second 0.
    turn: u64,
    pub(super) antenna: Antenna,
    pub(super) state: State,
    entropy: u64,
    body: Body,
    /// What a look asks of it, and nothing more.
    aircraft: Arc<Object>,
    /// Those that the receiver may mix with it; empty unless they were asked.
    neighbours: Vec<Passage>,
}

impl PartialEq for Passage {
    fn eq(&self, other: &Passage) -> bool {
        (self.time_s, self.entropy, self.antenna, self.state) == (other.time_s, other.entropy, other.antenna, other.state)
            && self.aircraft.squawks == other.aircraft.squawks
            && self.neighbours == other.neighbours
            && Arc::ptr_eq(&self.post.stand, &other.post.stand)
    }
}

impl Passage {
    pub(super) fn look<'a>(&'a self, terrain: &'a Terrain) -> Look<'a> {
        Look {
            time_s: self.time_s,
            turn: self.turn,
            entropy: self.entropy,
            radar: self.post.number,
            station: &self.post.station,
            model: self.post.model,
            antenna: self.antenna,
            aircraft: &self.aircraft,
            state: &self.state,
            body: self.body,
            stand: &self.post.stand,
            terrain,
        }
    }

    /// Itself and its neighbours as the replay gives them to the detector, and its place among them.
    pub(super) fn looks<'a>(&'a self, terrain: &'a Terrain) -> (Vec<Look<'a>>, usize) {
        let mut all: Vec<&Passage> = std::iter::once(self).chain(&self.neighbours).collect();
        all.sort_by(|a, b| a.order(b));
        let own = all.iter().position(|passage| std::ptr::eq(*passage, self)).expect("it is among them");
        (all.into_iter().map(|passage| passage.look(terrain)).collect(), own)
    }

    /// That of the replay: nothing may depend on the order of the recording.
    fn order(&self, other: &Passage) -> Ordering {
        let values = |passage: &Passage| {
            let State { position, altitude_m, heading_deg, .. } = passage.state;
            [passage.time_s, position[0], position[1], altitude_m, heading_deg]
        };
        let pairs = values(self).into_iter().zip(values(other));
        pairs.map(|(a, b)| a.total_cmp(&b)).find(|order| order.is_ne()).unwrap_or(Ordering::Equal)
    }

    /// Along the ray.
    pub(super) fn range_m(&self) -> f64 {
        let ground_m = distance_m(self.antenna.position, self.state.position);
        ground_m.hypot(self.state.altitude_m - self.antenna.altitude_m - drop_m(ground_m))
    }
}

impl<'a> Site<'a> {
    /// The one that the picture of that moment has at the index `radar`.
    pub fn of_picture(world: &'a World, side: Side, radar: usize, time_s: f64) -> Option<Site<'a>> {
        let objects = &world.recording.objects;
        // as `Stage` counts them
        let mut number = 0;
        let mut known = 0;
        for station in world.stations.iter().filter(|station| station.side == side) {
            let carrier = match station.mount {
                Mount::Fixed { .. } => None,
                Mount::Object { id, .. } => match objects.iter().position(|object| object.id == id) {
                    Some(index) => Some(index),
                    None => continue,
                },
            };
            for (model, station) in radars_of(station) {
                let is_there = carrier.is_none_or(|index| working_periods(model, &objects[index]).first().is_some_and(|&(from_s, _)| from_s <= time_s));
                if is_there && known == radar {
                    return Some(Site { world, site: StageSite::new(world, station, model, carrier, number), number });
                }
                known += usize::from(is_there);
                number += 1;
            }
        }
        None
    }

    /// Where it stands at a moment; none when it does not work.
    pub fn post(&self, time_s: f64) -> Option<Arc<Post>> {
        let StageSite { station, model, beams, .. } = &self.site;
        let antenna = self.site.antenna_at(self.world, time_s)?;
        Some(Arc::new(Post { number: self.number, model, station: station.clone(), stand: self.site.stand_at(time_s).clone(), beams: *beams, antenna }))
    }

    /// Turns are counted from the start of the recording, each from the moment when the beam passes north.
    pub fn turn_at(&self, time_s: f64) -> i64 {
        self.site.beams.turn_from_north(time_s)
    }

    pub fn north_s(&self, turn: i64) -> f64 {
        self.site.beams.north_s(turn)
    }

    /// Every aircraft that the beam passed in that turn, until a moment.
    pub fn passages(&self, turn: i64, until_s: f64) -> Vec<Passage> {
        let (from_s, to_s) = (self.north_s(turn).max(0.0), self.north_s(turn + 1));
        let Some(post) = self.post(from_s.min(until_s)).or_else(|| self.post(to_s.min(until_s))) else { return Vec::new() };
        let objects = 0..self.world.recording.objects.len();
        let mut passages: Vec<Passage> = objects.filter_map(|index| self.passage(&post, index, from_s, to_s)).filter(|passage| passage.time_s <= until_s).collect();
        passages.sort_by(|a, b| a.order(b));
        passages
    }

    /// One aircraft with its neighbours, in each of the last `count` turns until a moment: the oldest first.
    pub fn passages_over(&self, aircraft: ObjectId, count: usize, until_s: f64) -> Vec<Passage> {
        let Some(index) = self.world.recording.objects.iter().position(|object| object.id == aircraft) else { return Vec::new() };
        let last = self.turn_at(until_s);
        let mut passages = Vec::with_capacity(count + 1);
        for turn in last - count as i64..=last {
            let (from_s, to_s) = (self.north_s(turn).max(0.0), self.north_s(turn + 1));
            let passage = self.post(from_s.min(until_s)).and_then(|post| self.passage(&post, index, from_s, to_s));
            passages.extend(passage.filter(|passage| passage.time_s <= until_s));
        }
        passages.drain(..passages.len().saturating_sub(count));
        for passage in &mut passages {
            passage.neighbours = self.neighbours(passage, index);
        }
        passages
    }

    /// Those that the replay looks at together with that one.
    fn neighbours(&self, passage: &Passage, own: usize) -> Vec<Passage> {
        let beams = &self.site.beams;
        let near = OurModel.neighbourhood(self.site.model);
        let (near_s, half_turn_s) = (beams.crossing_s(near.across_deg), beams.turn_s / 2.0);
        // what moves in the time between two passages, and the bearings that the beam goes over meanwhile
        const MARGIN_M: f64 = 1000.0;
        let widest_m = near.along_m + near.across_deg.to_radians() * passage.range_m() + MARGIN_M;
        let mut taken = vec![own];
        let mut group = vec![passage.clone()];
        let mut done = 0;
        while done < group.len() {
            for (index, object) in self.world.recording.objects.iter().enumerate() {
                let centre = &group[done];
                let is_far = || object.state_at(centre.time_s).is_none_or(|state| distance_m(state.position, centre.state.position) > widest_m);
                if taken.contains(&index) || !is_flyer(object) || is_far() {
                    continue;
                }
                let Some(other) = self.passage(&passage.post, index, centre.time_s - half_turn_s, centre.time_s + half_turn_s) else { continue };
                let aside_deg = (other.bearing_deg - centre.bearing_deg + 180.0).rem_euclid(360.0) - 180.0;
                let is_near = (other.time_s - centre.time_s).abs() <= near_s
                    && (other.range_m() - centre.range_m()).abs() <= near.along_m
                    && aside_deg.abs() <= beams.spacing_deg / 2.0;
                if is_near {
                    taken.push(index);
                    group.push(other);
                }
            }
            done += 1;
        }
        group.split_off(1)
    }

    /// When the beam goes over an aircraft between two moments a turn apart at most, to the last bit of what the replay finds.
    fn passage(&self, post: &Arc<Post>, index: usize, from_s: f64, to_s: f64) -> Option<Passage> {
        let object = &self.world.recording.objects[index];
        // a radar aircraft does not see itself
        if !is_flyer(object) || self.site.carrier == Some(index) {
            return None;
        }
        let beams = &self.site.beams;
        let ahead_deg = |time_s: f64| {
            let (antenna, state) = (self.site.antenna_at(self.world, time_s)?, object.state_at(time_s)?);
            let bearing_deg = bearing_deg(antenna.position, state.position) - beams.origin_deg(antenna.facing_deg);
            Some(beams.ahead_deg(bearing_deg, beams.beam_deg(time_s)))
        };
        // it moves little while the beam comes to it: a few times are enough
        let is_there = |time_s: &f64| ahead_deg(*time_s).is_some();
        let mut met_s = [0.0, 0.5, 0.999].map(|part| from_s + (to_s - from_s) * part).into_iter().find(is_there)?;
        for _ in 0..4 {
            met_s += beams.crossing_s(ahead_deg(met_s)?);
            if met_s < from_s {
                met_s += beams.turn_s;
            } else if met_s >= to_s {
                met_s -= beams.turn_s;
            }
        }
        // the replay judges at the ends of a step, and takes the beam to go evenly in between
        let steps = i64::from(beams.steps_in_a_tick());
        let step_s = TICK_S / steps as f64;
        let nearest = (met_s / step_s).floor() as i64;
        let end_s = |step: i64, side: i64| (step.div_euclid(steps) as f64 + (step.rem_euclid(steps) + side) as f64 / steps as f64) * TICK_S;
        let time_s = (nearest - 1..=nearest + 1).filter(|step| *step >= 0).find_map(|step| {
            let start_s = end_s(step, 0);
            let (before_deg, after_deg) = (ahead_deg(start_s)?, ahead_deg(end_s(step, 1))?);
            let is_passed = (0.0..beams.spacing_deg / 4.0).contains(&before_deg) && after_deg < 0.0;
            is_passed.then(|| start_s + step_s * before_deg / (before_deg - after_deg))
        })?;
        if !(from_s..to_s).contains(&time_s) {
            return None;
        }
        let (antenna, state) = (self.site.antenna_at(self.world, time_s)?, object.state_at(time_s)?);
        let bearing_deg = bearing_deg(antenna.position, state.position);
        if !beams.covers(bearing_deg, antenna.facing_deg) {
            return None;
        }
        let post = if Arc::ptr_eq(self.site.stand_at(time_s), &post.stand) { post.clone() } else { self.post(time_s)? };
        let aircraft = Arc::new(remembered(object, time_s - TURNS_TO_BE_GROUND * beams.turn_s));
        let (turn, entropy, body) = (beams.turn(time_s), entropy_of(object), body_of(&object.kind, &object.tags));
        Some(Passage { time_s, bearing_deg, post, turn, antenna, state, entropy, body, aircraft, neighbours: Vec::new() })
    }
}

/// What a look asks of an aircraft besides its state: what it is, its codes, and where it was first and at that moment.
fn remembered(object: &Object, then_s: f64) -> Object {
    let next = object.samples.partition_point(|sample| sample.time_s <= then_s);
    let around = next.saturating_sub(1)..(next + 1).min(object.samples.len());
    let first = object.samples.first().filter(|_| around.start > 0);
    Object {
        kind: object.kind.clone(),
        side: object.side,
        tags: object.tags.clone(),
        squawks: object.squawks.clone(),
        samples: first.into_iter().chain(&object.samples[around.clone()]).copied().collect(),
        removed_s: object.removed_s,
        ..Object::default()
    }
}
