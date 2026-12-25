//! Readers that fill `world`: ACMI files, and the same text live from a running mission (PLAN.md, 6).

mod acmi;
mod archive;
pub mod live;
mod projection;

use std::path::Path;

/// Beyond this a file is refused: hours of a crowded server hold in a tenth of it, and a zip could pretend to anything.
const MAX_FILE_BYTES: u64 = 2 << 30;
/// Reasons kept for display; the lines beyond are only counted.
const MAX_DAMAGES_KEPT: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub recording: world::Recording,
    /// The first damaged lines, in the order of the file.
    pub damages: Vec<Damage>,
    /// All of them, those left out of `damages` included.
    pub damage_count: usize,
}

/// A line that made no sense: it was skipped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damage {
    /// Counted from 1, as text editors do.
    pub line: usize,
    pub reason: String,
}

/// Reads a recording, plain or in a zip.
pub fn read(path: &Path) -> Result<Loaded, String> {
    let could_not_read = |error: std::io::Error| format!("could not read {}: {error}", path.display());
    let file_bytes = std::fs::metadata(path).map_err(could_not_read)?.len();
    if file_bytes > MAX_FILE_BYTES {
        return Err(format!("{} is too large", path.display()));
    }
    parse(&std::fs::read(path).map_err(could_not_read)?)
}

/// Same as `read`, from the content of the file.
pub fn parse(bytes: &[u8]) -> Result<Loaded, String> {
    if archive::is_zip(bytes) { acmi::parse(&archive::recording_of(bytes)?) } else { acmi::parse(bytes) }
}
