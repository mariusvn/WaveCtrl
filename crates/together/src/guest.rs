//! A guest: it follows the room of its side, asks the host, and comes back by itself when the link is cut.

use crate::host::Mission;
use crate::room::{MemberId, Room, To};
use crate::rules::{Ask, Refusal};
use crate::wire::{NoEntry, PilotAboard, Snapshot, ToGuest, ToHost, VERSION, frame, read_frame, read_greeting, write_greeting};
use std::io::{self, Write};
use std::net::{Shutdown, SocketAddrV4, TcpStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const REACH_WITHIN: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(2);
/// A picture comes every second.
const CUT_AFTER: Duration = Duration::from_secs(8);
/// The mission of a side that nobody had asked for may have to be read.
const FIRST_ANSWER_WITHIN: Duration = Duration::from_secs(60);
const WAITS: [u64; 4] = [1, 2, 3, 5];
/// The host says something every second: past this, what one sends would be lost with the link.
const QUIET_AFTER: Duration = Duration::from_secs(3);
/// What was asked while the link was cut, and is older, is not what one wants any more.
const ASKED_FOR: Duration = Duration::from_secs(20);

pub struct Introduction {
    pub addresses: Vec<SocketAddrV4>,
    pub key: [u8; 3],
    /// The same from one evening to the next; that of `Host::token` for who holds the session.
    pub token: u64,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Nobody answers at these addresses.
    NoAnswer,
    NotWaveCtrl,
    /// Of the host.
    OtherVersion(u16),
    WrongKey,
    Removed,
    /// Its host closed it.
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    Reaching,
    Joined,
    /// Tried again by itself.
    Lost { since: Instant },
    Ended(Problem),
}

/// A piece of the voice of another controller.
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    pub from: MemberId,
    pub is_for_all: bool,
    pub number: u64,
    /// One Opus packet.
    pub audio: Vec<u8>,
}

struct Shared {
    link: Link,
    you: MemberId,
    room: Arc<Room>,
    /// Another one at each change.
    room_number: u64,
    mission: Option<Arc<Mission>>,
    mission_number: u64,
    snapshot: Option<Arc<Snapshot>>,
    snapshot_number: u64,
    refusals: Vec<Refusal>,
    /// There and back.
    delay: Option<Duration>,
    heard_at: Instant,
}

enum Event {
    Heard(u64, ToGuest),
    Cut(u64),
    Send(ToHost),
    Leave,
}

/// Leaves when it is dropped.
pub struct Guest {
    shared: Arc<Mutex<Shared>>,
    events: Sender<Event>,
    voices: Mutex<Option<Receiver<Received>>>,
}

/// To speak from the thread of the microphone.
#[derive(Clone)]
pub struct Mouth(Sender<Event>);

impl Mouth {
    /// False once the guest is gone.
    pub fn say(&self, to: To, number: u64, audio: Vec<u8>) -> bool {
        self.0.send(Event::Send(ToHost::Voice { to, number, audio })).is_ok()
    }
}

/// Another one each time the program runs.
fn own_run() -> u64 {
    static RUN: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *RUN.get_or_init(crate::host::random)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Guest {
    /// Returns at once. `changed` is called from its thread whenever there is something new to show.
    pub fn join(introduction: Introduction, changed: impl Fn() + Send + 'static) -> Guest {
        let shared = Arc::new(Mutex::new(Shared {
            link: Link::Reaching,
            you: 0,
            room: Arc::default(),
            room_number: 0,
            mission: None,
            mission_number: 0,
            snapshot: None,
            snapshot_number: 0,
            refusals: Vec::new(),
            delay: None,
            heard_at: Instant::now(),
        }));
        let (events, received) = channel();
        let (voices_out, voices) = channel();
        let runner = Runner { introduction, shared: shared.clone(), events: events.clone(), voices: voices_out, changed: Box::new(changed), attempt: 0, waiting: Vec::new() };
        std::thread::spawn(move || runner.run(&received));
        Guest { shared, events, voices: Mutex::new(Some(voices)) }
    }

    pub fn link(&self) -> Link {
        lock(&self.shared).link
    }

    pub fn you(&self) -> MemberId {
        lock(&self.shared).you
    }

    pub fn room(&self) -> (u64, Arc<Room>) {
        let shared = lock(&self.shared);
        (shared.room_number, shared.room.clone())
    }

    /// None until the host let one in; another number for another mission.
    pub fn mission(&self) -> (u64, Option<Arc<Mission>>) {
        let shared = lock(&self.shared);
        (shared.mission_number, shared.mission.clone())
    }

    pub fn snapshot(&self) -> (u64, Option<Arc<Snapshot>>) {
        let shared = lock(&self.shared);
        (shared.snapshot_number, shared.snapshot.clone())
    }

    /// Since the host last said something.
    pub fn silence(&self) -> Duration {
        lock(&self.shared).heard_at.elapsed()
    }

    pub fn delay(&self) -> Option<Duration> {
        lock(&self.shared).delay
    }

    /// What the host did not do, since the last time.
    pub fn take_refusals(&self) -> Vec<Refusal> {
        std::mem::take(&mut lock(&self.shared).refusals)
    }

    /// For one listener, the first that asks.
    pub fn take_voices(&self) -> Option<Receiver<Received>> {
        lock(&self.voices).take()
    }

    pub fn mouth(&self) -> Mouth {
        Mouth(self.events.clone())
    }

    /// Before the window closes: the guest that is still held elsewhere says goodbye now.
    pub fn say_goodbye(&self) {
        let _ = self.events.send(Event::Leave);
    }

    pub fn ask(&self, ask: Ask) {
        // the thread ends with the link: nothing is left to ask then
        let _ = self.events.send(Event::Send(ToHost::Ask(ask)));
    }

    pub fn tell_aboard(&self, pilots: Vec<PilotAboard>) {
        let _ = self.events.send(Event::Send(ToHost::Aboard(pilots)));
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Leave);
    }
}

struct Runner {
    introduction: Introduction,
    shared: Arc<Mutex<Shared>>,
    events: Sender<Event>,
    voices: Sender<Received>,
    changed: Box<dyn Fn() + Send>,
    attempt: u64,
    /// Asked while the link was cut.
    waiting: Vec<(Instant, ToHost)>,
}

enum Stop {
    /// The user leaves.
    Leave,
    Ended(Problem),
    Cut,
}

impl Runner {
    fn run(mut self, events: &Receiver<Event>) {
        loop {
            self.attempt += 1;
            let stop = match reach(&self.introduction.addresses) {
                Ok(stream) => self.follow(stream, events),
                Err(problem) if lock(&self.shared).mission.is_none() || matches!(problem, Problem::OtherVersion(_)) => Stop::Ended(problem),
                Err(_) => Stop::Cut,
            };
            match stop {
                Stop::Leave => return,
                Stop::Ended(problem) => {
                    lock(&self.shared).link = Link::Ended(problem);
                    return (self.changed)();
                }
                Stop::Cut => {}
            }
            {
                let mut shared = lock(&self.shared);
                if !matches!(shared.link, Link::Lost { .. }) {
                    shared.link = Link::Lost { since: shared.heard_at };
                    self.attempt = 0;
                }
            }
            (self.changed)();
            let wait = Duration::from_secs(WAITS[(self.attempt as usize).min(WAITS.len() - 1)]);
            let deadline = Instant::now() + wait;
            // orders are heard meanwhile
            loop {
                match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(Event::Leave) | Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Event::Send(message)) => self.put_aside(message),
                    Ok(_) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                }
            }
        }
    }

    fn put_aside(&mut self, message: ToHost) {
        if matches!(message, ToHost::Ask(_)) {
            self.waiting.push((Instant::now(), message));
        }
    }

    /// False when the link is cut.
    fn send_waiting(&mut self, stream: &mut TcpStream) -> bool {
        let recent = std::mem::take(&mut self.waiting).into_iter().filter(|(since, _)| since.elapsed() < ASKED_FOR);
        recent.map(|(_, message)| stream.write_all(&frame(&message))).all(|sent| sent.is_ok())
    }

    fn follow(&mut self, mut stream: TcpStream, events: &Receiver<Event>) -> Stop {
        let Introduction { key, token, name, .. } = &self.introduction;
        let hello = ToHost::Hello { key: *key, token: *token, run: own_run(), name: name.clone() };
        let connection = self.attempt;
        let Ok(mut reader) = stream.try_clone() else { return Stop::Cut };
        if stream.write_all(&frame(&hello)).is_err() {
            return Stop::Cut;
        }
        let from_reader = self.events.clone();
        std::thread::spawn(move || {
            while let Ok(message) = read_frame(&mut reader) {
                if from_reader.send(Event::Heard(connection, message)).is_err() {
                    return;
                }
            }
            let _ = from_reader.send(Event::Cut(connection));
        });
        let stop = self.exchange(&mut stream, connection, events);
        if matches!(stop, Stop::Leave) {
            let _ = stream.write_all(&frame(&ToHost::Bye));
        }
        let _ = stream.shutdown(Shutdown::Both);
        stop
    }

    fn exchange(&mut self, stream: &mut TcpStream, connection: u64, events: &Receiver<Event>) -> Stop {
        let mut next_ping = Instant::now() + PING_EVERY;
        let mut asked_at = None;
        let mut is_in = false;
        lock(&self.shared).heard_at = Instant::now();
        loop {
            if Instant::now() >= next_ping {
                next_ping = Instant::now() + PING_EVERY;
                asked_at.get_or_insert_with(Instant::now);
                if stream.write_all(&frame(&ToHost::Ping)).is_err() {
                    return Stop::Cut;
                }
            }
            if lock(&self.shared).heard_at.elapsed() > if is_in { CUT_AFTER } else { FIRST_ANSWER_WITHIN } {
                return Stop::Cut;
            }
            let message = match events.recv_timeout(next_ping.saturating_duration_since(Instant::now())) {
                Ok(Event::Leave) | Err(RecvTimeoutError::Disconnected) => return Stop::Leave,
                Ok(Event::Cut(of)) if of == connection => return Stop::Cut,
                Ok(Event::Send(message)) if !is_in || lock(&self.shared).heard_at.elapsed() > QUIET_AFTER => {
                    self.put_aside(message);
                    continue;
                }
                Ok(Event::Send(message)) => {
                    if stream.write_all(&frame(&message)).is_err() {
                        self.put_aside(message);
                        return Stop::Cut;
                    }
                    continue;
                }
                Ok(Event::Heard(of, message)) if of == connection => message,
                Ok(Event::Heard(..) | Event::Cut(_)) | Err(RecvTimeoutError::Timeout) => continue,
            };
            let mut shared = lock(&self.shared);
            shared.heard_at = Instant::now();
            match message {
                ToGuest::NoEntry(reason) => {
                    return Stop::Ended(match reason {
                        NoEntry::WrongKey => Problem::WrongKey,
                        NoEntry::Removed => Problem::Removed,
                        NoEntry::Closed => Problem::Closed,
                    });
                }
                ToGuest::Welcome { you, room, mission } => {
                    // the same mission after a cut is no other one
                    if shared.mission.as_deref() != Some(&*mission) {
                        (shared.mission, shared.snapshot) = (Some(Arc::from(mission)), None);
                        shared.mission_number += 1;
                    }
                    (shared.you, shared.room, shared.link) = (you, Arc::from(room), Link::Joined);
                    shared.room_number += 1;
                    drop(shared);
                    is_in = true;
                    if !self.send_waiting(stream) {
                        return Stop::Cut;
                    }
                }
                ToGuest::Changes(changes) => {
                    let room = Arc::make_mut(&mut shared.room);
                    changes.into_iter().for_each(|change| room.apply(change));
                    shared.room_number += 1;
                }
                ToGuest::NotDone(refusal) => shared.refusals.push(refusal),
                ToGuest::Snapshot(snapshot) => {
                    shared.snapshot = Some(Arc::from(snapshot));
                    shared.snapshot_number += 1;
                }
                ToGuest::Speaking { speaking, on_ground } => {
                    if let Some(snapshot) = &mut shared.snapshot {
                        let snapshot = Arc::make_mut(snapshot);
                        (snapshot.speaking, snapshot.speaking_on_ground) = (speaking, on_ground);
                        shared.snapshot_number += 1;
                    }
                }
                ToGuest::Voice { from, is_for_all, number, audio } => {
                    drop(shared);
                    let _ = self.voices.send(Received { from, is_for_all, number, audio });
                    continue;
                }
                ToGuest::Pong => {
                    shared.delay = asked_at.take().map(|asked_at: Instant| asked_at.elapsed()).or(shared.delay);
                    drop(shared);
                    // the host was only slow: what was put aside meanwhile is for it
                    if is_in && !self.send_waiting(stream) {
                        return Stop::Cut;
                    }
                    continue;
                }
            }
            (self.changed)();
        }
    }
}

/// The first of these addresses where WaveCtrl answers.
fn reach(addresses: &[SocketAddrV4]) -> Result<TcpStream, Problem> {
    let (sender, answers) = channel();
    for &address in addresses {
        let sender = sender.clone();
        std::thread::spawn(move || {
            // nobody may wait for it any more
            let _ = sender.send(greet(address));
        });
    }
    drop(sender);
    let mut problem = Problem::NoAnswer;
    for answer in answers {
        match answer {
            Ok(stream) => return Ok(stream),
            // whatever is there says more than nothing
            Err(other) if other != Problem::NoAnswer => problem = other,
            Err(_) => {}
        }
    }
    Err(problem)
}

fn greet(address: SocketAddrV4) -> Result<TcpStream, Problem> {
    let mut stream = TcpStream::connect_timeout(&address.into(), REACH_WITHIN).map_err(|_| Problem::NoAnswer)?;
    let mut greeted = || -> io::Result<Option<u16>> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(REACH_WITHIN))?;
        stream.set_write_timeout(Some(REACH_WITHIN))?;
        write_greeting(&mut stream)?;
        let version = read_greeting(&mut stream)?;
        stream.set_read_timeout(None)?;
        Ok(version)
    };
    match greeted() {
        Ok(Some(VERSION)) => Ok(stream),
        Ok(Some(version)) => Err(Problem::OtherVersion(version)),
        Ok(None) | Err(_) => Err(Problem::NotWaveCtrl),
    }
}
