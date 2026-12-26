//! The link with a server: one thread that does everything, and two that only wait for what comes.

use crate::message::{Client, Coalition, DISCONNECT, Introduction, Message, PASSWORD, RADIO_UPDATE, SYNC, UNIT_ID, VERSION_MISMATCH};
use crate::packet::{Guid, Packet, Sent, Tuning};
use crate::sound::{FRAME, Loudspeakers, Microphone, RATE, Sound, SoundProblem};
use opus_pure::{Application, MAX_PACKET_BYTES, OpusDecoder, OpusEncoder};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 5002;
const REACH_WITHIN: Duration = Duration::from_secs(5);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// The server forgets where to send voices otherwise.
const PING_EVERY: Duration = Duration::from_secs(15);
/// SRS has no word for the end of a call: this silence is it.
const SILENCE: Duration = Duration::from_millis(350);
const TICK: Duration = Duration::from_millis(50);
/// A device that failed is tried again after this.
const DEVICE_AGAIN: Duration = Duration::from_secs(3);
/// Lost packets that are made up from the voice before them; beyond, it is another call.
const MOST_LOST: u64 = 5;
const BITRATE: i32 = 24_000;
/// 120 ms, the longest an Opus packet can be.
const LONGEST_FRAME: usize = 5760;

pub struct Options {
    pub address: String,
    pub port: u16,
    /// Of External AWACS Mode; it chooses the side. Empty: on nobody's side, which most servers let speak and hear.
    pub password: String,
    /// Shown to the pilots.
    pub name: String,
    pub sound: Sound,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Channel {
    pub tuning: Tuning,
    pub is_listening: bool,
    /// The controller's voice goes there when they speak.
    pub is_transmitting: bool,
    /// Of the voices heard there; 1 is as they come.
    pub volume: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    UnknownHost,
    NoAnswer,
    NotSrs,
    /// Of the password, or the server has no External AWACS Mode.
    Refused,
    Cut,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Reaching,
    Joined(Coalition),
    Ended(Problem),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Status {
    pub step: Step,
    /// The controller is on the air.
    pub is_talking: bool,
    /// They only hear themselves.
    pub is_trying: bool,
    /// How loud the microphone was a moment ago, 0 to 1, while it is on.
    pub level: f32,
    pub sound_problem: Option<SoundProblem>,
    /// The server lets clients say who speaks.
    pub shows_names: bool,
}

/// What a pilot set in the cockpit.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Transponder {
    /// None: it answers no code.
    pub squawk: Option<u16>,
}

/// Somebody on the server, whatever their side.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Pilot {
    pub name: String,
    pub coalition: Coalition,
    /// The aircraft in DCS, and its type.
    pub unit_id: u32,
    pub unit: String,
    /// None when SRS knows nothing of it, or while it is off without having been on.
    pub transponder: Option<Transponder>,
    pub is_speaking: bool,
}

/// On a channel, listened to or not.
#[derive(Clone, PartialEq, Debug)]
pub enum Heard {
    Voice(Pilot),
    /// Since the last call, if there was one.
    Quiet(Option<Duration>),
}

struct Call {
    channel: Tuning,
    speaker: Guid,
    last: Instant,
}

struct Shared {
    status: Status,
    channels: Vec<Channel>,
    pilots: HashMap<Guid, Pilot>,
    /// The last call of each client on each channel.
    calls: Vec<Call>,
}

enum Event {
    Line(String),
    Datagram(Vec<u8>),
    /// The server hung up.
    Closed,
    Microphone(Vec<f32>),
    Tuned,
    Sound(Sound),
    Talk(Hand, bool),
    Try(bool),
    Leave,
}

/// What one speaks with: each is released by itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hand {
    Mouse,
    Key,
}

/// To speak from another thread, as that which watches a key.
#[derive(Clone)]
pub struct Talker(Sender<Event>);

impl Talker {
    /// False once the radio is gone.
    pub fn talk(&self, hand: Hand, is_talking: bool) -> bool {
        self.0.send(Event::Talk(hand, is_talking)).is_ok()
    }
}

/// Leaves the server when it is dropped.
pub struct Radio {
    shared: Arc<Mutex<Shared>>,
    events: Sender<Event>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().expect("nothing panics while it holds the state")
}

impl Radio {
    /// Returns at once. `changed` is called from the thread when there is something new to show.
    pub fn connect(options: Options, channels: Vec<Channel>, changed: impl Fn() + Send + 'static) -> Radio {
        let status = Status { step: Step::Reaching, is_talking: false, is_trying: false, level: 0.0, sound_problem: None, shows_names: false };
        let shared = Arc::new(Mutex::new(Shared { status, channels, pilots: HashMap::new(), calls: Vec::new() }));
        let (events, received) = channel();
        let (link_shared, link_events) = (shared.clone(), events.clone());
        std::thread::spawn(move || {
            let end = Link::run(&options, &link_shared, link_events, &received, &changed);
            if let Err(problem) = end {
                let mut shared = lock(&link_shared);
                (shared.status.step, shared.status.is_talking) = (Step::Ended(problem), false);
                shared.pilots.clear();
            }
            changed();
        });
        Radio { shared, events }
    }

    pub fn status(&self) -> Status {
        lock(&self.shared).status.clone()
    }

    pub fn channels(&self) -> Vec<Channel> {
        lock(&self.shared).channels.clone()
    }

    /// Ten at most: SRS has no more radios.
    pub fn tune(&self, channels: Vec<Channel>) {
        lock(&self.shared).channels = channels;
        // the thread ends with the link: nothing is left to tell then
        let _ = self.events.send(Event::Tuned);
    }

    /// Speaks as long as one of the hands does.
    pub fn talk(&self, hand: Hand, is_talking: bool) {
        let _ = self.events.send(Event::Talk(hand, is_talking));
    }

    pub fn talker(&self) -> Talker {
        Talker(self.events.clone())
    }

    /// The microphone comes back in the loudspeakers, and nothing is sent.
    pub fn try_microphone(&self, is_trying: bool) {
        let _ = self.events.send(Event::Try(is_trying));
    }

    pub fn set_sound(&self, sound: Sound) {
        let _ = self.events.send(Event::Sound(sound));
    }

    pub fn heard(&self, tuning: &Tuning) -> Heard {
        let shared = lock(&self.shared);
        let Some(call) = shared.calls.iter().filter(|call| call.channel == *tuning).max_by_key(|call| call.last) else { return Heard::Quiet(None) };
        let silence = call.last.elapsed();
        if silence > SILENCE {
            return Heard::Quiet(Some(silence));
        }
        Heard::Voice(shared.pilots.get(&call.speaker).cloned().unwrap_or_default())
    }

    /// Everybody else on the server, in the order of their names.
    pub fn pilots(&self) -> Vec<Pilot> {
        let shared = lock(&self.shared);
        let is_speaking = |guid: &Guid| shared.calls.iter().any(|call| call.speaker == *guid && call.last.elapsed() <= SILENCE);
        let mut pilots: Vec<Pilot> = shared.pilots.iter().map(|(guid, pilot)| Pilot { is_speaking: is_speaking(guid), ..pilot.clone() }).collect();
        pilots.sort_by(|a, b| (&a.name, a.unit_id).cmp(&(&b.name, b.unit_id)));
        pilots
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Leave);
    }
}

/// Nothing the standard library has is more random than the keys of its maps, which come from the system.
fn new_guid() -> Guid {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    std::array::from_fn(|_| LETTERS[(std::hash::RandomState::new().build_hasher().finish() % 64) as usize])
}

/// The voice of somebody, whose decoder remembers what came before.
struct Incoming {
    decoder: OpusDecoder,
    next_number: u64,
    last: Instant,
}

struct Link<'a> {
    guid: Guid,
    name: &'a str,
    coalition: Coalition,
    shared: &'a Mutex<Shared>,
    events: Sender<Event>,
    changed: &'a dyn Fn(),
    tcp: TcpStream,
    udp: UdpSocket,
    incoming: HashMap<Guid, Incoming>,
    loudspeakers: Option<Loudspeakers>,
    microphone: Option<Microphone>,
    sound: Sound,
    /// The mouse, then the key.
    hands: [bool; 2],
    next_try: Instant,
    /// Of the controller, not sent yet.
    said: Vec<f32>,
    encoder: OpusEncoder,
    next_number: u64,
}

impl Link<'_> {
    fn run(options: &Options, shared: &Mutex<Shared>, events: Sender<Event>, received: &Receiver<Event>, changed: &dyn Fn()) -> Result<(), Problem> {
        let mut last_problem = Problem::UnknownHost;
        let addresses = (options.address.as_str(), options.port).to_socket_addrs().map_err(|_| Problem::UnknownHost)?;
        let mut tcp = None;
        for address in addresses {
            last_problem = Problem::NoAnswer;
            if let Ok(stream) = TcpStream::connect_timeout(&address, REACH_WITHIN) {
                tcp = Some((stream, address));
                break;
            }
        }
        let (tcp, address) = tcp.ok_or(last_problem)?;
        let cut = |_| Problem::Cut;
        let udp = UdpSocket::bind(if address.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" }).map_err(cut)?;
        udp.connect(address).map_err(cut)?;

        let is_over = Arc::new(AtomicBool::new(false));
        read_lines(tcp.try_clone().map_err(cut)?, events.clone());
        read_datagrams(udp.try_clone().map_err(cut)?, events.clone(), is_over.clone());
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).expect("48,000 samples a second is a rate of Opus");
        encoder.bitrate_bps = BITRATE;
        let mut link = Link {
            guid: new_guid(),
            name: &options.name,
            coalition: Coalition::None,
            shared,
            events,
            changed,
            tcp,
            udp,
            incoming: HashMap::new(),
            loudspeakers: None,
            microphone: None,
            sound: options.sound.clone(),
            hands: [false; 2],
            next_try: Instant::now(),
            said: Vec::new(),
            encoder,
            next_number: 1,
        };
        let end = link.join(&options.password, received).and_then(|()| link.follow(received));
        is_over.store(true, Ordering::Relaxed);
        // the thread that waits for lines then ends
        let _ = link.tcp.shutdown(Shutdown::Both);
        end
    }

    fn send(&mut self, msg_type: u8, password: Option<&str>) -> Result<(), Problem> {
        let channels = lock(self.shared).channels.clone();
        let line = Introduction { guid: &self.guid, name: self.name, coalition: self.coalition, channels: &channels }.line(msg_type, password);
        self.tcp.write_all(line.as_bytes()).map_err(|_| Problem::Cut)
    }

    /// Says who one is, then on which side when there is a password. Err(Cut) also when the user leaves meanwhile: nobody looks any more.
    fn join(&mut self, password: &str, received: &Receiver<Event>) -> Result<(), Problem> {
        self.send(SYNC, None)?;
        let deadline = Instant::now() + ANSWER_WITHIN;
        let mut is_known = false;
        loop {
            let line = match received.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Event::Line(line)) => line,
                Ok(Event::Closed) => return Err(if is_known { Problem::Cut } else { Problem::NotSrs }),
                Ok(Event::Leave) | Err(RecvTimeoutError::Disconnected) => return Err(Problem::Cut),
                Err(RecvTimeoutError::Timeout) => return Err(if is_known { Problem::Cut } else { Problem::NotSrs }),
                Ok(_) => continue,
            };
            let Ok(message) = serde_json::from_str::<Message>(&line) else { return Err(Problem::NotSrs) };
            let answered = (message.msg_type == PASSWORD).then(|| message.client.as_ref().and_then(Client::coalition).unwrap_or_default());
            match (message.msg_type, answered) {
                (SYNC, _) if !is_known => {
                    is_known = true;
                    self.learn(message);
                    if password.is_empty() {
                        break;
                    }
                    self.send(PASSWORD, Some(password))?;
                }
                (_, Some(Coalition::None)) => return Err(Problem::Refused),
                (_, Some(coalition)) => {
                    self.coalition = coalition;
                    break;
                }
                (VERSION_MISMATCH, _) => return Err(Problem::NotSrs),
                _ => self.learn(message),
            }
        }
        // the side is lost at the first message that does not repeat it
        self.send(RADIO_UPDATE, None)?;
        lock(self.shared).status.step = Step::Joined(self.coalition);
        (self.changed)();
        Ok(())
    }

    fn follow(&mut self, received: &Receiver<Event>) -> Result<(), Problem> {
        let mut next_ping = Instant::now();
        loop {
            if Instant::now() >= next_ping {
                // lost ones are sent again soon enough
                let _ = self.udp.send(&self.guid);
                next_ping = Instant::now() + PING_EVERY;
            }
            self.keep_loudspeakers();
            match received.recv_timeout(TICK) {
                Ok(Event::Line(line)) => {
                    if let Ok(message) = serde_json::from_str(&line) {
                        self.learn(message);
                    }
                }
                Ok(Event::Datagram(bytes)) => self.hear(&bytes),
                Ok(Event::Microphone(samples)) => self.say(&samples),
                Ok(Event::Tuned) => self.send(RADIO_UPDATE, None)?,
                Ok(Event::Sound(sound)) => self.change_sound(sound),
                Ok(Event::Talk(hand, is_talking)) => {
                    self.hands[hand as usize] = is_talking;
                    self.use_microphone(self.hands.contains(&true), false);
                }
                Ok(Event::Try(is_trying)) => self.use_microphone(false, is_trying),
                Ok(Event::Closed) => return Err(Problem::Cut),
                Ok(Event::Leave) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn learn(&mut self, message: Message) {
        let mut shared = lock(self.shared);
        if let Some(settings) = &message.server_settings {
            shared.status.shows_names = settings.get("SHOW_TRANSMITTER_NAME").is_some_and(|text| text.eq_ignore_ascii_case("true"));
        }
        let is_gone = message.msg_type == DISCONNECT;
        for client in message.clients.into_iter().flatten().chain(message.client) {
            let Some(guid) = client.client_guid.as_ref().and_then(|text| Guid::try_from(text.as_bytes()).ok()).filter(|guid| *guid != self.guid) else { continue };
            if is_gone {
                shared.pilots.remove(&guid);
                self.incoming.remove(&guid);
                continue;
            }
            let pilot = shared.pilots.entry(guid).or_default();
            if let Some(coalition) = client.coalition() {
                pilot.coalition = coalition;
            }
            if let Some(name) = client.name {
                pilot.name = name;
            }
            if let Some(info) = client.radio_info {
                pilot.transponder = info.iff.as_ref().filter(|iff| iff.is_known()).map(|iff| Transponder { squawk: iff.squawk() });
                (pilot.unit_id, pilot.unit) = (info.unit_id, info.unit.unwrap_or_default());
            }
        }
        drop(shared);
        (self.changed)();
    }

    fn hear(&mut self, bytes: &[u8]) {
        let Some(packet) = Packet::parse(bytes) else { return };
        let now = Instant::now();
        let mut volume = 0.0f32;
        let mut is_new = false;
        {
            let mut shared = lock(self.shared);
            let reached: Vec<(Channel, u8)> =
                shared.channels.iter().filter_map(|channel| Some((*channel, packet.sent_on.iter().find(|sent| sent.is_on(&channel.tuning))?.key))).collect();
            for (channel, key) in reached {
                if channel.is_listening && key == 0 {
                    volume = volume.max(channel.volume);
                }
                match shared.calls.iter_mut().find(|call| call.speaker == packet.speaker && call.channel == channel.tuning) {
                    Some(call) => {
                        is_new |= now - call.last > SILENCE;
                        call.last = now;
                    }
                    None => {
                        is_new = true;
                        shared.calls.push(Call { channel: channel.tuning, speaker: packet.speaker, last: now });
                    }
                }
            }
        }
        if is_new {
            (self.changed)();
        }
        if volume > 0.0 {
            self.play(&packet, now, volume * self.sound.voices_volume);
        }
    }

    fn play(&mut self, packet: &Packet, now: Instant, volume: f32) {
        let Some(loudspeakers) = &self.loudspeakers else { return };
        let incoming = self.incoming.entry(packet.speaker).or_insert_with(|| Incoming {
            decoder: OpusDecoder::new(RATE as i32, 1).expect("48,000 samples a second is a rate of Opus"),
            next_number: packet.number,
            last: now,
        });
        if now - incoming.last > SILENCE {
            // another call
            let _ = incoming.decoder.reset_state();
            incoming.next_number = packet.number;
        }
        if packet.number < incoming.next_number {
            // too late: its place was filled
            return;
        }
        let mut samples = Vec::new();
        let mut frame = [0.0; LONGEST_FRAME];
        let lost = packet.number - incoming.next_number;
        for _ in 0..if lost <= MOST_LOST { lost } else { 0 } {
            // nothing: what was lost is made up
            let length = incoming.decoder.decode(&[], FRAME, &mut frame).unwrap_or(0);
            samples.extend(&frame[..length]);
        }
        let length = incoming.decoder.decode(packet.audio, LONGEST_FRAME, &mut frame).unwrap_or(0);
        samples.extend(&frame[..length]);
        (incoming.next_number, incoming.last) = (packet.number + 1, now);
        samples.iter_mut().for_each(|sample| *sample *= volume);
        loudspeakers.mixer.lock().expect("nothing panics while it holds the mixer").push(packet.speaker, &samples);
    }

    fn tell_of_sound(&self, problem: Option<SoundProblem>) {
        lock(self.shared).status.sound_problem = problem;
        (self.changed)();
    }

    fn keep_loudspeakers(&mut self) {
        let is_working = self.loudspeakers.as_ref().is_some_and(|loudspeakers| !loudspeakers.is_broken());
        if is_working || Instant::now() < self.next_try {
            return;
        }
        // the former ones first: some devices are for one stream only
        self.loudspeakers = None;
        self.next_try = Instant::now() + DEVICE_AGAIN;
        let opened = Loudspeakers::open(self.sound.loudspeakers.as_deref());
        self.tell_of_sound(opened.as_ref().err().cloned());
        self.loudspeakers = opened.ok();
    }

    fn change_sound(&mut self, sound: Sound) {
        if sound.loudspeakers != self.sound.loudspeakers {
            // opened again at the next turn of the loop
            (self.loudspeakers, self.next_try) = (None, Instant::now());
        }
        if sound.microphone != self.sound.microphone {
            self.use_microphone(false, false);
            self.microphone = None;
        }
        self.sound = sound;
        self.tell_of_sound(None);
    }

    /// On the air, heard by oneself alone, or neither: the microphone is then off.
    fn use_microphone(&mut self, is_talking: bool, is_trying: bool) {
        let (was_talking, was_trying) = {
            let status = &lock(self.shared).status;
            (status.is_talking, status.is_trying)
        };
        if (is_talking, is_trying) == (was_talking, was_trying) {
            return;
        }
        let was_on = was_talking || was_trying;
        if was_talking && !self.said.is_empty() {
            // the end of the last word
            self.said.resize(FRAME, 0.0);
            self.send_said(false);
        }
        self.said.clear();
        if !is_talking && !is_trying {
            if let Some(microphone) = &self.microphone {
                microphone.stop();
            }
        } else if !was_on {
            if self.microphone.as_ref().is_none_or(Microphone::is_broken) {
                self.microphone = None;
                let events = self.events.clone();
                match Microphone::open(self.sound.microphone.as_deref(), move |samples| _ = events.send(Event::Microphone(samples))) {
                    Ok(microphone) => self.microphone = Some(microphone),
                    Err(problem) => return self.tell_of_sound(Some(problem)),
                }
            }
            if let Some(Err(problem)) = self.microphone.as_ref().map(Microphone::start) {
                return self.tell_of_sound(Some(problem));
            }
            let _ = self.encoder.reset_state();
        }
        {
            let status = &mut lock(self.shared).status;
            (status.is_talking, status.is_trying, status.level) = (is_talking, is_trying, 0.0);
        }
        (self.changed)();
    }

    fn say(&mut self, samples: &[f32]) {
        // what the microphone still had when it was stopped is not for the pilots
        let (is_talking, is_trying) = {
            let status = &lock(self.shared).status;
            (status.is_talking, status.is_trying)
        };
        if is_talking || is_trying {
            let volume = self.sound.microphone_volume;
            self.said.extend(samples.iter().map(|sample| (sample * volume).clamp(-1.0, 1.0)));
            self.send_said(is_trying);
        }
    }

    /// To the pilots, or back to who tries their microphone.
    fn send_said(&mut self, is_trying: bool) {
        let spoken_on = |channel: &Channel| Sent { frequency_hz: channel.tuning.frequency_hz, modulation: channel.tuning.modulation(), key: 0 };
        let sent_on: Vec<Sent> = lock(self.shared).channels.iter().filter(|channel| channel.is_transmitting).map(spoken_on).collect();
        let mut audio = [0; MAX_PACKET_BYTES];
        while self.said.len() >= FRAME {
            lock(self.shared).status.level = self.said[..FRAME].iter().fold(0.0, |level, sample| sample.abs().max(level));
            if is_trying {
                if let Some(loudspeakers) = &self.loudspeakers {
                    let back: Vec<f32> = self.said[..FRAME].iter().map(|sample| sample * self.sound.voices_volume).collect();
                    loudspeakers.mixer.lock().expect("nothing panics while it holds the mixer").push(self.guid, &back);
                }
                self.said.drain(..FRAME);
                continue;
            }
            let encoded = self.encoder.encode(&self.said[..FRAME], FRAME, &mut audio);
            self.said.drain(..FRAME);
            let Ok(length) = encoded else { continue };
            if sent_on.is_empty() {
                continue;
            }
            let packet = Packet { audio: &audio[..length], sent_on: sent_on.clone(), unit_id: UNIT_ID, number: self.next_number, speaker: self.guid };
            self.next_number += 1;
            // a voice is not worth being sent again
            let _ = self.udp.send(&packet.write());
        }
    }
}

fn read_lines(tcp: TcpStream, events: Sender<Event>) {
    std::thread::spawn(move || {
        for line in BufReader::new(tcp).lines() {
            let Ok(line) = line else { break };
            if events.send(Event::Line(line)).is_err() {
                return;
            }
        }
        let _ = events.send(Event::Closed);
    });
}

fn read_datagrams(udp: UdpSocket, events: Sender<Event>, is_over: Arc<AtomicBool>) {
    // now and then it looks whether anybody still listens
    let _ = udp.set_read_timeout(Some(Duration::from_millis(500)));
    std::thread::spawn(move || {
        let mut bytes = [0; 2048];
        while !is_over.load(Ordering::Relaxed) {
            // an error is a timeout, or a server that is not there for a moment
            match udp.recv(&mut bytes) {
                Ok(length) => {
                    if events.send(Event::Datagram(bytes[..length].to_vec())).is_err() {
                        return;
                    }
                }
                Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    });
}
