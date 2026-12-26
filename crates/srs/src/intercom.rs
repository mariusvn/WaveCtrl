//! A line between controllers, with the sound of this crate and somebody else's network: pieces of voice go out through a function, and come in
//! through `Ear`. It has nothing of SRS.

use crate::sound::{FRAME, Loudspeakers, Microphone, RATE, SoundProblem};
use opus_pure::{Application, MAX_PACKET_BYTES, OpusDecoder, OpusEncoder};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const BITRATE: i32 = 24_000;
const SILENCE: Duration = Duration::from_millis(350);
const MOST_LOST: u64 = 5;
const DEVICE_AGAIN: Duration = Duration::from_secs(3);
/// 120 ms, the longest an Opus packet can be.
const LONGEST_FRAME: usize = 5760;
/// While a pilot speaks.
const LOWERED: f32 = 0.35;

/// 40 ms of somebody.
pub struct Piece {
    pub from: u32,
    pub number: u64,
    /// One Opus packet.
    pub audio: Vec<u8>,
}

enum Event {
    Heard(Piece),
    /// To whom; none: one stops.
    Speak(Option<String>),
    Lower(bool),
    Microphone(Vec<f32>),
    Close,
}

/// Closes when it is dropped.
pub struct Intercom {
    events: Sender<Event>,
    trouble: Arc<Mutex<Option<SoundProblem>>>,
}

#[derive(Clone)]
pub struct Ear(Sender<Event>);

impl Ear {
    /// False once the line is closed.
    pub fn hear(&self, piece: Piece) -> bool {
        self.0.send(Event::Heard(piece)).is_ok()
    }
}

impl Intercom {
    /// `say` receives to whom, the number of the piece and the piece; it returns false when nobody can be spoken to any more.
    pub fn open(say: impl FnMut(&str, u64, Vec<u8>) -> bool + Send + 'static) -> Intercom {
        let (events, received) = channel();
        let trouble: Arc<Mutex<Option<SoundProblem>>> = Arc::default();
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).expect("48,000 samples a second is a rate of Opus");
        encoder.bitrate_bps = BITRATE;
        let to_itself = events.clone();
        let told = trouble.clone();
        // the devices are not all of a kind that goes from a thread to another: they are opened there
        std::thread::spawn(move || {
            Line { events: to_itself, trouble: told, say, encoder, speakers: HashMap::new(), loudspeakers: None, microphone: None, next_try: Instant::now(), to: None, said: Vec::new(), next_number: 1, volume: 1.0 }.run(&received);
        });
        Intercom { events, trouble }
    }

    pub fn ear(&self) -> Ear {
        Ear(self.events.clone())
    }

    /// The microphone is only on while there is somebody to speak to.
    pub fn speak(&self, to: Option<String>) {
        let _ = self.events.send(Event::Speak(to));
    }

    pub fn lower(&self, is_lowered: bool) {
        let _ = self.events.send(Event::Lower(is_lowered));
    }

    pub fn trouble(&self) -> Option<SoundProblem> {
        self.trouble.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Intercom {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Close);
    }
}

struct Incoming {
    decoder: OpusDecoder,
    next_number: u64,
    last: Instant,
}

impl Incoming {
    fn new(number: u64) -> Incoming {
        Incoming { decoder: OpusDecoder::new(RATE as i32, 1).expect("48,000 samples a second is a rate of Opus"), next_number: number, last: Instant::now() }
    }

    /// Its samples, with what was lost before it made up; nothing when it comes too late.
    fn take(&mut self, piece: &Piece) -> Vec<f32> {
        if self.last.elapsed() > SILENCE {
            // another call
            let _ = self.decoder.reset_state();
            self.next_number = piece.number;
        }
        if piece.number < self.next_number {
            return Vec::new();
        }
        let mut samples = Vec::new();
        let mut frame = [0.0; LONGEST_FRAME];
        let lost = piece.number - self.next_number;
        for _ in 0..if lost <= MOST_LOST { lost } else { 0 } {
            let length = self.decoder.decode(&[], FRAME, &mut frame).unwrap_or(0);
            samples.extend(&frame[..length]);
        }
        let length = self.decoder.decode(&piece.audio, LONGEST_FRAME, &mut frame).unwrap_or(0);
        samples.extend(&frame[..length]);
        (self.next_number, self.last) = (piece.number + 1, Instant::now());
        samples
    }
}

struct Line<F> {
    events: Sender<Event>,
    trouble: Arc<Mutex<Option<SoundProblem>>>,
    say: F,
    encoder: OpusEncoder,
    speakers: HashMap<u32, Incoming>,
    loudspeakers: Option<Loudspeakers>,
    microphone: Option<Microphone>,
    next_try: Instant,
    to: Option<String>,
    said: Vec<f32>,
    next_number: u64,
    volume: f32,
}

impl<F: FnMut(&str, u64, Vec<u8>) -> bool> Line<F> {
    fn tell(&self, trouble: Option<SoundProblem>) {
        *self.trouble.lock().unwrap_or_else(PoisonError::into_inner) = trouble;
    }

    fn run(mut self, events: &Receiver<Event>) {
        loop {
            match events.recv_timeout(Duration::from_millis(500)) {
                Ok(Event::Close) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Event::Heard(piece)) => self.hear(&piece),
                Ok(Event::Speak(to)) => self.speak(to),
                Ok(Event::Lower(is_lowered)) => self.volume = if is_lowered { LOWERED } else { 1.0 },
                Ok(Event::Microphone(samples)) if self.to.is_some() => {
                    self.said.extend(samples);
                    if !self.send_said() {
                        return;
                    }
                }
                Ok(Event::Microphone(_)) | Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn hear(&mut self, piece: &Piece) {
        let samples = self.speakers.entry(piece.from).or_insert_with(|| Incoming::new(piece.number)).take(piece);
        // opened at the first voice: a session where nobody speaks keeps no device
        if self.loudspeakers.as_ref().is_none_or(Loudspeakers::is_broken) && Instant::now() >= self.next_try {
            self.loudspeakers = None;
            self.next_try = Instant::now() + DEVICE_AGAIN;
            match Loudspeakers::open(None) {
                Ok(loudspeakers) => {
                    self.loudspeakers = Some(loudspeakers);
                    self.tell(None);
                }
                Err(problem) => self.tell(Some(problem)),
            }
        }
        if let Some(loudspeakers) = &self.loudspeakers {
            let samples: Vec<f32> = samples.iter().map(|sample| sample * self.volume).collect();
            // the mixer knows people by the 22 letters of SRS
            let mut name = [0; 22];
            name[..4].copy_from_slice(&piece.from.to_le_bytes());
            loudspeakers.mixer.lock().unwrap_or_else(PoisonError::into_inner).push(name, &samples);
        }
    }

    fn speak(&mut self, to: Option<String>) {
        if self.to.is_some() && !self.said.is_empty() {
            // the end of the last word
            self.said.resize(FRAME, 0.0);
            self.send_said();
        }
        self.said.clear();
        let was_on = self.to.is_some();
        self.to = to;
        if self.to.is_none() {
            if let Some(microphone) = &self.microphone {
                microphone.stop();
            }
            return;
        }
        if was_on {
            return;
        }
        if self.microphone.as_ref().is_none_or(Microphone::is_broken) {
            self.microphone = None;
            let events = self.events.clone();
            match Microphone::open(None, move |samples| _ = events.send(Event::Microphone(samples))) {
                Ok(microphone) => self.microphone = Some(microphone),
                Err(problem) => return self.tell(Some(problem)),
            }
        }
        let started = self.microphone.as_ref().map(Microphone::start);
        self.tell(started.and_then(Result::err));
        let _ = self.encoder.reset_state();
    }

    /// False once nobody can be spoken to any more.
    fn send_said(&mut self) -> bool {
        let mut audio = [0; MAX_PACKET_BYTES];
        while self.said.len() >= FRAME {
            let encoded = self.encoder.encode(&self.said[..FRAME], FRAME, &mut audio);
            self.said.drain(..FRAME);
            let Ok(length) = encoded else { continue };
            let Some(to) = &self.to else { return true };
            let number = self.next_number;
            self.next_number += 1;
            if !(self.say)(to, number, audio[..length].to_vec()) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice goes through the way of the network and comes out as loud, a lost piece made up and a late one left out.
    #[test]
    fn a_voice_is_heard_as_it_was_said() {
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).unwrap();
        encoder.bitrate_bps = BITRATE;
        let wave: Vec<f32> = (0..20 * FRAME).map(|i| 0.5 * (i as f32 / RATE as f32 * 220.0 * std::f32::consts::TAU).sin()).collect();
        let pieces: Vec<Piece> = wave.chunks(FRAME).zip(1..).map(|(frame, number)| {
            let mut audio = [0; MAX_PACKET_BYTES];
            let length = encoder.encode(frame, FRAME, &mut audio).unwrap();
            Piece { from: 7, number, audio: audio[..length].to_vec() }
        }).collect();
        let mut incoming = Incoming::new(1);
        let mut heard = Vec::new();
        for (index, piece) in pieces.iter().enumerate().filter(|(index, _)| *index != 8) {
            heard.extend(incoming.take(piece));
            assert!(index == 0 || !incoming.take(&pieces[index - 1]).iter().any(|_| true));
        }
        assert_eq!(heard.len(), wave.len());
        let strength = |samples: &[f32]| (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt();
        let (said, came) = (strength(&wave[4 * FRAME..]), strength(&heard[4 * FRAME..]));
        assert!((came / said - 1.0).abs() < 0.35, "{said} {came}");
    }

    /// Without any device, as on this kind of machine, the line says why and goes on.
    #[test]
    fn a_computer_without_sound_says_so() {
        let intercom = Intercom::open(|_, _, _| true);
        let ear = intercom.ear();
        assert!(ear.hear(Piece { from: 1, number: 1, audio: vec![0; 10] }));
        intercom.speak(Some("BJ".into()));
        intercom.speak(None);
        drop(intercom);
        let deadline = Instant::now() + Duration::from_secs(5);
        while ear.hear(Piece { from: 1, number: 2, audio: Vec::new() }) {
            assert!(Instant::now() < deadline, "the line stays open");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
