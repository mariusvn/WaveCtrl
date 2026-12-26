//! The host: it holds the room of each side, decides, and tells everybody. One thread owns everything; each guest has one that reads and one
//! that writes, so that a slow guest makes nobody wait.

use crate::code::Code;
use crate::room::{Change, Member, MemberId, Room, To};
use crate::rules::{Ask, Judge};
use crate::wire::{NoEntry, PilotAboard, Snapshot, ToGuest, ToHost, VERSION, frame, read_frame_within, LONGEST_TO_HOST, read_greeting, write_greeting};
use picture::{Chart, Flat, Placement};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Where one plays: what a guest needs before the first picture.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mission {
    pub title: String,
    pub start_unix_s: i64,
    /// Where the recording has it.
    pub chart: Chart,
    pub placement: Placement,
    /// Where the side works.
    pub centre: Option<Flat>,
    pub is_red: bool,
}

/// Blue, then red.
pub const SIDES: usize = 2;
const TICK: Duration = Duration::from_millis(250);
/// Guests say something every two seconds.
const SILENT_FOR: Duration = Duration::from_secs(12);
/// A person who dropped finds their position again within this.
const KEPT_FOR_S: u64 = 180;
/// Frames that a guest has not taken yet; beyond, it is cut and comes back to a whole new room.
const FRAMES_AHEAD: usize = 256;
const WRITE_WITHIN: Duration = Duration::from_secs(8);
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// Those of a former evening are not taken back.
const SAVED_FOR_S: u64 = 12 * 3600;
const MOST_GUESTS: usize = 64;

type ConnectionId = u64;

enum Event {
    Connected(ConnectionId, SyncSender<Out>, LatestPicture, TcpStream),
    Heard(ConnectionId, ToHost),
    Cut(ConnectionId),
    Mission(usize, Box<Mission>, Option<Box<Room>>),
    Snapshot(usize, Box<Snapshot>),
    Stop,
}

enum Out {
    Frame(Arc<Vec<u8>>),
    /// The one that `LatestPicture` holds then.
    Picture,
}

/// The picture that this guest has not taken yet: over a slow link the next one takes its place, so that what is shown is never old.
type LatestPicture = Arc<Mutex<Option<Arc<Vec<u8>>>>>;

struct Connection {
    out: SyncSender<Out>,
    picture: LatestPicture,
    /// Of the program at the other end.
    run: u64,
    stream: TcpStream,
    /// Once it said who it is.
    guest: Option<(usize, MemberId)>,
    /// It knows the key of a side whose mission is not there yet.
    waiting: Option<Hello>,
    heard_at: Instant,
}

/// Somebody at the door.
#[derive(Clone)]
struct Hello {
    side: usize,
    token: u64,
    run: u64,
    name: String,
}

/// What is told to who holds the host.
#[derive(Default)]
struct Told {
    /// A guest of this side waits for its mission.
    wanted: [bool; SIDES],
    aboard: Option<Vec<PilotAboard>>,
    guests: usize,
}

/// What the sides ask of whoever makes the pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub sides: [bool; SIDES],
    /// Everybody on the radio, when that changed.
    pub aboard: Option<Vec<PilotAboard>>,
}

pub struct Host {
    events: Sender<Event>,
    told: Arc<Mutex<Told>>,
    port: u16,
    keys: [[u8; 3]; SIDES],
    /// The person whose session it is says it.
    pub token: u64,
    is_over: Arc<AtomicBool>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unix_now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Nothing the standard library has is more random than the keys of its maps, which come from the system.
pub fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish()
}

impl Host {
    /// Listens at once. `port`: the one that is wanted; another when somebody has it. `keys`: those of a host that never changes; none: drawn.
    /// `folder`: where the rooms are kept, to be found again after a crash, with the keys and the token when they were drawn: the guests of
    /// before then come back by themselves.
    pub fn open(name: &str, port: u16, keys: Option<[[u8; 3]; SIDES]>, folder: Option<PathBuf>) -> io::Result<Host> {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))?;
        let port = listener.local_addr()?.port();
        let identity = match keys {
            Some(keys) => IdentityOfHost { keys, token: random() },
            None => IdentityOfHost::of_folder(folder.as_deref()),
        };
        let IdentityOfHost { keys, token } = identity;
        let (events, received) = channel();
        let told: Arc<Mutex<Told>> = Arc::default();
        let is_over: Arc<AtomicBool> = Arc::default();
        let side = || Side { room: Room { name: name.to_string(), next_number: 1, ..Room::default() }, ..Side::default() };
        let desk = Desk { connections: HashMap::new(), sides: [side(), side()], keys, host_token: token, told: told.clone(), aboard_from: None, folder, saved_at: Instant::now() };
        std::thread::spawn(move || desk.run(&received));
        let (to_desk, accepts_over) = (events.clone(), is_over.clone());
        std::thread::spawn(move || accept(&listener, &to_desk, &accepts_over));
        Ok(Host { events, told, port, keys, token, is_over })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// To be given to the people of a side.
    pub fn code(&self, side: usize, public: Option<Ipv4Addr>, local: Ipv4Addr) -> Code {
        self.code_at(side, public, local, self.port)
    }

    /// Same, when the router gives another port outside.
    pub fn code_at(&self, side: usize, public: Option<Ipv4Addr>, local: Ipv4Addr, port: u16) -> Code {
        Code { public, local, port, key: self.keys[side] }
    }

    pub fn key(&self, side: usize) -> [u8; 3] {
        self.keys[side]
    }

    /// Another one than before: the tracks of the former mission are forgotten. `room`: its positions, plans and areas, at first.
    pub fn begin(&self, side: usize, mission: Mission, room: Option<Room>) {
        let _ = self.events.send(Event::Mission(side, Box::new(mission), room.map(Box::new)));
    }

    pub fn show(&self, side: usize, snapshot: Snapshot) {
        let _ = self.events.send(Event::Snapshot(side, Box::new(snapshot)));
    }

    /// What was asked since the last time.
    pub fn wanted(&self) -> Wanted {
        let mut told = lock(&self.told);
        Wanted { sides: std::mem::take(&mut told.wanted), aboard: told.aboard.take() }
    }

    pub fn guest_count(&self) -> usize {
        lock(&self.told).guests
    }
}

impl Drop for Host {
    /// Everybody is told that it is closed.
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
        let _ = self.events.send(Event::Stop);
        // the thread that accepts wakes up and sees that it is over
        let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_millis(200));
    }
}

/// What the codes given to the guests hold, and who the host is.
#[derive(Serialize, Deserialize)]
struct IdentityOfHost {
    keys: [[u8; 3]; SIDES],
    token: u64,
}

impl IdentityOfHost {
    fn file(folder: &Path) -> PathBuf {
        folder.join("together-host.bin")
    }

    /// That of a host that stopped without being closed, else a new one.
    fn of_folder(folder: Option<&Path>) -> IdentityOfHost {
        let file = folder.map(IdentityOfHost::file);
        let is_recent = |file: &PathBuf| std::fs::metadata(file).and_then(|data| data.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() < SAVED_FOR_S));
        if let Some(known) = file.as_ref().filter(|file| is_recent(file)).and_then(|file| postcard::from_bytes(&std::fs::read(file).ok()?).ok()) {
            return known;
        }
        let drawn = random().to_le_bytes();
        let identity = IdentityOfHost { keys: [[drawn[0], drawn[1], drawn[2]], [drawn[3], drawn[4], drawn[5]]], token: random() };
        if let (Some(folder), Some(file), Ok(bytes)) = (folder, file, postcard::to_stdvec(&identity)) {
            let _ = std::fs::create_dir_all(folder);
            let _ = std::fs::write(file, bytes);
        }
        identity
    }
}

fn accept(listener: &TcpListener, events: &Sender<Event>, is_over: &AtomicBool) {
    let mut next_id: ConnectionId = 1;
    for stream in listener.incoming() {
        if is_over.load(Ordering::Relaxed) {
            return;
        }
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let (id, events) = (next_id, events.clone());
        next_id += 1;
        std::thread::spawn(move || {
            // whoever connects and says nothing keeps nothing busy
            if welcome(id, stream, &events).is_err() {
                let _ = events.send(Event::Cut(id));
            }
        });
    }
}

/// Reads one guest until its link is cut.
fn welcome(id: ConnectionId, mut stream: TcpStream, events: &Sender<Event>) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(SILENT_FOR))?;
    stream.set_write_timeout(Some(WRITE_WITHIN))?;
    write_greeting(&mut stream)?;
    if read_greeting(&mut stream)? != Some(VERSION) {
        return Ok(());
    }
    let (out, frames) = sync_channel::<Out>(FRAMES_AHEAD);
    let picture = LatestPicture::default();
    let to_write = picture.clone();
    let mut writer = stream.try_clone()?;
    std::thread::spawn(move || {
        for frame in frames {
            let bytes = match frame {
                Out::Frame(bytes) => Some(bytes),
                Out::Picture => lock(&to_write).take(),
            };
            if bytes.is_some_and(|bytes| writer.write_all(&bytes).is_err()) {
                break;
            }
        }
        // the thread that reads ends too
        let _ = writer.shutdown(Shutdown::Both);
    });
    let _ = events.send(Event::Connected(id, out, picture, stream.try_clone()?));
    loop {
        let message = read_frame_within(&mut stream, LONGEST_TO_HOST)?;
        if events.send(Event::Heard(id, message)).is_err() {
            return Ok(());
        }
    }
}

#[derive(Default)]
struct Side {
    room: Room,
    mission: Option<Mission>,
    snapshot: Snapshot,
    /// Who each guest is, for when they come back.
    tokens: HashMap<u64, MemberId>,
    next_member: MemberId,
    is_changed: bool,
}

/// What the file of a side holds.
#[derive(Serialize, Deserialize)]
struct Saved {
    version: u16,
    title: String,
    start_unix_s: i64,
    saved_unix_s: u64,
    room: Room,
    tokens: Vec<(u64, MemberId)>,
    next_member: MemberId,
}

struct Desk {
    connections: HashMap<ConnectionId, Connection>,
    sides: [Side; SIDES],
    keys: [[u8; 3]; SIDES],
    host_token: u64,
    told: Arc<Mutex<Told>>,
    /// The guest whose radio is listened to.
    aboard_from: Option<ConnectionId>,
    folder: Option<PathBuf>,
    saved_at: Instant,
}

impl Desk {
    fn run(mut self, events: &Receiver<Event>) {
        let mut next_tick = Instant::now() + TICK;
        loop {
            match events.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(event) => self.take(event),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= next_tick {
                self.tick();
                next_tick = Instant::now() + TICK;
            }
        }
        // somebody closed it: there is nothing to find again
        let identity = self.folder.as_deref().map(IdentityOfHost::file);
        (0..SIDES).filter_map(|side| self.file(side)).chain(identity).for_each(|file| _ = std::fs::remove_file(file));
        let closed = Arc::new(frame(&ToGuest::NoEntry(NoEntry::Closed)));
        self.connections.values().for_each(|connection| _ = connection.out.try_send(Out::Frame(closed.clone())));
    }

    fn take(&mut self, event: Event) {
        match event {
            Event::Connected(id, out, picture, stream) => {
                if self.connections.len() >= MOST_GUESTS {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                self.connections.insert(id, Connection { out, picture, run: 0, stream, guest: None, waiting: None, heard_at: Instant::now() });
            }
            Event::Heard(id, message) => self.hear(id, message),
            Event::Cut(id) => self.cut(id),
            Event::Mission(side, mission, room) => self.begin(side, *mission, room.map(|room| *room)),
            Event::Snapshot(side, snapshot) => {
                if self.sides[side].snapshot.picture == snapshot.picture {
                    let speaking = frame(&ToGuest::Speaking { speaking: snapshot.speaking.clone(), on_ground: snapshot.speaking_on_ground.clone() });
                    self.sides[side].snapshot = *snapshot;
                    return self.send_to(side, |_| true, &Arc::new(speaking));
                }
                let bytes = Arc::new(frame(&ToGuest::Snapshot(snapshot.clone())));
                self.sides[side].snapshot = *snapshot;
                self.send_picture(side, &bytes);
            }
            Event::Stop => {}
        }
    }

    fn send(&mut self, id: ConnectionId, message: &ToGuest) {
        self.send_bytes(id, Arc::new(frame(message)));
    }

    fn send_bytes(&mut self, id: ConnectionId, bytes: Arc<Vec<u8>>) {
        let is_slow = self.connections.get(&id).is_some_and(|connection| connection.out.try_send(Out::Frame(bytes)).is_err());
        if is_slow {
            self.cut(id);
        }
    }

    /// Takes the place of the one before, for who has not taken it yet.
    fn send_picture(&mut self, side: usize, bytes: &Arc<Vec<u8>>) {
        let of_side = self.connections.iter().filter(|(_, connection)| connection.guest.is_some_and(|(of, _)| of == side));
        let is_full = |connection: &Connection| lock(&connection.picture).replace(bytes.clone()).is_none() && connection.out.try_send(Out::Picture).is_err();
        let slow: Vec<ConnectionId> = of_side.filter(|(_, connection)| is_full(connection)).map(|(id, _)| *id).collect();
        slow.into_iter().for_each(|id| self.cut(id));
    }

    fn send_to(&mut self, side: usize, is_for: impl Fn(MemberId) -> bool, bytes: &Arc<Vec<u8>>) {
        let ids: Vec<ConnectionId> = self.connections.iter().filter(|(_, connection)| connection.guest.is_some_and(|(of, member)| of == side && is_for(member))).map(|(id, _)| *id).collect();
        ids.into_iter().for_each(|id| self.send_bytes(id, bytes.clone()));
    }

    fn tell(&mut self, side: usize, changes: Vec<Change>) {
        if changes.is_empty() {
            return;
        }
        self.sides[side].is_changed = true;
        // a message for one is not for the others: it is told apart
        for change in &changes {
            if let Change::Message(message) = change
                && message.to != To::Everybody
            {
                let room = &self.sides[side].room;
                let readers: Vec<MemberId> = room.members.iter().map(|member| member.id).filter(|&id| room.is_for(message, id)).collect();
                self.send_to(side, |member| readers.contains(&member), &Arc::new(frame(&ToGuest::Changes(vec![change.clone()]))));
            }
        }
        let is_private = |change: &Change| matches!(change, Change::Message(message) if message.to != To::Everybody);
        let public: Vec<Change> = changes.into_iter().filter(|change| !is_private(change)).collect();
        if !public.is_empty() {
            self.send_to(side, |_| true, &Arc::new(frame(&ToGuest::Changes(public))));
        }
    }

    fn judge(&mut self, side: usize) -> Judge<'_> {
        let Side { room, snapshot, .. } = &mut self.sides[side];
        Judge { room, picture: &snapshot.picture }
    }

    fn hear(&mut self, id: ConnectionId, message: ToHost) {
        let Some(connection) = self.connections.get_mut(&id) else { return };
        connection.heard_at = Instant::now();
        let guest = connection.guest;
        match (message, guest) {
            (ToHost::Hello { key, token, run, name }, None) => {
                let Some(side) = self.keys.iter().position(|known| *known == key) else {
                    return self.send(id, &ToGuest::NoEntry(NoEntry::WrongKey));
                };
                connection.run = run;
                let hello = Hello { side, token, run, name };
                if self.sides[side].mission.is_some() {
                    self.enter(id, hello);
                } else {
                    connection.waiting = Some(hello);
                    lock(&self.told).wanted[side] = true;
                }
            }
            (ToHost::Ping, _) => self.send(id, &ToGuest::Pong),
            (ToHost::Bye, Some((side, member))) => {
                let changes = self.judge(side).leave(member);
                self.sides[side].tokens.retain(|_, known| *known != member);
                self.forget(id);
                self.tell(side, changes);
            }
            (ToHost::Ask(ask), Some((side, member))) => {
                let removed = if let Ask::Remove(other) = &ask { Some(*other) } else { None };
                match self.judge(side).ask(member, ask) {
                    Ok(changes) => {
                        self.tell(side, changes);
                        if let Some(removed) = removed {
                            self.sides[side].tokens.retain(|_, known| *known != removed);
                            let of_removed: Vec<ConnectionId> = self.connections.iter().filter(|(_, connection)| connection.guest == Some((side, removed))).map(|(id, _)| *id).collect();
                            for id in of_removed {
                                self.send(id, &ToGuest::NoEntry(NoEntry::Removed));
                                if let Some(connection) = self.connections.get_mut(&id) {
                                    connection.guest = None;
                                }
                            }
                        }
                    }
                    Err(refusal) => self.send(id, &ToGuest::NotDone(refusal)),
                }
            }
            (ToHost::Voice { to, number, audio }, Some((side, member))) => {
                let is_for_all = to == To::Everybody;
                let reader = if let To::Position(code) = &to { self.sides[side].room.holder(code).map(|other| other.id) } else { None };
                let bytes = Arc::new(frame(&ToGuest::Voice { from: member, is_for_all, number, audio }));
                self.send_to(side, |other| other != member && (is_for_all || reader == Some(other)), &bytes);
            }
            (ToHost::Aboard(pilots), Some(_)) => {
                // several windows hear the same radio: one is enough
                if self.aboard_from.is_none_or(|from| from == id) {
                    // who hears nobody leaves the place to another one
                    self.aboard_from = Some(id).filter(|_| !pilots.is_empty());
                    lock(&self.told).aboard = Some(pilots);
                }
            }
            _ => {}
        }
    }

    fn forget(&mut self, id: ConnectionId) -> Option<Connection> {
        if self.aboard_from == Some(id) {
            self.aboard_from = None;
        }
        self.connections.remove(&id)
    }

    fn enter(&mut self, id: ConnectionId, Hello { side, token, run, name }: Hello) {
        let is_host = token == self.host_token;
        // two windows of one computer have the same token: the second one is somebody else, now and when it comes back
        let of_window = token ^ run;
        let tokens = &self.sides[side].tokens;
        let has_other_window = tokens.get(&token).is_some_and(|member| self.connections.iter().any(|(other, connection)| *other != id && connection.guest == Some((side, *member)) && connection.run != run));
        let token = if tokens.contains_key(&of_window) || has_other_window { of_window } else { token };
        let name: String = name.trim().chars().filter(|letter| !letter.is_control()).take(24).collect();
        let place = &mut self.sides[side];
        let known = place.tokens.get(&token).and_then(|member| place.room.member(*member)).cloned();
        let member = match known {
            Some(member) => Member { lost_unix_s: None, name: if name.is_empty() { member.name.clone() } else { name }, is_host, ..member },
            None => {
                place.next_member += 1;
                Member { id: place.next_member, name: if name.is_empty() { format!("#{}", place.next_member) } else { name }, is_host, ..Member::default() }
            }
        };
        let member_id = member.id;
        place.tokens.insert(token, member_id);
        place.room.apply(Change::Member(member.clone()));
        // the same person twice: the link of before is dead, or they opened two windows
        let former: Vec<ConnectionId> = self.connections.iter().filter(|(_, connection)| connection.guest == Some((side, member_id))).map(|(id, _)| *id).collect();
        for former in former {
            if let Some(connection) = self.forget(former) {
                let _ = connection.stream.shutdown(Shutdown::Both);
            }
        }
        self.tell(side, vec![Change::Member(member)]);
        if let Some(connection) = self.connections.get_mut(&id) {
            (connection.guest, connection.waiting) = (Some((side, member_id)), None);
        }
        self.show_room(id, side, member_id);
    }

    /// The whole of it, without what is written to others.
    fn show_room(&mut self, id: ConnectionId, side: usize, member: MemberId) {
        let place = &self.sides[side];
        let Some(mission) = &place.mission else { return };
        let mut room = place.room.clone();
        room.messages.retain(|message| place.room.is_for(message, member));
        let welcome = ToGuest::Welcome { you: member, room: Box::new(room), mission: Box::new(mission.clone()) };
        let snapshot = ToGuest::Snapshot(Box::new(place.snapshot.clone()));
        self.send(id, &welcome);
        self.send(id, &snapshot);
    }

    fn cut(&mut self, id: ConnectionId) {
        let Some(connection) = self.forget(id) else { return };
        let _ = connection.stream.shutdown(Shutdown::Both);
        let Some((side, member)) = connection.guest else { return };
        let Some(member) = self.sides[side].room.member(member).cloned() else { return };
        let change = Change::Member(Member { lost_unix_s: Some(unix_now_s()), ..member });
        self.sides[side].room.apply(change.clone());
        self.tell(side, vec![change]);
    }

    fn begin(&mut self, side: usize, mission: Mission, first: Option<Room>) {
        let is_first = self.sides[side].mission.is_none();
        let saved = if is_first { self.read(side, &mission) } else { None };
        let place = &mut self.sides[side];
        if let Some(saved) = saved {
            // people come back by their token; their tracks have other numbers now
            place.room = Room { name: place.room.name.clone(), ..saved.room };
            place.room.steps.iter_mut().for_each(|step| step.commands.retain(|command| matches!(command.subject, picture::Subject::Callsign(_))));
            place.room.members.iter_mut().for_each(|member| member.lost_unix_s = Some(unix_now_s()));
            (place.tokens, place.next_member) = (saved.tokens.into_iter().collect(), saved.next_member);
        } else {
            match first {
                Some(first) if is_first => {
                    place.room = Room { name: place.room.name.clone(), members: std::mem::take(&mut place.room.members), next_number: first.next_number.max(1), ..first };
                }
                first => {
                    let is_same_map = place.mission.as_ref().is_some_and(|former| former.chart.name == mission.chart.name && former.placement == mission.placement);
                    place.room.for_another_mission(first.unwrap_or_default(), is_same_map);
                }
            }
        }
        place.mission = Some(mission);
        place.is_changed = true;
        place.snapshot = Snapshot::default();
        let guests: Vec<(ConnectionId, MemberId)> = self.connections.iter().filter_map(|(id, connection)| Some((*id, connection.guest.filter(|(of, _)| *of == side)?.1))).collect();
        guests.into_iter().for_each(|(id, member)| self.show_room(id, side, member));
        let waiting: Vec<(ConnectionId, Hello)> = self.connections.iter().filter_map(|(id, connection)| Some((*id, connection.waiting.clone().filter(|hello| hello.side == side)?))).collect();
        waiting.into_iter().for_each(|(id, hello)| self.enter(id, hello));
    }

    fn tick(&mut self) {
        let silent: Vec<ConnectionId> = self.connections.iter().filter(|(_, connection)| connection.heard_at.elapsed() > SILENT_FOR).map(|(id, _)| *id).collect();
        silent.into_iter().for_each(|id| self.cut(id));
        let now_s = unix_now_s();
        for side in 0..SIDES {
            // who held nothing is not waited for
            let is_gone = |member: &&Member| member.lost_unix_s.is_some_and(|lost_s| member.positions.is_empty() || now_s.saturating_sub(lost_s) > KEPT_FOR_S);
            let gone: Vec<MemberId> = self.sides[side].room.members.iter().filter(is_gone).map(|member| member.id).collect();
            for member in gone {
                let changes = self.judge(side).leave(member);
                self.tell(side, changes);
            }
            let changes = self.judge(side).tidy();
            self.tell(side, changes);
        }
        lock(&self.told).guests = self.connections.values().filter(|connection| connection.guest.is_some()).count();
        if self.saved_at.elapsed() > SAVE_EVERY {
            self.saved_at = Instant::now();
            (0..SIDES).for_each(|side| self.save(side));
        }
    }

    fn file(&self, side: usize) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(["together-blue.bin", "together-red.bin"][side]))
    }

    fn save(&mut self, side: usize) {
        let Some(file) = self.file(side) else { return };
        let place = &mut self.sides[side];
        let Some(mission) = place.mission.as_ref().filter(|_| std::mem::take(&mut place.is_changed)) else { return };
        let saved = Saved {
            version: VERSION,
            title: mission.title.clone(),
            start_unix_s: mission.start_unix_s,
            saved_unix_s: unix_now_s(),
            room: place.room.clone(),
            tokens: place.tokens.iter().map(|(token, member)| (*token, *member)).collect(),
            next_member: place.next_member,
        };
        let Ok(bytes) = postcard::to_stdvec(&saved) else { return };
        // whole or not at all
        let draft = file.with_extension("new");
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
        if std::fs::write(&draft, bytes).is_ok() {
            let _ = std::fs::rename(&draft, &file);
        }
    }

    /// The room of the same mission, when the host stopped without being closed.
    fn read(&self, side: usize, mission: &Mission) -> Option<Saved> {
        let saved: Saved = postcard::from_bytes(&std::fs::read(self.file(side)?).ok()?).ok()?;
        let is_same = saved.version == VERSION && saved.title == mission.title && saved.start_unix_s == mission.start_unix_s;
        (is_same && unix_now_s().saturating_sub(saved.saved_unix_s) < SAVED_FOR_S).then_some(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::read_frame;
    use picture::{Picture, Track};

    fn host() -> Host {
        let host = Host::open("Trial", 0, None, None).unwrap();
        host.begin(0, Mission::default(), Some(Room { positions: vec![picture::Position { code: "BJ".into(), name: "Blackjack".into(), ..Default::default() }], ..Room::default() }));
        host
    }

    /// Of another program: `Guest` says the same `run` for all those of this one.
    fn enter(host: &Host, token: u64, run: u64) -> (TcpStream, MemberId, Room) {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, host.port())).unwrap();
        write_greeting(&mut stream).unwrap();
        assert_eq!(read_greeting(&mut stream).unwrap(), Some(VERSION));
        say(&mut stream, &ToHost::Hello { key: host.key(0), token, run, name: "marius".into() });
        loop {
            if let ToGuest::Welcome { you, room, .. } = read_frame(&mut stream).unwrap() {
                return (stream, you, *room);
            }
        }
    }

    fn say(stream: &mut TcpStream, message: &ToHost) {
        stream.write_all(&frame(message)).unwrap();
    }

    fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(found) = look() {
                return found;
            }
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn two_windows_of_one_computer_are_two_people() {
        let host = host();
        let (_first, one, _) = enter(&host, 9, 1);
        let (_second, two, room) = enter(&host, 9, 2);
        assert!(one != two && room.members.len() == 2);
        // each finds its own place again
        assert_eq!((enter(&host, 9, 2).1, enter(&host, 9, 1).1), (two, one));
    }

    #[test]
    fn a_program_that_stopped_badly_finds_its_place_again() {
        let host = host();
        let (first, one, _) = enter(&host, 9, 1);
        drop(first);
        until("lost", || (host.guest_count() == 0).then_some(()));
        assert_eq!(enter(&host, 9, 2).1, one);
    }

    #[test]
    fn the_radio_of_another_one_is_heard_once_the_first_is_gone() {
        let host = host();
        let pilots = |name: &str| vec![PilotAboard { name: name.into(), unit_id: 1, kind: String::new(), squawk: None, is_speaking: false }];
        let heard = |host: &Host| until("the radio", || host.wanted().aboard);
        let (mut first, ..) = enter(&host, 1, 1);
        let (mut second, ..) = enter(&host, 2, 2);
        say(&mut first, &ToHost::Aboard(pilots("Viper")));
        assert_eq!(heard(&host), pilots("Viper"));
        say(&mut first, &ToHost::Bye);
        until("gone", || (host.guest_count() == 1).then_some(()));
        say(&mut second, &ToHost::Aboard(pilots("Hog")));
        assert_eq!(heard(&host), pilots("Hog"));
    }

    /// Over a link too slow for every picture, old ones are left out: the traffic that is shown is that of now.
    #[test]
    fn a_slow_guest_gets_the_newest_picture() {
        const SHOWN: u32 = 300;
        let host = host();
        let (mut slow, ..) = enter(&host, 1, 1);
        for second in 1..=SHOWN {
            let tracks = (0..1500).map(|number| Track { number, ..Track::default() }).collect();
            host.show(0, Snapshot { picture: Picture { time_s: second.into(), tracks, ..Picture::default() }, ..Snapshot::default() });
        }
        until("all are given", || (host.guest_count() == 1).then_some(()));
        let mut read = 0;
        loop {
            if let ToGuest::Snapshot(snapshot) = read_frame(&mut slow).unwrap() {
                read += 1;
                if snapshot.picture.time_s == f64::from(SHOWN) {
                    break;
                }
            }
        }
        assert!(read < SHOWN, "{read}");
    }
}
