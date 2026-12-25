//! What the user did on a recording, kept in a file of its own and taken back when the recording is opened again. One thread reads and
//! writes these files, in the order it is asked to: the interface never waits for the disk.
//!
//! An order that is in a file only leaves it when the window that gave it, or read it there, takes it back: each writing changes what is
//! there, for another window may have written it, and a file that must begin again is put aside first. The label profiles (`labels/library.rs`) are written with the same functions.

use crate::session::{Opened, Session};
use i18n::tr;
use picture::{Command, Subject};
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use world::World;

/// Several orders given in a row make one writing.
const QUIET: Duration = Duration::from_millis(800);
/// What could not be written is written again after this.
const TRY_AGAIN: Duration = Duration::from_secs(5);
/// While nothing is ordered, the moment is written now and then: after a crash one is not taken far back.
const MOMENT_EVERY: Duration = Duration::from_secs(30);

// ---------------- what is kept ----------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSession {
    /// For whoever reads the file.
    pub title: String,
    /// Where one stopped.
    pub time_s: f64,
    /// Those of the user, without those of the exercise.
    pub commands: Vec<Command>,
    /// Given, maybe written already, then taken back. The file itself does not hold them; only its rest does (`Worker::rest_path_of`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub taken_back: Vec<Command>,
    /// What gave their numbers to the tracks that `commands` speak of (`numbering_of`).
    pub numbering: String,
    /// Said of tracks that have other numbers now: on them it would name the wrong aircraft.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub of_other_numberings: Vec<OfTracks>,
}

/// Orders about echoes, and what gave its number to each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfTracks {
    pub numbering: String,
    pub commands: Vec<Command>,
}

/// Those of `given` that `known` does not hold. One given twice must be known twice: at a paused moment, heading 070, then 080, then 070
/// again ends on 070.
pub fn missing_from(given: &[Command], known: &[Command]) -> Vec<Command> {
    // nearly always one goes on where the other ends
    let same_count = given.iter().zip(known).take_while(|(one, other)| one == other).count();
    let mut left: Vec<&Command> = known[same_count..].iter().collect();
    let is_missing = |command: &&Command| match left.iter().position(|known| known == command) {
        Some(index) => {
            left.swap_remove(index);
            false
        }
        None => true,
    };
    given[same_count..].iter().filter(is_missing).cloned().collect()
}

/// Those that both hold, each as many times as both do.
fn common(one: &[Command], other: &[Command]) -> Vec<Command> {
    missing_from(one, &missing_from(one, other))
}

fn is_about_track(command: &Command) -> bool {
    matches!(command.subject, Subject::Track(_))
}

impl SavedSession {
    /// The same where tracks are numbered by `numbering`: what was said of the others is put aside, and what was put aside for this
    /// numbering is found again.
    pub fn for_numbering(mut self, numbering: &str) -> SavedSession {
        if self.numbering != numbering {
            let (of_tracks, others) = self.commands.into_iter().partition(is_about_track);
            self.commands = others;
            let former = std::mem::replace(&mut self.numbering, numbering.to_string());
            self.put_aside(OfTracks { numbering: former, commands: of_tracks });
        }
        if let Some(index) = self.of_other_numberings.iter().position(|aside| aside.numbering == numbering) {
            let found = self.of_other_numberings.remove(index).commands;
            let missing = missing_from(&found, &self.commands);
            self.commands.extend(missing);
        }
        self
    }

    fn put_aside(&mut self, of_tracks: OfTracks) {
        if of_tracks.commands.is_empty() {
            return;
        }
        match self.of_other_numberings.iter_mut().find(|aside| aside.numbering == of_tracks.numbering) {
            Some(aside) => {
                let missing = missing_from(&of_tracks.commands, &aside.commands);
                aside.commands.extend(missing);
            }
            None => self.of_other_numberings.push(of_tracks),
        }
    }

    /// What was given, then what was taken back, since the window knew `ours`. `taken_back` holds those of all the session: one that
    /// left `ours` already is not taken back twice.
    pub fn changes_since(&self, ours: &[Command]) -> [Vec<Command>; 2] {
        [missing_from(&self.commands, ours), common(&self.taken_back, &missing_from(ours, &self.commands))]
    }

    /// This one with what `newer` changes in it. `ours`: what the window that made `newer` read here or wrote here already; the rest is of
    /// another window, and stays, even when it is the same order.
    fn with(self, newer: &SavedSession, ours: &[Command]) -> SavedSession {
        let mut whole = self;
        newer.of_other_numberings.iter().cloned().for_each(|aside| whole.put_aside(aside));
        let mut whole = whole.for_numbering(&newer.numbering);
        let [given, taken_back] = newer.changes_since(ours);
        for command in &taken_back {
            if let Some(index) = whole.commands.iter().rposition(|known| known == command) {
                whole.commands.remove(index);
            }
        }
        whole.commands.extend(given);
        // taken away by another window, which put its file aside or took them back: in force here, they stay
        let missing = missing_from(&newer.commands, &whole.commands);
        whole.commands.extend(missing);
        let missing = missing_from(&newer.taken_back, &whole.taken_back);
        whole.taken_back.extend(missing);
        SavedSession { title: newer.title.clone(), time_s: newer.time_s, ..whole }
    }
}

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// One step of FNV-1a.
fn mixed(hash: u64, value: impl Into<u64>) -> u64 {
    (hash ^ value.into()).wrapping_mul(0x0100_0000_01b3)
}

/// The same for the same recording, wherever it lies on the disk: its name, its length, and a hash of its beginning and end.
pub fn key_of(file_name: &str, content: &mut (impl Read + Seek)) -> io::Result<String> {
    const END_BYTES: u64 = 64 << 10;
    let length = content.seek(SeekFrom::End(0))?;
    let mut ends = Vec::new();
    for start in [0, length.saturating_sub(END_BYTES)] {
        content.seek(SeekFrom::Start(start))?;
        content.by_ref().take(END_BYTES).read_to_end(&mut ends)?;
    }
    let hash = file_name.bytes().chain(length.to_le_bytes()).chain(ends).fold(FNV_START, mixed);
    let stem = file_name.split('.').next().unwrap_or_default();
    // only what every system accepts in the name of a file; never an underscore, which is for the keys of live sessions
    let stem: String = stem.chars().take(40).map(|letter| if letter.is_ascii_alphanumeric() { letter.to_ascii_lowercase() } else { '-' }).collect();
    Ok(format!("{stem}-{length}-{hash:016x}"))
}

/// Names what the numbers of the tracks depend on, besides the recording: the ground, the radars, and how they detect and follow. Two
/// worlds with another one may give the same number to two aircraft.
pub fn numbering_of(world: &World) -> String {
    let terrain = &world.terrain;
    let mut text = format!("{} {} {} {} {} {}", radar::DETECTION_VERSION, terrain.columns(), terrain.rows(), terrain.west_m(), terrain.south_m(), terrain.cell_m());
    for station in &world.stations {
        // called otherwise, it sees the same
        text += &format!("\n{} {:?} {:?}", station.kind, station.mount, station.side);
    }
    for line in radar::TABLES.iter().flat_map(|table| table.lines()) {
        // a source written in a comment changes no value
        text += line.split("//").next().unwrap_or_default().trim();
    }
    let hash = text.bytes().fold(FNV_START, mixed);
    let hash = terrain.heights().iter().fold(hash, |hash, &height_m| mixed(hash, height_m as u16));
    format!("{hash:016x}")
}

// ---------------- files ----------------

/// How long another program (an antivirus, a copy to a cloud) may hold a file before it is said to be unreadable.
pub const READ_PATIENCE: Duration = Duration::from_millis(600);
const LOCK_PATIENCE: Duration = Duration::from_secs(2);

/// `path` with something more at the end of its name.
pub fn with_suffix(path: &Path, suffix: impl AsRef<OsStr>) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// None when there is no such file. One that cannot be read is asked for again until `patience` is over.
pub fn read_patiently(path: &Path, patience: Duration) -> io::Result<Option<Vec<u8>>> {
    let deadline = Instant::now() + patience;
    loop {
        match fs::read(path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) if Instant::now() >= deadline => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Kept as long as a file is read then written, so that no other window writes in between; given back when it is dropped, or by the system
/// when the program dies. None where it cannot be had: on a folder without locks, or when another program hangs, writing is still better
/// than losing.
pub fn lock(path: &Path) -> Option<fs::File> {
    fs::create_dir_all(path.parent()?).ok()?;
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
    let deadline = Instant::now() + LOCK_PATIENCE;
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return None,
        }
    }
}

/// Written whole beside its place, then put there at once: a crash or a full disk leaves the former file, never half of the new one.
pub fn write_whole(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // another window may write at the same moment
    let temporary = with_suffix(path, format!(".{}.tmp", std::process::id()));
    let write = || -> io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(content)?;
        file.sync_all()?;
        // Windows does not rename an open file
        drop(file);
        fs::rename(&temporary, path)
    };
    write().inspect_err(|_| {
        // what is left of it would only fill the disk
        let _ = fs::remove_file(&temporary);
    })
}

/// Renames a file beside itself, never over another one: ".bak", then ".2.bak"… None when there is no such file.
pub fn move_aside(path: &Path) -> io::Result<Option<PathBuf>> {
    let name = |number: u32| with_suffix(path, if number == 1 { ".bak".to_string() } else { format!(".{number}.bak") });
    let aside = (1..).map(name).find(|aside| fs::symlink_metadata(aside).is_err()).expect("numbers do not end");
    match fs::rename(path, &aside) {
        Ok(()) => Ok(Some(aside)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn to_text(value: &impl Serialize) -> Result<String, String> {
    ron::ser::to_string_pretty(value, PrettyConfig::default().depth_limit(2)).map_err(|e| e.to_string())
}

/// Where sessions are kept. None: nothing of the user's may be read or written.
pub fn folder(is_automated: bool) -> Option<PathBuf> {
    // a check that gives orders then opens again says where
    if let Some(folder) = std::env::var_os("WAVECTRL_SESSIONS") {
        return Some(folder.into());
    }
    eframe::storage_dir(osm::program().name).filter(|_| !is_automated).map(|folder| folder.join("sessions"))
}

#[derive(Default)]
struct Loaded {
    saved: Option<SavedSession>,
    /// The file was damaged: what became of it.
    note: Option<String>,
}

/// A damaged file is put aside, so that nothing written later covers it. An error means that something may be there: nothing may be written
/// over it.
fn load_one(path: &Path, patience: Duration) -> Result<Loaded, String> {
    let told = |e: io::Error| format!("{}: {e}", path.display());
    let Some(bytes) = read_patiently(path, patience).map_err(told)? else { return Ok(Loaded::default()) };
    let error = match ron::de::from_bytes(&bytes) {
        Ok(saved) => return Ok(Loaded { saved: Some(saved), note: None }),
        Err(e) => e,
    };
    log::warn!("{}: {error}", path.display());
    let kept_as = move_aside(path).map_err(told)?;
    let note = kept_as.map(|file| tr!("What you did on this recording was damaged on the disk; the file is kept as {file}", file = file.display()));
    Ok(Loaded { saved: None, note })
}

// ---------------- the thread ----------------

/// What was done with a recording the last time.
struct Answer {
    saved: Option<SavedSession>,
    /// To be told: all of it did not come back.
    problem: Option<String>,
}

enum Request {
    Write { key: String, session: SavedSession },
    Read { key: String, numbering: String, answer: Sender<Answer> },
    /// A session with this key takes the place of the one before. `is_anew`: the file is put aside before the first order is written.
    Begin { key: String, is_anew: bool },
    /// Not deleted: a wrong click must not cost an evening.
    PutAside { key: String },
    Stop,
}

struct Worker {
    folder: PathBuf,
    /// By key: written once nothing more comes for a moment, and kept here until it could be.
    waiting: HashMap<String, SavedSession>,
    has_failed: bool,
    /// By key: the orders of the file that this window read there or wrote there.
    ours: HashMap<String, Vec<Command>>,
    /// Keys whose file belongs to a session that was not taken back.
    begun_anew: HashSet<String>,
    messages: Sender<(String, bool)>,
    /// The last problem that was told: it is not told at each new try.
    told: Option<String>,
}

impl Worker {
    fn run(mut self, requests: &Receiver<Request>) {
        loop {
            let pause = if self.has_failed { TRY_AGAIN } else { QUIET };
            let request = if self.waiting.is_empty() { requests.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { requests.recv_timeout(pause) };
            match request {
                Ok(Request::Write { key, session }) => {
                    // added to the one that waits: it may be of a session that this one replaced
                    let session = match self.waiting.remove(&key) {
                        Some(waiting) => {
                            let ours = waiting.commands.clone();
                            waiting.with(&session, &ours)
                        }
                        None => session,
                    };
                    self.waiting.insert(key, session);
                    self.has_failed = false;
                }
                Ok(Request::Read { key, numbering, answer }) => {
                    self.write_waiting(READ_PATIENCE);
                    // the program may have ended meanwhile
                    let _ = answer.send(self.answer(&key, &numbering));
                }
                Ok(Request::Begin { key, is_anew }) => {
                    self.write_waiting(Duration::ZERO);
                    if is_anew {
                        self.begun_anew.insert(key);
                    } else {
                        self.begun_anew.remove(&key);
                    }
                }
                Ok(Request::PutAside { key }) => self.forget(&key),
                Err(RecvTimeoutError::Timeout) => self.write_waiting(Duration::ZERO),
                Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => return self.finish(),
            }
        }
    }

    fn path_of(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.ron"))
    }

    /// What could not be added to the file before the program ended, because nothing could read it.
    fn rest_path_of(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.rest.ron"))
    }

    fn lock(&self) -> Option<fs::File> {
        lock(&self.folder.join("sessions.lock"))
    }

    /// The file and its rest, as one.
    fn load(&self, key: &str, patience: Duration) -> Result<Loaded, String> {
        let file = load_one(&self.path_of(key), patience)?;
        let rest = load_one(&self.rest_path_of(key), patience)?;
        let saved = match (file.saved, rest.saved) {
            (Some(saved), Some(rest)) => {
                let ours = saved.commands.clone();
                Some(saved.with(&rest, &ours))
            }
            (saved, rest) => saved.or(rest),
        };
        Ok(Loaded { saved, note: file.note.or(rest.note) })
    }

    fn answer(&mut self, key: &str, numbering: &str) -> Answer {
        let _lock = self.lock();
        let (loaded, unread) = match self.load(key, READ_PATIENCE) {
            Ok(loaded) => (loaded, None),
            Err(error) => (Loaded::default(), Some(tr!("What you did on this recording could not be read: {error}", error = error))),
        };
        // the disk may be full
        let saved = match (loaded.saved, self.waiting.get(key)) {
            (Some(saved), Some(waiting)) => Some(saved.with(waiting, self.ours_in(key))),
            (saved, waiting) => saved.or_else(|| waiting.cloned()),
        };
        let is_renumbered = saved.as_ref().is_some_and(|saved| saved.numbering != numbering && saved.commands.iter().any(is_about_track));
        let renumbered = is_renumbered.then(|| tr!("What you said of echoes is put aside: with this terrain or this version, the radars number them otherwise").to_string());
        let saved = saved.map(|saved| SavedSession { taken_back: Vec::new(), ..saved.for_numbering(numbering) });
        if let Some(saved) = &saved {
            // those that still wait are not in the file: `write` must find them new
            let [unwritten, _] = self.waiting.get(key).map(|waiting| waiting.changes_since(self.ours_in(key))).unwrap_or_default();
            let read = missing_from(&saved.commands, &unwritten);
            self.know(key, &read);
        }
        Answer { saved, problem: unread.or(loaded.note).or(renumbered) }
    }

    fn ours_in(&self, key: &str) -> &[Command] {
        self.ours.get(key).map_or(&[], Vec::as_slice)
    }

    fn know(&mut self, key: &str, commands: &[Command]) {
        let ours = self.ours.entry(key.to_string()).or_default();
        let missing = missing_from(commands, ours);
        ours.extend(missing);
    }

    /// Adds a session to its file.
    fn write(&mut self, key: &str, session: &SavedSession, patience: Duration) -> Result<(), String> {
        let path = self.path_of(key);
        let _lock = self.lock();
        if self.begun_anew.contains(key) {
            if session.commands.is_empty() {
                // its only order was taken back before it was written: the former file is not disturbed
                return Ok(());
            }
            if let Some(file) = self.move_both_aside(key)? {
                self.tell(tr!("What you did before on this recording is kept as {file}", file = file.display()), false);
            }
            self.begun_anew.remove(key);
            self.ours.remove(key);
        }
        let Loaded { saved, note } = self.load(key, patience)?;
        if let Some(note) = note {
            self.tell(note, true);
        }
        let whole = match saved {
            Some(saved) => saved.with(session, self.ours_in(key)),
            None => session.clone(),
        };
        let whole = SavedSession { taken_back: Vec::new(), ..whole };
        write_whole(&path, to_text(&whole)?.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        // it is in the file now; left there, it would bring back what is taken back later
        let rest = self.rest_path_of(key);
        if let Err(e) = fs::remove_file(&rest)
            && e.kind() != ErrorKind::NotFound
        {
            log::warn!("{}: {e}", rest.display());
        }
        let [_, taken_back] = session.changes_since(self.ours_in(key));
        if let Some(ours) = self.ours.get_mut(key) {
            *ours = missing_from(ours, &taken_back);
        }
        self.know(key, &session.commands);
        Ok(())
    }

    /// Returns where the file is now, if there was one.
    fn move_both_aside(&self, key: &str) -> Result<Option<PathBuf>, String> {
        let move_aside = |path: PathBuf| move_aside(&path).map_err(|e| format!("{}: {e}", path.display()));
        let rest = move_aside(self.rest_path_of(key))?;
        Ok(move_aside(self.path_of(key))?.or(rest))
    }

    /// What fails waits for the next time.
    fn write_waiting(&mut self, patience: Duration) {
        if self.waiting.is_empty() {
            return;
        }
        let mut failed = HashMap::new();
        for (key, session) in std::mem::take(&mut self.waiting) {
            if let Err(problem) = self.write(&key, &session, patience) {
                self.tell_problem(problem);
                failed.insert(key, session);
            }
        }
        self.has_failed = !failed.is_empty();
        if !self.has_failed {
            self.told = None;
        }
        self.waiting = failed;
    }

    fn forget(&mut self, key: &str) {
        // the last orders go with the others
        self.write_waiting(READ_PATIENCE);
        let mut moved = self.move_file_aside(key);
        self.ours.remove(key);
        if moved.is_ok()
            && let Some(session) = self.waiting.remove(key)
        {
            // they could not be added to what was there; now the place is free
            moved = self.write(key, &session, Duration::ZERO).and_then(|()| self.move_file_aside(key));
            self.ours.remove(key);
            if moved.is_err() {
                self.waiting.insert(key.to_string(), session);
            }
        }
        if let Err(problem) = moved {
            self.tell_problem(problem);
        }
    }

    fn move_file_aside(&self, key: &str) -> Result<(), String> {
        let _lock = self.lock();
        self.move_both_aside(key).map(drop)
    }

    fn finish(mut self) {
        self.write_waiting(READ_PATIENCE);
        for (key, session) in std::mem::take(&mut self.waiting) {
            // later nobody will know which ones of the file were ours: only those that must still leave it are written
            let [_, taken_back] = session.changes_since(self.ours_in(&key));
            let session = SavedSession { taken_back, ..session };
            let path = self.rest_path_of(&key);
            let _lock = self.lock();
            let written = load_one(&path, READ_PATIENCE).and_then(|rest| {
                let whole = match rest.saved {
                    Some(rest) => {
                        let ours = rest.commands.clone();
                        rest.with(&session, &ours)
                    }
                    None => session.clone(),
                };
                write_whole(&path, to_text(&whole)?.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
            });
            if let Err(error) = written {
                log::error!("orders are lost: {error}");
            }
        }
    }

    fn tell(&self, message: String, is_problem: bool) {
        // nobody listens any more once the window is closed
        let _ = self.messages.send((message, is_problem));
    }

    fn tell_problem(&mut self, problem: String) {
        if self.told.as_ref() != Some(&problem) {
            self.tell(tr!("What you did could not be saved: {error}", error = problem), true);
            self.told = Some(problem);
        }
    }
}

// ---------------- the interface's side ----------------

/// What was last asked to be written, or found as it was opened.
struct Mark {
    key: String,
    change_number: u64,
    time_s: f64,
    at: Instant,
}

pub struct Keeper {
    worker: Option<(Sender<Request>, JoinHandle<()>)>,
    messages: Receiver<(String, bool)>,
    mark: Option<Mark>,
}

impl Keeper {
    /// Without a folder it keeps nothing.
    pub fn new(folder: Option<PathBuf>) -> Keeper {
        let (messages_sender, messages) = channel();
        let worker = folder.map(|folder| {
            let (sender, requests) = channel();
            let worker = Worker { folder, waiting: HashMap::new(), has_failed: false, ours: HashMap::new(), begun_anew: HashSet::new(), messages: messages_sender, told: None };
            let thread = std::thread::Builder::new().name("sessions".into()).spawn(move || worker.run(&requests)).expect("starting the thread that keeps sessions");
            (sender, thread)
        });
        Keeper { worker, messages, mark: None }
    }

    fn ask(&self, request: Request) {
        if let Some((requests, _)) = &self.worker {
            // the thread only ends with this
            let _ = requests.send(request);
        }
    }

    /// Call it when a session takes the place of another one, or of none, and before it is followed. `is_anew`: what was done with this
    /// recording was not taken back; it stays where it is until the first order, then it is put aside.
    pub fn begin(&mut self, session: &Session, is_anew: bool) {
        self.mark_as_kept(session);
        self.ask(Request::Begin { key: session.key.clone(), is_anew });
    }

    /// Call it at each frame: it writes what changed, in a moment.
    pub fn follow(&mut self, session: &Session) {
        if self.worker.is_none() {
            return;
        }
        match &self.mark {
            Some(mark) if mark.key == session.key => {
                let has_moved = mark.at.elapsed() >= MOMENT_EVERY && mark.time_s != session.time_s();
                if mark.change_number != session.change_number || has_moved {
                    self.keep(session);
                }
            }
            _ => self.mark_as_kept(session),
        }
    }

    /// Call it before a session is closed or replaced.
    pub fn keep(&mut self, session: &Session) {
        self.mark_as_kept(session);
        if let Some(saved) = session.to_save().filter(|_| self.worker.is_some()) {
            self.ask(Request::Write { key: session.key.clone(), session: saved });
        }
    }

    /// After `Session::forget_orders`. The file stays as `.bak`.
    pub fn forget(&mut self, session: &Session) {
        self.mark_as_kept(session);
        self.ask(Request::PutAside { key: session.key.clone() });
    }

    fn mark_as_kept(&mut self, session: &Session) {
        self.mark = Some(Mark { key: session.key.clone(), change_number: session.change_number, time_s: session.time_s(), at: Instant::now() });
    }

    /// For the thread that opens a recording.
    pub fn reader(&self) -> Reader {
        Reader(self.worker.as_ref().map(|(requests, _)| requests.clone()))
    }

    /// What to say of the files, once each, and whether it is a problem.
    pub fn message(&self) -> Option<(String, bool)> {
        self.messages.try_recv().ok()
    }

    /// Returns once everything is on the disk. Call it when the program ends.
    pub fn finish(&mut self) {
        if let Some((requests, thread)) = self.worker.take() {
            let _ = requests.send(Request::Stop);
            // had it panicked, there would be nothing more to do
            let _ = thread.join();
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.finish();
    }
}

pub struct Reader(Option<Sender<Request>>);

impl Reader {
    /// Fills in what was done with this recording the last time. It waits for the disk.
    pub fn take_back(&self, opened: &mut Opened) {
        let Some(requests) = &self.0 else { return };
        let (answer, answered) = channel();
        let request = Request::Read { key: opened.key.clone(), numbering: opened.numbering.clone(), answer };
        // an error: the program ends
        if requests.send(request).is_ok() && let Ok(Answer { saved, problem }) = answered.recv() {
            (opened.saved, opened.problem) = (saved, problem);
        }
    }
}

// ---------------- exercises ----------------

/// "evening.exercise.ron", the name with which a recording finds it, from what was typed.
fn named_as_exercise(chosen: &Path) -> PathBuf {
    const ENDING: &str = ".exercise.ron";
    let name = chosen.file_name().unwrap_or_default().to_string_lossy();
    let stem = [ENDING, ".exercise", ".ron", ".acmi"].into_iter().find_map(|ending| name.strip_suffix(ending)).unwrap_or(&name);
    chosen.with_file_name(format!("{stem}{ENDING}"))
}

/// Asks where, then writes the plans and every order given so far. Returns what to say of it, and whether it is a problem; None when the
/// user changed their mind.
pub fn save_exercise_as(session: &Session) -> Option<(String, bool)> {
    let proposed = session.exercise_path();
    let mut dialog = rfd::FileDialog::new().add_filter(tr!("Exercises"), &["ron"]);
    if let Some(name) = proposed.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy());
    }
    if let Some(folder) = proposed.parent().filter(|folder| folder.is_dir()) {
        dialog = dialog.set_directory(folder);
    }
    let chosen = dialog.save_file()?;
    let path = named_as_exercise(&chosen);
    // the dialog only asked about the name that was typed
    if path != chosen && path.exists() {
        return Some((tr!("{file} exists already: choose it to replace it", file = path.display()), true));
    }
    Some(match write_exercise(session, &path) {
        Ok(()) => (tr!("Exercise saved: {file}", file = path.display()), false),
        Err(error) => (tr!("The exercise could not be saved: {error}", error = error), true),
    })
}

fn write_exercise(session: &Session, path: &Path) -> Result<(), String> {
    write_whole(path, to_text(&session.exercise_now())?.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice;
    use picture::{Chart, Exercise, Identity, Order};
    use std::io::Cursor;

    /// A folder of its own, removed with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("wavectrl-saved-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Folder(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn opened() -> Opened {
        let chart = ron::from_str::<Chart>(include_str!("../data/georgia.ron")).unwrap().from_nautical();
        crate::session::open(&practice::path(), &chart).unwrap()
    }

    #[test]
    fn a_key_follows_the_content_and_the_name() {
        let key = |name: &str, content: &[u8]| key_of(name, &mut Cursor::new(content)).unwrap();
        let mut long = vec![7_u8; 300_000];
        let before = key("Évening rush.zip.acmi", &long);
        // written on disks: another value would lose every session
        assert_eq!(key("a.acmi", b"abc"), "a-3-01012f58a3ca513f");
        assert_eq!(before, key("Évening rush.zip.acmi", &long));
        assert!(before.starts_with("-vening-rush-300000-") && before.is_ascii());
        assert_ne!(before, key("evening rush.zip.acmi", &long));
        *long.last_mut().unwrap() = 8;
        assert_ne!(before, key("Évening rush.zip.acmi", &long));
    }

    fn heading(time_s: f64, degrees: u16) -> Command {
        Command { time_s, subject: Subject::Callsign("HAWG41".into()), order: Order::Heading(Some(degrees)) }
    }

    fn hostile(track: u32) -> Command {
        Command { time_s: 20.0, subject: Subject::Track(track), order: Order::declare(Identity::Hostile) }
    }

    fn session(commands: &[Command]) -> SavedSession {
        SavedSession { title: "Evening".into(), time_s: 100.0, commands: commands.to_vec(), numbering: "hills".into(), ..SavedSession::default() }
    }

    fn write(keeper: &Keeper, commands: &[Command]) {
        keeper.ask(Request::Write { key: "k".into(), session: session(commands) });
    }

    /// What is written waits for nothing more: a reading comes after it.
    fn read(keeper: &Keeper, numbering: &str) -> Answer {
        let (answer, answered) = channel();
        keeper.ask(Request::Read { key: "k".into(), numbering: numbering.into(), answer });
        answered.recv().unwrap()
    }

    /// Writes at once, without reading the file as a session that opens would.
    fn settle(keeper: &Keeper) {
        let (answer, answered) = channel();
        keeper.ask(Request::Read { key: "another".into(), numbering: String::new(), answer });
        answered.recv().unwrap();
    }

    /// What is left of a session, and all that was taken back in it.
    fn write_after_undo(keeper: &Keeper, commands: &[Command], taken_back: &[Command]) {
        keeper.ask(Request::Write { key: "k".into(), session: SavedSession { taken_back: taken_back.to_vec(), ..session(commands) } });
    }

    fn commands_of(path: &Path) -> Vec<Command> {
        ron::de::from_bytes::<SavedSession>(&fs::read(path).unwrap()).unwrap().commands
    }

    fn files_in(folder: &Folder) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&folder.0).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).filter(|name| name != "sessions.lock").collect();
        names.sort();
        names
    }

    #[test]
    fn orders_come_back_from_the_disk() {
        let folder = Folder::new("sessions");
        let subject = Subject::Callsign("HAWG41".into());
        let mut keeper = Keeper::new(Some(folder.0.clone()));
        let mut session = Session::new(opened(), 100.0, || {});
        keeper.begin(&session, false);
        session.give(&subject, Order::Heading(Some(70)));
        keeper.follow(&session);
        // at once, without waiting for the thread to be quiet
        let mut again = opened();
        keeper.reader().take_back(&mut again);
        assert_eq!((again.saved, again.problem), (session.to_save(), None));

        session.give(&subject, Order::Note("two\nlines \"quoted\"".into()));
        keeper.follow(&session);
        keeper.finish();
        let mut keeper = Keeper::new(Some(folder.0.clone()));
        let mut again = opened();
        keeper.reader().take_back(&mut again);
        assert_eq!(again.saved, session.to_save());

        session.forget_orders();
        keeper.forget(&session);
        let mut again = opened();
        keeper.reader().take_back(&mut again);
        assert_eq!((again.saved, again.problem), (None, None));
        keeper.finish();
        assert_eq!(files_in(&folder), [format!("{}.ron.bak", session.key)]);
    }

    /// Each has its own thread and its own locks, as two programs have.
    #[test]
    fn two_windows_keep_the_orders_of_both() {
        let folder = Folder::new("two-windows");
        let (one, other) = (Keeper::new(Some(folder.0.clone())), Keeper::new(Some(folder.0.clone())));
        write(&one, &[heading(1.0, 70), heading(2.0, 80)]);
        read(&one, "hills");
        // the other one was opened before, and only plays
        write(&other, &[]);
        assert_eq!(read(&other, "hills").saved.unwrap().commands, [heading(1.0, 70), heading(2.0, 80)]);
        std::thread::scope(|scope| {
            for (keeper, degrees) in [(one, 100), (other, 200)] {
                scope.spawn(move || {
                    for count in 1..=15 {
                        let given: Vec<Command> = (0..count).map(|index| heading(10.0 + index as f64, degrees)).collect();
                        write(&keeper, &given);
                        read(&keeper, "hills");
                    }
                });
            }
        });
        let kept = commands_of(&folder.0.join("k.ron"));
        assert_eq!(kept.len(), 32, "{kept:?}");
        assert_eq!(files_in(&folder), ["k.ron"]);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_covered() {
        let folder = Folder::new("unreadable");
        let (path, elsewhere) = (folder.0.join("k.ron"), folder.0.join("elsewhere"));
        let mut keeper = Keeper::new(Some(folder.0.clone()));
        write(&keeper, &[heading(1.0, 70)]);
        read(&keeper, "hills");
        // a folder in its place: it is there, and no system reads it
        fs::rename(&path, &elsewhere).unwrap();
        fs::create_dir(&path).unwrap();
        write(&keeper, &[heading(2.0, 80)]);
        let answer = read(&keeper, "hills");
        assert!(answer.problem.is_some() && answer.saved.unwrap().commands == [heading(2.0, 80)]);
        assert!(keeper.message().is_some_and(|(_, is_problem)| is_problem));
        keeper.finish();
        assert!(path.is_dir());

        // read again at last, it is joined to what was given meanwhile
        fs::remove_dir(&path).unwrap();
        fs::rename(&elsewhere, &path).unwrap();
        let keeper = Keeper::new(Some(folder.0.clone()));
        let answer = read(&keeper, "hills");
        assert!(answer.problem.is_none() && answer.saved.unwrap().commands == [heading(1.0, 70), heading(2.0, 80)]);
        write(&keeper, &[heading(1.0, 70), heading(2.0, 80), heading(3.0, 90)]);
        read(&keeper, "hills");
        assert_eq!((commands_of(&path).len(), files_in(&folder)), (3, vec!["k.ron".to_string()]));
    }

    #[test]
    fn an_order_taken_back_stays_out_until_it_is_given_again() {
        let folder = Folder::new("undone");
        let subject = Subject::Callsign("HAWG41".into());
        let mut keeper = Keeper::new(Some(folder.0.clone()));
        let mut session = Session::new(opened(), 100.0, || {});
        keeper.begin(&session, false);
        session.give(&subject, Order::Heading(Some(70)));
        keeper.follow(&session);
        settle(&keeper);
        session.undo();
        keeper.follow(&session);
        keeper.finish();

        let mut keeper = Keeper::new(Some(folder.0.clone()));
        let mut again = opened();
        keeper.reader().take_back(&mut again);
        assert!(again.saved.as_ref().is_some_and(|saved| saved.commands.is_empty()));
        let mut session = Session::new(again, 100.0, || {});
        keeper.begin(&session, false);
        // the very same one, written, taken back, and given again
        session.give(&subject, Order::Heading(Some(70)));
        keeper.follow(&session);
        settle(&keeper);
        session.undo();
        keeper.follow(&session);
        settle(&keeper);
        session.redo();
        keeper.follow(&session);
        keeper.finish();
        assert_eq!(commands_of(&folder.0.join(format!("{}.ron", session.key))), session.to_save().unwrap().commands);
        assert!(session.has_orders());
    }

    #[test]
    fn taking_back_an_order_leaves_the_same_one_of_another_window() {
        let folder = Folder::new("same-order");
        let path = folder.0.join("k.ron");
        let (one, other) = (Keeper::new(Some(folder.0.clone())), Keeper::new(Some(folder.0.clone())));
        for keeper in [&one, &other] {
            write(keeper, &[heading(1.0, 70)]);
            settle(keeper);
        }
        // the moment is written again and again, with all that was taken back
        for _ in 0..3 {
            write_after_undo(&one, &[], &[heading(1.0, 70)]);
            settle(&one);
        }
        assert_eq!(commands_of(&path), [heading(1.0, 70)]);
        drop(other);
        assert_eq!(commands_of(&path), [heading(1.0, 70)]);
    }

    #[test]
    fn what_is_taken_back_before_it_is_written_is_taken_once() {
        let folder = Folder::new("quick-undo");
        let keeper = Keeper::new(Some(folder.0.clone()));
        let (turn, back) = (heading(5.0, 70), heading(5.0, 80));
        write(&keeper, &[turn.clone(), back.clone(), turn.clone()]);
        write_after_undo(&keeper, &[turn.clone(), back.clone()], &[turn.clone()]);
        let left = [turn.clone(), back, heading(6.0, 90)];
        write_after_undo(&keeper, &left, &[turn.clone()]);
        settle(&keeper);
        write_after_undo(&keeper, &left, &[turn]);
        settle(&keeper);
        assert_eq!(commands_of(&folder.0.join("k.ron")), left);
    }

    #[test]
    fn an_order_taken_back_while_the_file_was_unreadable_leaves_it_later() {
        let folder = Folder::new("undone-unreadable");
        let (path, elsewhere) = (folder.0.join("k.ron"), folder.0.join("elsewhere"));
        let mut keeper = Keeper::new(Some(folder.0.clone()));
        write(&keeper, &[heading(1.0, 70), heading(2.0, 80)]);
        settle(&keeper);
        fs::rename(&path, &elsewhere).unwrap();
        fs::create_dir(&path).unwrap();
        write_after_undo(&keeper, &[heading(1.0, 70)], &[heading(2.0, 80)]);
        keeper.finish();
        fs::remove_dir(&path).unwrap();
        fs::rename(&elsewhere, &path).unwrap();
        let keeper = Keeper::new(Some(folder.0.clone()));
        assert_eq!(read(&keeper, "hills").saved.unwrap().commands, [heading(1.0, 70)]);
        write(&keeper, &[heading(1.0, 70)]);
        settle(&keeper);
        assert_eq!((commands_of(&path), files_in(&folder)), (vec![heading(1.0, 70)], vec!["k.ron".to_string()]));
    }

    #[test]
    fn a_practice_begun_again_puts_the_former_one_aside_at_its_first_order() {
        let folder = Folder::new("practice");
        let path = folder.0.join("k.ron");
        let keeper = Keeper::new(Some(folder.0.clone()));
        // still waiting to be written when the practice begins
        write(&keeper, &[heading(1.0, 70)]);
        keeper.ask(Request::Begin { key: "k".into(), is_anew: true });
        assert_eq!(read(&keeper, "hills").saved.unwrap().commands, [heading(1.0, 70)]);
        write(&keeper, &[heading(2.0, 80)]);
        assert_eq!(read(&keeper, "hills").saved.unwrap().commands, [heading(2.0, 80)]);
        assert_eq!(commands_of(&with_suffix(&path, ".bak")), [heading(1.0, 70)]);
        assert!(keeper.message().is_some_and(|(_, is_problem)| !is_problem));
        // the next ones go on in the same file
        write(&keeper, &[heading(2.0, 80), heading(3.0, 90)]);
        read(&keeper, "hills");
        assert_eq!((commands_of(&path).len(), files_in(&folder).len()), (2, 2));
    }

    #[test]
    fn forgetting_twice_keeps_both() {
        let folder = Folder::new("forgotten");
        let mut keeper = Keeper::new(Some(folder.0.clone()));
        for degrees in [70, 80] {
            write(&keeper, &[heading(1.0, degrees)]);
            keeper.ask(Request::PutAside { key: "k".into() });
        }
        assert!(read(&keeper, "hills").saved.is_none());
        keeper.finish();
        assert_eq!(files_in(&folder), ["k.ron.2.bak", "k.ron.bak"]);
        assert_eq!(commands_of(&folder.0.join("k.ron.bak")), [heading(1.0, 70)]);
        assert_eq!(commands_of(&folder.0.join("k.ron.2.bak")), [heading(1.0, 80)]);
    }

    #[test]
    fn orders_given_while_the_recording_is_opened_again_are_kept() {
        let subject = Subject::Callsign("HAWG41".into());
        let mut former = Session::new(opened(), 100.0, || {});
        former.give(&subject, Order::Heading(Some(70)));
        former.give(&subject, Order::Speed(Some(250)));
        let mut again = opened();
        again.saved = former.to_save();
        let mut session = Session::new(again, 100.0, || {});
        former.undo();
        former.give(&subject, Order::Heading(Some(80)));
        former.give(&subject, Order::Heading(Some(70)));
        session.take_over(&former);
        assert!(session.board == former.board && session.works == former.works && session.to_save() == former.to_save());
    }

    /// The same number is another aircraft once the mountains hide some of them.
    #[test]
    fn what_was_said_of_tracks_is_put_aside_when_they_are_numbered_otherwise() {
        let folder = Folder::new("numbering");
        let keeper = Keeper::new(Some(folder.0.clone()));
        write(&keeper, &[hostile(4014), heading(30.0, 70)]);
        let answer = read(&keeper, "plain");
        let saved = answer.saved.unwrap();
        assert!(answer.problem.is_some() && saved.commands == [heading(30.0, 70)]);
        // the session of the window does not hold what is aside: the file does
        keeper.ask(Request::Write { key: "k".into(), session: SavedSession { numbering: "plain".into(), ..session(&[heading(30.0, 70), hostile(4001)]) } });
        let answer = read(&keeper, "plain");
        assert!(answer.problem.is_none() && answer.saved.unwrap().commands == [heading(30.0, 70), hostile(4001)]);
        // the terrain is as it was again
        let saved = read(&keeper, "hills").saved.unwrap();
        assert_eq!(saved.commands, [heading(30.0, 70), hostile(4014)]);
        assert_eq!(saved.of_other_numberings, [OfTracks { numbering: "plain".into(), commands: vec![hostile(4001)] }]);
    }

    #[test]
    fn a_numbering_follows_the_ground_and_the_radars_not_their_names() {
        let mut world = World::clone(&opened().world);
        let numbering = numbering_of(&world);
        world.stations[0].name = "Tower".into();
        assert_eq!(numbering_of(&world), numbering);
        let removed = world.stations.pop();
        assert!(removed.is_some() && numbering_of(&world) != numbering);
        world.stations.extend(removed);
        world.terrain = world::Terrain::flat();
        assert_ne!(numbering_of(&world), numbering);
    }

    #[test]
    fn the_same_order_given_again_is_another_order() {
        let given = [heading(5.0, 70), heading(5.0, 80), heading(5.0, 70)];
        assert_eq!(missing_from(&given, &given[..2]), given[2..]);
        assert_eq!(missing_from(&given, &[hostile(4001), heading(5.0, 70)]), given[1..]);
        assert!(missing_from(&given[..1], &given).is_empty());
    }

    #[test]
    fn a_damaged_file_is_told_and_put_aside() {
        let folder = Folder::new("damaged");
        fs::create_dir_all(&folder.0).unwrap();
        let mut again = opened();
        let path = folder.0.join(format!("{}.ron", again.key));
        fs::write(&path, b"(time_s: 12.0, commands: [\xff").unwrap();
        Keeper::new(Some(folder.0.clone())).reader().take_back(&mut again);
        assert!(again.saved.is_none() && again.problem.is_some());
        assert!(!path.exists() && with_suffix(&path, ".bak").exists());
    }

    /// As the first version of the program wrote them.
    #[test]
    fn former_files_are_still_read() {
        for (written, identity) in [("DeclareHostile", Identity::Hostile), ("DeclareFriend", Identity::Friend), ("DeclareNeutral", Identity::Neutral), ("DeclareUnknown", Identity::Unknown)] {
            let commands = format!("(commands: [(time_s: 253.0, subject: Track(4014), order: {written})])");
            let of_session = ron::from_str::<SavedSession>(&commands).unwrap().commands;
            assert_eq!(of_session, ron::from_str::<Exercise>(&commands).unwrap().commands);
            let works = picture::Board::new(of_session).works_at(300.0);
            assert_eq!(works[&Subject::Track(4014)].declaration.as_ref().map(|declaration| declaration.identity), Some(identity));
        }
    }

    #[test]
    fn an_exercise_is_read_again_beside_a_recording() {
        for typed in ["evening", "evening.ron", "evening.exercise.ron", "evening.acmi"] {
            assert_eq!(named_as_exercise(&Path::new("folder").join(typed)), Path::new("folder").join("evening.exercise.ron"));
        }
        let folder = Folder::new("exercise");
        let mut session = Session::new(opened(), 100.0, || {});
        session.give(&Subject::Track(4001), Order::declare(Identity::Hostile));
        let path = folder.0.join("evening.exercise.ron");
        write_exercise(&session, &path).unwrap();
        let read: Exercise = ron::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(read == session.exercise_now() && read.commands.len() == session.exercise.commands.len() + 1);
    }
}
