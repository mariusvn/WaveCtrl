//! What is being worked on: a recording played as if it were live, with its exercise, and what the controller does with it.

use crate::dcs_pavement::Pavements;
use crate::missing;
use crate::player::{LIVE_DELAY_S, Mission, Moment, Player, VideoPicture, Wishes};
use crate::practice;
use crate::saved_session::{self, SavedSession};
use crate::theatres;
use i18n::tr;
use picture::chart::{AirfieldRadar, Sector};
use picture::conflict::Minima;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, distance_m};
use picture::surface::{self, Occupied, Plan, RunwayAxis};
use picture::exercise::Weather;
use picture::{Board, Chart, Command, Conflict, Contact, Exercise, Flat, FlightPlan, MapFile, Order, Picture, Placement, Position, Procedures, Subject, Work};
use radar::inspection::{Aim, Beam};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use together::{Ask, Guest, MemberId, Room};
use world::{Airport, Recording, Side, Terrain, World};

/// The position held where the chart has no sector to give: it is shown as it is, and no sector has this code.
const NO_POSITION: &str = "—";
/// From the origin, the scope still finds the traffic by itself.
const NEAR_CHART_M: f64 = 100.0 * METRES_PER_NM;
/// Of an approach radar that the user declares: as those of the sample.
const DECLARED_MAST_M: f64 = 25.0;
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
    /// Where the side works, on the chart of a real theatre: the scope opens there.
    centre: Option<Flat>,
    /// Of the airports, as DCS has them: `read_plans` fills it.
    plans_of_airports: Vec<Plan>,
    pavements: Option<Pavements>,
    ranges: Option<MapFile>,
    missing: Option<missing::Reason>,
    /// Of the airfields of the chart, by their index: the wind of the exercise chose their runway.
    decided_runways: Vec<usize>,
    pub exercise: Exercise,
    pub relief: Option<scope::Relief>,
    /// Metres between two heights, when the terrain is that of a theatre of the program and not of a file.
    theatre_cell_m: Option<f64>,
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
    /// Or the session that it is shared in: `shared` fills it.
    pub guest: Option<Arc<Guest>>,
}

/// The room that one shares with the controllers of one's side, as it was last read.
pub struct Shared {
    pub guest: Arc<Guest>,
    pub room: Arc<Room>,
    room_number: u64,
    pub you: MemberId,
    /// The positions one holds, the main one first.
    pub mine: Vec<String>,
    /// Drawn with them: the positions take their limits from it.
    limits_of: Vec<Sector>,
}

impl Shared {
    pub fn is_mine(&self, code: &str) -> bool {
        self.mine.iter().any(|mine| mine == code)
    }

    /// The first position one holds; none for who watches.
    pub fn own(&self) -> Option<&str> {
        self.room.member(self.you)?.positions.first().map(String::as_str)
    }
}

pub struct Session {
    /// "Senaki, morning traffic".
    pub title: String,
    pub path: PathBuf,
    pub key: String,
    numbering: String,
    pub player: Player,
    pub relief: Option<scope::Relief>,
    theatre_cell_m: Option<f64>,
    pub damaged_lines: usize,
    /// Otherwise its places, its coordinates and its bullseye mean nothing here.
    pub is_on_chart: bool,
    /// Where this recording has it, with the runways in use.
    pub chart: Arc<Chart>,
    centre: Option<Flat>,
    /// Of the airports, as DCS has them; none without it.
    pub plans_of_airports: Vec<Plan>,
    /// How the ground of each looks, from close.
    pub pavements: Option<Pavements>,
    /// Those of the NTTR as DCS draws them, in flat metres; none elsewhere, or without DCS.
    pub ranges: Option<MapFile>,
    /// Why those layers of DCS are not there, when they should be.
    pub missing: Option<missing::Reason>,
    /// Airfields whose runway the wind or the user chose: the traffic does not change it.
    decided_runways: Vec<usize>,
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
    /// What was last asked of the radars.
    wishes: Wishes,
    beam_clock: BeamClock,
    picture_came_at: Instant,
    /// The last moment the player gave, and what follows from it.
    pub moment: Moment,
    pub works: HashMap<Subject, Work>,
    pub contacts: Vec<Contact>,
    /// The soonest first, those of flights the controller works on.
    pub conflicts: Vec<Conflict>,
    /// Of the conflict alert: `use_minima` changes them.
    pub minima: Minima,
    /// Pairs whose alert was acknowledged: still red on the scope, without the box.
    pub acknowledged: Vec<[Subject; 2]>,
    /// Runways where an aircraft is.
    pub busy_runways: Vec<RunwayAxis>,
    /// Those where another one is about to land.
    pub occupied: Vec<Occupied>,
    /// With other controllers; none when one is alone.
    pub shared: Option<Shared>,
}

/// The time between two pictures, for what turns without a jerk: pictures only come once a second.
#[derive(Clone, Copy, Debug)]
struct BeamClock {
    shown_s: f64,
    read_at: Instant,
}

impl BeamClock {
    /// Farther than this from the picture, one jumped.
    const LONGEST_GAP_S: f64 = 1.5;
    /// A picture may come a little early or late: what is shown follows without a jerk.
    const CATCH_UP_S: f64 = 0.4;

    /// `picture_s`: time of the picture, which came `age_s` seconds ago.
    fn advance(&mut self, picture_s: f64, age_s: f64, speed: Option<u32>, delta_s: f64) -> f64 {
        let Some(speed) = speed.map(f64::from) else {
            self.shown_s = picture_s;
            return picture_s;
        };
        // no farther than the next picture: the radars' thread may be late
        let target_s = picture_s + (age_s * speed).min(1.2);
        let walked_s = self.shown_s + delta_s * speed;
        let gap_s = target_s - walked_s;
        self.shown_s = if gap_s.abs() > Self::LONGEST_GAP_S * speed.max(1.0) { target_s } else { walked_s + gap_s * (delta_s / Self::CATCH_UP_S).min(1.0) };
        self.shown_s
    }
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

/// The mission of a shared session, for a guest: its chart is that of the host, its mountains are those of the program. Reads files: not
/// from the interface's thread.
pub fn of_guest(mission: &together::Mission, guest: Arc<Guest>, repaint: impl Fn() + Send + Sync + 'static) -> Session {
    let mut chart = mission.chart.clone();
    chart.placement = mission.placement.clone();
    let found = theatres::terrain_of(&chart, mission.centre.unwrap_or_default());
    let theatre_cell_m = found.as_ref().map(|(_, cell_m)| *cell_m);
    let terrain = found.map(|(terrain, _)| terrain).or_else(|| practice::terrain_of(&chart)).unwrap_or_else(Terrain::flat);
    let recording = Recording { title: mission.title.clone(), start_unix_s: mission.start_unix_s, ..Recording::default() };
    let world = World { recording, terrain, stations: Vec::new(), airports: Vec::new() };
    let mut opened = Opened {
        // a mission is no file: nobody opens it again
        path: crate::connect::path_of(&mission.title),
        key: "shared".into(),
        numbering: String::new(),
        relief: relief_of(&world.terrain),
        theatre_cell_m,
        world: Arc::new(world),
        is_on_chart: !chart.airfields.is_empty(),
        chart: Arc::new(chart),
        centre: mission.centre,
        plans_of_airports: Vec::new(),
        ranges: None,
        missing: None,
        pavements: None,
        decided_runways: Vec::new(),
        exercise: Exercise { position: NO_POSITION.into(), ..Exercise::default() },
        damaged_lines: 0,
        saved: None,
        problem: None,
        side: if mission.is_red { Side::Red } else { Side::Blue },
        mission: None,
        guest: Some(guest),
    };
    opened.read_plans();
    Session::new(opened, 0.0, repaint)
}

impl Opened {
    pub fn centre(&self) -> Option<Flat> {
        self.centre
    }
}

/// `practice::path` opens what the program holds.
pub fn open(path: &Path, chart: &Chart) -> Result<Opened, String> {
    build(if practice::is_practice(path) { practice::files()? } else { Files::read(path)? }, chart, Side::Blue)
}

pub fn build(files: Files, chart: &Chart, side: Side) -> Result<Opened, String> {
    let could_not_read = |extension: &str, error: String| format!("{}: {error}", beside(&files.path, extension).display());
    let mut exercise: Exercise = match &files.exercise {
        Some(text) => ron::from_str(text).map_err(|e| could_not_read("exercise.ron", e.to_string()))?,
        None => Exercise::default(),
    };
    let recording = files.recording.recording;
    // a map that counts from the origin of our own chart was drawn over it, invented sectors included: the sample. Any other is a real one.
    let is_invented = Placement::of(chart, &recording.anchors).is_some_and(|placement| placement.is_same_map());
    let theatre = if is_invented { None } else { theatres::locate(&recording, side) };
    let terrain = match (&files.terrain, &theatre) {
        (Some(bytes), _) => Terrain::parse(bytes).map_err(|e| could_not_read("terrain", e))?,
        (None, Some(theatre)) => theatre.terrain(),
        (None, None) => Terrain::flat(),
    };
    let theatre_cell_m = theatre.as_ref().filter(|_| files.terrain.is_none()).map(|theatre| theatre.cell_m);
    let is_on_chart = is_invented || theatre.is_some();
    let centre = theatre.as_ref().map(|theatre| theatre.centre);
    let mut placed = match theatre {
        Some(theatre) => theatre.chart,
        None if is_invented => chart.clone(),
        // nothing of a chart of elsewhere holds here
        None => Chart::default(),
    };
    if let Some(bullseye) = recording.bullseye(side) {
        (placed.bullseye, placed.bullseye_name) = (Some(bullseye), recording.bullseye_name(side).to_string());
    }
    if let Some(variation_deg) = exercise.variation_deg {
        // from true north, as everybody writes it; the north of the flat map is another one
        let here = centre.map_or([0.0, 0.0], |centre| placed.placement.on_chart(centre));
        placed.variation_deg = variation_deg + placed.placement.turn_deg(here);
    }
    let mut decided_runways = Vec::new();
    for weather in &exercise.weather {
        let Some(index) = placed.airfields.iter().position(|airfield| airfield.name == weather.airfield) else { continue };
        // pilots are given a magnetic wind
        let wind = (f64::from(weather.wind_from_deg) + placed.variation_deg, f64::from(weather.wind_kt));
        let name = placed.airfields[index].runway_for(Some(wind), &[]).to_string();
        placed.airfields[index].use_runway(&name);
        decided_runways.push(index);
    }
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
    let airports = placed.airfields.iter().map(|airfield| Airport { position: airfield.position, elevation_m: airfield.elevation_ft * METRES_PER_FOOT }).collect();
    let world = World { recording, terrain: terrain.with_sea(&placed.sea), stations, airports };
    Ok(Opened {
        path: files.path,
        key: files.key,
        numbering: saved_session::numbering_of(&world),
        relief: relief_of(&world.terrain),
        theatre_cell_m,
        world: Arc::new(world),
        is_on_chart,
        chart: Arc::new(placed),
        centre,
        plans_of_airports: Vec::new(),
        ranges: None,
        missing: None,
        pavements: None,
        decided_runways,
        exercise,
        damaged_lines: files.recording.damage_count,
        saved: None,
        problem: None,
        side,
        mission: None,
        guest: None,
    })
}

/// What the map of DCS on this computer has of this chart, whose runways take the places of those of DCS: plans of the airports, their
/// ground, the ranges. Without them, why.
fn layers_of_dcs(chart: &mut Arc<Chart>) -> (Vec<Plan>, Option<Pavements>, Option<MapFile>, Option<missing::Reason>) {
    let found = crate::dcs_ground::of_chart(chart);
    let reason = missing::reason(chart, found.is_some());
    let Some((map, plans)) = found else { return (Vec::new(), None, None, reason) };
    let ranges = (chart.name == "Nevada").then(|| crate::dcs_ranges::read(&map)).flatten();
    for airfield in &mut Arc::make_mut(chart).airfields {
        if let Some(plan) = surface::plan_of(&plans, airfield) {
            plan.correct(airfield);
        }
    }
    (plans, Some(Pavements::new(map)), ranges, reason)
}

/// None when there is no terrain.
pub fn relief_of(terrain: &Terrain) -> Option<scope::Relief> {
    (!terrain.is_flat()).then(|| scope::Relief::new(terrain.columns(), terrain.rows(), terrain.west_m(), terrain.south_m(), terrain.cell_m(), terrain.heights()))
}

/// In the middle of `places`, whatever a few strays do.
pub fn median(places: impl Iterator<Item = Flat>) -> Option<Flat> {
    let (mut easts, mut norths): (Vec<f64>, Vec<f64>) = places.map(|[east, north]| (east, north)).unzip();
    let middle = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).copied()
    };
    Some([middle(&mut easts)?, middle(&mut norths)?])
}

impl Opened {
    /// Gives an approach radar to these airfields of the chart, by their names. A recording does not say which airfields have one, so none
    /// has until the user says so: a radar that the mission does not have would show aircraft that no controller of it sees.
    /// Call it before what was done with the recording is taken back: the tracks get other numbers.
    pub fn declare_radars(&mut self, airfields: &[String]) {
        let stations = &self.world.stations;
        let wanted = self.chart.airfields.iter().filter(|airfield| airfields.contains(&airfield.name) && !stations.iter().any(|station| station.name == airfield.name));
        let declared: Vec<AirfieldRadar> = wanted.map(|airfield| AirfieldRadar { name: airfield.name.clone(), position: airfield.position, mast_m: DECLARED_MAST_M }).collect();
        if declared.is_empty() {
            return;
        }
        let world = Arc::make_mut(&mut self.world);
        let carried = std::mem::replace(&mut world.stations, radar::stations(&Recording::default(), &declared, self.side));
        world.stations.extend(carried);
        self.numbering = saved_session::numbering_of(world);
    }

    /// Takes the plans of the airports from the DCS of this computer, if there is one: its runways are then those of the chart, to the
    /// metre. Reads many files: not from the interface's thread.
    pub fn read_plans(&mut self) {
        (self.plans_of_airports, self.pavements, self.ranges, self.missing) = layers_of_dcs(&mut self.chart);
    }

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
        if self.guest.is_some() {
            return None;
        }
        if self.world.stations.is_empty() && self.centre.is_some() {
            return Some((tr!("No radar of your side in this recording: the scope stays empty. Approach can give one to an airfield, in its settings").to_string(), true));
        }
        if self.world.stations.is_empty() {
            return Some((tr!("No radar of your side in this recording: the scope stays empty").to_string(), true));
        }
        if let Some(time_s) = self.resumes_at_s() {
            return Some((tr!("Taken back where you stopped, at {time}", time = clock_text(start_unix_s, time_s)), false));
        }
        let without_plans = if self.mission.is_some() {
            tr!("No flight plan came with this mission: flights are tracks, with the code they answer")
        } else {
            tr!("No flight plan came with this recording: flights are tracks, with the code they answer")
        };
        self.exercise.plans.is_empty().then(|| (without_plans.to_string(), false))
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
    pub fn new(opened: Opened, start_s: f64, repaint: impl Fn() + Send + Sync + 'static) -> Session {
        let recording = &opened.world.recording;
        let file_stem = opened.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let title = [&opened.exercise.title, &recording.title].into_iter().find(|title| !title.is_empty()).cloned().unwrap_or(file_stem);
        let (start_unix_s, duration_s) = (recording.start_unix_s, recording.duration_s);
        let opening_message = opened.message(start_unix_s);
        // given away: a world that others hold would be copied to grow
        let shared = opened.guest.as_ref().map(|guest| Shared { guest: guest.clone(), room: Arc::default(), room_number: 0, you: 0, mine: Vec::new(), limits_of: opened.chart.sectors.clone() });
        let player = match (opened.mission, opened.guest) {
            (_, Some(guest)) => Player::of_guest(opened.world, opened.side, guest, repaint),
            (Some(mission), None) => Player::of_mission(opened.world, opened.side, mission, repaint),
            (None, None) => Player::new(opened.world, opened.side, start_s, repaint),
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
            theatre_cell_m: opened.theatre_cell_m,
            damaged_lines: opened.damaged_lines,
            is_on_chart: opened.is_on_chart,
            chart: opened.chart,
            centre: opened.centre,
            plans_of_airports: opened.plans_of_airports,
            ranges: opened.ranges,
            missing: opened.missing,
            pavements: opened.pavements,
            decided_runways: opened.decided_runways,
            explains: false,
            wishes: Wishes::default(),
            beam_clock: BeamClock { shown_s: start_s, read_at: Instant::now() },
            picture_came_at: Instant::now(),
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
            minima: Minima::default(),
            acknowledged: Vec::new(),
            busy_runways: Vec::new(),
            occupied: Vec::new(),
            shared,
        };
        session.read_room();
        session.follow();
        session
    }

    /// Takes the last picture, if it is new. Call it at the start of each frame.
    pub fn update(&mut self) {
        let is_room_new = self.read_room();
        if self.player.moment_number() != self.moment.number {
            let former = std::mem::replace(&mut self.moment, self.player.moment());
            // pictures of a radar come between two of the traffic, which then stays as it is
            if Arc::ptr_eq(&former.picture, &self.moment.picture) {
                return;
            }
            self.picture_came_at = Instant::now();
            self.player.reveal();
            self.duration_s = self.moment.duration_s;
            self.follow();
        } else if is_room_new {
            self.follow();
        }
    }

    /// Takes what the others changed in the room. Returns whether something did.
    fn read_room(&mut self) -> bool {
        let Some(shared) = &mut self.shared else { return false };
        let (number, room) = shared.guest.room();
        if number == shared.room_number {
            return false;
        }
        let is_first = shared.room_number == 0;
        (shared.room_number, shared.room, shared.you) = (number, room, shared.guest.you());
        shared.mine = shared.room.positions_of(shared.you);
        self.board = shared.room.board();
        self.plans = shared.room.shared_plans();
        self.exercise.position = shared.own().unwrap_or(NO_POSITION).to_string();
        // what others wrote since is to be read; what was there when one came in is not news
        let known = std::mem::take(&mut self.exercise.weather);
        let own_name = shared.room.member(shared.you).map(|member| member.name.clone()).unwrap_or_default();
        for field in &shared.room.fields {
            let written = Weather { is_new: false, ..field.weather.clone() };
            let before = known.iter().find(|known| known.airfield == written.airfield);
            let is_changed = before.is_none_or(|before| Weather { is_new: false, ..before.clone() } != written);
            let is_new = !is_first && field.by != own_name && (is_changed || before.is_some_and(|before| before.is_new));
            self.exercise.weather.push(Weather { is_new, ..written });
        }
        let sector = |position: &Position| {
            let known = shared.limits_of.iter().find(|sector| sector.code == position.code);
            let (limits, name_position) = known.map(|sector| (sector.limits.clone(), sector.name_position)).unwrap_or_default();
            Sector { name: position.name.clone(), code: position.code.clone(), frequency: position.frequency.clone(), limits, name_position }
        };
        let sectors: Vec<Sector> = shared.room.positions.iter().map(sector).collect();
        let runways: Vec<(usize, String)> = shared.room.fields.iter().filter(|field| !field.runway.is_empty()).filter_map(|field| Some((self.chart.airfields.iter().position(|airfield| airfield.name == field.weather.airfield)?, field.runway.clone()))).collect();
        if sectors != self.chart.sectors || runways.iter().any(|(index, name)| self.chart.airfields[*index].runway.name != *name) {
            let chart = Arc::make_mut(&mut self.chart);
            chart.sectors = sectors;
            for (index, name) in &runways {
                chart.airfields[*index].use_runway(name);
            }
        }
        self.decided_runways = runways.into_iter().map(|(index, _)| index).collect();
        self.change_number += 1;
        true
    }

    /// What the views want of the radars: it is worked out while they show it, and at no other time. Call it at each frame.
    pub fn wish(&mut self, wishes: Wishes) {
        if wishes.watched != self.wishes.watched {
            self.player.watch(wishes.watched);
        }
        if wishes.inspected != self.wishes.inspected {
            self.player.inspect(wishes.inspected.clone());
        }
        if wishes.explained != self.wishes.explained {
            self.player.ask_attempts(wishes.explained.clone());
        }
        self.wishes = wishes;
    }

    /// Everything that was wished for a working radar is there.
    pub fn is_answered(&self) -> bool {
        let is_working = |radar: usize| self.picture().radars.get(radar).is_some_and(|radar| radar.state == picture::RadarState::Working);
        let is_video_missing = self.wishes.watched.is_some_and(is_working) && self.moment.video.is_empty();
        let is_beam_missing = self.wishes.inspected.as_ref().is_some_and(|(radar, aim)| {
            let is_there = |beam: &Arc<Beam>| !matches!(aim, Aim::Bearing(bearing_deg) if bearing_deg.rem_euclid(360.0) != beam.bearing_deg);
            is_working(*radar) && !self.moment.beam.as_ref().is_some_and(is_there)
        });
        let is_explanation_missing = self.wishes.explained.is_some() && self.moment.attempts.is_empty();
        self.moment.wishes == self.wishes && !is_video_missing && !is_beam_missing && !is_explanation_missing
    }

    /// Seconds since the start, between two pictures as well, for the beam of a radar. Call it once a frame.
    pub fn follow_beam(&mut self) -> f64 {
        let now = Instant::now();
        let delta_s = (now - self.beam_clock.read_at).as_secs_f64().min(0.1);
        self.beam_clock.read_at = now;
        let speed = self.moment.is_playing.then_some(self.moment.speed);
        let delay_s = if self.is_live() { LIVE_DELAY_S } else { 0.0 };
        self.beam_clock.advance(self.time_s() - delay_s, (now - self.picture_came_at).as_secs_f64(), speed, delta_s)
    }

    /// The video to draw at that time of `follow_beam`, and where the beam is, in degrees from true north.
    pub fn video_at(&self, beam_s: f64) -> Option<(&Arc<VideoPicture>, f64)> {
        let pictures = &self.moment.video;
        let picture = pictures.iter().rev().find(|picture| picture.video.north_s <= beam_s).or(pictures.first())?;
        Some((picture, ((beam_s - picture.video.north_s) / picture.video.turn_s * 360.0).rem_euclid(360.0)))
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
        self.follow_runways();
        // together one is always in the present, and the clock of the host has the last word
        self.works = self.board.works_at(if self.shared.is_some() { f64::INFINITY } else { self.moment.picture.time_s });
        self.contacts = picture::flight::contacts(&self.moment.picture, &self.plans, &self.works);
        if let Some(shared) = &self.shared {
            shared.room.show_to(&shared.mine, self.contacts.iter_mut().map(|contact| &mut contact.work).chain(self.works.values_mut()));
        }
        self.conflicts = picture::conflict::find(&self.contacts, &self.chart.airfields, self.minima);
        let targets = &self.moment.picture.surface;
        self.occupied = surface::occupied(&self.chart, &self.plans_of_airports, targets, &self.contacts);
        self.busy_runways = surface::busy(&self.chart, &self.plans_of_airports, targets);
        // an alert that ended may come back: it must be seen again
        self.acknowledged.retain(|pair| self.conflicts.iter().any(|conflict| conflict.between == *pair));
    }

    /// Where nobody chose the runway, the traffic seen landing does; it stays in use until some lands otherwise.
    fn follow_runways(&mut self) {
        let tracks = &self.moment.picture.tracks;
        let is_free = |index: &usize| !self.decided_runways.contains(index);
        let changed_to = |index: usize| {
            let airfield = &self.chart.airfields[index];
            airfield.runway_of_traffic(tracks).filter(|name| *name != airfield.runway.name).map(|name| (index, name.to_string()))
        };
        let changes: Vec<(usize, String)> = (0..self.chart.airfields.len()).filter(is_free).filter_map(changed_to).collect();
        if !changes.is_empty() {
            let chart = Arc::make_mut(&mut self.chart);
            for (index, name) in changes {
                chart.airfields[index].use_runway(&name);
            }
        }
    }

    /// The user puts an end in use, for an airfield of the chart by its index. It stays until they choose another one.
    pub fn use_runway(&mut self, airfield: usize, name: &str) {
        if airfield >= self.chart.airfields.len() {
            return;
        }
        Arc::make_mut(&mut self.chart).airfields[airfield].use_runway(name);
        if !self.decided_runways.contains(&airfield) {
            self.decided_runways.push(airfield);
        }
        self.follow();
    }

    pub fn use_minima(&mut self, minima: Minima) {
        if self.minima != minima {
            self.minima = minima;
            self.follow();
        }
    }

    /// Same as `Opened::read_plans`, once DCS is elsewhere: a moment of the interface's thread, after a click.
    pub fn read_dcs(&mut self) {
        (self.plans_of_airports, self.pavements, self.ranges, self.missing) = layers_of_dcs(&mut self.chart);
    }

    /// Puts the points and the circuits of the user's group on the chart.
    pub fn take_procedures(&mut self, procedures: &Procedures) {
        if procedures.is_for(&self.chart) {
            procedures.apply(Arc::make_mut(&mut self.chart));
        }
    }

    /// Whether that airfield has a radar, of the chart or declared by the user.
    pub fn has_radar(&self, airfield: &str) -> bool {
        self.moment.picture.radars.iter().any(|radar| radar.name == airfield)
    }

    /// Where the mountains come from, when it is the program itself.
    pub fn terrain_text(&self) -> Option<String> {
        self.theatre_cell_m.map(|cell_m| tr!("Terrain: Copernicus, {cell} m cells", cell = cell_m))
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
        if let Some(shared) = &self.shared {
            self.undone.clear();
            // the host decides, and what it did comes back
            return shared.guest.ask(Ask::Orders { subject: subject.clone(), orders, anyway: false });
        }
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
        if let Some(shared) = &self.shared {
            return shared.room.steps.iter().rfind(|step| step.by == shared.you && !step.is_automatic()).map(|step| step.commands.as_slice());
        }
        self.steps.last().map(Vec::as_slice)
    }

    /// The last one taken back, which `redo` gives again.
    pub fn next_step(&self) -> Option<&[Command]> {
        self.undone.last().map(Vec::as_slice)
    }

    pub fn undo(&mut self) {
        if let Some(shared) = &self.shared {
            if let Some(step) = shared.room.steps.iter().rfind(|step| step.by == shared.you && !step.is_automatic()) {
                self.undone.push(step.commands.clone());
            }
            return shared.guest.ask(Ask::Undo);
        }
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
            if let Some(shared) = &self.shared {
                if let Some(subject) = step.first().map(|command| command.subject.clone()) {
                    shared.guest.ask(Ask::Orders { subject, orders: step.into_iter().map(|command| command.order).collect(), anyway: false });
                }
                return;
            }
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

    /// What a shared session begins with: what one had done alone, in the words of several.
    pub fn first_orders(&self) -> Vec<Command> {
        let mut orders = Vec::new();
        for command in self.board.until(self.time_s()) {
            let order = match command.order.clone() {
                Order::Assume => Order::Hold { by: self.exercise.position.clone() },
                Order::Transfer(to) => Order::Hold { by: to },
                Order::Release => Order::LetGo,
                Order::Announce | Order::Concern | Order::Ask { .. } | Order::AcceptAsk | Order::RefuseAsk => continue,
                order => order,
            };
            orders.push(Command { order, ..command.clone() });
        }
        orders
    }

    pub fn side_is_red(&self) -> bool {
        self.player.side == Side::Red
    }

    pub fn centre(&self) -> Option<Flat> {
        self.centre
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

    /// Where the scope should look: at the airfield of the side in a real theatre; without a chart, around what the radars see now, else
    /// around the radars themselves. None: the chart's own place.
    pub fn suggested_centre(&self) -> Option<Flat> {
        if self.is_on_chart {
            return self.centre;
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
    fn the_beam_turns_without_a_jerk() {
        let mut clock = BeamClock { shown_s: 10.0, read_at: Instant::now() };
        // sixty frames a second, and pictures that come up to 40 ms late
        let (mut last_s, mut picture_s, mut came_at_s) = (10.0, 10.0, 0.0);
        for frame in 1..600 {
            let now_s = f64::from(frame) / 60.0;
            if now_s >= picture_s - 9.0 + if picture_s as u32 % 2 == 0 { 0.04 } else { 0.0 } {
                (picture_s, came_at_s) = (picture_s + 1.0, now_s);
            }
            let shown_s = clock.advance(picture_s, now_s - came_at_s, Some(1), 1.0 / 60.0);
            assert!((0.012..0.021).contains(&(shown_s - last_s)), "{frame}: {last_s} to {shown_s}");
            last_s = shown_s;
        }
        assert!((last_s - 10.0 - 599.0 / 60.0).abs() < 0.06, "{last_s}");
        // paused, it is where the picture is; after a jump too
        assert_eq!((clock.advance(20.0, 5.0, None, 0.01), clock.advance(300.0, 0.0, Some(1), 0.01)), (20.0, 300.0));
    }

    /// Four places of the Caucasus as DCS counts them: an early warning radar in the plain of Senaki, two trucks far away, and two aircraft
    /// over Svaneti, one of them behind the mountains.
    const DCS: &str = "FileType=text/acmi/tacview\nFileVersion=2.2\n0,ReferenceTime=2016-06-01T09:00:00Z\n#0\n\
        1,T=42.06|42.24|14|0|0|0|648279.61|-281770.78|0,Type=Ground+Static+AntiAircraft,Name=55G6 EWR,Color=Blue\n\
        2,T=41.2|43.0|0|0|0|0|569008.30|-204557.87|0,Type=Ground+Vehicle,Name=Ural,Color=Red\n\
        3,T=44.0|42.7|1500|0|0|0|801849.97|-211556.14|0,Type=Ground+Vehicle,Name=Ural,Color=Red\n\
        4,T=42.7|42.9|3200|0|0|90|692663.73|-202529.23|90,Type=Air+FixedWing,Name=Su-25,Color=Red\n\
        5,T=42.7|42.9|7000|0|0|90|692663.73|-202529.23|90,Type=Air+FixedWing,Name=Su-27,Color=Red\n#60\n";

    /// `cargo test -p wavectrl once_dcs_is_found -- --ignored`
    #[test]
    #[ignore = "needs DCS on this computer"]
    fn the_ground_appears_once_dcs_is_found() {
        use crate::control::dcs_towers::look_in;
        look_in(Some("nowhere".into()));
        let mut opened = open_alone("no-dcs", DCS.as_bytes());
        opened.read_plans();
        let mut session = Session::new(opened, 0.0, || {});
        assert_eq!((session.plans_of_airports.len(), session.missing.clone()), (0, Some(missing::Reason::NoDcs)));
        look_in(None);
        session.read_dcs();
        assert!(session.plans_of_airports.len() > 10 && session.pavements.is_some() && session.missing.is_none());
    }

    #[test]
    fn a_recording_of_dcs_opens_over_its_theatre() {
        let mut opened = open_alone("caucasus", DCS.as_bytes());
        assert!(opened.is_on_chart && opened.relief.is_some() && opened.chart.sectors.is_empty() && opened.exercise.position == NO_POSITION);
        assert_eq!((opened.chart.name.as_str(), opened.chart.airfields[0].name.as_str()), ("Caucasus", "Senaki"));
        assert!(opened.chart.airfield_radars.is_empty() && opened.world.stations.len() == 1);

        let terrain = &opened.world.terrain;
        let antenna = radar::antenna_at(&opened.world, &opened.world.stations[0], 0.0).unwrap();
        let sight = radar::lowest_visible(terrain, antenna.position, antenna.altitude_m, [692_663.73, -202_529.23]);
        // over ground at some 2,800 m, a ridge hides up to some 3,700 m
        assert!((3300.0..4300.0).contains(&sight.lowest_visible_m) && sight.ridge.is_some(), "{sight:?}");

        let numbering = opened.numbering.clone();
        opened.declare_radars(&["Senaki".to_string(), "Nowhere".to_string()]);
        assert_eq!((opened.world.stations.len(), opened.world.stations[0].name.as_str()), (2, "Senaki"));
        assert_ne!(opened.numbering, numbering);

        let mut session = Session::new(opened, 0.0, || {});
        assert!(session.has_radar("Senaki") && !session.has_radar("Kutaisi"));
        assert_eq!(session.suggested_centre(), Some(session.chart.airfields[0].position));
        assert_eq!(session.terrain_text().as_deref(), Some("Terrain: Copernicus, 500 m cells"));
        // each end has a name, and the one the user chose stays
        assert_eq!(session.chart.airfields[0].runway.name, "09");
        session.use_runway(0, "27");
        assert_eq!(session.chart.airfields[0].runway.name, "27");
    }

    /// An exercise says 6.5 degrees, as a chart does. The north of the map of DCS is 6.1 degrees away from the true one at Senaki.
    #[test]
    fn the_variation_of_an_exercise_counts_from_true_north() {
        let files = Files {
            path: PathBuf::from("caucasus.acmi"),
            key: String::new(),
            recording: feed::parse(DCS.as_bytes()).unwrap(),
            terrain: None,
            exercise: Some("(variation_deg: Some(6.5), weather: [(airfield: \"Senaki\", wind_from_deg: 260, wind_kt: 10, qnh_hpa: 1013, is_new: false)])".into()),
        };
        let opened = build(files, &chart(), Side::Blue).unwrap();
        assert!((opened.chart.variation_deg - 0.39).abs() < 0.05, "{}", opened.chart.variation_deg);
        // the wind comes from the west
        assert_eq!((opened.chart.airfields[0].runway.name.as_str(), opened.decided_runways.as_slice()), ("27", [0].as_slice()));
    }

    #[test]
    fn what_is_wished_of_the_radars_comes_and_leaves_the_traffic_alone() {
        let mut session = Session::new(open(&practice::path(), &chart()).unwrap(), 300.0, || {});
        assert!(session.is_answered());
        let track = session.picture().tracks.iter().find(|track| track.seen_by.contains(&0)).unwrap().number;
        let picture = session.moment.picture.clone();
        session.wish(Wishes { watched: Some(0), inspected: Some((0, Aim::Track(track))), explained: None });
        assert!(!session.is_answered());
        let wait_for_answers = |session: &mut Session| {
            crate::player::tests::until("the radars answer", || {
                session.update();
                session.is_answered().then_some(())
            });
        };
        wait_for_answers(&mut session);
        let study = session.moment.study.clone().unwrap();
        assert!(study.track == Some(track) && study.passes.len() == 25 && study.time_s <= 300.0 && study.time_s > 295.0, "{study:?}");
        assert!(Arc::ptr_eq(&picture, &session.moment.picture));
        // the turn under way, then the next one: the beam never waits
        let (now, beam_deg) = session.video_at(300.0).unwrap();
        assert!(now.video.north_s <= 300.0 && (0.0..360.0).contains(&beam_deg));
        let (next, _) = session.video_at(now.video.north_s + now.video.turn_s + 0.1).unwrap();
        assert!(!Arc::ptr_eq(now, next) && next.video.raw.before == now.video.raw.now);
        // a radar that is destroyed answers nothing, and nothing of the former one stays
        let lost = session.picture().radars.iter().position(|radar| radar.state != picture::RadarState::Working).unwrap();
        session.wish(Wishes { watched: Some(lost), inspected: Some((lost, Aim::Bearing(10.0))), explained: None });
        wait_for_answers(&mut session);
        assert!(session.moment.video.is_empty() && session.moment.study.is_none() && session.moment.beam.is_none());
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
