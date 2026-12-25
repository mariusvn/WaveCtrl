//! Reader of ACMI 2.x, Tacview's text format (PLAN.md, 6).
//!
//! What the format leaves open is settled so:
//! - Frames may come out of order: samples are sorted by time, and the last one written wins for a same time. "Unchanged" fields of
//!   `T` are those of the line before in the file, not in time.
//! - After a frame line that cannot be read, positions are skipped until the next frame, since their time is unknown. Everything
//!   else is kept, at the time of the frame before.
//! - An object holds one name, type and side for its whole life: the last one written that is not empty. Its codes keep their times,
//!   and an empty one means that its transponder was switched off.
//! - Second 0 is the first frame, not `ReferenceTime`: a program that joins a mission of six hours writes `#21600` first.
//! - An identifier used again after its removal is another object. Identifiers must stay unique, so the newcomer receives one that
//!   the file does not use, counted down from the largest.
//! - Objects that never had a position are left out.
//! - Positions without `U|V` go through `projection`, around the reference point of the file, or around the first position when
//!   there is no reference. Should a file mix both kinds, a place given in both ties them together.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use world::{Event, EventKind, Flat, Object, ObjectId, Recording, Sample, Side};

use crate::projection::{Geographic, TangentPlane};
use crate::{Damage, Loaded, MAX_DAMAGES_KEPT};

const HEADER: &str = "FileType=text/acmi/tacview";

// Beyond these a number is damage, not a position; they also keep all later arithmetic finite.
const MAX_FLAT_M: f64 = 1e8;
const MAX_ALTITUDE_M: f64 = 1e7;
const MAX_ANGLE_DEG: f64 = 1e4;
/// Four months.
const MAX_TIME_S: f64 = 1e7;
/// A frame that comes later than this after the one before is damage, unless the next one agrees with it.
const LONGEST_SILENCE_S: f64 = 6.0 * 3600.0;

/// One anchor for each cell of this size, in degrees: some 5 km.
const ANCHOR_CELL_DEG: f64 = 0.05;
const MAX_ANCHORS: usize = 512;

/// Without a heading in the source, a shorter move between samples does not tell where the nose points.
const MIN_MOVE_FOR_HEADING_M: f64 = 1.0;

type Reason = &'static str;

pub fn parse(bytes: &[u8]) -> Result<Loaded, String> {
    let mut lines = Lines::new(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).peekable();
    if !lines.next().is_some_and(|(_, line)| line.trim_ascii() == HEADER.as_bytes()) {
        return Err(format!("this is not an ACMI recording: its first line is not {HEADER}"));
    }
    if let Some(version) = lines.peek().and_then(|(_, line)| line.strip_prefix(b"FileVersion=")) {
        let version = version.trim_ascii();
        if version != b"2" && !version.starts_with(b"2.") {
            return Err(format!("ACMI version {} is not supported, only 2.x is", String::from_utf8_lossy(version)));
        }
        lines.next();
    }

    let mut reader = Reader { is_time_known: true, ..Reader::default() };
    let mut damages = Vec::new();
    let mut damage_count = 0;
    for (line_number, line) in lines {
        // a pilot's name cut in the middle of a letter must not cost the whole line
        if let Err(reason) = reader.read_line(&String::from_utf8_lossy(line)) {
            damage_count += 1;
            if damages.len() < MAX_DAMAGES_KEPT {
                damages.push(Damage { line: line_number, reason: reason.into() });
            }
        }
    }
    Ok(Loaded { recording: reader.finish(), damages, damage_count })
}

/// Lines with the number of the first one they come from: a backslash at the end of a line continues it on the next.
struct Lines<'a> {
    rest: &'a [u8],
    next_number: usize,
}

impl<'a> Lines<'a> {
    fn new(bytes: &'a [u8]) -> Lines<'a> {
        Lines { rest: bytes, next_number: 1 }
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = (usize, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let text = self.rest;
        let number = self.next_number;
        let is_comment = text.starts_with(b"//");
        let mut searched_from = 0;
        let end = loop {
            let Some(offset) = text[searched_from..].iter().position(|&byte| byte == b'\n') else {
                break text.len();
            };
            self.next_number += 1;
            let line_end = searched_from + offset;
            if is_comment || !is_continued(&text[searched_from..line_end]) {
                break line_end;
            }
            searched_from = line_end + 1;
        };
        self.rest = text.get(end + 1..).unwrap_or_default();
        Some((number, &text[..end]))
    }
}

fn is_continued(line: &[u8]) -> bool {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    // two backslashes are one written backslash, which continues nothing
    line.iter().rev().take_while(|&&byte| byte == b'\\').count() % 2 == 1
}

/// Last known fields of `T`, since an empty one means unchanged.
#[derive(Default)]
struct Cursor {
    longitude_deg: Option<f64>,
    latitude_deg: Option<f64>,
    altitude_m: Option<f64>,
    yaw_deg: Option<f64>,
    east_m: Option<f64>,
    north_m: Option<f64>,
    heading_deg: Option<f64>,
    /// The last position came with `U|V`, not with longitude and latitude alone.
    is_flat: bool,
}

/// One object between its appearance and its removal.
#[derive(Default)]
struct Life {
    object: Object,
    cursor: Cursor,
    /// Indexes of the samples whose position is still `[longitude, latitude]`, relative to the reference point.
    geographic_samples: Vec<usize>,
    colour_side: Option<Side>,
    coalition_side: Option<Side>,
    /// The cell it was last in: a look at the anchors for each line would cost.
    anchor_cell: Option<(i32, i32)>,
    /// Its identifier belonged to an object removed before.
    is_newcomer: bool,
}

enum Subject {
    Life(usize),
    /// Named by an event, never described.
    Unknown(ObjectId),
}

#[derive(Default)]
struct Reader {
    lives: Vec<Life>,
    /// The latest life of each identifier of the file.
    latest_lives: HashMap<u64, usize>,
    events: Vec<(Event, Vec<Subject>)>,
    time_s: f64,
    is_time_known: bool,
    /// The earliest one.
    first_frame_s: Option<f64>,
    /// The time of a frame that came too long after the one before.
    doubtful_frame_s: Option<f64>,
    title: String,
    /// `ReferenceTime`.
    reference_unix_s: i64,
    reference: Geographic,
    /// A place known both ways, before the reference is added.
    anchor: Option<(Geographic, Flat)>,
    /// Places by cell, before the reference is added, with their flat position when the file gives it.
    anchors: BTreeMap<(i32, i32), (Geographic, Option<Flat>)>,
}

impl Reader {
    fn read_line(&mut self, line: &str) -> Result<(), Reason> {
        let line = line.trim();
        match line.as_bytes() {
            [] | [b'/', b'/', ..] => return Ok(()),
            [b'#', ..] => return self.start_frame(&line[1..]),
            [b'-', ..] => return self.remove(&line[1..]),
            _ => {}
        }
        let (id, properties) = line.split_once(',').ok_or("neither a frame, nor a removal, nor an object")?;
        match parse_id(id)? {
            0 => self.read_global_properties(properties),
            id => {
                // read whole before anything is applied: a damaged line changes nothing
                let update = ObjectUpdate::parse(properties)?;
                self.apply(id, &update);
                Ok(())
            }
        }
    }

    fn start_frame(&mut self, time: &str) -> Result<(), Reason> {
        self.is_time_known = false;
        let time_s = parse_number(time, MAX_TIME_S)?.ok_or("a frame without its time")?;
        let is_after_silence = |before_s: f64| time_s - before_s > LONGEST_SILENCE_S;
        let is_confirmed = self.doubtful_frame_s.is_some_and(|doubtful_s| time_s >= doubtful_s && !is_after_silence(doubtful_s));
        if self.first_frame_s.is_some() && is_after_silence(self.time_s) && !is_confirmed {
            self.doubtful_frame_s = Some(time_s);
            return Err("a frame hours after the one before");
        }
        self.doubtful_frame_s = None;
        // turns -0 into 0, which sorting would otherwise tell apart
        self.time_s = time_s + 0.0;
        self.is_time_known = true;
        self.first_frame_s = Some(self.first_frame_s.map_or(self.time_s, |first_s| first_s.min(self.time_s)));
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), Reason> {
        let id = parse_id(id.split(',').next().unwrap_or(id))?;
        if let Some(&index) = self.latest_lives.get(&id) {
            let removed_s = &mut self.lives[index].object.removed_s;
            *removed_s = Some(removed_s.map_or(self.time_s, |known_s| known_s.min(self.time_s)));
        }
        Ok(())
    }

    fn read_global_properties(&mut self, properties: &str) -> Result<(), Reason> {
        for property in Properties(properties) {
            let (key, value) = property?;
            match key {
                "ReferenceTime" => self.reference_unix_s = parse_unix_s(value).ok_or("a date that cannot be read")?,
                "ReferenceLongitude" => self.reference[0] = parse_number(value, MAX_ANGLE_DEG)?.unwrap_or(0.0),
                "ReferenceLatitude" => self.reference[1] = parse_number(value, MAX_ANGLE_DEG)?.unwrap_or(0.0),
                "Title" => self.title = unescaped(value).into_owned(),
                "Event" => self.read_event(value),
                _ => {}
            }
        }
        Ok(())
    }

    /// `Kind|id|id|…|text`. Kinds unknown here are left out: the format grows.
    fn read_event(&mut self, value: &str) {
        let (kind, mut rest) = value.split_once('|').unwrap_or((value, ""));
        let kind = match kind.trim() {
            "Destroyed" => EventKind::Destroyed,
            "LeftArea" => EventKind::LeftArea,
            "Landed" => EventKind::Landed,
            "TakenOff" => EventKind::TakenOff,
            "Message" => EventKind::Message,
            "Bookmark" => EventKind::Bookmark,
            "Timeout" => EventKind::Timeout,
            _ => return,
        };
        let mut subjects = Vec::new();
        while let Some((field, after)) = rest.split_once('|') {
            if !field.trim().is_empty() {
                // the text has begun, and holds a bar
                let Ok(id) = parse_id(field) else { break };
                subjects.push(self.subject(id));
            }
            rest = after;
        }
        // some programs leave out the bar before an empty text
        let is_about_objects =
            matches!(kind, EventKind::Destroyed | EventKind::LeftArea | EventKind::Landed | EventKind::TakenOff);
        if is_about_objects && subjects.is_empty() && let Ok(id) = parse_id(rest) {
            subjects.push(self.subject(id));
            rest = "";
        }
        if kind == EventKind::Destroyed && let Some(Subject::Life(index)) = subjects.first() {
            self.lives[*index].object.destroyed_s.get_or_insert(self.time_s);
        }
        let event = Event { time_s: self.time_s, kind, objects: Vec::new(), text: unescaped(rest).into_owned() };
        self.events.push((event, subjects));
    }

    fn subject(&self, id: u64) -> Subject {
        self.latest_lives.get(&id).map_or(Subject::Unknown(ObjectId(id)), |&index| Subject::Life(index))
    }

    fn apply(&mut self, id: u64, update: &ObjectUpdate) {
        let time_s = self.time_s;
        let known_index = self.latest_lives.get(&id).copied();
        let current_index = known_index
            .filter(|&index| self.lives[index].object.removed_s.is_none_or(|removed_s| time_s < removed_s));
        let index = current_index.unwrap_or_else(|| {
            let object = Object { id: ObjectId(id), ..Object::default() };
            self.lives.push(Life { object, is_newcomer: known_index.is_some(), ..Life::default() });
            self.latest_lives.insert(id, self.lives.len() - 1);
            self.lives.len() - 1
        });
        let life = &mut self.lives[index];

        if let Some(transform) = &update.transform {
            life.cursor.follow(transform);
            if self.anchor.is_none() {
                self.anchor = life.cursor.geographic().zip(life.cursor.flat());
            }
            // a flat position that this line does not renew says nothing of its place
            if let Some(place) = life.cursor.geographic()
                && (transform.has_flat_fields || !life.cursor.is_flat)
            {
                let cell = (cell_of(place[0]), cell_of(place[1]));
                if life.anchor_cell != Some(cell) && self.anchors.len() < MAX_ANCHORS {
                    let flat = if life.cursor.is_flat { life.cursor.flat() } else { None };
                    self.anchors.entry(cell).or_insert((place, flat));
                }
                life.anchor_cell = Some(cell);
            }
            if self.is_time_known {
                life.add_sample(time_s);
            }
        }
        let object = &mut life.object;
        set_text(&mut object.kind, update.name);
        set_text(&mut object.pilot, update.pilot);
        set_text(&mut object.group, update.group);
        if let Some(tags) = update.tags.map(unescaped).filter(|tags| !tags.is_empty()) {
            let tags = tags.split('+').map(str::trim).filter(|tag| !tag.is_empty());
            object.tags = tags.map(String::from).collect();
        }
        if let Some(squawk) = update.squawk.and_then(parse_squawk) {
            object.squawks.push((time_s, squawk));
        }
        life.colour_side = update.colour.and_then(side_of_colour).or(life.colour_side);
        life.coalition_side = update.coalition.and_then(side_of_coalition).or(life.coalition_side);
    }

    fn finish(mut self) -> Recording {
        let anchors = self.flatten_positions();
        // whole seconds, as the date is
        let start_s = self.first_frame_s.unwrap_or(0.0).floor();
        let mut newcomer_id = u64::MAX;
        for life in &mut self.lives {
            life.start_at(start_s);
            life.tidy();
            if life.is_newcomer {
                while self.latest_lives.contains_key(&newcomer_id) {
                    newcomer_id -= 1;
                }
                life.object.id = ObjectId(newcomer_id);
                newcomer_id -= 1;
            }
        }

        let lives = &self.lives;
        let mut events: Vec<Event> = self
            .events
            .into_iter()
            .map(|(event, subjects)| {
                let id_of = |subject| match subject {
                    Subject::Life(index) => lives[index].object.id,
                    Subject::Unknown(id) => id,
                };
                Event { time_s: (event.time_s - start_s).max(0.0), objects: subjects.into_iter().map(id_of).collect(), ..event }
            })
            .collect();
        events.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));

        let mut objects: Vec<Object> =
            self.lives.into_iter().map(|life| life.object).filter(|object| !object.samples.is_empty()).collect();
        objects.sort_unstable_by_key(|object| object.id);
        let ends_s = objects.iter().flat_map(|object| [object.samples.last().map(|sample| sample.time_s), object.removed_s]).flatten();
        let duration_s = ends_s.chain(events.last().map(|event| event.time_s)).fold(0.0, f64::max);
        Recording { title: self.title, start_unix_s: self.reference_unix_s + start_s as i64, duration_s, objects, events, anchors }
    }

    /// Returns the anchors of the recording.
    fn flatten_positions(&mut self) -> Vec<(Geographic, Flat)> {
        let reference = self.reference;
        let absolute = |place: Geographic| [place[0] + reference[0], place[1] + reference[1]];
        let places = std::mem::take(&mut self.anchors).into_values();
        let first_position =
            self.lives.iter().find_map(|life| life.geographic_samples.first().map(|&index| life.object.samples[index].position));
        let Some(first_position) = first_position else {
            return places.filter_map(|(place, flat)| Some((absolute(place), flat?))).collect();
        };
        let origin = if reference != [0.0, 0.0] {
            reference
        } else {
            self.anchor.map_or(first_position, |(place, _)| place)
        };
        let plane = TangentPlane::new(origin);
        let shift = self.anchor.map_or([0.0, 0.0], |(place, flat)| {
            let projected = plane.flat_of(absolute(place));
            [flat[0] - projected[0], flat[1] - projected[1]]
        });
        let on_plane = |place: Geographic| {
            let projected = plane.flat_of(absolute(place));
            [projected[0] + shift[0], projected[1] + shift[1]]
        };
        for life in &mut self.lives {
            for &index in &life.geographic_samples {
                let sample = &mut life.object.samples[index];
                sample.position = on_plane(sample.position);
            }
        }
        // what the source says of its own map is worth more than our plane
        let is_given = self.anchor.is_some();
        places.filter_map(|(place, flat)| Some((absolute(place), if is_given { flat? } else { on_plane(place) }))).collect()
    }
}

impl Cursor {
    fn follow(&mut self, transform: &Transform) {
        if transform.east_m.is_some() || transform.north_m.is_some() {
            self.is_flat = true;
        } else if !transform.has_flat_fields && (transform.longitude_deg.is_some() || transform.latitude_deg.is_some()) {
            self.is_flat = false;
        }
        self.longitude_deg = transform.longitude_deg.or(self.longitude_deg);
        self.latitude_deg = transform.latitude_deg.or(self.latitude_deg);
        self.altitude_m = transform.altitude_m.or(self.altitude_m);
        self.yaw_deg = transform.yaw_deg.or(self.yaw_deg);
        self.east_m = transform.east_m.or(self.east_m);
        self.north_m = transform.north_m.or(self.north_m);
        self.heading_deg = transform.heading_deg.or(self.heading_deg);
    }

    fn geographic(&self) -> Option<Geographic> {
        Some([self.longitude_deg?, self.latitude_deg?])
    }

    fn flat(&self) -> Option<Flat> {
        Some([self.east_m?, self.north_m?])
    }
}

impl Life {
    fn add_sample(&mut self, time_s: f64) {
        let position = if self.cursor.is_flat { self.cursor.flat() } else { self.cursor.geographic() };
        let Some(position) = position else { return };
        if !self.cursor.is_flat {
            self.geographic_samples.push(self.object.samples.len());
        }
        self.object.samples.push(Sample {
            time_s,
            position,
            altitude_m: self.cursor.altitude_m.unwrap_or(0.0),
            // not a number until `fill_headings`, when the source gives none
            heading_deg: self.cursor.heading_deg.or(self.cursor.yaw_deg).map_or(f64::NAN, normalised_heading_deg),
        });
    }

    /// Counts its times from another second. What came before the first frame belongs to it.
    fn start_at(&mut self, start_s: f64) {
        let object = &mut self.object;
        let samples = object.samples.iter_mut().map(|sample| &mut sample.time_s);
        let codes = object.squawks.iter_mut().map(|(from_s, _)| from_s);
        for time_s in samples.chain(codes).chain(&mut object.removed_s).chain(&mut object.destroyed_s) {
            *time_s = (*time_s - start_s).max(0.0);
        }
    }

    fn tidy(&mut self) {
        let samples = &mut self.object.samples;
        samples.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
        samples.dedup_by(|later, kept| {
            let is_same_time = later.time_s == kept.time_s;
            if is_same_time {
                *kept = *later;
            }
            is_same_time
        });
        if let Some(removed_s) = self.object.removed_s {
            samples.retain(|sample| sample.time_s <= removed_s);
        }
        fill_headings(samples);
        let squawks = &mut self.object.squawks;
        squawks.sort_by(|a, b| a.0.total_cmp(&b.0));
        squawks.dedup_by(|later, kept| {
            let is_same_time = later.0 == kept.0;
            if is_same_time {
                *kept = *later;
            }
            is_same_time
        });
        // some programs write it at every frame
        squawks.dedup_by_key(|(_, code)| *code);
        self.object.side = self.colour_side.or(self.coalition_side);
    }
}

fn fill_headings(samples: &mut [Sample]) {
    if !samples.iter().any(|sample| sample.heading_deg.is_nan()) {
        return;
    }
    let mut heading_deg = f64::NAN;
    for index in 0..samples.len() {
        if samples[index].heading_deg.is_nan() {
            let from = samples[index.saturating_sub(1)].position;
            let to = samples[(index + 1).min(samples.len() - 1)].position;
            let (east_m, north_m) = (to[0] - from[0], to[1] - from[1]);
            if east_m.hypot(north_m) >= MIN_MOVE_FOR_HEADING_M {
                heading_deg = normalised_heading_deg(east_m.atan2(north_m).to_degrees());
            }
            samples[index].heading_deg = heading_deg;
        } else {
            heading_deg = samples[index].heading_deg;
        }
    }
    // before it first moved, an object already pointed where it then went
    let first_known_deg = samples.iter().map(|sample| sample.heading_deg).find(|heading_deg| !heading_deg.is_nan());
    for sample in samples.iter_mut().take_while(|sample| sample.heading_deg.is_nan()) {
        sample.heading_deg = first_known_deg.unwrap_or(0.0);
    }
}

fn normalised_heading_deg(heading_deg: f64) -> f64 {
    let turned_deg = heading_deg.rem_euclid(360.0);
    // the remainder of a tiny negative number rounds up to 360 itself
    if turned_deg >= 360.0 { 0.0 } else { turned_deg }
}

/// The properties of one line that matter here, as written.
#[derive(Default)]
struct ObjectUpdate<'a> {
    transform: Option<Transform>,
    name: Option<&'a str>,
    pilot: Option<&'a str>,
    group: Option<&'a str>,
    tags: Option<&'a str>,
    colour: Option<&'a str>,
    coalition: Option<&'a str>,
    squawk: Option<&'a str>,
}

impl<'a> ObjectUpdate<'a> {
    fn parse(properties: &'a str) -> Result<ObjectUpdate<'a>, Reason> {
        let mut update = ObjectUpdate::default();
        for property in Properties(properties) {
            let (key, value) = property?;
            match key {
                "T" => update.transform = Some(Transform::parse(value)?),
                "Name" => update.name = Some(value),
                "Pilot" => update.pilot = Some(value),
                "Group" => update.group = Some(value),
                "Type" => update.tags = Some(value),
                "Color" => update.colour = Some(value),
                "Coalition" => update.coalition = Some(value),
                "Squawk" => update.squawk = Some(value),
                _ => {}
            }
        }
        Ok(update)
    }
}

struct Transform {
    longitude_deg: Option<f64>,
    latitude_deg: Option<f64>,
    altitude_m: Option<f64>,
    yaw_deg: Option<f64>,
    east_m: Option<f64>,
    north_m: Option<f64>,
    heading_deg: Option<f64>,
    /// It has room for `U|V`, even when both are empty because unchanged.
    has_flat_fields: bool,
}

impl Transform {
    fn parse(value: &str) -> Result<Transform, Reason> {
        const WRONG_COUNT: Reason = "a position has 3, 5, 6 or 9 fields";
        let mut fields = [""; 9];
        let mut count = 0;
        for field in value.split('|') {
            *fields.get_mut(count).ok_or(WRONG_COUNT)? = field;
            count += 1;
        }
        let (yaw, east, north, heading) = match count {
            3 => ("", "", "", ""),
            5 => ("", fields[3], fields[4], ""),
            6 => (fields[5], "", "", ""),
            9 => (fields[5], fields[6], fields[7], fields[8]),
            _ => return Err(WRONG_COUNT),
        };
        Ok(Transform {
            longitude_deg: parse_number(fields[0], MAX_ANGLE_DEG)?,
            latitude_deg: parse_number(fields[1], MAX_ANGLE_DEG)?,
            altitude_m: parse_number(fields[2], MAX_ALTITUDE_M)?,
            yaw_deg: parse_number(yaw, MAX_ANGLE_DEG)?,
            east_m: parse_number(east, MAX_FLAT_M)?,
            north_m: parse_number(north, MAX_FLAT_M)?,
            heading_deg: parse_number(heading, MAX_ANGLE_DEG)?,
            has_flat_fields: count == 5 || count == 9,
        })
    }
}

/// `Key=Value` pairs between commas; values keep their escapes.
struct Properties<'a>(&'a str);

impl<'a> Iterator for Properties<'a> {
    type Item = Result<(&'a str, &'a str), Reason>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.0.is_empty() {
                return None;
            }
            let end = first_bare_comma(self.0).unwrap_or(self.0.len());
            let property = &self.0[..end];
            self.0 = self.0.get(end + 1..).unwrap_or("");
            // a comma too many harms nothing
            if !property.trim().is_empty() {
                let pair = property.split_once('=').ok_or("a property without its value");
                return Some(pair.map(|(key, value)| (key.trim(), value)));
            }
        }
    }
}

fn first_bare_comma(text: &str) -> Option<usize> {
    let mut is_escaped = false;
    text.bytes().position(|byte| {
        let is_bare_comma = byte == b',' && !is_escaped;
        is_escaped = byte == b'\\' && !is_escaped;
        is_bare_comma
    })
}

fn unescaped(value: &str) -> Cow<'_, str> {
    let value = value.trim();
    if !value.contains('\\') {
        return Cow::Borrowed(value);
    }
    let mut text = String::with_capacity(value.len());
    let mut characters = value.chars().peekable();
    while let Some(character) = characters.next() {
        let escaped = if character == '\\' {
            characters.next_if(|next| matches!(next, ',' | '\\' | '\n' | '\r'))
        } else {
            None
        };
        // of an escaped "\r\n", only the "\n" that follows is kept
        if escaped != Some('\r') {
            text.push(escaped.unwrap_or(character));
        }
    }
    Cow::Owned(text)
}

fn set_text(text: &mut String, value: Option<&str>) {
    if let Some(value) = value.map(unescaped)
        && !value.is_empty()
        && *text != value
    {
        *text = value.into_owned();
    }
}

fn parse_id(text: &str) -> Result<u64, Reason> {
    u64::from_str_radix(text.trim(), 16).map_err(|_| "an identifier that is not hexadecimal")
}

/// None when empty, which means unchanged.
fn parse_number(text: &str, limit: f64) -> Result<Option<f64>, Reason> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let number: f64 = text.parse().map_err(|_| "a number that cannot be read")?;
    // false for "NaN" and "inf" as well, which Rust reads as numbers
    if number.abs() <= limit { Ok(Some(number)) } else { Err("a number out of all bounds") }
}

/// `Some(None)` when it is empty: switched off. None when it makes no sense.
fn parse_squawk(text: &str) -> Option<Option<u16>> {
    let digits = text.trim();
    if digits.is_empty() {
        return Some(None);
    }
    let is_code = digits.len() <= 4 && digits.bytes().all(|digit| (b'0'..=b'7').contains(&digit));
    if is_code { Some(digits.parse().ok()) } else { None }
}

fn cell_of(degrees: f64) -> i32 {
    (degrees / ANCHOR_CELL_DEG).floor() as i32
}

/// The colour wins over the coalition: it is what players see, and DCS calls its blue side "Enemies".
fn side_of_colour(colour: &str) -> Option<Side> {
    match colour.trim() {
        "Blue" => Some(Side::Blue),
        "Red" => Some(Side::Red),
        _ => None,
    }
}

fn side_of_coalition(coalition: &str) -> Option<Side> {
    match coalition.trim() {
        "Allies" | "Blue" => Some(Side::Blue),
        "Enemies" | "Red" => Some(Side::Red),
        "Neutrals" | "Neutral" => Some(Side::Neutral),
        _ => None,
    }
}

/// Seconds since 1970 of `2026-12-24T09:37:18Z`; a fraction of a second is dropped.
fn parse_unix_s(text: &str) -> Option<i64> {
    let text = text.trim();
    let text = text.strip_suffix('Z').unwrap_or(text);
    let (date, time) = text.split_once('T').unwrap_or((text, "00:00:00"));
    let time = time.split_once('.').map_or(time, |(whole, _)| whole);
    let [year, month, day] = whole_numbers(date, '-')?;
    let [hour, minute, second] = whole_numbers(time, ':')?;
    let is_possible = (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second <= 60;
    is_possible.then(|| days_since_1970(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

fn whole_numbers(text: &str, separator: char) -> Option<[i64; 3]> {
    let mut parts = text.split(separator).map(|part| part.parse::<u16>().ok().map(i64::from));
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// Gregorian calendar, counting years from March so that the leap day comes last, in eras of 400 years, which all have the same
/// number of days.
fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let march_year = if month <= 2 { year - 1 } else { year };
    let era = march_year.div_euclid(400);
    let year_of_era = march_year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests;
