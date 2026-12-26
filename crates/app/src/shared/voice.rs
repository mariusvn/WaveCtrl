//! The line between controllers: held to speak, heard at once, and never by pilots. The sound is that of `srs::Intercom`, the way is the link of
//! the session.

use crate::app::App;
use egui::Key;
use i18n::tr;
use srs::{Intercom, Piece, SoundProblem};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use together::{Guest, MemberId, To};

/// Who spoke is answered by the same key within this.
const ANSWERED_FOR: Duration = Duration::from_secs(20);
/// A call is over after this silence.
const SILENCE: Duration = Duration::from_millis(350);

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Line {
    #[default]
    Everybody,
    Position(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speaker {
    pub is_for_all: bool,
}

struct Heard {
    last: Instant,
    is_for_all: bool,
}

#[derive(Default)]
pub struct Voice {
    intercom: Option<Intercom>,
    /// When each controller was last heard.
    heard: Arc<Mutex<HashMap<MemberId, Heard>>>,
    /// Held by the mouse in this frame.
    held: Option<Line>,
    /// Being spoken to.
    speaking: Option<Line>,
    /// Who spoke to us alone, and when.
    caller: Option<(String, Instant)>,
    is_key_down: bool,
    pub asks_position: std::cell::Cell<bool>,
}

impl Voice {
    /// Opens the loudspeakers; the microphone only opens while one speaks.
    pub fn start(&mut self, guest: Option<Arc<Guest>>) {
        self.stop();
        let Some(guest) = guest else { return };
        let mouth = guest.mouth();
        let intercom = Intercom::open(move |to_position: &str, number, audio| {
            let to = if to_position.is_empty() { To::Everybody } else { To::Position(to_position.to_string()) };
            mouth.say(to, number, audio)
        });
        if let Some(voices) = guest.take_voices() {
            let (ear, heard) = (intercom.ear(), self.heard.clone());
            std::thread::spawn(move || {
                for voice in voices {
                    heard.lock().unwrap_or_else(PoisonError::into_inner).insert(voice.from, Heard { last: Instant::now(), is_for_all: voice.is_for_all });
                    if !ear.hear(Piece { from: voice.from, number: voice.number, audio: voice.audio }) {
                        return;
                    }
                }
            });
        }
        self.intercom = Some(intercom);
    }

    pub fn stop(&mut self) {
        self.intercom = None;
        (self.held, self.speaking, self.caller, self.is_key_down) = (None, None, None, false);
        self.heard = Arc::default();
    }

    /// Whether this controller speaks now, and to whom.
    pub fn speaker(&self, id: MemberId) -> Option<Speaker> {
        let heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
        heard.get(&id).filter(|heard| heard.last.elapsed() < SILENCE).map(|heard| Speaker { is_for_all: heard.is_for_all })
    }

    pub fn is_speaking_to(&self, line: &Line) -> bool {
        self.speaking.as_ref() == Some(line)
    }

    /// To answer who just spoke to us alone, else everybody. It does not change while one speaks.
    pub fn line_of_key(&self) -> Line {
        if let Some(line) = self.speaking.as_ref().filter(|_| self.is_key_down) {
            return line.clone();
        }
        match &self.caller {
            Some((code, at)) if at.elapsed() < ANSWERED_FOR => Line::Position(code.clone()),
            _ => Line::Everybody,
        }
    }

    pub fn answers(&self) -> bool {
        self.line_of_key() != Line::Everybody
    }

    /// Call it at each frame as long as something holds the line.
    pub fn hold(&mut self, line: Line) {
        self.held = Some(line);
    }

    /// Why nobody hears or is heard, in words.
    pub fn trouble(&self) -> Option<String> {
        self.intercom.as_ref()?.trouble().map(|problem| match problem {
            SoundProblem::NoMicrophone => tr!("No microphone on this computer").to_string(),
            SoundProblem::NoLoudspeakers => tr!("No loudspeakers on this computer").to_string(),
            SoundProblem::System(problem) => tr!("No sound: {problem}", problem = problem),
        })
    }
}

/// The key, who speaks, and what is held. Call it before the panels are drawn: what they hold counts for the next frame.
pub fn follow(app: &mut App, ctx: &egui::Context) {
    let Some(shared) = super::view(app) else { return };
    // the one who speaks to us alone is the one that the key answers
    let caller = {
        let heard = app.shared.voice.heard.lock().unwrap_or_else(PoisonError::into_inner);
        let last = heard.iter().filter(|(_, heard)| !heard.is_for_all).max_by_key(|(_, heard)| heard.last);
        last.and_then(|(id, heard)| Some((shared.room.member(*id)?.positions.first()?.clone(), heard.last)))
    };
    let is_heard = app.shared.voice.heard.lock().unwrap_or_else(PoisonError::into_inner).values().any(|heard| heard.last.elapsed() < SILENCE);
    let is_typing = ctx.egui_wants_keyboard_input() || app.work.search.is_open;
    let is_key_down = !is_typing && ctx.input(|input| input.focused && input.key_down(Key::T) && input.modifiers.is_none());
    let voice = &mut app.shared.voice;
    voice.caller = caller;
    let line = voice.held.take().or_else(|| is_key_down.then(|| voice.line_of_key()));
    voice.is_key_down = is_key_down;
    if line != voice.speaking {
        voice.speaking = line;
        if let Some(intercom) = &voice.intercom {
            intercom.speak(match &voice.speaking {
                None => None,
                Some(Line::Everybody) => Some(String::new()),
                Some(Line::Position(code)) => Some(code.clone()),
            });
        }
        ctx.request_repaint();
    }
    if voice.speaking.is_some() || is_heard {
        // a row that is held says so at each frame
        ctx.request_repaint_after(Duration::from_millis(60));
    }
    // a pilot goes before a controller: the line gets lower while one is heard
    let is_pilot_heard = app.control.srs.is_somebody_heard();
    if let Some(intercom) = &app.shared.voice.intercom {
        intercom.lower(is_pilot_heard);
    }
}
