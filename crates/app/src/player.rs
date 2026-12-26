//! Plays a recording on a thread of its own, or follows a mission: the clock and the radars run there, and hand over finished pictures.
//! The interface never waits for them.
//!
//! Of a mission that goes on, the interface is not even given the truth: it stays in the thread until the mission is over (rule 1).

mod inspected;

pub use inspected::{LIVE_DELAY_S, VideoPicture, Wishes};

use crate::session::{self, Opened};
use feed::live::{Client, Problem, Status, Step};
use inspected::{Giver, Inspected};
use picture::{Chart, Flat, Picture};
use radar::inspection::{Aim, Attempts, Beam, EchoStudy};
use radar::{Hidden, Replay};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use together::{Guest, Link, PilotAboard, Snapshot};
use world::{Clock, Object, ObjectId, Recording, Side, World};

/// The picture changes once a second, as the clock of the window does; a radar turns in 4 s at best, so nothing is lost.
const PICTURE_STEP_S: f64 = 1.0;
/// At high speeds, no more pictures than this many a second.
const FASTEST_REFRESH: Duration = Duration::from_millis(33);
/// Longest calculation ahead before orders are read again.
const SLICE: Duration = Duration::from_millis(15);
/// How often one is told how far a long calculation is.
const PROGRESS_STEP: Duration = Duration::from_millis(200);
/// How often one looks at what came of a mission.
const LIVE_POLL: Duration = Duration::from_millis(100);
/// A host that says nothing for longer than this is worth a word: its simulator may be paused.
const NOTABLE_SILENCE_S: u64 = 5;

enum Request {
    Play(bool),
    Speed(u32),
    Jump(f64),
    /// Back to the present of a mission.
    Follow,
    /// Leaves the mission.
    Leave,
    /// Whether what no radar sees is wanted too.
    Explain(bool),
    /// Everybody on the radio, each time something changes.
    Aboard(Vec<Aboard>),
    /// The other side is wanted too: what it is made of is sent back.
    OtherSide(Box<Chart>, Sender<Result<OtherSide, String>>),
    /// Which radar's video is wanted, by its index in the picture.
    Watch(Option<usize>),
    /// What is looked at with which radar.
    Inspect(Option<(usize, Aim)>),
    /// Of which hidden aircraft one wants to know what each radar lacked: its type and its place.
    Attempts(Option<(String, Flat)>),
}

/// What the radars of the other side give of the same mission, for a session that both share. The window that asks for it never shows it.
pub struct OtherSide {
    pub opened: Opened,
    moment: Arc<Mutex<Moment>>,
}

impl OtherSide {
    pub fn moment(&self) -> Moment {
        self.moment.lock().expect("the radar's thread does not panic").clone()
    }
}

/// A pilot as the radio knows them.
#[derive(Clone, Debug, PartialEq)]
pub struct Aboard {
    pub name: String,
    /// Of their aircraft, as DCS gives them to its own programs.
    pub unit_id: u32,
    pub kind: String,
    /// What their transponder answers; none when the radio does not know.
    pub transponder: Option<srs::Transponder>,
    pub is_speaking: bool,
}

/// A mission that is being followed.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub status: Status,
    /// The picture is that of the present, not of a moment one went back to.
    pub is_following: bool,
    /// From the picture to the last thing the host said, in seconds of the mission.
    pub behind_s: f64,
    /// Since the host last said something, once it is long.
    pub silence_s: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ending {
    /// The user left.
    Left,
    /// The host began another one.
    OtherMission,
}

/// What the thread last gave.
#[derive(Clone, Default)]
pub struct Moment {
    pub picture: Arc<Picture>,
    /// Debrief only: empty unless `explain` was asked, and always while a mission goes on.
    pub hidden: Arc<Vec<Hidden>>,
    /// `hidden` was looked for.
    pub is_explained: bool,
    pub is_playing: bool,
    pub speed: u32,
    /// Of the recording; of a mission, as far as one may go now.
    pub duration_s: f64,
    /// None for a recording, and once the mission is over.
    pub live: Option<Live>,
    /// Why the mission is over.
    pub ending: Option<Ending>,
    /// Tracks of our side whose pilots speak on the radio, with their units: as a direction finder shows them.
    pub speaking: Vec<(u32, u32)>,
    /// Same, for those whom the surface radar shows on the ground: where they are.
    pub speaking_on_ground: Vec<Flat>,
    /// What was asked for of the radars. The answers come when they are ready: until then, those of before stay.
    pub wishes: Wishes,
    /// Raw video: of the turn under way, then of the next one.
    pub video: Vec<Arc<VideoPicture>>,
    /// The bearing that is inspected.
    pub beam: Option<Arc<Beam>>,
    /// The aircraft that is inspected. The truth: always none while a mission goes on.
    pub study: Option<Arc<EchoStudy>>,
    /// What each radar lacked to see the aircraft of `Wishes::explained`. The truth: always empty while a mission goes on.
    pub attempts: Arc<Vec<Attempts>>,
    /// The picture asked for is still a long way to compute, and this part of it is done: until then, that of before stays.
    pub computed_part: Option<f64>,
    /// Changes with each new moment.
    pub number: u64,
}

pub struct Player {
    requests: Sender<Request>,
    moment: Arc<Mutex<Moment>>,
    /// Of a mission that goes on: its terrain and nothing else.
    pub world: Arc<World>,
    /// The truth of a mission that is over, until `reveal` takes it.
    revealed: Arc<Mutex<Option<Arc<World>>>>,
    pub side: Side,
}

/// A mission whose first frame came, and what is left to come.
pub struct Mission {
    pub client: Client,
    /// Of the batch that `World::recording` holds.
    pub newest_s: f64,
    pub settled_s: f64,
}

impl Player {
    /// Starts paused at `start_s`; the first picture is ready when this returns. `repaint` is called from the thread at each new one.
    pub fn new(world: Arc<World>, side: Side, start_s: f64, repaint: impl Fn() + Send + Sync + 'static) -> Player {
        let mut clock = Clock::new(world.recording.duration_s);
        clock.jump(start_s);
        Player::start(world.clone(), Replay::new(world, side), clock, None, side, repaint)
    }

    /// Follows a mission from now on; `world` holds what its first batch said, and must not be shared any more.
    pub fn of_mission(world: Arc<World>, side: Side, mission: Mission, repaint: impl Fn() + Send + Sync + 'static) -> Player {
        let known = &world.recording;
        let recording = Recording { title: known.title.clone(), start_unix_s: known.start_unix_s, ..Recording::default() };
        let shown_world = Arc::new(World { recording, terrain: world.terrain.clone(), stations: Vec::new(), airports: Vec::new() });
        let replay = Replay::of_mission(world, side, mission.settled_s);
        let clock = Clock::live(replay.end_s());
        Player::start(shown_world, replay, clock, Some(mission), side, repaint)
    }

    fn start(shown_world: Arc<World>, mut replay: Replay, clock: Clock, mission: Option<Mission>, side: Side, repaint: impl Fn() + Send + Sync + 'static) -> Player {
        let live = mission.as_ref().map(|mission| mission.live(&clock, clock.time_s()));
        let first = Moment {
            picture: replay.picture_at(clock.time_s()),
            hidden: Arc::default(),
            is_explained: false,
            is_playing: clock.is_playing(),
            speed: clock.speed(),
            duration_s: clock.duration_s(),
            live,
            ending: None,
            speaking: Vec::new(),
            speaking_on_ground: Vec::new(),
            wishes: Wishes::default(),
            video: Vec::new(),
            beam: None,
            study: None,
            attempts: Arc::default(),
            computed_part: None,
            number: 1,
        };
        let moment = Arc::new(Mutex::new(first));
        let revealed = Arc::new(Mutex::new(None));
        let (requests, receiver) = channel();
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);
        let given = Given { moment: moment.clone(), revealed: revealed.clone(), side };
        let inspected = Inspected::new(shown_world.clone(), side, Giver { moment: moment.clone(), repaint: repaint.clone() });
        std::thread::spawn(move || run(&receiver, replay, clock, mission, &given, inspected, repaint));
        Player { requests, moment, world: shown_world, revealed, side }
    }

    /// Call it when the moment changed: once a mission is over, `world` holds all of it, and Debrief may open.
    pub fn reveal(&mut self) {
        if let Some(world) = self.revealed.lock().expect("the radar's thread does not panic").take() {
            self.world = world;
        }
    }

    pub fn moment(&self) -> Moment {
        self.moment.lock().expect("the radar's thread does not panic").clone()
    }

    /// The number of the last moment, without copying it.
    pub fn moment_number(&self) -> u64 {
        self.moment.lock().expect("the radar's thread does not panic").number
    }

    pub fn play(&self, is_playing: bool) {
        // the thread only ends with the player
        let _ = self.requests.send(Request::Play(is_playing));
    }

    pub fn set_speed(&self, speed: u32) {
        let _ = self.requests.send(Request::Speed(speed));
    }

    pub fn jump(&self, time_s: f64) {
        let _ = self.requests.send(Request::Jump(time_s));
    }

    /// Back to the present of a mission.
    pub fn follow(&self) {
        let _ = self.requests.send(Request::Follow);
    }

    /// Leaves the mission: what was received of it stays, as a recording.
    pub fn leave(&self) {
        let _ = self.requests.send(Request::Leave);
    }

    /// Who is on the radio, during a mission: their transponders answer the radars, and the tracks of those who speak are given.
    pub fn tell_aboard(&self, aboard: Vec<Aboard>) {
        let _ = self.requests.send(Request::Aboard(aboard));
    }

    /// The radars of the other side, from now on. The answer comes later: its first picture may be long to make.
    pub fn other_side(&self, chart: &Chart) -> Receiver<Result<OtherSide, String>> {
        let (sender, receiver) = channel();
        let _ = self.requests.send(Request::OtherSide(Box::new(chart.clone()), sender));
        receiver
    }

    /// Follows the pictures that the host of a shared session makes, instead of making them. `world`: its terrain and nothing else.
    pub fn of_guest(world: Arc<World>, side: Side, guest: Arc<Guest>, repaint: impl Fn() + Send + 'static) -> Player {
        let first = Moment { live: Some(Live::of_guest(&guest, None)), is_playing: true, speed: 1, ..Moment::default() };
        let moment = Arc::new(Mutex::new(first));
        let (requests, receiver) = channel();
        let shown = moment.clone();
        std::thread::spawn(move || follow_guest(&receiver, &guest, &shown, repaint));
        Player { requests, moment, world, revealed: Arc::default(), side }
    }

    /// Whether the next moments also hold the aircraft that no radar sees. The truth stays in the thread otherwise.
    pub fn explain(&self, is_wanted: bool) {
        let _ = self.requests.send(Request::Explain(is_wanted));
    }

    /// The raw video of a radar, by its index in the picture, or of none.
    pub fn watch(&self, radar: Option<usize>) {
        let _ = self.requests.send(Request::Watch(radar));
    }

    /// What a radar receives along a bearing or from an aircraft, or nothing.
    pub fn inspect(&self, inspected: Option<(usize, Aim)>) {
        let _ = self.requests.send(Request::Inspect(inspected));
    }

    /// What each radar lacked to see one of `Moment::hidden`, by its type and its place.
    pub fn ask_attempts(&self, explained: Option<(String, Flat)>) {
        let _ = self.requests.send(Request::Attempts(explained));
    }
}

impl Live {
    fn of_guest(guest: &Guest, snapshot: Option<&Snapshot>) -> Live {
        let step = match guest.link() {
            Link::Lost { .. } => Step::Lost { problem: Problem::Cut, attempt: 1 },
            Link::Ended(_) => Step::Lost { problem: Problem::Cut, attempt: 0 },
            Link::Reaching | Link::Joined => Step::Live,
        };
        Live {
            status: Status { step, host_name: guest.room().1.name.clone() },
            is_following: true,
            behind_s: snapshot.map_or(0.0, |snapshot| snapshot.behind_s),
            silence_s: snapshot.and_then(|snapshot| snapshot.silence_s),
        }
    }
}

/// The pictures come made: one only shows the last one, and tells the host who is on the radio.
fn follow_guest(requests: &Receiver<Request>, guest: &Guest, shown: &Mutex<Moment>, repaint: impl Fn()) {
    const LOOK_EVERY: Duration = Duration::from_millis(30);
    /// A picture comes every second.
    const CARRIED_AFTER: Duration = Duration::from_secs(3);
    let mut last_number = 0;
    let mut last_link = guest.link();
    // whole seconds that the picture was carried on without the host
    let mut carried_s = 0;
    loop {
        match requests.recv_timeout(LOOK_EVERY) {
            Ok(Request::Aboard(pilots)) => guest.tell_aboard(pilots.into_iter().map(PilotAboard::from).collect()),
            // one is always in the present, and nothing is explained while others fly
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let ((number, snapshot), link) = (guest.snapshot(), guest.link());
        let silence = guest.silence();
        let late_s = if silence >= CARRIED_AFTER { silence.as_secs() } else { 0 };
        if number == last_number && link == last_link && late_s == carried_s {
            continue;
        }
        carried_s = late_s;
        (last_number, last_link) = (number, link);
        let mut moment = shown.lock().expect("the interface does not panic while reading");
        if let Some(snapshot) = &snapshot {
            moment.picture = Arc::new(carried_on(&snapshot.picture, late_s));
            (moment.speaking, moment.speaking_on_ground) = (snapshot.speaking.clone(), snapshot.speaking_on_ground.clone());
            moment.duration_s = snapshot.picture.time_s;
        }
        moment.live = Some(Live::of_guest(guest, snapshot.as_deref()));
        moment.number += 1;
        drop(moment);
        repaint();
    }
}

/// The host is not heard: each aircraft goes on as it flew, dashed, for as long as that means something. Then there is nothing to show.
fn carried_on(picture: &Picture, late_s: u64) -> Picture {
    if late_s == 0 {
        return picture.clone();
    }
    let elapsed_s = late_s as f64;
    let mut carried = Picture { time_s: picture.time_s + elapsed_s, ..picture.clone() };
    carried.surface.clear();
    if late_s > crate::shared::LOST_AFTER.as_secs() {
        carried.tracks.clear();
    }
    for track in &mut carried.tracks {
        track.position = [track.position[0] + track.velocity_mps[0] * elapsed_s, track.position[1] + track.velocity_mps[1] * elapsed_s];
        track.coasting_s = Some(track.coasting_s.unwrap_or(0.0) + elapsed_s);
    }
    carried
}

impl From<Aboard> for PilotAboard {
    fn from(pilot: Aboard) -> PilotAboard {
        PilotAboard { name: pilot.name, unit_id: pilot.unit_id, kind: pilot.kind, squawk: pilot.transponder.map(|transponder| transponder.squawk), is_speaking: pilot.is_speaking }
    }
}

impl From<PilotAboard> for Aboard {
    fn from(pilot: PilotAboard) -> Aboard {
        Aboard { name: pilot.name, unit_id: pilot.unit_id, kind: pilot.kind, transponder: pilot.squawk.map(|squawk| srs::Transponder { squawk }), is_speaking: pilot.is_speaking }
    }
}

/// Whole seconds while it plays: the same pictures whatever the moment it was started. But never before what was last shown, unless the
/// clock itself went back: orders given at 10.7 s would vanish until the eleventh second.
fn time_to_show(clock_s: f64, is_playing: bool, last_clock_s: f64, last_shown_s: f64) -> f64 {
    let time_s = if is_playing { clock_s.floor() } else { clock_s };
    if clock_s < last_clock_s { time_s } else { time_s.max(last_shown_s) }
}

fn set_playing(clock: &mut Clock, is_playing: bool) {
    if is_playing { clock.play() } else { clock.pause() }
}

impl Mission {
    fn live(&self, clock: &Clock, shown_s: f64) -> Live {
        let silence_s = self.client.silence().as_secs();
        Live {
            status: self.client.status(),
            is_following: clock.is_following(),
            behind_s: (self.newest_s - shown_s).max(0.0),
            silence_s: (silence_s >= NOTABLE_SILENCE_S).then_some(silence_s),
        }
    }

    /// Takes in what came. Returns why the mission is over, if it is.
    fn take_in(&mut self, replay: &mut Replay, other: Option<&mut Replay>, clock: &mut Clock) -> Option<Ending> {
        let mut other = other;
        loop {
            match self.client.try_next() {
                Ok(batch) => {
                    if let Some(other) = &mut other {
                        other.grow(batch.piece.clone(), batch.settled_s);
                    }
                    replay.grow(batch.piece, batch.settled_s);
                    clock.grow(replay.end_s());
                    self.newest_s = batch.newest_s;
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(Ending::OtherMission),
            }
        }
    }
}

/// What the thread hands over.
struct Given {
    moment: Arc<Mutex<Moment>>,
    revealed: Arc<Mutex<Option<Arc<World>>>>,
    side: Side,
}

fn run(requests: &Receiver<Request>, mut replay: Replay, mut clock: Clock, mut mission: Option<Mission>, given: &Given, mut inspected: Inspected, repaint: Arc<dyn Fn() + Send + Sync>) {
    let mut before = Instant::now();
    let mut is_prepared = false;
    let mut explains = false;
    let mut aboard = Vec::new();
    let mut ending = None;
    let mut other: Option<(Replay, Side, Arc<Mutex<Moment>>)> = None;
    // the clock when the last picture was made, and the time of that picture
    let (mut last_clock_s, mut last_shown_s) = (clock.time_s(), clock.time_s());
    let mut was_playing = clock.is_playing();
    // a moment far from all that was computed is reached little by little, and other orders are heard meanwhile
    let mut awaited_s: Option<f64> = None;
    // what was last said of the link, to say it again only when it changes
    let mut last_link = mission.as_ref().map(|mission| link_of(&mission.live(&clock, last_shown_s), &clock));
    loop {
        let wait = if awaited_s.is_some() {
            PROGRESS_STEP
        } else if clock.is_playing() {
            let to_next_s = (last_clock_s.floor() + PICTURE_STEP_S - clock.time_s()).max(0.0) / clock.speed() as f64;
            Duration::from_secs_f64(to_next_s).max(FASTEST_REFRESH)
        } else {
            Duration::from_secs(3600)
        };
        let wait = if mission.is_some() { wait.min(LIVE_POLL) } else { wait };
        // the time left is used to compute ahead, so that jumps are immediate
        let request = if is_prepared {
            requests.recv_timeout(wait)
        } else {
            let deadline = Instant::now() + wait;
            loop {
                match requests.try_recv() {
                    Ok(request) => break Ok(request),
                    Err(TryRecvError::Disconnected) => break Err(RecvTimeoutError::Disconnected),
                    Err(TryRecvError::Empty) => {}
                }
                if awaited_s.is_some_and(|time_s| replay.is_near(time_s)) {
                    break Err(RecvTimeoutError::Timeout);
                }
                if is_prepared || Instant::now() >= deadline {
                    break requests.recv_timeout(deadline.saturating_duration_since(Instant::now()));
                }
                is_prepared = replay.prepare(SLICE);
            }
        };
        let now = Instant::now();
        // time does not go by before the picture it waits for
        if awaited_s.is_none() {
            clock.advance(now - before);
        }
        before = now;
        let mut wants_to_leave = false;
        let mut is_asked = false;
        let mut other_side = None;
        let mut wishes = inspected.wishes.clone();
        let mut follow_request = |request| {
            // the others are answered once they are worked out
            is_asked |= !matches!(request, Request::Watch(_) | Request::Inspect(_) | Request::Attempts(_));
            match request {
                Request::Play(is_playing) => set_playing(&mut clock, is_playing),
                Request::Speed(speed) => clock.set_speed(speed),
                Request::Jump(time_s) => clock.jump(time_s),
                Request::Follow => clock.follow(),
                Request::Leave => wants_to_leave = true,
                Request::Explain(is_wanted) => explains = is_wanted,
                Request::Aboard(pilots) => aboard = pilots,
                Request::OtherSide(chart, answer) => other_side = Some((chart, answer)),
                Request::Watch(radar) => wishes.watched = radar,
                Request::Inspect(aim) => wishes.inspected = aim,
                Request::Attempts(aircraft) => wishes.explained = aircraft,
            }
        };
        match request {
            Ok(request) => follow_request(request),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // several jumps at once (a dragged timeline): only the last one is worth a picture
        while let Ok(request) = requests.try_recv() {
            follow_request(request);
        }
        if let Some((chart, answer)) = other_side {
            let side = if given.side == Side::Red { Side::Blue } else { Side::Red };
            let made = open_other_side(&replay, side, &chart, mission.is_some());
            let sent = made.map(|(made, opened)| {
                let moment = Arc::new(Mutex::new(Moment::default()));
                other = Some((made, side, moment.clone()));
                OtherSide { opened, moment }
            });
            // nobody may want it any more
            let _ = answer.send(sent);
        }
        if let Some(followed) = &mut mission {
            let is_over = followed.take_in(&mut replay, other.as_mut().map(|(other, ..)| other), &mut clock);
            set_transponders(&mut replay, &aboard);
            if let Some((other, ..)) = &mut other {
                set_transponders(other, &aboard);
            }
            // there may be more to compute ahead
            is_prepared = false;
            ending = is_over.or(wants_to_leave.then_some(Ending::Left));
        }
        if ending.is_some() && mission.take().is_some() {
            replay.finish();
            clock.grow(replay.end_s());
            clock.end_live();
            *given.revealed.lock().expect("the interface does not panic while reading") = Some(replay.world().clone());
            is_asked = true;
        }

        let time_s = time_to_show(clock.time_s(), clock.is_playing(), last_clock_s, last_shown_s);
        let live = mission.as_ref().map(|mission| mission.live(&clock, time_s));
        let link = live.as_ref().map(|live| link_of(live, &clock));
        if wishes != inspected.wishes {
            inspected.wishes = wishes.clone();
            // the pictures of before are freed once the interface can read again
            let (picture, _forgotten) = {
                let mut moment = given.moment.lock().expect("the interface does not panic while reading");
                let forgotten = forget_unwanted(&mut moment, wishes);
                moment.number += 1;
                (moment.picture.clone(), forgotten)
            };
            repaint();
            inspected.follow(&replay, &picture, mission.is_some());
        }
        if awaited_s.is_none() && !is_asked && time_s == last_shown_s && clock.is_playing() == was_playing && link == last_link {
            continue;
        }
        if !replay.is_near(time_s) {
            awaited_s = Some(time_s);
            let mut moment = given.moment.lock().expect("the interface does not panic while reading");
            moment.computed_part = Some((replay.prepared_s() / time_s).clamp(0.0, 1.0));
            (moment.is_playing, moment.speed) = (clock.is_playing(), clock.speed());
            moment.number += 1;
            drop(moment);
            repaint();
            continue;
        }
        awaited_s = None;
        (last_link, was_playing) = (link, clock.is_playing());
        (last_clock_s, last_shown_s) = (clock.time_s(), time_s);
        let picture = replay.picture_at(time_s);
        // what follows it is made ahead
        is_prepared = false;
        // the enemy of a mission that goes on is nobody's to see, whoever asks
        let hidden = if explains && mission.is_none() { Arc::new(replay.hidden()) } else { Arc::default() };
        if let Some((other, side, shown)) = &mut other {
            let picture = other.picture_at(time_s);
            let (speaking, speaking_on_ground) = speaking_places(other, *side, &picture, &aboard);
            let mut moment = shown.lock().expect("whoever reads it does not panic");
            *moment = Moment { picture, speaking, speaking_on_ground, live: live.clone(), is_playing: clock.is_playing(), speed: clock.speed(), duration_s: clock.duration_s(), number: moment.number + 1, ..Moment::default() };
        }
        let (speaking, speaking_on_ground) = if mission.is_some() { speaking_places(&replay, given.side, &picture, &aboard) } else { Default::default() };
        let before = {
            let mut moment = given.moment.lock().expect("the interface does not panic while reading");
            // the truth of a mission that goes on was never given, and nothing of it is kept
            let is_live = live.is_some();
            let next = Moment {
                picture: picture.clone(),
                hidden,
                is_explained: explains,
                is_playing: clock.is_playing(),
                speed: clock.speed(),
                duration_s: clock.duration_s(),
                live,
                ending,
                speaking,
                speaking_on_ground,
                wishes: std::mem::take(&mut moment.wishes),
                video: std::mem::take(&mut moment.video),
                beam: moment.beam.take(),
                study: moment.study.take().filter(|_| !is_live),
                attempts: if is_live { Arc::default() } else { moment.attempts.clone() },
                computed_part: None,
                number: moment.number + 1,
            };
            std::mem::replace(&mut *moment, next)
        };
        // freed once the interface can read again
        drop(before);
        inspected.follow(&replay, &picture, mission.is_some());
        repaint();
    }
}

/// The same mission as it is known now, for the other side. It takes a moment: it is done once.
fn open_other_side(replay: &Replay, side: Side, chart: &Chart, is_live: bool) -> Result<(Replay, Opened), String> {
    let files = session::Files {
        path: PathBuf::new(),
        key: String::new(),
        recording: feed::Loaded { recording: replay.world().recording.clone(), ..feed::Loaded::default() },
        terrain: None,
        exercise: None,
    };
    let mut opened = session::build(files, chart, side)?;
    // the mountains are the same for both, whatever they come from
    let world = World { terrain: replay.world().terrain.clone(), ..World::clone(&opened.world) };
    let settled_s = replay.end_s();
    let made = if is_live { Replay::of_mission(Arc::new(world), side, settled_s) } else { Replay::new(Arc::new(world), side) };
    // only what a controller may know goes on
    opened.world = Arc::new(World { recording: Recording::default(), terrain: World::clone(replay.world()).terrain, stations: Vec::new(), airports: Vec::new() });
    Ok((made, opened))
}

/// What was worked out for another radar or another aircraft is not shown for this one. Returns the pictures that go, heavy to free.
fn forget_unwanted(moment: &mut Moment, wishes: Wishes) -> Vec<Arc<VideoPicture>> {
    let forgotten = if wishes.watched != moment.wishes.watched { std::mem::take(&mut moment.video) } else { Vec::new() };
    let radar_of = |wishes: &Wishes| wishes.inspected.as_ref().map(|(radar, _)| *radar);
    if radar_of(&wishes) != radar_of(&moment.wishes) {
        (moment.beam, moment.study) = (None, None);
    }
    // along another bearing, no aircraft; another aircraft takes the place of the one before
    if !matches!(&wishes.inspected, Some((_, Aim::Track(_) | Aim::Unseen { .. }))) {
        moment.study = None;
    }
    let kind_of = |wishes: &Wishes| wishes.explained.as_ref().map(|(kind, _)| kind.clone());
    if kind_of(&wishes) != kind_of(&moment.wishes) {
        moment.attempts = Arc::default();
    }
    moment.wishes = wishes;
    forgotten
}

/// The aircraft of a pilot. DCS counts its aircraft from 0x01000000, Tacview from 1; the name tells when they do not agree.
fn flown_by<'a>(world: &'a World, pilot: &Aboard) -> Option<&'a Object> {
    let is_flown = |object: &&Object| object.is_aircraft() && object.kind == pilot.kind && object.removed_s.is_none();
    let numbered = u64::from(pilot.unit_id & 0x00ff_ffff) + 1;
    let by_name = |object: &&Object| !pilot.name.is_empty() && object.pilot == pilot.name;
    let mut aircraft = world.recording.objects.iter().filter(is_flown);
    aircraft.clone().find(|object| object.id.0 == numbered).or_else(|| aircraft.find(by_name))
}

/// Their codes become those of the mission from now on, and only a radar that sees them hears them. DCS gives none.
fn set_transponders(replay: &mut Replay, aboard: &[Aboard]) {
    let now_s = replay.end_s();
    let changed = |pilot: &Aboard| {
        let (object, squawk) = (flown_by(replay.world(), pilot)?, pilot.transponder?.squawk);
        // shortcut: an aircraft that answers in mode 4 alone is taken for one that is silent; to be told apart when `Object` knows mode 4
        let is_new = object.squawks.last().is_none_or(|&(_, last)| last != squawk);
        // all of it but its samples: a piece says again what the object is
        is_new.then(|| Object { squawks: vec![(now_s, squawk)], samples: Vec::new(), ..description_of(object) })
    };
    let objects: Vec<Object> = aboard.iter().filter_map(changed).collect();
    if !objects.is_empty() {
        let known = &replay.world().recording;
        // a piece says again what the recording is
        let piece = Recording { title: known.title.clone(), start_unix_s: known.start_unix_s, objects, ..Recording::default() };
        replay.grow(piece, now_s);
    }
}

fn description_of(object: &Object) -> Object {
    Object {
        id: object.id,
        kind: object.kind.clone(),
        pilot: object.pilot.clone(),
        group: object.group.clone(),
        side: object.side,
        tags: object.tags.clone(),
        removed_s: object.removed_s,
        destroyed_s: object.destroyed_s,
        ..Object::default()
    }
}

/// Rule 1: only what the radars show now, and of our side. The tracks, then the places on the ground.
fn speaking_places(replay: &Replay, side: Side, picture: &Picture, aboard: &[Aboard]) -> (Vec<(u32, u32)>, Vec<Flat>) {
    let speaking = aboard.iter().filter(|pilot| pilot.is_speaking);
    let heard: Vec<(u32, ObjectId)> = speaking.filter_map(|pilot| Some((pilot.unit_id, flown_by(replay.world(), pilot).filter(|object| object.side == Some(side))?.id))).collect();
    let tracks = heard.iter().filter_map(|&(unit_id, id)| Some((unit_id, replay.track_of(id, picture)?))).collect();
    (tracks, heard.iter().filter_map(|&(_, id)| replay.place_on_ground(id, picture)).collect())
}

/// What a new moment is worth being given for, even when its picture is the same: for one who went back, the present goes on.
fn link_of(live: &Live, clock: &Clock) -> (Status, bool, Option<u64>, u64) {
    (live.status.clone(), live.is_following, live.silence_s, clock.duration_s() as u64)
}

/// The host of the trials of `feed`. Each test needs a part of it.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../feed/examples/fake_tacview/server.rs"]
mod fake_host;

#[cfg(test)]
pub mod tests {
    use super::fake_host::Server;
    use super::*;
    use world::Terrain;

    pub fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(found) = look() {
                return found;
            }
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The sample, flown until that second.
    pub fn host_at(time_s: f64) -> Server {
        let host = Server::start(0, include_str!("../../../samples/senaki.acmi"), &[]).unwrap();
        host.play_until(time_s);
        host
    }

    fn moment_when(player: &Player, what: &str, is_right: impl Fn(&Moment) -> bool) -> Moment {
        until(what, || Some(player.moment()).filter(&is_right))
    }

    #[test]
    fn a_mission_is_followed_then_left() {
        let host = host_at(0.0);
        let client = Client::connect("127.0.0.1", host.address.port(), "");
        let first = until("the first batch", || client.try_next().ok());
        let mut recording = Recording::default();
        recording.add(first.piece);
        let stations = radar::stations(&recording, &[], Side::Blue);
        let world = Arc::new(World { recording, terrain: Terrain::flat(), stations, airports: Vec::new() });
        let mission = Mission { client, newest_s: first.newest_s, settled_s: first.settled_s };
        let mut player = Player::of_mission(world, Side::Blue, mission, || {});
        let live = |moment: &Moment| moment.live.clone().unwrap();

        host.play_until(60.0);
        moment_when(&player, "the mission is known until 58 s", |moment| moment.duration_s >= 58.0);
        player.follow();
        let moment = moment_when(&player, "the present is shown", |moment| moment.picture.time_s >= 57.0);
        assert!(moment.picture.time_s <= 58.0 && live(&moment).is_following && live(&moment).behind_s >= 2.0);
        assert!(!moment.picture.tracks.is_empty());
        // what no radar sees is not given, even to whoever asks
        player.explain(true);
        let moment = moment_when(&player, "the question is heard", |moment| moment.is_explained);
        assert!(moment.hidden.is_empty() && player.world.recording.objects.is_empty());
        // nor is the truth about an aircraft that a radar has: only what comes back from there, mixed with the noise
        let radar = moment.picture.radars.iter().position(|radar| radar.state == picture::RadarState::Working).unwrap();
        let track = moment.picture.tracks.iter().find(|track| track.seen_by.contains(&radar)).unwrap();
        player.watch(Some(radar));
        player.inspect(Some((radar, Aim::Track(track.number))));
        player.ask_attempts(Some(("MiG-29S".into(), track.position)));
        let moment = moment_when(&player, "the radar is inspected", |moment| moment.beam.is_some() && moment.video.len() == 2);
        assert!(moment.study.is_none() && moment.attempts.is_empty());
        let bearing = picture::geometry::bearing_deg(moment.picture.radars[radar].position, track.position);
        assert!((moment.beam.unwrap().bearing_deg - bearing).abs() < 5.0);
        // what no radar has is not known to be anywhere
        player.inspect(Some((radar, Aim::Unseen { kind: "MiG-29S".into(), position: track.position })));
        host.play_until(62.0);
        let moment = moment_when(&player, "it goes on", |moment| moment.picture.time_s >= 59.0 && moment.beam.is_some());
        assert!(moment.study.is_none() && moment.attempts.is_empty());

        // a pilot of our side comes on the radio, with another code than that of the recording, and speaks: Enfield 1-1 is 101 in it
        let pilot = |unit_id: u32, kind: &str, squawk: u16| Aboard { name: String::new(), unit_id, kind: kind.into(), transponder: Some(srs::Transponder { squawk: Some(squawk) }), is_speaking: true };
        player.tell_aboard(vec![pilot(0x0100_0100, "F-16C_50", 1234), pilot(0x0100_0200, "MiG-29S", 4321)]);
        host.play_until(75.0);
        let moment = moment_when(&player, "the new code is heard", |moment| moment.picture.tracks.iter().any(|track| track.code == Some(1234)));
        let speaking = moment.picture.tracks.iter().find(|track| track.code == Some(1234)).unwrap().number;
        // the enemy who speaks is not shown, whatever the server says of them
        assert_eq!(moment.speaking, [(0x0100_0100, speaking)]);
        player.tell_aboard(Vec::new());
        moment_when(&player, "nobody speaks", |moment| moment.speaking.is_empty());

        // one goes back while the mission goes on, and nothing pulls them forward
        player.play(false);
        player.jump(20.0);
        host.play_until(80.0);
        let moment = moment_when(&player, "the mission is known until 78 s", |moment| moment.duration_s >= 78.0 && moment.picture.time_s < 57.0);
        assert!(moment.picture.time_s == 20.0 && !moment.is_playing && !live(&moment).is_following);
        player.follow();
        moment_when(&player, "back to the present", |moment| moment.picture.time_s >= 77.0 && live(moment).is_following);

        // once it is left, it is a recording like another
        player.leave();
        let moment = moment_when(&player, "the mission is over", |moment| moment.live.is_none());
        assert_eq!((moment.ending, moment.duration_s, moment.is_playing), (Some(Ending::Left), 80.0, false));
        assert!(!moment.hidden.is_empty());
        // and what was asked in vain is answered
        let track = moment.picture.tracks.iter().find(|track| track.seen_by.contains(&radar)).unwrap();
        player.inspect(Some((radar, Aim::Track(track.number))));
        let hidden = &moment.hidden[0];
        player.ask_attempts(Some((hidden.kind.clone(), hidden.position)));
        moment_when(&player, "each radar says what it lacked", |moment| !moment.attempts.is_empty());
        let answered = moment_when(&player, "the truth is told", |moment| moment.study.is_some());
        let study = answered.study.unwrap();
        assert!(study.track == Some(track.number) && !study.kind.is_empty() && !study.passes.is_empty());
        assert_eq!(answered.attempts.len(), moment.picture.radars.len());
        player.reveal();
        assert_eq!(player.world.recording.objects.len(), 23);
        let mut replay = Replay::new(player.world.clone(), Side::Blue);
        assert_eq!(*replay.picture_at(moment.picture.time_s), *moment.picture);
    }

    #[test]
    fn playing_again_does_not_go_back_in_time() {
        // paused at 10.7 s, played: 10 would take the last orders back
        assert_eq!(time_to_show(10.7, true, 10.7, 10.7), 10.7);
        assert_eq!(time_to_show(11.02, true, 10.7, 10.7), 11.0);
        assert_eq!(time_to_show(11.4, false, 11.02, 11.0), 11.4);
        // a jump back, and playing again from the end
        assert_eq!((time_to_show(5.6, true, 11.4, 11.4), time_to_show(0.0, true, 600.0, 600.0)), (5.0, 0.0));
    }
}
