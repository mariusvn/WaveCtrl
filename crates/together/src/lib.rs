//! Several controllers on one map (docs/TOGETHER.md): one host holds the room of each side, everybody else is a guest. This crate knows what
//! controllers know (`picture`) and never the truth: what a guest is not to see never reaches it.

mod code;
mod guest;
mod host;
pub mod room;
mod router;
mod rules;
mod wire;

pub use code::Code;
pub use guest::{Guest, Introduction, Link, Mouth, Problem, Received};
pub use host::{Host, Mission, SIDES, Wanted, random};
pub use room::{Field, Mark, MarkKind, Member, MemberId, Message, Room, Step, To};
pub use router::{OpenPort, Router, open_port, own_address};
pub use rules::{Ask, Refusal, Then};
pub use wire::{PilotAboard, Snapshot, Speaking, VERSION};

/// The one that is proposed; another is taken when somebody has it.
pub const DEFAULT_PORT: u16 = 10_320;
