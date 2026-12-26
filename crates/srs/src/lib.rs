//! The radio of SimpleRadio Standalone (SRS): who is on its server, who speaks, their voices and that of the controller.
//!
//! SRS is under the GPL and nothing of it was copied: this was written from a description of what goes over the wire (`docs/SRS.md`), checked
//! against a server that ran.
//!
//! The server tells every client the name, place and transponder of everybody, the enemy included. What the window may show of it is decided
//! by who uses this crate (rule 1).

mod intercom;
mod link;
mod message;
mod packet;
mod sound;

pub use intercom::{Ear, Intercom, Piece};
pub use link::{Channel, DEFAULT_PORT, Hand, Heard, Options, Pilot, Problem, Radio, Status, Step, Talker, Transponder};
pub use message::Coalition;
pub use packet::Tuning;
pub use sound::{Device, Devices, Sound, SoundProblem, devices};
