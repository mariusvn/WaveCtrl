//! `cargo test --release -p radar --test sameness -- --ignored --nocapture`: one number for all the pictures of a recording. A change that
//! is only meant to be faster leaves both as they were.

mod common;

use picture::chart::AirfieldRadar;
use picture::geometry::METRES_PER_NM;
use radar::{Replay, stations};
use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;
use world::{Side, Terrain, World};

/// FNV-1a of what is printed: a number that is printed whole tells its bits.
struct Hash(u64);

impl Write for Hash {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        for byte in text.bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        }
        Ok(())
    }
}

fn hash(world: World, step_s: usize) -> (u64, usize) {
    let duration_s = world.recording.duration_s as usize;
    let mut replay = Replay::new(Arc::new(world), Side::Blue).on_threads(2);
    let (mut hash, mut track_count) = (Hash(0xCBF2_9CE4_8422_2325), 0);
    for time_s in (0..=duration_s).step_by(step_s) {
        let picture = replay.picture_at(time_s as f64);
        track_count += picture.tracks.len();
        write!(hash, "{picture:?}").unwrap();
    }
    (hash.0, track_count)
}

#[test]
#[ignore = "to compare before and after a change of speed, in a release build"]
fn all_the_pictures_in_two_numbers() {
    let samples = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples"));
    let recording = feed::read(&samples.join("senaki.acmi")).unwrap().recording;
    let airfield_radar = |name: &str, position_nm: [f64; 2]| {
        AirfieldRadar { name: name.into(), position: position_nm.map(|nm| nm * METRES_PER_NM), mast_m: 25.0 }
    };
    let airfield_radars = [airfield_radar("Senaki", [0.0, 0.0]), airfield_radar("Kobuleti", [-8.306564, -18.6])];
    let stations = stations(&recording, &airfield_radars, Side::Blue);
    let terrain = Terrain::parse(&std::fs::read(samples.join("senaki.terrain")).unwrap()).unwrap();
    let (sample, track_count) = hash(World { recording, terrain, stations, airports: Vec::new() }, 1);
    println!("samples/senaki.acmi, each second: {sample:016x}, {track_count} tracks");
    let (hour, track_count) = hash(common::hour(), 10);
    println!("the hour of speed.rs, each 10 s: {hour:016x}, {track_count} tracks");
}
