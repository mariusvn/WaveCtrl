//! A recording that comes inside the program, with its terrain and its exercise: something to control without DCS nor any file.

use crate::saved_session;
use crate::session::{self, Files};
use std::borrow::Cow;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use world::Terrain;

pub const RECORDING: &[u8] = include_bytes!("../../../samples/senaki.acmi");
const TERRAIN: &[u8] = include_bytes!("../../../samples/senaki.terrain");
const EXERCISE: &str = include_str!("../../../samples/senaki.exercise.ron");
const FILE_NAME: &str = "senaki.acmi";

/// Stands for it among the recent recordings. No system lets a folder have this name by accident.
pub fn path() -> PathBuf {
    Path::new("<practice>").join(FILE_NAME)
}

pub fn is_practice(path: &Path) -> bool {
    path == self::path()
}

pub fn files() -> Result<Files, String> {
    Ok(Files {
        path: path(),
        key: saved_session::key_of(FILE_NAME, &mut Cursor::new(RECORDING)).map_err(|e| e.to_string())?,
        recording: feed::parse(RECORDING)?,
        terrain: Some(Cow::Borrowed(TERRAIN)),
        exercise: Some(Cow::Borrowed(EXERCISE)),
    })
}

/// The mountains of the sample, when it is what a host shares: only its chart has this name.
pub fn terrain_of(chart: &picture::Chart) -> Option<Terrain> {
    if chart.name == "Western Georgia" { Terrain::parse(TERRAIN).ok() } else { None }
}

/// For the picture of the welcome card. Too long for the interface's thread.
pub fn relief() -> Option<scope::Relief> {
    session::relief_of(&Terrain::parse(TERRAIN).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_practice_is_the_sample_itself() {
        let chart = ron::from_str::<picture::Chart>(include_str!("../data/georgia.ron")).unwrap().from_nautical();
        let from_disk = session::open(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.acmi")), &chart).unwrap();
        let practice = session::open(&path(), &chart).unwrap();
        assert!(practice.world.recording == from_disk.world.recording && practice.world.stations == from_disk.world.stations);
        assert!(practice.exercise == from_disk.exercise && practice.world.terrain.heights() == from_disk.world.terrain.heights());
        assert!(practice.relief.is_some() && !practice.exercise.plans.is_empty());
        assert_eq!(practice.key, from_disk.key);
    }
}
