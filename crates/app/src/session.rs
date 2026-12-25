//! What is being worked on: a recording played as if it were live, with its exercise, and what the controller does with it.

use crate::player::{Mission, Moment, Player};
use crate::practice;
use crate::saved_session::{self, SavedSession};
use i18n::tr;
use picture::geometry::{METRES_PER_NM, distance_m};
use picture::{Board, Chart, Command, Conflict, Contact, Exercise, Flat, FlightPlan, Order, Picture, Placement, Subject, Work};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::{Side, Terrain, World};

/// The position held where the chart has no sector to give: it is shown as it is, and no sector has this code.
const NO_POSITION: &str = "—";
/// From the origin, the scope still finds the traffic by itself.
const NEAR_CHART_M: f64 = 100.0 * METRES_PER_NM;
/// Without any order, the moment where one stopped is worth keeping from there on.
const WORTH_KEEPING_S: f64 = 60.0;

/// A recording and what goes with it, from the disk or from the program itself.
pub struct Files {
    pub path: PathBuf,
    /// Names what is kept of the recording (`saved_session::key_of`).
    pub key: String,
    pub recording: feed::Loaded,
    pub terrain: Option<Cow<'static, [u8]>>,
    pub exercise: Option<Cow<'static, str>>,
}

/// Made off the interface's thread.
pub struct Opened {
    pub path: PathBuf,
    pub key: String,
    /// What the numbers of the tracks depend on (`saved_session::numbering_of`).
    pub numbering: String,
    pub world: Arc<World>,
    /// Its traffic is where the chart is.
    pub is_on_chart: bool,
    /// The chart where this recording has it; an empty one elsewhere.
    pub chart: Arc<Chart>,
    pub exercise: Exercise,
    pub relief: Option<scope::Relief>,
    /// Lines of the recording that could not be read.
    pub damaged_lines: usize,
    /// What was done with this recording the last time: `saved_session::Reader` fills it.
    pub saved: Option<SavedSession>,
    /// Why what was done could not be taken back.
    pub problem: Option<String>,
    /// That of the controller.
    pub side: Side,
    /// Where the rest comes from, when it is a mission that goes on: `connect` fills it.
    pub mission: Option<Mission>,
}

pub struct Session {
    /// "Senaki, morning traffic".
    pub title: String,
    pub path: PathBuf,
    pub key: String,
    numbering: String,
    pub player: Player,
    pub relief: Option<scope::Relief>,
    pub damaged_lines: usize,
    /// Otherwise its places, its coordinates and its bullseye mean nothing here.
    pub is_on_chart: bool,
    /// Where this recording has it.
    pub chart: Arc<Chart>,
    pub exercise: Exercise,
    pub plans: Vec<Arc<FlightPlan>>,
    /// The commands of the exercise and those of the user.
    pub board: Board,
    /// Those of the user alone, in the order they were given, former sessions included.
    given: Vec<Command>,
    /// What each gesture of the user gave, the last one at the end: one is taken back whole.
    steps: Vec<Vec<Command>>,
    /// Those taken back, to be given again; a new order empties it.
    undone: Vec<Vec<Command>>,
    /// Taken back and maybe in the file already: `saved_session` takes them out of it.
    taken_back: Vec<Command>,
    /// Another number after each thing done that must be kept.
    pub change_number: u64,
    /// Something of it is kept already.
    is_kept: bool,
    /// Told once the recording is open, and whether it is a problem.
    opening_message: Option<(String, bool)>,
    pub start_unix_s: i64,
    pub duration_s: f64,

    /// Debrief was last asked for what no radar sees.
    explains: bool,
    /// The last moment the player gave, and what follows from it.
    pub moment: Moment,
    pub works: HashMap<Subject, Work>,
    pub contacts: Vec<Contact>,
    /// The soonest first, those of flights the controller works on.
    pub conflicts: Vec<Conflict>,
    /// Pairs whose alert was acknowledged: still red on the scope, without the box.
    pub acknowledged: Vec<[Subject; 2]>,
}

/// The files beside a recording: `senaki.terrain`, `senaki.exercise.ron`.
fn beside(path: &Path, extension: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Tacview writes "name.acmi", "name.zip.acmi" and "name.txt.acmi"
    let stem = name.strip_suffix(".acmi").unwrap_or(&name);
    let stem = stem.strip_suffix(".zip").or_else(|| stem.strip_suffix(".txt")).unwrap_or(stem);
    path.with_file_name(format!("{stem}.{extension}"))
}

/// What a file beside a recording holds. None when there is no such file; one that cannot be read is an error: without its terrain a
/// recording would show what the mountains hide.
fn unless_absent<T>(path: &Path, read: io::Result<T>) -> Result<Option<T>, String> {
    match read {
        Ok(content) => Ok(Some(content)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl Files {
    fn read(path: &Path) -> Result<Files, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let key = std::fs::File::open(path).and_then(|mut file| saved_session::key_of(&name, &mut file));
        let (terrain, exercise) = (beside(path, "terrain"), beside(path, "exercise.ron"));
        Ok(Files {
            recording: feed::read(path)?,
            key: key.map_err(|e| format!("{}: {e}", path.display()))?,
            terrain: unless_absent(&terrain, std::fs::read(&terrain))?.map(Cow::Owned),
            exercise: unless_absent(&exercise, std::fs::read_to_string(&exercise))?.map(Cow::Owned),
            path: path.to_path_buf(),
        })
    }
}

/// `practice::path` opens what the program holds.
pub fn open(path: &Path, chart: &Chart) -> Result<Opened, String> {
    build(if practice::is_practice(path) { practice::files()? } else { Files::read(path)? }, chart, Side::Blue)
}

pub fn build(files: Files, chart: &Chart, side: Side) -> Result<Opened, String> {
    let could_not_read = |extension: &str, error: String| format!("{}: {error}", beside(&files.path, extension).display());
    let terrain = match &files.terrain {
        Some(bytes) => Terrain::parse(bytes).map_err(|e| could_not_read("terrain", e))?,
        None => Terrain::flat(),
    };
    let mut exercise: Exercise = match &files.exercise {
        Some(text) => ron::from_str(text).map_err(|e| could_not_read("exercise.ron", e.to_string()))?,
        None => Exercise::default(),
    };
    let recording = files.recording.recording;
    let placement = Placement::of(chart, &recording.anchors);
    let is_on_chart = placement.is_some();
    // nothing of a chart of elsewhere holds here
    let mut placed = placement.map_or_else(Chart::default, |placement| Chart { placement: placement.clone(), ..placement.placed(chart) });
    if let Some(bullseye) = recording.bullseye(side) {
        (placed.bullseye, placed.bullseye_name) = (Some(bullseye), recording.bullseye_name(side).to_string());
    }
    placed.variation_deg = exercise.variation_deg.unwrap_or(placed.variation_deg);
    if exercise.position.is_empty() {
        exercise.position = placed.sectors.first().map_or(NO_POSITION, |sector| sector.code.as_str()).to_string();
    }
    let mut stations = radar::stations(&recording, &placed.airfield_radars, side);
    // a controller calls their own AWACS as its flight plan does
    for station in &mut stations {
        if let Some(plan) = exercise.plans.iter().find(|plan| plan.spoken == station.name) {
            station.name = plan.callsign.clone();
        }
    }
    let world = World { recording, terrain, stations };
    Ok(Opened {
        path: files.path,
        key: files.key,
        numbering: saved_session::numbering_of(&world),
        relief: relief_of(&world.terrain),
        world: Arc::new(world),
        is_on_chart,
        chart: Arc::new(placed),
        exercise,
        damaged_lines: files.recording.damage_count,
        saved: None,
        problem: None,
        side,
        mission: None,
    })
}

/// None when there is no terrain.
pub fn relief_of(terrain: &Terrain) -> Option<scope::Relief> {
    (!terrain.is_flat()).then(|| scope::Relief::new(terrain.columns(), terrain.rows(), terrain.west_m(), terrain.south_m(), terrain.cell_m(), terrain.heights()))
}

/// In the middle of `places`, whatever a few strays do.
fn median(places: impl Iterator<Item = Flat>) -> Option<Flat> {
    let (mut easts, mut norths): (Vec<f64>, Vec<f64>) = places.map(|[east, north]| (east, north)).unzip();
    let middle = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).copied()
    };
    Some([middle(&mut easts)?, middle(&mut norths)?])
}

impl Opened {
    /// Where one stopped the last time; none at the very end, where nothing is left to do.
    pub fn resumes_at_s(&self) -> Option<f64> {
        let last_s = self.world.recording.duration_s - 1.0;
        self.saved.as_ref().map(|saved| saved.time_s).filter(|time_s| (1.0..last_s).contains(time_s))
    }

    /// The first that matters.
    fn message(&self, start_unix_s: i64) -> Option<(String, bool)> {
        if let Some(problem) = &self.problem {
            return Some((problem.clone(), true));
        }
        if self.damaged_lines > 0 {
            return Some((tr!("{count} damaged lines were skipped", count = self.damaged_lines), true));
        }
        if self.world.stations.is_empty() {
            return Some((tr!("No radar of your side in this recording: the scope stays empty").to_string(), true));
        }
        if let Some(time_s) = self.resumes_at_s() {
            return Some((tr!("Taken back where you stopped, at {time}", time = clock_text(start_unix_s, time_s)), false));
        }
        self.exercise.plans.is_empty().then(|| (tr!("No flight plan came with this recording: flights are tracks, with the code they answer").to_string(), false))
    }
}

/// "09:42:18".
fn clock_text(start_unix_s: i64, time_s: f64) -> String {
    let second = second_of_day(start_unix_s, time_s);
    format!("{:02}:{:02}:{:02}", second / 3600, second / 60 % 60, second % 60)
}

fn second_of_day(start_unix_s: i64, time_s: f64) -> u32 {
    (start_unix_s + time_s.floor() as i64).rem_euclid(86_400) as u32
}

impl Session {
    /// Computes the first picture: too long for the interface's thread.
    pub fn new(opened: Opened, start_s: f64, repaint: impl Fn() + Send + 'static) -> Session {
        let recording = &opened.world.recording;
        let file_stem = opened.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let title = [&opened.exercise.title, &recording.title].into_iter().find(|title| !title.is_empty()).cloned().unwrap_or(file_stem);
        let (start_unix_s, duration_s) = (recording.start_unix_s, recording.duration_s);
        let opening_message = opened.message(start_unix_s);
        // given away: a world that others hold would be copied to grow
        let player = match opened.mission {
            Some(mission) => Player::of_mission(opened.world, opened.side, mission, repaint),
            None => Player::new(opened.world, opened.side, start_s, repaint),
        };
        let mut board = Board::new(opened.exercise.commands.clone());
        let is_kept = opened.saved.is_some();
        let mut given = opened.saved.map(|saved| saved.commands).unwrap_or_default();
        // an exercise that was saved beside the recording holds some of them already
        given.retain(|command| command.time_s.is_finite());
        let given = saved_session::missing_from(&given, &opened.exercise.commands);
        given.iter().cloned().for_each(|command| board.give(command));
        let mut session = Session {
            title,
            path: opened.path,
            key: opened.key,
            numbering: opened.numbering,
            moment: player.moment(),
            player,
            relief: opened.relief,
            damaged_lines: opened.damaged_lines,
            is_on_chart: opened.is_on_chart,
            chart: opened.chart,
            explains: false,
            plans: opened.exercise.plans.iter().cloned().map(Arc::new).collect(),
            board,
            steps: given.iter().map(|command| vec![command.clone()]).collect(),
            undone: Vec::new(),
            taken_back: Vec::new(),
            given,
            change_number: 0,
            is_kept,
            opening_message,
            exercise: opened.exercise,
            start_unix_s,
            duration_s,
            works: HashMap::new(),
            contacts: Vec::new(),
            conflicts: Vec::new(),
            acknowledged: Vec::new(),
        };
        session.follow();
        session
    }

    /// Takes the last picture, if it is new. Call it at the start of each frame.
    pub fn update(&mut self) {
        if self.player.moment_number() != self.moment.number {
            self.moment = self.player.moment();
            self.player.reveal();
            self.duration_s = self.moment.duration_s;
            self.follow();
        }
    }

    /// A mission that goes on: Debrief stays closed.
    pub fn is_live(&self) -> bool {
        self.moment.live.is_some()
    }

    /// What no radar sees is the truth: it is asked for while Debrief shows it, and at no other time. Call it at each frame.
    pub fn explain(&mut self, is_wanted: bool) {
        if self.explains != is_wanted {
            self.explains = is_wanted;
            self.player.explain(is_wanted);
        }
    }

    fn follow(&mut self) {
        self.works = self.board.works_at(self.moment.picture.time_s);
        self.contacts = picture::flight::contacts(&self.moment.picture, &self.plans, &self.works);
        self.conflicts = picture::conflict::find(&self.contacts, &self.chart.airfields);
        // an alert that ended may come back: it must be seen again
        self.acknowledged.retain(|pair| self.conflicts.iter().any(|conflict| conflict.between == *pair));
    }

    /// Seconds since the start of the recording.
    pub fn time_s(&self) -> f64 {
        self.moment.picture.time_s
    }

    /// Seconds of the day at the start of the recording.
    pub fn day_start_s(&self) -> f64 {
        f64::from(second_of_day(self.start_unix_s, 0.0))
    }

    pub fn picture(&self) -> &Picture {
        &self.moment.picture
    }

    /// One order, as most gestures give.
    #[cfg(test)]
    pub fn give(&mut self, subject: &Subject, order: Order) {
        self.give_together(subject, vec![order]);
    }

    /// Orders of one gesture: they are taken back together.
    pub fn give_together(&mut self, subject: &Subject, orders: Vec<Order>) {
        let time_s = self.time_s();
        self.undone.clear();
        self.add_step(orders.into_iter().map(|order| Command { time_s, subject: subject.clone(), order }).collect());
    }

    fn add_step(&mut self, step: Vec<Command>) {
        for command in &step {
            // the same one, taken back a moment ago: it is in force again
            if let Some(index) = self.taken_back.iter().position(|taken_back| taken_back == command) {
                self.taken_back.remove(index);
            }
            self.board.give(command.clone());
            self.given.push(command.clone());
        }
        self.steps.push(step);
        self.change_number += 1;
        self.follow();
    }

    /// The last gesture of the user, which `undo` takes back.
    pub fn last_step(&self) -> Option<&[Command]> {
        self.steps.last().map(Vec::as_slice)
    }

    /// The last one taken back, which `redo` gives again.
    pub fn next_step(&self) -> Option<&[Command]> {
        self.undone.last().map(Vec::as_slice)
    }

    pub fn undo(&mut self) {
        let Some(step) = self.steps.pop() else { return };
        for command in step.iter().rev() {
            self.board.take_back(command);
            if let Some(index) = self.given.iter().rposition(|given| given == command) {
                self.given.remove(index);
            }
            self.taken_back.push(command.clone());
        }
        self.undone.push(step);
        self.change_number += 1;
        self.follow();
    }

    pub fn redo(&mut self) {
        if let Some(step) = self.undone.pop() {
            self.add_step(step);
        }
    }

    /// What was done in `former`, the same recording, while this one was being read.
    pub fn take_over(&mut self, former: &Session) {
        let Some(saved) = former.to_save().filter(|_| former.key == self.key) else { return };
        let saved = saved.for_numbering(&self.numbering);
        let [_, taken_back] = saved.changes_since(&self.given);
        let [given, _] = saved.changes_since(self.board.all());
        for command in taken_back {
            self.board.take_back(&command);
            if let Some(index) = self.given.iter().rposition(|given| *given == command) {
                self.given.remove(index);
            }
            if let Some(index) = self.steps.iter().rposition(|step| step.as_slice() == std::slice::from_ref(&command)) {
                self.steps.remove(index);
            }
            self.taken_back.push(command);
        }
        for command in given {
            self.add_step(vec![command]);
        }
        self.follow();
    }

    /// Whether the user gave any order.
    pub fn has_orders(&self) -> bool {
        !self.given.is_empty()
    }

    /// Back to the commands of the exercise alone. Then call `Keeper::forget`.
    pub fn forget_orders(&mut self) {
        self.given.clear();
        self.steps.clear();
        self.undone.clear();
        self.taken_back.clear();
        self.board = Board::new(self.exercise.commands.clone());
        self.acknowledged.clear();
        self.is_kept = false;
        self.change_number += 1;
        self.follow();
    }

    /// What must be found again at the next opening. None as long as nothing is worth it: a practice begun again does not erase the
    /// former one before the first order.
    pub fn to_save(&self) -> Option<SavedSession> {
        let is_followed = self.time_s() >= WORTH_KEEPING_S && !practice::is_practice(&self.path);
        // an order taken back must leave the file, even when it was the only one
        let is_worth_it = self.has_orders() || !self.taken_back.is_empty() || self.is_kept || is_followed;
        // a mission is no file: nobody will open it again
        (is_worth_it && !crate::connect::is_mission(&self.path)).then(|| SavedSession {
            title: self.title.clone(),
            time_s: self.time_s(),
            commands: self.given.clone(),
            taken_back: self.taken_back.clone(),
            numbering: self.numbering.clone(),
            of_other_numberings: Vec::new(),
        })
    }

    /// The exercise as it is now, with every order given.
    pub fn exercise_now(&self) -> Exercise {
        let position = if self.exercise.position == NO_POSITION { String::new() } else { self.exercise.position.clone() };
        Exercise {
            title: self.title.clone(),
            position,
            plans: self.plans.iter().map(|plan| FlightPlan::clone(plan)).collect(),
            commands: self.board.all().to_vec(),
            ..self.exercise.clone()
        }
    }

    /// Where an exercise is found again with the recording.
    pub fn exercise_path(&self) -> PathBuf {
        beside(&self.path, "exercise.ron")
    }

    /// "senaki.terrain": the file that would bring the mountains.
    pub fn terrain_name(&self) -> String {
        beside(&self.path, "terrain").file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// For the status bar, once the recording is open: what one should know first, and whether it is a problem.
    pub fn take_opening_message(&mut self) -> Option<(String, bool)> {
        self.opening_message.take()
    }

    /// Where the scope should look when the traffic is far from the chart: around what the radars see now, else around the radars
    /// themselves. None: the chart's own place.
    pub fn suggested_centre(&self) -> Option<Flat> {
        if self.is_on_chart {
            let placement = &self.chart.placement;
            return (!placement.is_same_map()).then(|| placement.on_map([0.0, 0.0]));
        }
        let picture = self.picture();
        let seen = median(picture.tracks.iter().map(|track| track.position)).or_else(|| median(picture.radars.iter().map(|radar| radar.position)));
        seen.filter(|&centre| distance_m([0.0, 0.0], centre) > NEAR_CHART_M)
    }

    pub fn contact(&self, subject: &Subject) -> Option<&Contact> {
        crate::control::find_contact(&self.contacts, subject)
    }

    /// The first conflict that nobody acknowledged.
    pub fn alert(&self) -> Option<&Conflict> {
        self.conflicts.iter().find(|conflict| !self.acknowledged.contains(&conflict.between))
    }

    pub fn acknowledge(&mut self) {
        if let Some(between) = self.alert().map(|conflict| conflict.between.clone()) {
            self.acknowledged.push(between);
        }
    }

    pub fn second_of_day(&self, time_s: f64) -> u32 {
        second_of_day(self.start_unix_s, time_s)
    }

    /// "09:42:18".
    pub fn clock(&self, time_s: f64) -> String {
        clock_text(self.start_unix_s, time_s)
    }

    /// "09:42".
    pub fn short_clock(&self, time_s: f64) -> String {
        self.clock(time_s)[..5].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart() -> Chart {
        ron::from_str::<Chart>(include_str!("../data/georgia.ron")).unwrap().from_nautical()
    }

    /// Opens `content` alone in a folder of its own.
    fn open_alone(name: &str, content: &[u8]) -> Opened {
        let folder = std::env::temp_dir().join(format!("wavectrl-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{name}.acmi"));
        std::fs::write(&path, content).unwrap();
        let opened = open(&path, &chart());
        std::fs::remove_dir_all(&folder).unwrap();
        opened.unwrap()
    }

    #[test]
    fn files_beside_a_recording() {
        for name in ["senaki.acmi", "senaki.zip.acmi", "senaki.txt.acmi"] {
            assert_eq!(beside(&Path::new("samples").join(name), "terrain"), Path::new("samples").join("senaki.terrain"));
        }
    }

    #[test]
    fn a_recording_of_the_chart_opens_without_anything_beside_it() {
        let opened = open_alone("alone", practice::RECORDING);
        assert!(opened.relief.is_none() && opened.exercise.plans.is_empty() && opened.exercise.position == "SA");
        let mut session = Session::new(opened, 300.0, || {});
        assert!(!session.contacts.is_empty() && session.contacts.iter().all(|contact| contact.plan.is_none()));
        assert_eq!(session.suggested_centre(), None);
        assert!(session.take_opening_message().is_some_and(|(_, is_problem)| !is_problem));
    }

    /// Opened as a flat world, it would show what the mountains hide.
    #[test]
    fn a_terrain_that_cannot_be_read_is_an_error() {
        let folder = std::env::temp_dir().join(format!("wavectrl-unreadable-{}", std::process::id()));
        // a folder where the file should be: it exists, and no system reads it
        std::fs::create_dir_all(folder.join("alone.terrain")).unwrap();
        std::fs::write(folder.join("alone.acmi"), practice::RECORDING).unwrap();
        let opened = open(&folder.join("alone.acmi"), &chart());
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(opened.err().is_some_and(|error| error.contains("alone.terrain")));
    }

    /// As DCS gives them: metres from an origin far away from Senaki.
    #[test]
    fn a_recording_of_elsewhere_is_shown_where_its_radars_are() {
        let mut text = String::from("FileType=text/acmi/tacview\nFileVersion=2.2\n0,ReferenceTime=2026-12-24T09:00:00Z\n#0\n");
        text += "1,T=0|0|100|0|0|0|650000|-280000|0,Type=Ground+Static+AntiAircraft,Name=55G6 EWR,Color=Blue\n";
        for second in 0..60 {
            text += &format!("#{second}\n2,T=0|0|8000|0|0|0|{}|-250000|90,Type=Air+FixedWing,Name=F-16C_50,Color=Red\n", 660_000 + second * 200);
        }
        let opened = open_alone("elsewhere", text.as_bytes());
        assert_eq!((opened.world.stations.len(), opened.exercise.position.as_str()), (1, NO_POSITION));
        let session = Session::new(opened, 50.0, || {});
        let centre = session.suggested_centre().unwrap();
        assert!(distance_m(centre, [650_000.0, -280_000.0]) < 60_000.0, "{centre:?}");
        assert_eq!(session.exercise_now().position, "");
    }

    #[test]
    fn a_session_is_taken_back_as_it_was_left() {
        let chart = chart();
        let open_practice = || open(&practice::path(), &chart).unwrap();
        let mut session = Session::new(open_practice(), 100.0, || {});
        assert_eq!(session.to_save(), None);
        let subject = Subject::Callsign("HAWG41".into());
        session.give(&subject, Order::Level(50));
        let taken_back = |saved: Option<SavedSession>| {
            let opened = Opened { saved, ..open_practice() };
            let start_s = opened.resumes_at_s().unwrap_or(0.0);
            Session::new(opened, start_s, || {})
        };
        let mut again = taken_back(session.to_save());
        assert!(again.time_s() == 100.0 && again.board == session.board && again.works == session.works);
        assert_eq!(again.to_save(), session.to_save());

        // an exercise saved with the orders in it does not give them twice
        let saved = session.to_save();
        let opened = Opened { saved, exercise: session.exercise_now(), ..open_practice() };
        assert_eq!(Session::new(opened, 100.0, || {}).board.all().len(), session.board.all().len());

        again.forget_orders();
        assert!(!again.has_orders() && again.to_save().is_none() && again.board.all() == again.exercise.commands);
    }
}
