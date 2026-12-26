//! The truth of the simulator: aircraft, radar stations, terrain, time. Only `feed` fills it and only `radar` turns it into what
//! a controller may see (PLAN.md, 3). Nothing that draws may depend on this crate.

pub mod clock;
pub mod recording;
pub mod terrain;

pub use clock::Clock;
pub use recording::{Attitude, Event, EventKind, Object, ObjectId, Recording, Sample, Side, State};
pub use terrain::Terrain;

/// Flat metres of the simulator's own map: `[east, north]`.
pub type Flat = [f64; 2];

/// A radar as the simulator has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub name: String,
    /// Key of the table of radars (`crates/radar/data/radars.ron`): "55G6 EWR", "E-3A", "Approach"…
    pub kind: String,
    pub mount: Mount,
    pub side: Side,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mount {
    /// Declared by the program, not an object of the recording: it cannot be destroyed.
    Fixed { position: Flat, mast_m: f64 },
    /// Carried by an object of the recording, or being that object; it stops with it.
    Object { id: ObjectId, mast_m: f64 },
}

/// Everything `radar` needs.
#[derive(Clone, Debug)]
pub struct World {
    pub recording: Recording,
    pub terrain: Terrain,
    pub stations: Vec<Station>,
    /// Where the airports are: the recording does not say it.
    pub airports: Vec<Airport>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Airport {
    pub position: Flat,
    pub elevation_m: f64,
}
