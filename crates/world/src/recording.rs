//! A recording: every object with its samples in time order, so that the state at any moment is found without playing what comes
//! before. Jumping therefore gives the same state as playing.

use crate::Flat;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ObjectId(pub u64);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Blue,
    Red,
    Neutral,
}

/// One line of the recording about one object. Never drawn: see `State`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sample {
    pub time_s: f64,
    pub position: Flat,
    pub altitude_m: f64,
    pub heading_deg: f64,
}

/// An object at one moment, between two samples.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct State {
    pub position: Flat,
    pub altitude_m: f64,
    pub heading_deg: f64,
    pub velocity_mps: Flat,
    pub climb_mps: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object {
    pub id: ObjectId,
    /// Its type: `Name` in ACMI ("F-16C_50").
    pub kind: String,
    /// `Pilot` in ACMI: a player's name or a callsign.
    pub pilot: String,
    pub group: String,
    pub side: Option<Side>,
    /// `Type` in ACMI, split at `+` ("Air", "Rotorcraft").
    pub tags: Vec<String>,
    /// Codes of its transponder, each with the second from which it answers with it, in time order. The four octal digits are read as
    /// written ("4201" is 4201); none: it keeps silent from then on.
    pub squawks: Vec<(f64, Option<u16>)>,
    /// In time order, never two at the same time.
    pub samples: Vec<Sample>,
    /// Landed for good, left, or its wreck is gone: no state from then on.
    pub removed_s: Option<f64>,
    /// It may still fall for a while after that.
    pub destroyed_s: Option<f64>,
}

/// Where nobody looks closely any more, an aircraft keeps one sample for each of these: in the tightest turn, 11 m from the truth.
const THINNED_AIRCRAFT_GAP_S: f64 = 1.0;
/// Same, for what only sails, rolls or stands.
const THINNED_OTHER_GAP_S: f64 = 10.0;

/// Two samples closer than this say nothing of the speed.
const MIN_SAMPLE_GAP_S: f64 = 1e-6;

impl Object {
    /// Where it is at a moment; none before its first sample and from `removed_s` on. After its last sample it stays there,
    /// without speed: recordings say nothing more of what no longer moves.
    pub fn state_at(&self, time_s: f64) -> Option<State> {
        if self.removed_s.is_some_and(|removed_s| time_s >= removed_s) {
            return None;
        }
        let next_index = self.samples.partition_point(|sample| sample.time_s <= time_s);
        let before = self.samples.get(next_index.checked_sub(1)?)?;
        if let Some(after) = self.samples.get(next_index) {
            return Some(state_between(before, after, time_s));
        }
        // on its very last sample it still has the speed that brought it there
        if time_s == before.time_s && let Some(previous) = next_index.checked_sub(2).and_then(|index| self.samples.get(index)) {
            return Some(state_between(previous, before, time_s));
        }
        Some(State {
            position: before.position,
            altitude_m: before.altitude_m,
            heading_deg: before.heading_deg,
            velocity_mps: [0.0, 0.0],
            climb_mps: 0.0,
        })
    }

    /// What its transponder says at a moment. Never what it will say later: nobody could know it.
    pub fn squawk_at(&self, time_s: f64) -> Option<u16> {
        let next_index = self.squawks.partition_point(|&(from_s, _)| from_s <= time_s);
        self.squawks.get(next_index.checked_sub(1)?)?.1
    }

    /// The end of what it does: destroyed or removed, whichever comes first.
    pub fn out_of_action_s(&self) -> Option<f64> {
        match (self.destroyed_s, self.removed_s) {
            (Some(destroyed_s), Some(removed_s)) => Some(destroyed_s.min(removed_s)),
            (destroyed_s, removed_s) => destroyed_s.or(removed_s),
        }
    }

    /// Takes in what is new about it: later samples and codes, and its description as it is now. Returns whether that one changed.
    fn add(&mut self, piece: Object) -> bool {
        let is_described_anew = (&self.kind, &self.pilot, &self.group, self.side, &self.tags) != (&piece.kind, &piece.pilot, &piece.group, piece.side, &piece.tags);
        if is_described_anew {
            (self.kind, self.pilot, self.group, self.side, self.tags) = (piece.kind, piece.pilot, piece.group, piece.side, piece.tags);
        }
        let is_later = self.samples.last().zip(piece.samples.first()).is_none_or(|(last, first)| first.time_s > last.time_s);
        self.samples.extend(piece.samples);
        if !is_later {
            order_samples(&mut self.samples);
        }
        if !piece.squawks.is_empty() {
            self.squawks.extend(piece.squawks);
            order_codes(&mut self.squawks);
        }
        (self.removed_s, self.destroyed_s) = (piece.removed_s, piece.destroyed_s);
        if let Some(removed_s) = self.removed_s {
            self.samples.truncate(self.samples.partition_point(|sample| sample.time_s <= removed_s));
        }
        is_described_anew
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|known| known == tag)
    }

    pub fn is_aircraft(&self) -> bool {
        self.has_tag("Air")
    }

    pub fn is_rotorcraft(&self) -> bool {
        self.has_tag("Rotorcraft")
    }
}

/// In time order; of several at the same time, the last one written.
pub fn order_samples(samples: &mut Vec<Sample>) {
    samples.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
    samples.dedup_by(|later, kept| {
        let is_same_time = later.time_s == kept.time_s;
        if is_same_time {
            *kept = *later;
        }
        is_same_time
    });
}

/// Same, and without those that repeat the one before: some programs write it at every frame.
pub fn order_codes(squawks: &mut Vec<(f64, Option<u16>)>) {
    squawks.sort_by(|a, b| a.0.total_cmp(&b.0));
    squawks.dedup_by(|later, kept| {
        let is_same_time = later.0 == kept.0;
        if is_same_time {
            *kept = *later;
        }
        is_same_time
    });
    squawks.dedup_by_key(|(_, code)| *code);
}

fn state_between(before: &Sample, after: &Sample, time_s: f64) -> State {
    let gap_s = after.time_s - before.time_s;
    let part = ((time_s - before.time_s) / gap_s).clamp(0.0, 1.0);
    // exact at both ends, which `before + (after - before) * part` is not
    let between = |from: f64, to: f64| from * (1.0 - part) + to * part;
    let rate = |from: f64, to: f64| if gap_s < MIN_SAMPLE_GAP_S { 0.0 } else { (to - from) / gap_s };
    let turn_deg = (after.heading_deg - before.heading_deg + 540.0).rem_euclid(360.0) - 180.0;
    let heading_deg = (before.heading_deg + turn_deg * part).rem_euclid(360.0);
    State {
        position: [between(before.position[0], after.position[0]), between(before.position[1], after.position[1])],
        altitude_m: between(before.altitude_m, after.altitude_m),
        // the remainder of a tiny negative number rounds up to 360 itself
        heading_deg: if heading_deg >= 360.0 { 0.0 } else { heading_deg },
        velocity_mps: [rate(before.position[0], after.position[0]), rate(before.position[1], after.position[1])],
        climb_mps: rate(before.altitude_m, after.altitude_m),
    }
}

impl Default for ObjectId {
    fn default() -> Self {
        ObjectId(0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EventKind {
    Destroyed,
    LeftArea,
    Landed,
    TakenOff,
    Message,
    Bookmark,
    Timeout,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub time_s: f64,
    pub kind: EventKind,
    pub objects: Vec<ObjectId>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub title: String,
    /// Second 0 of the recording, in seconds since 1970.
    pub start_unix_s: i64,
    pub duration_s: f64,
    /// In the order of their identifiers, each present once.
    pub objects: Vec<Object>,
    /// In time order.
    pub events: Vec<Event>,
    /// Places known both ways, a few kilometres apart: `[longitude, latitude]` in degrees, and flat. They tell how the flat map lies on
    /// the Earth (`picture::placement`).
    pub anchors: Vec<([f64; 2], Flat)>,
}

impl Recording {
    pub fn object(&self, id: ObjectId) -> Option<&Object> {
        self.objects.binary_search_by_key(&id, |object| object.id).ok().map(|index| &self.objects[index])
    }

    /// Takes in what came since: a piece holds the new samples, codes, events and anchors, and the objects they are about as they are
    /// now. Returns the objects that are new, or described otherwise than before.
    pub fn add(&mut self, piece: Recording) -> Vec<ObjectId> {
        self.title = piece.title;
        self.start_unix_s = piece.start_unix_s;
        self.duration_s = self.duration_s.max(piece.duration_s);
        self.anchors.extend(piece.anchors);
        if !piece.events.is_empty() {
            self.events.extend(piece.events);
            // stable: those of a same time stay in the order they came
            self.events.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
        }
        let mut described = Vec::new();
        let mut newcomers = Vec::new();
        for object in piece.objects {
            let id = object.id;
            let is_described_anew = match self.objects.binary_search_by_key(&id, |known| known.id) {
                Ok(index) => self.objects[index].add(object),
                Err(_) => {
                    newcomers.push(object);
                    true
                }
            };
            if is_described_anew {
                described.push(id);
            }
        }
        if !newcomers.is_empty() {
            self.objects.extend(newcomers);
            self.objects.sort_unstable_by_key(|object| object.id);
        }
        described
    }

    /// Between two moments, keeps only the samples that a picture of the past needs. A mission followed for hours would otherwise fill
    /// the memory.
    pub fn thin(&mut self, from_s: f64, to_s: f64) {
        for object in &mut self.objects {
            let least_gap_s = if object.is_aircraft() { THINNED_AIRCRAFT_GAP_S } else { THINNED_OTHER_GAP_S };
            let samples = &mut object.samples;
            let [start, end] = [from_s, to_s].map(|time_s| samples.partition_point(|sample| sample.time_s < time_s));
            let mut kept_s = start.checked_sub(1).map_or(f64::NEG_INFINITY, |index| samples[index].time_s);
            let mut write = start;
            for read in start..end {
                // the last one too: what follows is interpolated from it
                if samples[read].time_s - kept_s >= least_gap_s || read + 1 == end {
                    kept_s = samples[read].time_s;
                    samples[write] = samples[read];
                    write += 1;
                }
            }
            samples.drain(write..end.max(write));
        }
    }

    /// The reference point that this side gives its positions from, when the recording has one.
    pub fn bullseye(&self, side: Side) -> Option<Flat> {
        self.bullseye_object(side)?.samples.first().map(|sample| sample.position)
    }

    /// Empty when the recording gives it none.
    pub fn bullseye_name(&self, side: Side) -> &str {
        self.bullseye_object(side).map_or("", |bullseye| bullseye.kind.as_str())
    }

    fn bullseye_object(&self, side: Side) -> Option<&Object> {
        self.objects.iter().find(|object| object.side == Some(side) && object.has_tag("Bullseye"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(time_s: f64, east_m: f64, altitude_m: f64, heading_deg: f64) -> Sample {
        Sample { time_s, position: [east_m, -east_m], altitude_m, heading_deg }
    }

    fn aircraft() -> Object {
        Object {
            id: ObjectId(7),
            tags: vec!["Air".into(), "FixedWing".into()],
            samples: vec![sample(10.0, 0.0, 1000.0, 350.0), sample(12.0, 200.0, 1010.0, 10.0), sample(16.0, 200.0, 1010.0, 10.0)],
            ..Object::default()
        }
    }

    #[test]
    fn a_state_is_interpolated_between_its_samples() {
        let state = aircraft().state_at(11.0).unwrap();
        assert_eq!((state.position, state.altitude_m), ([100.0, -100.0], 1005.0));
        assert_eq!((state.velocity_mps, state.climb_mps), ([100.0, -100.0], 5.0));
        assert!(state.heading_deg < 1e-9, "by the short way through north: {}", state.heading_deg);
        assert_eq!(aircraft().state_at(10.5).unwrap().heading_deg, 355.0);
    }

    #[test]
    fn an_object_exists_from_its_first_sample_to_its_removal() {
        let mut object = aircraft();
        assert_eq!(object.state_at(9.99), None);
        assert_eq!(object.state_at(f64::NAN), None);
        assert_eq!(object.state_at(10.0).unwrap().position, [0.0, 0.0]);
        object.samples.pop();
        assert_eq!(object.state_at(12.0).unwrap().velocity_mps, [100.0, -100.0]);
        let left_there = object.state_at(500.0).unwrap();
        assert_eq!((left_there.position, left_there.velocity_mps), ([200.0, -200.0], [0.0, 0.0]));
        object.removed_s = Some(13.0);
        assert!(object.state_at(12.9).is_some());
        assert_eq!(object.state_at(13.0), None);
    }

    #[test]
    fn objects_are_found_by_identifier() {
        let with_id = |id| Object { id: ObjectId(id), ..aircraft() };
        let recording = Recording { objects: vec![with_id(2), with_id(7), with_id(40)], ..Recording::default() };
        assert_eq!(recording.object(ObjectId(40)).unwrap().id, ObjectId(40));
        assert!(recording.object(ObjectId(3)).is_none());
        assert!(aircraft().is_aircraft() && !aircraft().is_rotorcraft());
    }

    #[test]
    fn a_recording_grows_piece_by_piece() {
        let object = |id, samples: Vec<Sample>| Object { samples, ..Object { id: ObjectId(id), ..aircraft() } };
        let piece = |objects| Recording { objects, ..Recording::default() };
        let mut recording = Recording::default();
        assert_eq!(recording.add(piece(vec![object(7, vec![sample(0.0, 0.0, 0.0, 0.0), sample(2.0, 2.0, 0.0, 0.0)])])), [ObjectId(7)]);
        // another one before it, and a sample that comes late
        let late = object(7, vec![sample(1.0, 1.0, 0.0, 0.0), sample(3.0, 3.0, 0.0, 0.0)]);
        assert_eq!(recording.add(piece(vec![object(3, vec![sample(3.0, 0.0, 0.0, 0.0)]), late])), [ObjectId(3)]);
        let times_s: Vec<f64> = recording.object(ObjectId(7)).unwrap().samples.iter().map(|sample| sample.time_s).collect();
        assert_eq!((recording.objects[0].id, times_s), (ObjectId(3), vec![0.0, 1.0, 2.0, 3.0]));
        // renamed, then gone
        let renamed = Object { kind: "Su-27".into(), removed_s: Some(2.5), ..object(7, Vec::new()) };
        assert_eq!(recording.add(piece(vec![renamed.clone()])), [ObjectId(7)]);
        assert!(recording.add(piece(vec![renamed])).is_empty());
        assert_eq!(recording.object(ObjectId(7)).unwrap().samples.len(), 3);
    }

    #[test]
    fn old_samples_are_thinned_and_the_others_kept() {
        let samples = (0..100).map(|index| sample(f64::from(index) * 0.25, f64::from(index), 0.0, 90.0)).collect();
        let mut recording = Recording { objects: vec![Object { samples, ..aircraft() }], ..Recording::default() };
        let before = recording.objects[0].state_at(7.1).unwrap();
        recording.thin(0.0, 10.0);
        let samples = &recording.objects[0].samples;
        assert_eq!(samples.iter().filter(|sample| sample.time_s < 10.0).count(), 11);
        assert_eq!(samples.iter().filter(|sample| sample.time_s >= 10.0).count(), 60);
        let after = recording.objects[0].state_at(7.1).unwrap();
        assert!((after.position[0] - before.position[0]).abs() < 1e-9);
        let count = samples.len();
        recording.thin(0.0, 0.0);
        assert_eq!(recording.objects[0].samples.len(), count);
    }

    #[test]
    fn a_code_is_not_known_before_it_is_set() {
        let object = Object { squawks: vec![(10.0, Some(1200)), (60.0, Some(4201)), (90.0, None)], ..aircraft() };
        let codes = [9.9, 10.0, 59.9, 60.0, 90.0].map(|time_s| object.squawk_at(time_s));
        assert_eq!(codes, [None, Some(1200), Some(1200), Some(4201), None]);
    }

    #[test]
    fn a_wreck_is_out_of_action_before_it_is_gone() {
        let until_s = |destroyed_s, removed_s| Object { destroyed_s, removed_s, ..aircraft() }.out_of_action_s();
        assert_eq!([until_s(Some(12.0), Some(15.0)), until_s(None, Some(15.0)), until_s(None, None)], [Some(12.0), Some(15.0), None]);
    }

    #[test]
    fn each_side_has_its_own_bullseye() {
        let of = |id, side| Object { id: ObjectId(id), side: Some(side), tags: vec!["Navaid".into(), "Bullseye".into()], samples: vec![sample(0.0, id as f64, 0.0, 0.0)], ..Object::default() };
        let recording = Recording { objects: vec![aircraft(), of(8, Side::Red), of(9, Side::Blue)], ..Recording::default() };
        assert_eq!(recording.bullseye(Side::Blue), Some([9.0, -9.0]));
        assert_eq!((recording.bullseye(Side::Neutral), recording.bullseye_name(Side::Blue)), (None, ""));
    }
}
