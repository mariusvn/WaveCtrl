//! Reader of ACMI 2.x, Tacview's text format (PLAN.md, 6), whether it comes whole from a file or bit by bit from a running mission.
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
//!
//! A stream gives the same recording as its file, but for what cannot be known before it comes: a name or a side written later than
//! the first positions only holds from there on, and a heading that the source does not give is that of the movement so far.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use world::recording::{order_codes, order_samples, stored_heading_deg};
use world::{Attitude, Event, EventKind, Flat, Object, ObjectId, Recording, Sample, Side};

use crate::projection::{Geographic, TangentPlane};
use crate::{Damage, Loaded, MAX_DAMAGES_KEPT};

const HEADER: &str = "FileType=text/acmi/tacview";

// Beyond these a number is damage, not a position; they also keep all later arithmetic finite.
const MAX_FLAT_M: f64 = 1e8;
const MAX_ALTITUDE_M: f64 = 1e7;
const MAX_ANGLE_DEG: f64 = 1e4;
const MAX_PRESSURE_HPA: f64 = 1100.0;
/// Four months.
const MAX_TIME_S: f64 = 1e7;
/// A frame that comes later than this after the one before is damage, unless the next one agrees with it.
const LONGEST_SILENCE_S: f64 = 6.0 * 3600.0;

/// Far more than the longest mission has; whoever sends us lines without end does not fill the memory.
const MAX_LIVES: usize = 500_000;

/// One anchor for each cell of this size, in degrees: some 5 km.
const ANCHOR_CELL_DEG: f64 = 0.05;
const MAX_ANCHORS: usize = 512;

/// Without a heading in the source, a shorter move between samples does not tell where the nose points.
const MIN_MOVE_FOR_HEADING_M: f64 = 1.0;

/// Slower than this over the map, an aircraft may be left out of frames because it stands still.
const LEAST_FLIGHT_MPS: f64 = 25.0;
/// A longer silence about an aircraft in flight is a cut, not the pace of the source.
const LONGEST_PACE_S: f64 = 10.0;

type Reason = &'static str;

pub fn parse(bytes: &[u8]) -> Result<Loaded, String> {
    let mut stream = Stream::default();
    stream.push(bytes)?;
    stream.end()?;
    Ok(Loaded { recording: stream.reader.take(), damages: stream.damages, damage_count: stream.damage_count })
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Expected {
    #[default]
    Header,
    Version,
    Body,
}

/// Cuts into lines a text that comes in any number of parts, and reads them.
#[derive(Default)]
pub struct Stream {
    pub reader: Reader,
    expected: Expected,
    /// The beginning of a line whose end did not come yet.
    unfinished: Vec<u8>,
    lines_read: usize,
    /// The first ones.
    damages: Vec<Damage>,
    damage_count: usize,
}

impl Stream {
    /// An error means that this is not a recording at all; damaged lines are only counted.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.unfinished.is_empty() {
            let read_bytes = self.read_lines(bytes)?;
            self.unfinished.extend_from_slice(&bytes[read_bytes..]);
            return Ok(());
        }
        let mut text = std::mem::take(&mut self.unfinished);
        text.extend_from_slice(bytes);
        let read_bytes = self.read_lines(&text)?;
        text.drain(..read_bytes);
        self.unfinished = text;
        Ok(())
    }

    /// Nothing follows: what remains is the last line, though nothing ends it.
    pub fn end(&mut self) -> Result<(), String> {
        let line = std::mem::take(&mut self.unfinished);
        if !line.is_empty() {
            self.read_line(&line)?;
        }
        if self.expected == Expected::Header { Err(no_header()) } else { Ok(()) }
    }

    /// Another connection to the same source begins with the header again.
    pub fn begin_again(&mut self) {
        (self.expected, self.lines_read) = (Expected::Header, 0);
        self.unfinished.clear();
        self.reader.begin_again();
    }

    /// Of the line that did not end yet.
    pub fn unfinished_bytes(&self) -> usize {
        self.unfinished.len()
    }

    /// Returns the length of the lines that were whole.
    fn read_lines(&mut self, text: &[u8]) -> Result<usize, String> {
        let mut read_bytes = 0;
        while let Some((length, line_count)) = length_of_line(&text[read_bytes..]) {
            self.read_line(&text[read_bytes..read_bytes + length - 1])?;
            // those that a backslash joined count too, for whoever looks for a damaged line in an editor
            self.lines_read += line_count - 1;
            read_bytes += length;
        }
        Ok(read_bytes)
    }

    fn read_line(&mut self, line: &[u8]) -> Result<(), String> {
        self.lines_read += 1;
        match self.expected {
            Expected::Header => {
                if line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line).trim_ascii() != HEADER.as_bytes() {
                    return Err(no_header());
                }
                self.expected = Expected::Version;
                return Ok(());
            }
            Expected::Version => {
                self.expected = Expected::Body;
                if let Some(version) = line.strip_prefix(b"FileVersion=") {
                    let version = version.trim_ascii();
                    if version != b"2" && !version.starts_with(b"2.") {
                        return Err(format!("ACMI version {} is not supported, only 2.x is", String::from_utf8_lossy(version)));
                    }
                    return Ok(());
                }
            }
            Expected::Body => {}
        }
        // a pilot's name cut in the middle of a letter must not cost the whole line
        if let Err(reason) = self.reader.read_line(&String::from_utf8_lossy(line)) {
            self.damage_count += 1;
            if self.damages.len() < MAX_DAMAGES_KEPT {
                self.damages.push(Damage { line: self.lines_read, reason: reason.into() });
            }
        }
        Ok(())
    }
}

fn no_header() -> String {
    format!("this is not an ACMI recording: its first line is not {HEADER}")
}

/// Bytes of the first line, its end included, and how many lines an editor shows for it: a backslash at the end of one continues it on
/// the next. None as long as its end did not come.
fn length_of_line(text: &[u8]) -> Option<(usize, usize)> {
    let is_comment = text.starts_with(b"//");
    let mut start = 0;
    let mut line_count = 1;
    loop {
        let end = start + text[start..].iter().position(|&byte| byte == b'\n')?;
        if is_comment || !is_continued(&text[start..end]) {
            return Some((end + 1, line_count));
        }
        start = end + 1;
        line_count += 1;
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
    /// Once the source gave a place for them.
    roll_deg: Option<f64>,
    pitch_deg: Option<f64>,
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
    /// As it is now, with the samples and the codes that were not taken yet.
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
    /// Something of it is to be taken.
    is_touched: bool,
    /// The last sample that was taken, since the last connection.
    last_taken: Option<Sample>,
    was_taken: bool,
    /// The source did not speak of it since the last connection.
    is_unconfirmed: bool,
}

enum Subject {
    Life(usize),
    /// Named by an event, never described.
    Unknown(ObjectId),
}

#[derive(Default)]
pub struct Reader {
    lives: Vec<Life>,
    /// Those with something to take.
    touched: Vec<usize>,
    /// The latest life of each identifier of the file.
    latest_lives: HashMap<u64, usize>,
    /// Identifiers given to newcomers, or found taken on the way, counted down from the largest.
    newcomer_ids_used: u64,
    /// Not taken yet.
    events: Vec<(Event, Vec<Subject>)>,
    time_s: f64,
    /// The line of the frame could not be read: when what follows happens is not known.
    is_time_lost: bool,
    /// The earliest one.
    first_frame_s: Option<f64>,
    /// The time of a frame that came too long after the one before.
    doubtful_frame_s: Option<f64>,
    /// Second 0 of the recording, once something was taken.
    start_s: Option<f64>,
    title: String,
    pressure_hpa: Option<f64>,
    /// `ReferenceTime`.
    reference_unix_s: i64,
    reference: Geographic,
    /// Where positions without flat coordinates are laid, once there is one.
    plane: Option<TangentPlane>,
    /// A place known both ways, before the reference is added.
    anchor: Option<(Geographic, Flat)>,
    anchor_cells: BTreeSet<(i32, i32)>,
    /// Not taken yet: one place for each cell, before the reference is added, with its flat position when the file gives it.
    anchors: Vec<(Geographic, Option<Flat>)>,

    // of a source that is followed
    /// The latest one, and the latest that another one followed.
    newest_frame_s: Option<f64>,
    newest_whole_frame_s: Option<f64>,
    /// In a row, far before the latest one.
    frames_far_back: u32,
    frames_since_beginning: u32,
    /// `ReferenceTime` before the last connection.
    former_unix_s: Option<i64>,
    /// When the former connection was lost, until what is missing since then is dropped.
    cut_s: Option<f64>,
    /// Between two samples of an aircraft in flight.
    longest_gap_s: f64,
}

/// Frames may come out of order, but not by this much, nor several times in a row: the clock of the source went back.
const FAR_BACK_S: f64 = 60.0;
const FRAMES_TO_GO_BACK: u32 = 3;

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
                self.apply(id, &update)
            }
        }
    }

    fn start_frame(&mut self, time: &str) -> Result<(), Reason> {
        self.is_time_lost = true;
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
        self.is_time_lost = false;
        self.first_frame_s = Some(self.first_frame_s.map_or(self.time_s, |first_s| first_s.min(self.time_s)));
        let is_far_back = self.newest_frame_s.is_some_and(|newest_s| self.time_s < newest_s - FAR_BACK_S);
        self.frames_far_back = if is_far_back { self.frames_far_back + 1 } else { 0 };
        self.frames_since_beginning = self.frames_since_beginning.saturating_add(1);
        self.newest_whole_frame_s = self.newest_frame_s;
        self.newest_frame_s = Some(self.newest_frame_s.map_or(self.time_s, |newest_s| newest_s.max(self.time_s)));
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), Reason> {
        let id = parse_id(id.split(',').next().unwrap_or(id))?;
        if let Some(&index) = self.latest_lives.get(&id) {
            self.remove_life(index, self.time_s);
        }
        Ok(())
    }

    fn remove_life(&mut self, index: usize, time_s: f64) {
        let removed_s = &mut self.lives[index].object.removed_s;
        *removed_s = Some(removed_s.map_or(time_s, |known_s| known_s.min(time_s)));
        self.touch(index);
    }

    fn touch(&mut self, index: usize) {
        if !std::mem::replace(&mut self.lives[index].is_touched, true) {
            self.touched.push(index);
        }
    }

    fn read_global_properties(&mut self, properties: &str) -> Result<(), Reason> {
        for property in Properties(properties) {
            let (key, value) = property?;
            match key {
                "ReferenceTime" => self.reference_unix_s = parse_unix_s(value).ok_or("a date that cannot be read")?,
                "ReferenceLongitude" => self.reference[0] = parse_number(value, MAX_ANGLE_DEG)?.unwrap_or(0.0),
                "ReferenceLatitude" => self.reference[1] = parse_number(value, MAX_ANGLE_DEG)?.unwrap_or(0.0),
                "Title" => self.title = unescaped(value).into_owned(),
                "QNH" => self.pressure_hpa = parse_number(value, MAX_PRESSURE_HPA)?.filter(|&pressure_hpa| pressure_hpa > 0.0),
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
            let index = *index;
            self.lives[index].object.destroyed_s.get_or_insert(self.time_s);
            self.touch(index);
        }
        let event = Event { time_s: self.time_s, kind, objects: Vec::new(), text: unescaped(rest).into_owned() };
        self.events.push((event, subjects));
    }

    fn subject(&self, id: u64) -> Subject {
        self.latest_lives.get(&id).map_or(Subject::Unknown(ObjectId(id)), |&index| Subject::Life(index))
    }

    fn apply(&mut self, id: u64, update: &ObjectUpdate) -> Result<(), Reason> {
        let time_s = self.time_s;
        let known_index = self.latest_lives.get(&id).copied();
        let current_index = known_index
            .filter(|&index| self.lives[index].object.removed_s.is_none_or(|removed_s| time_s < removed_s));
        let index = match current_index {
            Some(index) => index,
            None if self.lives.len() >= MAX_LIVES => return Err("more objects than any mission has"),
            None => {
                let object = Object { id: ObjectId(id), ..Object::default() };
                // another object may have received this identifier already, from us
                let is_newcomer = known_index.is_some() || id > u64::MAX - self.newcomer_ids_used;
                self.lives.push(Life { object, is_newcomer, ..Life::default() });
                self.latest_lives.insert(id, self.lives.len() - 1);
                self.lives.len() - 1
            }
        };
        self.touch(index);
        let life = &mut self.lives[index];
        life.is_unconfirmed = false;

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
                if life.anchor_cell != Some(cell) && self.anchor_cells.len() < MAX_ANCHORS && self.anchor_cells.insert(cell) {
                    let flat = if life.cursor.is_flat { life.cursor.flat() } else { None };
                    self.anchors.push((place, flat));
                }
                life.anchor_cell = Some(cell);
            }
            if !self.is_time_lost {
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
        life.object.side = life.colour_side.or(life.coalition_side);
        Ok(())
    }

    /// What came since the last time, as a piece of the recording (`Recording::add`): all of it, for a file.
    pub fn take(&mut self) -> Recording {
        // whole seconds, as the date is
        let start_s = *self.start_s.get_or_insert(self.first_frame_s.unwrap_or(0.0).floor());
        let mut touched = std::mem::take(&mut self.touched);
        // in the order they appeared
        touched.sort_unstable();
        for &index in &touched {
            self.lives[index].is_touched = false;
            if std::mem::take(&mut self.lives[index].is_newcomer) {
                while self.latest_lives.contains_key(&(u64::MAX - self.newcomer_ids_used)) {
                    self.newcomer_ids_used += 1;
                }
                self.lives[index].object.id = ObjectId(u64::MAX - self.newcomer_ids_used);
                self.newcomer_ids_used += 1;
            }
        }
        let anchors = self.flatten_positions(&touched);

        let lives = &self.lives;
        let mut events: Vec<Event> = std::mem::take(&mut self.events)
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

        let mut objects = Vec::with_capacity(touched.len());
        for index in touched {
            let life = &mut self.lives[index];
            let former = life.last_taken;
            if let Some(object) = life.take(start_s) {
                if object.is_aircraft() {
                    self.longest_gap_s = self.longest_gap_s.max(longest_flight_gap_s(former.as_ref(), &object.samples));
                }
                objects.push(object);
            }
        }
        objects.sort_unstable_by_key(|object| object.id);
        let ends_s = objects.iter().flat_map(|object| [object.samples.last().map(|sample| sample.time_s), object.removed_s]).flatten();
        let duration_s = ends_s.chain(events.last().map(|event| event.time_s)).fold(0.0, f64::max);
        Recording { title: self.title.clone(), start_unix_s: self.reference_unix_s + start_s as i64, duration_s, objects, events, anchors, pressure_hpa: self.pressure_hpa }
    }

    /// Lays the positions to be taken on the flat map. Returns the anchors to be taken.
    fn flatten_positions(&mut self, touched: &[usize]) -> Vec<(Geographic, Flat)> {
        let reference = self.reference;
        let absolute = |place: Geographic| [place[0] + reference[0], place[1] + reference[1]];
        if self.plane.is_none() {
            let mut lives = touched.iter().map(|&index| &self.lives[index]);
            let first_position = lives.find_map(|life| life.geographic_samples.first().map(|&index| life.object.samples[index].position));
            self.plane = first_position.map(|first_position| {
                let origin = if reference != [0.0, 0.0] { reference } else { self.anchor.map_or(first_position, |(place, _)| place) };
                TangentPlane::new(origin)
            });
        }
        let places = std::mem::take(&mut self.anchors).into_iter();
        let Some(plane) = &self.plane else {
            return places.filter_map(|(place, flat)| Some((absolute(place), flat?))).collect();
        };
        let shift = self.anchor.map_or([0.0, 0.0], |(place, flat)| {
            let projected = plane.flat_of(absolute(place));
            [flat[0] - projected[0], flat[1] - projected[1]]
        });
        let on_plane = |place: Geographic| {
            let projected = plane.flat_of(absolute(place));
            [projected[0] + shift[0], projected[1] + shift[1]]
        };
        for &index in touched {
            let life = &mut self.lives[index];
            for sample_index in life.geographic_samples.drain(..) {
                let sample = &mut life.object.samples[sample_index];
                sample.position = on_plane(sample.position);
            }
        }
        // what the source says of its own map is worth more than our plane
        let is_given = self.anchor.is_some();
        places.filter_map(|(place, flat)| Some((absolute(place), if is_given { flat? } else { on_plane(place) }))).collect()
    }

    // ---------------- a source that is followed ----------------

    /// Seconds of the recording at its last frame, those that may still be coming left out; none before it.
    pub fn newest_whole_s(&self) -> Option<f64> {
        let start_s = self.start_s.or(self.first_frame_s.map(f64::floor))?;
        Some((self.newest_whole_frame_s? - start_s).max(0.0))
    }

    /// The source pauses: its last frame is whole.
    pub fn end_frame(&mut self) {
        self.newest_whole_frame_s = self.newest_frame_s;
    }

    /// Something came since the last piece was taken.
    pub fn has_news(&self) -> bool {
        !self.touched.is_empty() || !self.events.is_empty()
    }

    /// The longest silence about an aircraft in flight since the last call.
    pub fn take_longest_gap_s(&mut self) -> f64 {
        std::mem::take(&mut self.longest_gap_s)
    }

    /// The source says everything again, from where it is now.
    fn begin_again(&mut self) {
        self.former_unix_s = Some(self.reference_unix_s);
        self.cut_s = self.cut_s.or(self.newest_frame_s);
        (self.frames_far_back, self.frames_since_beginning) = (0, 0);
        (self.doubtful_frame_s, self.is_time_lost) = (None, false);
        self.end_frame();
        for life in &mut self.lives {
            life.is_unconfirmed = life.object.removed_s.is_none();
            (life.cursor, life.last_taken) = (Cursor::default(), None);
        }
    }

    /// The clock went back or the date changed: it is not the mission that was followed.
    pub fn is_other_mission(&self) -> bool {
        let has_other_date = self.frames_since_beginning > 0 && self.former_unix_s.is_some_and(|unix_s| unix_s != self.reference_unix_s);
        has_other_date || self.frames_far_back >= FRAMES_TO_GO_BACK
    }

    /// It may be another mission: the next frames will tell.
    pub fn is_in_doubt(&self) -> bool {
        self.frames_far_back > 0
    }

    /// Whatever was there before the last connection and is not any more left while nobody listened. Call it before taking a piece.
    pub fn drop_missing(&mut self) {
        // the first frame holds everything there is
        if self.frames_since_beginning < 2 {
            return;
        }
        let Some(cut_s) = self.cut_s.take() else { return };
        for index in 0..self.lives.len() {
            if std::mem::take(&mut self.lives[index].is_unconfirmed) {
                self.remove_life(index, cut_s);
            }
        }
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
        if transform.has_attitude_fields {
            // DCS leaves out a zero that was never anything else
            self.roll_deg = transform.roll_deg.or(self.roll_deg).or(Some(0.0));
            self.pitch_deg = transform.pitch_deg.or(self.pitch_deg).or(Some(0.0));
        }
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
            heading_deg: self.cursor.heading_deg.or(self.cursor.yaw_deg).map_or(f32::NAN, stored_heading_deg),
            attitude: self.cursor.roll_deg.zip(self.cursor.pitch_deg).map_or(Attitude::UNKNOWN, |(roll_deg, pitch_deg)| Attitude::new(roll_deg, pitch_deg)),
        });
    }

    /// What is to be taken of it, with times counted from `start_s`: what came before the first frame belongs to it. None as long as it
    /// has no position.
    fn take(&mut self, start_s: f64) -> Option<Object> {
        let since_start_s = |time_s: f64| (time_s - start_s).max(0.0);
        let removed_s = self.object.removed_s.map(since_start_s);
        let mut samples = std::mem::take(&mut self.object.samples);
        for sample in &mut samples {
            sample.time_s = since_start_s(sample.time_s);
        }
        order_samples(&mut samples);
        if let Some(removed_s) = removed_s {
            samples.retain(|sample| sample.time_s <= removed_s);
        }
        if samples.is_empty() && !self.was_taken {
            return None;
        }
        fill_headings(&mut samples, self.last_taken.as_ref());
        self.was_taken = true;
        self.last_taken = samples.last().copied().or(self.last_taken);
        let mut squawks = std::mem::take(&mut self.object.squawks);
        for (from_s, _) in &mut squawks {
            *from_s = since_start_s(*from_s);
        }
        order_codes(&mut squawks);
        // the description stays here: the next piece says it again
        Some(Object { samples, squawks, removed_s, destroyed_s: self.object.destroyed_s.map(since_start_s), ..self.object.clone() })
    }
}

/// Between two samples of an aircraft that flies.
fn longest_flight_gap_s(former: Option<&Sample>, samples: &[Sample]) -> f64 {
    let before = former.into_iter().chain(samples);
    let gaps_s = before.zip(samples.iter().skip(usize::from(former.is_none()))).filter_map(|(from, to)| {
        let (gap_s, east_m, north_m) = (to.time_s - from.time_s, to.position[0] - from.position[0], to.position[1] - from.position[1]);
        (gap_s > 0.0 && gap_s <= LONGEST_PACE_S && east_m.hypot(north_m) >= LEAST_FLIGHT_MPS * gap_s).then_some(gap_s)
    });
    gaps_s.fold(0.0, f64::max)
}

/// `former` is the sample before them.
fn fill_headings(samples: &mut [Sample], former: Option<&Sample>) {
    if !samples.iter().any(|sample| sample.heading_deg.is_nan()) {
        return;
    }
    let mut heading_deg = former.map_or(f32::NAN, |former| former.heading_deg);
    for index in 0..samples.len() {
        if samples[index].heading_deg.is_nan() {
            let from = index.checked_sub(1).map(|before| &samples[before]).or(former).unwrap_or(&samples[0]).position;
            let to = samples[(index + 1).min(samples.len() - 1)].position;
            let (east_m, north_m) = (to[0] - from[0], to[1] - from[1]);
            if east_m.hypot(north_m) >= MIN_MOVE_FOR_HEADING_M {
                heading_deg = stored_heading_deg(east_m.atan2(north_m).to_degrees());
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
    roll_deg: Option<f64>,
    pitch_deg: Option<f64>,
    yaw_deg: Option<f64>,
    east_m: Option<f64>,
    north_m: Option<f64>,
    heading_deg: Option<f64>,
    /// It has room for roll and pitch, even when they are empty.
    has_attitude_fields: bool,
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
        let ([roll, pitch, yaw], [east, north, heading]) = match count {
            3 => ([""; 3], [""; 3]),
            5 => ([""; 3], [fields[3], fields[4], ""]),
            6 => ([fields[3], fields[4], fields[5]], [""; 3]),
            9 => ([fields[3], fields[4], fields[5]], [fields[6], fields[7], fields[8]]),
            _ => return Err(WRONG_COUNT),
        };
        // seldom read before: a damaged one must not cost the position
        let angle_deg = |text: &str| parse_number(text, MAX_ANGLE_DEG).unwrap_or(None);
        Ok(Transform {
            longitude_deg: parse_number(fields[0], MAX_ANGLE_DEG)?,
            latitude_deg: parse_number(fields[1], MAX_ANGLE_DEG)?,
            altitude_m: parse_number(fields[2], MAX_ALTITUDE_M)?,
            roll_deg: angle_deg(roll),
            pitch_deg: angle_deg(pitch),
            yaw_deg: parse_number(yaw, MAX_ANGLE_DEG)?,
            east_m: parse_number(east, MAX_FLAT_M)?,
            north_m: parse_number(north, MAX_FLAT_M)?,
            heading_deg: parse_number(heading, MAX_ANGLE_DEG)?,
            has_attitude_fields: count == 6 || count == 9,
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
