//! What the user did on a recording, kept in a file of its own and taken back when the recording is opened again. One thread reads and
//! writes these files, in the order it is asked to: the interface never waits for the disk.

use crate::session::{Opened, Session};
use i18n::tr;
use picture::Command;
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Several orders given in a row make one writing.
const QUIET: Duration = Duration::from_millis(800);
/// While nothing is ordered, the moment is written now and then: after a crash one is not taken far back.
const MOMENT_EVERY: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSession {
    /// For whoever reads the file.
    pub title: String,
    /// Where one stopped.
    pub time_s: f64,
    /// Those of the user, without those of the exercise.
    pub commands: Vec<Command>,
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
    // FNV-1a
    let bytes = file_name.bytes().chain(length.to_le_bytes()).chain(ends);
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    let stem = file_name.split('.').next().unwrap_or_default();
    // only what every system accepts in the name of a file
    let stem: String = stem.chars().take(40).map(|letter| if letter.is_ascii_alphanumeric() { letter.to_ascii_lowercase() } else { '-' }).collect();
    Ok(format!("{stem}-{length}-{hash:016x}"))
}

/// Where sessions are kept. None: nothing of the user's may be read or written.
pub fn folder(is_automated: bool) -> Option<PathBuf> {
    // a check that gives orders then opens again says where
    if let Some(folder) = std::env::var_os("WAVECTRL_SESSIONS") {
        return Some(folder.into());
    }
    eframe::storage_dir(osm::program().name).filter(|_| !is_automated).map(|folder| folder.join("sessions"))
}

/// Written whole beside its place, then put there at once: a crash leaves the former file, never half of the new one.
fn write_whole(path: &Path, text: &str) -> Result<(), String> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    let write = || -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = fs::File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        // Windows does not rename an open file
        drop(file);
        fs::rename(&temporary, path)
    };
    write().map_err(|e| format!("{}: {e}", path.display()))
}

fn to_text(value: &impl Serialize) -> Result<String, String> {
    ron::ser::to_string_pretty(value, PrettyConfig::default().depth_limit(2)).map_err(|e| e.to_string())
}

/// Extension of a file that is not read any more.
const ASIDE: &str = "ron.bak";

/// A damaged file is put aside as `.bak`, so that nothing written later covers it.
fn read(path: &Path) -> Result<Option<SavedSession>, String> {
    let error = match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(tr!("What you did on this recording could not be read: {error}", error = e)),
        Ok(bytes) => match ron::de::from_bytes(&bytes) {
            Ok(saved) => return Ok(Some(saved)),
            Err(e) => e,
        },
    };
    log::warn!("{}: {error}", path.display());
    let kept_as = path.with_extension(ASIDE);
    match fs::rename(path, &kept_as) {
        Ok(()) => Err(tr!("What you did on this recording was damaged on the disk; the file is kept as {file}", file = kept_as.display())),
        Err(e) => Err(tr!("What you did on this recording could not be read: {error}", error = e)),
    }
}

enum Request {
    Write { key: String, session: SavedSession },
    Read { key: String, answer: Sender<Result<Option<SavedSession>, String>> },
    /// Not deleted: a wrong click must not cost an evening.
    PutAside { key: String },
    Stop,
}

struct Worker {
    folder: PathBuf,
    /// Written once nothing more comes for a moment.
    waiting: Option<(String, SavedSession)>,
    problems: Sender<String>,
}

impl Worker {
    fn run(mut self, requests: &Receiver<Request>) {
        loop {
            let request = if self.waiting.is_some() { requests.recv_timeout(QUIET) } else { requests.recv().map_err(|_| RecvTimeoutError::Disconnected) };
            match request {
                Ok(Request::Write { key, session }) => {
                    if self.waiting.as_ref().is_some_and(|(waiting, _)| *waiting != key) {
                        self.write_waiting();
                    }
                    self.waiting = Some((key, session));
                }
                Ok(Request::Read { key, answer }) => {
                    self.write_waiting();
                    // the program may have ended meanwhile
                    let _ = answer.send(read(&self.path_of(&key)));
                }
                Ok(Request::PutAside { key }) => {
                    self.write_waiting();
                    let path = self.path_of(&key);
                    if let Err(e) = fs::rename(&path, path.with_extension(ASIDE))
                        && e.kind() != ErrorKind::NotFound
                    {
                        self.tell(format!("{}: {e}", path.display()));
                    }
                }
                Err(RecvTimeoutError::Timeout) => self.write_waiting(),
                Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => return self.write_waiting(),
            }
        }
    }

    fn path_of(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.ron"))
    }

    fn write_waiting(&mut self) {
        let Some((key, session)) = self.waiting.take() else { return };
        if let Err(problem) = to_text(&session).and_then(|text| write_whole(&self.path_of(&key), &text)) {
            self.tell(problem);
        }
    }

    fn tell(&self, problem: String) {
        // nobody listens any more once the window is closed
        let _ = self.problems.send(tr!("What you did could not be saved: {error}", error = problem));
    }
}

/// What was last asked to be written, or found as it was opened.
struct Mark {
    key: String,
    change_number: u64,
    time_s: f64,
    at: Instant,
}

/// The interface's side.
pub struct Keeper {
    worker: Option<(Sender<Request>, JoinHandle<()>)>,
    problems: Receiver<String>,
    mark: Option<Mark>,
}

impl Keeper {
    /// Without a folder it keeps nothing.
    pub fn new(folder: Option<PathBuf>) -> Keeper {
        let (problems_sender, problems) = channel();
        let worker = folder.map(|folder| {
            let (sender, requests) = channel();
            let worker = Worker { folder, waiting: None, problems: problems_sender };
            let thread = std::thread::Builder::new().name("sessions".into()).spawn(move || worker.run(&requests)).expect("starting the thread that keeps sessions");
            (sender, thread)
        });
        Keeper { worker, problems, mark: None }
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
        if let (Some((requests, _)), Some(saved)) = (&self.worker, session.to_save()) {
            let _ = requests.send(Request::Write { key: session.key.clone(), session: saved });
        }
    }

    /// After `Session::forget_orders`. The file stays as `.bak`.
    pub fn forget(&mut self, session: &Session) {
        self.mark_as_kept(session);
        if let Some((requests, _)) = &self.worker {
            let _ = requests.send(Request::PutAside { key: session.key.clone() });
        }
    }

    fn mark_as_kept(&mut self, session: &Session) {
        self.mark = Some(Mark { key: session.key.clone(), change_number: session.change_number, time_s: session.time_s(), at: Instant::now() });
    }

    /// For the thread that opens a recording.
    pub fn reader(&self) -> Reader {
        Reader(self.worker.as_ref().map(|(requests, _)| requests.clone()))
    }

    /// Why something was not written, to be told once.
    pub fn problem(&self) -> Option<String> {
        self.problems.try_recv().ok()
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
        if requests.send(Request::Read { key: opened.key.clone(), answer }).is_err() {
            return;
        }
        match answered.recv() {
            Ok(Ok(saved)) => opened.saved = saved,
            Ok(Err(problem)) => opened.problem = Some(problem),
            // the program ends
            Err(_) => {}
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
    write_whole(path, &to_text(&session.exercise_now())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice;
    use picture::{Chart, Exercise, Identity, Order, Subject};
    use std::io::Cursor;

    /// A folder of its own, removed with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("wavectrl-{name}-{}", std::process::id()));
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

    #[test]
    fn orders_come_back_from_the_disk() {
        let folder = Folder::new("sessions");
        let subject = Subject::Callsign("HAWG41".into());
        let mut keeper = Keeper::new(Some(folder.0.clone()));
        let mut session = Session::new(opened(), 100.0, || {});
        keeper.follow(&session);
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
        let left: Vec<PathBuf> = fs::read_dir(&folder.0).unwrap().map(|entry| entry.unwrap().path()).collect();
        assert_eq!(left, [folder.0.join(format!("{}.{ASIDE}", session.key))]);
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
        assert!(!path.exists() && path.with_extension(ASIDE).exists());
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
