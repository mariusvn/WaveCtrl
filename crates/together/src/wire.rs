//! What goes between a guest and the host: frames of `postcard`, each after its length, on one TCP connection.

use crate::room::{Change, MemberId, Room, To};
use crate::rules::{Ask, Refusal};
use crate::host::Mission;
use picture::{Flat, Picture};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// Add one when a message, or anything inside one, changes: `postcard` does not tell one field from another.
pub const VERSION: u16 = 2;
const MAGIC: [u8; 4] = *b"WCTG";
/// A whole room with its chart is ten times less.
const LONGEST_FRAME: usize = 32 << 20;
/// What a guest sends is small, and is read before one knows who they are.
pub const LONGEST_TO_HOST: usize = 256 << 10;

/// Track and unit of a pilot who speaks: as a direction finder shows them.
pub type Speaking = (u32, u32);

/// A pilot as SRS knows them: the host needs their transponders, whoever hears them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PilotAboard {
    pub name: String,
    pub unit_id: u32,
    pub kind: String,
    /// None: the radio does not know. Some(None): it answers no code.
    pub squawk: Option<Option<u16>>,
    pub is_speaking: bool,
}

/// The picture of one side, and what goes with it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub picture: Picture,
    pub speaking: Vec<Speaking>,
    pub speaking_on_ground: Vec<Flat>,
    /// From the picture to the last word of the simulator.
    pub behind_s: f64,
    /// Since the simulator last said something, once it is long.
    pub silence_s: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToHost {
    /// `token`: the same person after a cut finds their place again.
    /// `run`: another one for another window with the same token.
    Hello { key: [u8; 3], token: u64, run: u64, name: String },
    Ask(Ask),
    Voice { to: To, number: u64, audio: Vec<u8> },
    Aboard(Vec<PilotAboard>),
    Ping,
    Bye,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoEntry {
    /// The code is that of another session.
    WrongKey,
    Removed,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToGuest {
    NoEntry(NoEntry),
    /// Also when everything is to be taken anew: another mission.
    Welcome { you: MemberId, room: Box<Room>, mission: Box<Mission> },
    Changes(Vec<Change>),
    NotDone(Refusal),
    Snapshot(Box<Snapshot>),
    /// Between two pictures: who speaks on the radio changes more often than the radars turn.
    Speaking { speaking: Vec<Speaking>, on_ground: Vec<Flat> },
    Voice { from: MemberId, is_for_all: bool, number: u64, audio: Vec<u8> },
    Pong,
}

/// Both sides say it first, before any frame.
pub fn write_greeting(stream: &mut impl Write) -> io::Result<()> {
    let mut greeting = MAGIC.to_vec();
    greeting.extend(VERSION.to_le_bytes());
    stream.write_all(&greeting)
}

/// The version of the other one; none when it is something else that listens there.
pub fn read_greeting(stream: &mut impl Read) -> io::Result<Option<u16>> {
    let mut greeting = [0; 6];
    stream.read_exact(&mut greeting)?;
    Ok((greeting[..4] == MAGIC).then(|| u16::from_le_bytes([greeting[4], greeting[5]])))
}

pub fn frame(message: &impl Serialize) -> Vec<u8> {
    let mut frame = postcard::to_extend(message, vec![0; 4]).expect("what is sent has a known length");
    let length = (frame.len() - 4) as u32;
    frame[..4].copy_from_slice(&length.to_le_bytes());
    frame
}

/// An error is a cut link as well as a damaged message: nothing after it could be read.
pub fn read_frame<T: DeserializeOwned>(stream: &mut impl Read) -> io::Result<T> {
    read_frame_within(stream, LONGEST_FRAME)
}

pub fn read_frame_within<T: DeserializeOwned>(stream: &mut impl Read, longest: usize) -> io::Result<T> {
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    let damaged = |reason: &str| io::Error::new(io::ErrorKind::InvalidData, reason.to_string());
    if length > longest {
        return Err(damaged("too long"));
    }
    // it grows as it comes: a length alone reserves nothing
    let mut bytes = Vec::new();
    stream.take(length as u64).read_to_end(&mut bytes)?;
    if bytes.len() < length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    postcard::from_bytes(&bytes).map_err(|error| damaged(&error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::{Order, Subject, Track};

    #[test]
    fn messages_come_back_whole() {
        let picture = Picture { time_s: 4.0, tracks: vec![Track { number: 3, altitude_ft: Some(1200.0), history: vec![[1.0, 2.0]], ..Track::default() }], ..Picture::default() };
        let sent = [ToGuest::Snapshot(Box::new(Snapshot { picture, silence_s: Some(4), ..Snapshot::default() })), ToGuest::Pong, ToGuest::NotDone(Refusal::HeldBy("BJ".into()))];
        let bytes: Vec<u8> = sent.iter().flat_map(frame).collect();
        let mut stream = &bytes[..];
        assert_eq!(std::array::from_fn::<ToGuest, 3, _>(|_| read_frame(&mut stream).unwrap()), sent);
        assert!(read_frame::<ToGuest>(&mut stream).is_err());
        let ask = ToHost::Ask(Ask::Orders { subject: Subject::Callsign("HOG11".into()), orders: vec![Order::Level(150), Order::CheckOut], anyway: false });
        assert_eq!(read_frame::<ToHost>(&mut &frame(&ask)[..]).unwrap(), ask);
    }

    #[test]
    fn a_request_holds_no_other_request() {
        let request = |order: Order| Order::RequestOf { by: "BJ".into(), to: "KE".into(), order: Box::new(order) };
        let asked = |order: Order| ToHost::Ask(Ask::Orders { subject: Subject::Track(1), orders: vec![order], anyway: false });
        let good = asked(request(Order::Level(150)));
        assert_eq!(read_frame::<ToHost>(&mut &frame(&good)[..]).unwrap(), good);
        assert!(read_frame::<ToHost>(&mut &frame(&asked(request(request(Order::Level(150)))))[..]).is_err());
        // and the next one is read as before
        assert_eq!(read_frame::<ToHost>(&mut &frame(&good)[..]).unwrap(), good);
    }

    /// Whatever comes from the network, nothing panics and nothing huge is reserved.
    #[test]
    fn damaged_messages_are_errors() {
        let good = frame(&ToHost::Hello { key: [1, 2, 3], token: 9, run: 1, name: "iris".into() });
        let mut state = 1_u32;
        for _ in 0..20_000 {
            let mut bytes = good.clone();
            for _ in 0..3 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let place = (state >> 8) as usize % bytes.len();
                bytes[place] = (state >> 16) as u8;
            }
            let _ = read_frame::<ToHost>(&mut &bytes[..]);
            let _ = read_frame::<ToGuest>(&mut &bytes[..]);
        }
        assert!(read_frame::<ToHost>(&mut &[255, 255, 255, 255, 0][..]).is_err());
        assert_eq!(read_greeting(&mut &b"GET / HTTP"[..]).unwrap(), None);
    }
}
