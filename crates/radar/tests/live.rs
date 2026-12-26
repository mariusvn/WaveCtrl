//! A mission followed while it is flown gives the pictures of its whole recording, and no more.

use feed::live::Telemetry;
use picture::Picture;
use picture::chart::AirfieldRadar;
use radar::{Replay, stations};
use std::sync::Arc;
use std::time::Duration;
use world::{Object, ObjectId, Recording, Sample, Side, Terrain, World};

const SAMPLE: &str = include_str!("../../../samples/senaki.acmi");

fn world_of(recording: Recording) -> World {
    let terrain = Terrain::parse(include_bytes!("../../../samples/senaki.terrain")).unwrap();
    let stations = stations(&recording, &[AirfieldRadar { name: "Senaki".into(), position: [0.0, 0.0], mast_m: 25.0 }], Side::Blue);
    World { recording, terrain, stations, airports: Vec::new() }
}

/// One text for each frame, with what comes before the first.
fn frames() -> impl Iterator<Item = &'static str> {
    let line_starts = SAMPLE.split_inclusive('\n').scan(0, |end, line| {
        let start = *end;
        *end += line.len();
        Some((start, line))
    });
    let frame_starts = line_starts.filter_map(|(start, line)| line.starts_with('#').then_some(start));
    frame_starts.chain([SAMPLE.len()]).scan(0, |former, end| {
        let text = &SAMPLE[*former..end];
        *former = end;
        Some(text)
    })
}

#[test]
fn the_pictures_of_a_mission_are_those_of_its_recording() {
    let whole = world_of(feed::parse(SAMPLE.as_bytes()).unwrap().recording);
    let duration_s = whole.recording.duration_s;
    let mut expected = Replay::new(Arc::new(whole), Side::Blue);

    let mut telemetry = Telemetry::default();
    let mut mission: Option<Replay> = None;
    // at second 0 nobody knows yet that the radar aircraft moves, hence that it is on
    let mut next_s = 1.0;
    for frame in frames() {
        telemetry.push(frame.as_bytes()).unwrap();
        telemetry.pause();
        let Some(batch) = telemetry.take() else { continue };
        match &mut mission {
            Some(replay) => replay.grow(batch.piece, batch.settled_s),
            None => {
                let mut recording = Recording::default();
                recording.add(batch.piece);
                mission = Some(Replay::of_mission(Arc::new(world_of(recording)), Side::Blue, batch.settled_s));
            }
        }
        let replay = mission.as_mut().unwrap();
        // nothing is shown before it is settled
        assert!(replay.end_s() < batch.newest_s || batch.newest_s == 0.0);
        while next_s <= replay.end_s() {
            assert_eq!(replay.picture_at(next_s), expected.picture_at(next_s), "at {next_s} s");
            next_s += 1.0;
        }
        // back in the past now and then, and the copies made ahead of the clock, as the player does
        if next_s % 100.0 < 2.0 && next_s > 100.0 {
            assert_eq!(replay.picture_at(next_s - 77.0), expected.picture_at(next_s - 77.0));
            replay.prepare(Duration::from_secs(1));
        }
    }
    let mut replay = mission.unwrap();
    assert!(next_s > duration_s - 4.0, "{next_s}");
    replay.finish();
    assert_eq!(replay.picture_at(f64::INFINITY), expected.picture_at(duration_s));
}

/// Radars and aircraft that appear later find their place, whatever their identifiers.
#[test]
fn a_radar_that_comes_later_begins_to_see() {
    let mut telemetry = Telemetry::default();
    let text = |from: u32, to: u32, has_radar: bool| {
        let mut text = String::new();
        for second in from..to {
            text += &format!("#{second}\n9,T=0|0|8000|0|0|90|{}|20000|90,Type=Air+FixedWing,Name=Su-27,Color=Red\n", second * 200);
            if has_radar && second == from {
                text += "1,T=0|0|10|0|0|0|0|0|0,Type=Ground+Static+AntiAircraft,Name=55G6 EWR,Color=Blue\n";
                text += "2,T=0|0|8000|0|0|90|5000|60000|90,Type=Air+FixedWing,Name=Su-27,Color=Red\n";
            }
        }
        text
    };
    telemetry.push(b"FileType=text/acmi/tacview\nFileVersion=2.2\n").unwrap();
    telemetry.push(text(0, 30, false).as_bytes()).unwrap();
    let first = telemetry.take().unwrap();
    let mut recording = Recording::default();
    recording.add(first.piece);
    let world = World { recording, terrain: Terrain::flat(), stations: Vec::new(), airports: Vec::new() };
    let mut replay = Replay::of_mission(Arc::new(world), Side::Blue, first.settled_s);
    let picture = replay.picture_at(25.0);
    assert!(picture.tracks.is_empty() && picture.radars.is_empty());

    telemetry.push(text(30, 90, true).as_bytes()).unwrap();
    let batch = telemetry.take().unwrap();
    replay.grow(batch.piece, batch.settled_s);
    assert_eq!((replay.world().stations.len(), replay.world().recording.objects.len()), (1, 3));
    // the second one stands still in the air: too slow for the radar's filter
    let picture = replay.picture_at(80.0);
    assert_eq!((picture.radars.len(), picture.tracks.len(), picture.radars[0].contacts), (1, 1, 1));
    assert!(replay.picture_at(20.0).radars.is_empty());
}

/// The simulator gives identifiers again: a radar that comes later may stand before the others in the file, never in the mission.
#[test]
fn a_radar_that_comes_later_looks_as_in_the_recording() {
    let radar = |id: u64, kind: &str, from_s: f64, east_m: f64| {
        Object { id: ObjectId(id), kind: kind.into(), side: Some(Side::Blue), samples: vec![Sample::new(from_s, [east_m, 0.0], 10.0, 0.0)], ..Object::default() }
    };
    let samples = (0..=200).map(|second| Sample::new(f64::from(second), [-20_000.0 + 200.0 * f64::from(second), 30_000.0], 6000.0, 90.0)).collect();
    let flying = Object { id: ObjectId(9), kind: "Su-27".into(), tags: vec!["Air".into(), "FixedWing".into()], side: Some(Side::Red), samples, ..Object::default() };
    let whole = Recording { duration_s: 200.0, objects: vec![radar(3, "Dog Ear radar", 50.0, 9000.0), radar(7, "55G6 EWR", 0.0, 0.0), flying], ..Recording::default() };
    let piece = |from_s: f64, to_s: f64| {
        let part = |object: &Object| Object { samples: object.samples.iter().copied().filter(|sample| sample.time_s > from_s && sample.time_s <= to_s).collect(), ..object.clone() };
        Recording { duration_s: to_s, objects: whole.objects.iter().map(part).filter(|object| !object.samples.is_empty()).collect(), ..Recording::default() }
    };
    let mut mission = Replay::of_mission(Arc::new(world_of(piece(-1.0, 10.0))), Side::Blue, 8.0);
    let mut recording = Replay::new(Arc::new(world_of(whole.clone())), Side::Blue);
    let mut seen_count = 0;
    for step in 2..=40 {
        let known_s = f64::from(step) * 5.0;
        mission.grow(piece(known_s - 5.0, known_s), known_s - 2.0);
        let told = |picture: &Picture| picture.tracks.iter().map(|track| (track.number, track.position, track.altitude_ft, track.velocity_mps)).collect::<Vec<_>>();
        let (live, read) = (told(&mission.picture_at(known_s - 2.0)), told(&recording.picture_at(known_s - 2.0)));
        assert_eq!(live, read, "at {known_s} s");
        seen_count += live.len();
    }
    assert!(seen_count > 30);
}
