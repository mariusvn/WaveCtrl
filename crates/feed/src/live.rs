//! Follows a mission while it is flown, from Tacview's real-time telemetry: a host (the simulator with Tacview's exporter) sends the text
//! of an ACMI file as it writes it. One thread listens, and hands over pieces of recording; nobody waits for the network.

pub mod handshake;
mod telemetry;

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use handshake::{GreetingError, MAX_GREETING_BYTES, client_greeting, host_name, password_hashes};
pub use telemetry::{Batch, Telemetry};

/// Where Tacview's exporters listen unless told otherwise.
pub const DEFAULT_PORT: u16 = 42674;

const CONNECT_PATIENCE: Duration = Duration::from_secs(5);
const GREETING_PATIENCE: Duration = Duration::from_secs(10);
/// How long a reading waits. A host sends whole frames at once: such a silence means that the last one is complete.
const READ_PATIENCE: Duration = Duration::from_millis(100);
/// Pieces are not made more often: the picture changes once a second.
const BATCH_EVERY: Duration = Duration::from_millis(100);
/// Batches that nobody took yet. When there are as many, what comes gathers in one piece, up to `MOST_BYTES_AHEAD` of text; then nothing
/// is read any more, and the host waits.
const BATCHES_AHEAD: usize = 32;
const MOST_BYTES_AHEAD: usize = 64 << 20;

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No computer has this name.
    UnknownHost,
    /// The computer is there, and nothing listens on this port.
    NothingListens,
    /// Nobody answers at this address: wrong, off, or behind a firewall.
    NoAnswer,
    /// Something listens there that is not Tacview's telemetry.
    NotTacview,
    /// Its version of the protocol.
    OtherVersion(String),
    /// The host does not say why it closes: the documentation leaves only this.
    PasswordRefused,
    /// Same, when none was given.
    PasswordNeeded,
    /// The connection was cut, or closed by the host.
    Cut,
}

/// Why nothing more comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// The mission could not be reached at all. Once it was, the connection is tried again instead.
    Failed(Problem),
    /// The host began another one, or the same one again.
    OtherMission,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Looking for the computer.
    #[default]
    Reaching,
    /// It is there: the protocols are compared.
    Greeting,
    /// It speaks our protocol. If the password is wrong it hangs up now; if not, its first frame comes.
    Waiting,
    Live,
    /// It was live. Tried again by itself, for the `attempt`th time in a row.
    Lost { problem: Problem, attempt: u32 },
    Ended(End),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub step: Step,
    /// The name the host gives itself; empty until it did.
    pub host_name: String,
}

/// What the listening thread and its client both hold.
struct Shared {
    is_wanted: AtomicBool,
    /// To wake the thread up when nobody wants it any more.
    socket: Mutex<Option<TcpStream>>,
    status: Mutex<Status>,
    heard_at: Mutex<Instant>,
}

/// None of these threads leaves a value half written.
fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Listens until it is dropped.
pub struct Client {
    batches: Receiver<Batch>,
    shared: Arc<Shared>,
}

impl Client {
    /// `host` is a name or an address. Returns at once: `status` tells the rest.
    pub fn connect(host: &str, port: u16, password: &str) -> Client {
        let (sender, batches) = sync_channel(BATCHES_AHEAD);
        let shared = Arc::new(Shared {
            is_wanted: AtomicBool::new(true),
            socket: Mutex::new(None),
            status: Mutex::default(),
            heard_at: Mutex::new(Instant::now()),
        });
        let listener = Listener {
            host: host.to_string(),
            port,
            has_password: !password.is_empty(),
            hashes: password_hashes(password),
            shared: shared.clone(),
            sender,
            telemetry: Telemetry::default(),
            waiting: None,
            bytes_since_batch: 0,
            batch_at: Instant::now(),
            was_live: false,
        };
        std::thread::spawn(move || listener.run());
        Client { batches, shared }
    }

    /// `Disconnected`: nothing more will ever come, and `status` says why.
    pub fn try_next(&self) -> Result<Batch, TryRecvError> {
        self.batches.try_recv()
    }

    pub fn status(&self) -> Status {
        held(&self.shared.status).clone()
    }

    /// Since the host last said something.
    pub fn silence(&self) -> Duration {
        held(&self.shared.heard_at).elapsed()
    }
}

impl Drop for Client {
    /// Does not wait for the thread: it may be looking for a computer that does not answer.
    fn drop(&mut self) {
        self.shared.is_wanted.store(false, Ordering::Relaxed);
        if let Some(socket) = held(&self.shared.socket).take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

/// Why one connection is over.
enum Stop {
    NotWanted,
    OtherMission,
    Problem(Problem),
}

struct Listener {
    host: String,
    port: u16,
    has_password: bool,
    hashes: [String; 2],
    shared: Arc<Shared>,
    sender: SyncSender<Batch>,
    telemetry: Telemetry,
    /// Made, and not taken yet: no room.
    waiting: Option<Batch>,
    bytes_since_batch: usize,
    batch_at: Instant,
    /// Something of the mission was handed over.
    was_live: bool,
}

impl Listener {
    fn run(mut self) {
        let mut hash = 0;
        let mut attempt = 0;
        loop {
            let started = Instant::now();
            let problem = match self.listen(hash) {
                Stop::NotWanted => return,
                Stop::OtherMission => return self.end(End::OtherMission),
                Stop::Problem(problem) => problem,
            };
            if !self.is_wanted() {
                return;
            }
            if !self.was_live {
                // hosts that have not been updated for long compare the other hash
                if problem == Problem::PasswordRefused && hash == 0 {
                    hash = 1;
                    continue;
                }
                return self.end(End::Failed(problem));
            }
            // it held for a while: this is another cut, not the same one
            attempt = if started.elapsed() > LONGEST_RETRY { 1 } else { attempt + 1 };
            self.say(Step::Lost { problem, attempt });
            let retry_at = Instant::now() + retry_delay(attempt);
            while Instant::now() < retry_at {
                self.hand_over(false);
                std::thread::sleep(READ_PATIENCE);
                if !self.is_wanted() {
                    return;
                }
            }
        }
    }

    fn is_wanted(&self) -> bool {
        self.shared.is_wanted.load(Ordering::Relaxed)
    }

    fn say(&self, step: Step) {
        let mut status = held(&self.shared.status);
        // while it is tried again, what one must know is that it was lost
        let is_retry = matches!(status.step, Step::Lost { .. }) && matches!(step, Step::Reaching | Step::Greeting | Step::Waiting);
        if !is_retry {
            status.step = step;
        }
    }

    /// Whatever came before is still handed over.
    fn end(mut self, end: End) {
        while self.waiting.is_some() && self.is_wanted() {
            self.hand_over(false);
            std::thread::sleep(READ_PATIENCE);
        }
        self.say(Step::Ended(end));
    }

    /// One connection, from the search of the computer to its end.
    fn listen(&mut self, hash: usize) -> Stop {
        self.say(Step::Reaching);
        let mut socket = match self.reach() {
            Ok(socket) => socket,
            Err(problem) => return Stop::Problem(problem),
        };
        match socket.try_clone() {
            Ok(clone) => *held(&self.shared.socket) = Some(clone),
            Err(_) => return Stop::Problem(Problem::Cut),
        }
        // the client may have been dropped just before it could close this one
        if !self.is_wanted() {
            return Stop::NotWanted;
        }
        self.say(Step::Greeting);
        let is_ready = socket.set_read_timeout(Some(READ_PATIENCE)).is_ok() && socket.set_write_timeout(Some(CONNECT_PATIENCE)).is_ok();
        if !is_ready || socket.write_all(&client_greeting(&self.hashes[hash])).is_err() {
            return Stop::Problem(Problem::Cut);
        }
        let first_bytes = match self.read_greeting(&mut socket) {
            Ok(first_bytes) => first_bytes,
            Err(stop) => return stop,
        };
        self.say(Step::Waiting);
        if self.was_live {
            self.telemetry.begin_again();
        }
        self.follow(&mut socket, &first_bytes)
    }

    fn reach(&self) -> Result<TcpStream, Problem> {
        let addresses = (self.host.as_str(), self.port).to_socket_addrs().map_err(|_| Problem::UnknownHost)?;
        let mut problem = Problem::UnknownHost;
        for address in addresses {
            if !self.is_wanted() {
                break;
            }
            match TcpStream::connect_timeout(&address, CONNECT_PATIENCE) {
                Ok(socket) => return Ok(socket),
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => problem = Problem::NothingListens,
                // a computer has several addresses: that nothing listens on one says more than the silence of another
                Err(_) if problem == Problem::NothingListens => {}
                Err(_) => problem = Problem::NoAnswer,
            }
        }
        Err(problem)
    }

    /// Returns what came after it.
    fn read_greeting(&self, socket: &mut TcpStream) -> Result<Vec<u8>, Stop> {
        let deadline = Instant::now() + GREETING_PATIENCE;
        let mut greeting = Vec::new();
        let mut buffer = [0; 4096];
        let end = loop {
            if !self.is_wanted() {
                return Err(Stop::NotWanted);
            }
            match socket.read(&mut buffer) {
                Ok(0) => return Err(Stop::Problem(if greeting.is_empty() { Problem::Cut } else { Problem::NotTacview })),
                Ok(count) => greeting.extend_from_slice(&buffer[..count]),
                Err(e) if is_silence(&e) => {}
                Err(_) => return Err(Stop::Problem(Problem::Cut)),
            }
            if let Some(end) = greeting.iter().position(|&byte| byte == 0) {
                break end;
            }
            if greeting.len() > MAX_GREETING_BYTES || Instant::now() >= deadline {
                return Err(Stop::Problem(Problem::NotTacview));
            }
        };
        match host_name(&greeting[..end]) {
            Ok(name) => held(&self.shared.status).host_name = name,
            Err(GreetingError::NotTacview) => return Err(Stop::Problem(Problem::NotTacview)),
            Err(GreetingError::OtherVersion(version)) => return Err(Stop::Problem(Problem::OtherVersion(version))),
        }
        Ok(greeting.split_off(end + 1))
    }

    /// Reads the telemetry until the connection ends.
    fn follow(&mut self, socket: &mut TcpStream, first_bytes: &[u8]) -> Stop {
        let mut has_heard = !first_bytes.is_empty();
        if self.telemetry.push(first_bytes).is_err() {
            return Stop::Problem(Problem::NotTacview);
        }
        let mut buffer = vec![0; 64 << 10];
        loop {
            if !self.is_wanted() {
                return Stop::NotWanted;
            }
            if self.waiting.is_some() && self.bytes_since_batch > MOST_BYTES_AHEAD {
                std::thread::sleep(READ_PATIENCE);
                self.hand_over(false);
                continue;
            }
            let is_over = match socket.read(&mut buffer) {
                Ok(0) => true,
                Ok(count) => {
                    has_heard = true;
                    *held(&self.shared.heard_at) = Instant::now();
                    self.bytes_since_batch += count;
                    if self.telemetry.push(&buffer[..count]).is_err() {
                        return Stop::Problem(Problem::NotTacview);
                    }
                    false
                }
                Err(e) if is_silence(&e) => {
                    self.telemetry.pause();
                    false
                }
                Err(_) => true,
            };
            if self.telemetry.is_other_mission() {
                return Stop::OtherMission;
            }
            if is_over {
                self.telemetry.pause();
            }
            if self.hand_over(is_over) {
                self.say(Step::Live);
            }
            if is_over {
                // a host that refuses the password says so by closing before the first word
                return Stop::Problem(match (has_heard, self.has_password) {
                    (true, _) => Problem::Cut,
                    (false, true) => Problem::PasswordRefused,
                    (false, false) => Problem::PasswordNeeded,
                });
            }
        }
    }

    /// Gives what came to whoever follows the mission, without ever waiting for them. Returns whether they have something new.
    fn hand_over(&mut self, is_urgent: bool) -> bool {
        if self.waiting.is_none() && (is_urgent || self.batch_at.elapsed() >= BATCH_EVERY) {
            self.waiting = self.telemetry.take();
            if self.waiting.is_some() {
                (self.batch_at, self.bytes_since_batch) = (Instant::now(), 0);
            }
        }
        let Some(batch) = self.waiting.take() else { return false };
        match self.sender.try_send(batch) {
            Ok(()) => {
                self.was_live = true;
                true
            }
            Err(TrySendError::Full(batch)) => {
                self.waiting = Some(batch);
                false
            }
            // the client is gone: the loops see it
            Err(TrySendError::Disconnected(_)) => false,
        }
    }
}

/// Nothing came within `READ_PATIENCE`: Windows and the others name it differently.
fn is_silence(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}

/// 1, 2, 4, 8, 16, then 30 seconds.
fn retry_delay(attempt: u32) -> Duration {
    FIRST_RETRY.saturating_mul(1 << attempt.saturating_sub(1).min(10)).min(LONGEST_RETRY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_that_is_gone_is_asked_less_and_less_often() {
        assert_eq!([1, 2, 3, 5, 6, 400].map(|attempt| retry_delay(attempt).as_secs()), [1, 2, 4, 16, 30, 30]);
    }
}
