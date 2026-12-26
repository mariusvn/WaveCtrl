//! The model and the tracker on samples/senaki.acmi, whose moment at 300 s is that of the mock-ups.

use picture::chart::{Airfield, AirfieldRadar, Runway};
use picture::geometry::{METRES_PER_NM, distance_m};
use picture::pattern::{self, Leg};
use picture::{BreakSide, Picture, RadarState, Track};
use radar::{Hidden, Reason, Replay, lowest_visible, stations};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use world::{ObjectId, Side, State, Terrain, World};

fn samples() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples"))
}

fn terrain() -> Terrain {
    Terrain::parse(&std::fs::read(samples().join("senaki.terrain")).unwrap()).unwrap()
}

fn sample() -> World {
    let recording = feed::read(&samples().join("senaki.acmi")).unwrap().recording;
    let airfield_radar = |name: &str, position_nm: [f64; 2]| {
        let position = position_nm.map(|nm| nm * METRES_PER_NM);
        AirfieldRadar { name: name.into(), position, mast_m: 25.0 }
    };
    let airfield_radars = [airfield_radar("Senaki", [0.0, 0.0]), airfield_radar("Kobuleti", [-8.306564, -18.6])];
    let stations = stations(&recording, &airfield_radars, Side::Blue);
    World { recording, terrain: terrain(), stations, airports: Vec::new() }
}

fn replay_of(world: World) -> Replay {
    Replay::new(Arc::new(world), Side::Blue)
}

fn truth(world: &World, pilot: &str, time_s: f64) -> State {
    world.recording.objects.iter().find(|object| object.pilot == pilot).unwrap().state_at(time_s).unwrap()
}

fn track_near<'a>(picture: &'a Picture, state: &State) -> Option<&'a Track> {
    let nearest = picture.tracks.iter().min_by(|a, b| distance_m(a.position, state.position).total_cmp(&distance_m(b.position, state.position)));
    nearest.filter(|track| distance_m(track.position, state.position) < 1.5 * METRES_PER_NM)
}

#[test]
fn the_line_of_sight_agrees_with_every_line_of_the_reference() {
    let terrain = terrain();
    // the script places its radars by latitude and longitude
    let flat = |latitude: f64, longitude: f64| {
        [(longitude - 42.05) * 60.0 * 42.24f64.to_radians().cos() * METRES_PER_NM, (latitude - 42.24) * 60.0 * METRES_PER_NM]
    };
    let antennas = [("Senaki", [0.0, 0.0], 25.0), ("Kobuleti", flat(41.93, 41.863), 25.0), ("EWR Zugdidi", flat(42.51, 41.87), 45.0)];
    let reference = std::fs::read_to_string(samples().join("senaki.sight.csv")).unwrap();
    let mut line_count = 0;
    for line in reference.lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        let number = |index: usize| fields[index].parse::<f64>().unwrap();
        let (_, position, mast_m) = *antennas.iter().find(|(name, ..)| *name == fields[2]).unwrap();
        let sight = lowest_visible(&terrain, position, terrain.height_m(position) + mast_m, [number(3), number(4)]);
        assert!((sight.lowest_visible_m - number(6)).abs() < 1.0, "{line}: {sight:?}");
        assert!((sight.distance_m - number(7)).abs() < 1.0, "{line}: {sight:?}");
        line_count += 1;
    }
    assert!(line_count > 600);
}

fn reason_of<'a>(hidden: &'a Hidden, radar: &str) -> &'a Reason {
    &hidden.by_radar.iter().find(|(name, _)| name == radar).unwrap().1
}

#[test]
fn two_helicopters_are_hidden_each_for_its_own_reason() {
    let mut replay = replay_of(sample());
    let picture = replay.picture_at(300.0);
    let hidden = replay.hidden();
    let of_kind = |kind: &str| hidden.iter().find(|hidden| hidden.kind == kind).unwrap();

    let in_its_valley = of_kind("Mi-24P");
    for radar in ["Senaki", "Kobuleti"] {
        let reason = reason_of(in_its_valley, radar);
        assert!(matches!(reason, Reason::Hidden { is_horizon: false, too_low_m, .. } if *too_low_m > 300.0), "{radar}: {reason:?}");
    }
    // the AWACS is the nearest to seeing it: some 400 ft
    assert_eq!(in_its_valley.reason_radar, "Magic 1-1");
    assert!(matches!(in_its_valley.reason, Reason::Hidden { too_low_m, .. } if (100.0..160.0).contains(&too_low_m)), "{in_its_valley:?}");

    let hovering = of_kind("Ka-50");
    assert!(matches!(reason_of(hovering, "Senaki"), Reason::TooSlow { is_hovering: true, .. }), "{hovering:?}");
    assert!(matches!(reason_of(hovering, "Kobuleti"), Reason::Hidden { is_horizon: true, .. }), "{hovering:?}");
    assert!(matches!(hovering.reason, Reason::TooSlow { is_hovering: true, .. }));
    assert_eq!(hovering.unseen_for_s, 300.0);
    assert!(matches!(reason_of(hovering, "EWR Gudauta"), Reason::Destroyed { since_s } if *since_s == 42.0));

    for pilot in ["Red 61", "Red 62"] {
        assert!(track_near(&picture, &truth(replay.world(), pilot, 300.0)).is_none(), "{pilot}");
    }
}

#[test]
fn an_aircraft_that_crosses_the_beams_disappears() {
    // for the AWACS alone: the others look at it from elsewhere
    let world = sample();
    let stations = world.stations.iter().filter(|station| station.name == "Magic 1-1").cloned().collect();
    let mut replay = replay_of(World { stations, ..world });
    let crossing = (100..400).step_by(10).any(|time_s| {
        replay.picture_at(time_s as f64);
        let is_crossing = |hidden: &Hidden| {
            hidden.kind == "Su-27" && matches!(reason_of(hidden, "Magic 1-1"), Reason::TooSlow { is_crossing: true, is_hovering: false, .. })
        };
        replay.hidden().iter().any(is_crossing)
    });
    assert!(crossing);
}

#[test]
fn the_picture_of_the_mock_ups() {
    let mut replay = replay_of(sample());
    let picture = replay.picture_at(300.0);
    for object in &replay.world().recording.objects {
        let Some(code) = object.squawk_at(300.0) else { continue };
        let track = track_near(&picture, &object.state_at(300.0).unwrap()).unwrap_or_else(|| panic!("{} is not seen", object.pilot));
        assert_eq!((track.code, track.is_friend, track.has_velocity, track.coasting_s), (Some(code), true, true, None), "{}", object.pilot);
        let altitude_ft = object.state_at(300.0).unwrap().altitude_m / 0.3048;
        assert!((track.altitude_ft.unwrap() - altitude_ft).abs() < 200.0, "{}: {track:?}", object.pilot);
    }
    let echo = |pilot: &str| track_near(&picture, &truth(replay.world(), pilot, 300.0)).unwrap_or_else(|| panic!("{pilot} is not seen"));
    assert!((echo("Red 33").altitude_ft.unwrap() - 24_000.0).abs() < 1000.0);
    // three times the error that the table gives to the radar aircraft which measures it
    let altitude_ft = echo("Red 47").altitude_ft.unwrap();
    assert!((altitude_ft - 8500.0).abs() < 3000.0, "{altitude_ft} ft");
    // across the beam of the AWACS: its height comes from the metric radar alone, which is rough and turns slowly. Without one for 15 s, it is
    // not told
    assert!(echo("Red 41").altitude_ft.is_none_or(|altitude_ft| (altitude_ft - 9000.0).abs() < 2000.0), "{:?}", echo("Red 41"));
    for pilot in ["Red 33", "Red 41", "Red 47"] {
        assert_eq!((echo(pilot).code, echo(pilot).is_friend), (None, false));
    }
    // the exercise declares the first echo from the north by the number that the tracker gives it
    let exercise = std::fs::read_to_string(samples().join("senaki.exercise.ron")).unwrap();
    assert!(exercise.contains(&format!("subject: Track({}), order: Declare(identity: Hostile", echo("Red 33").number)), "Red 33 is P{}", echo("Red 33").number);

    let radars: Vec<(&str, &str, bool)> =
        picture.radars.iter().map(|radar| (radar.name.as_str(), radar.kind.as_str(), radar.state == RadarState::Working)).collect();
    let expected = [
        ("Senaki", "approach radar", true),
        ("Kobuleti", "approach radar", true),
        ("EWR Zugdidi", "55G6", true),
        ("EWR Gudauta", "55G6", false),
        ("Magic 1-1", "E-3A", true),
    ];
    assert_eq!(radars, expected);
    assert_eq!(picture.radars[3].state, RadarState::Lost { since_s: 42.0 });
    assert_eq!(picture.radars[3].contacts, 0);
    assert!(picture.radars[0].contacts > 10);
}

#[test]
fn no_track_without_an_aircraft() {
    let mut replay = replay_of(sample());
    for minute in 1..=15 {
        let time_s = minute as f64 * 60.0;
        let picture = replay.picture_at(time_s);
        let objects = replay.world().recording.objects.iter().filter(|object| object.is_aircraft());
        // one that has just landed is still shown where it was
        let places: Vec<_> = objects
            .filter(|object| object.removed_s.is_none_or(|removed_s| time_s < removed_s + 60.0))
            .map(|object| object.state_at(time_s).map_or(object.samples.last().unwrap().position, |state| state.position))
            .collect();
        assert!(picture.tracks.len() <= places.len(), "{} tracks for {} aircraft at {time_s} s", picture.tracks.len(), places.len());
        for track in picture.tracks.iter().filter(|track| track.coasting_s.is_none()) {
            // a 55G6 alone holds what is far, between slow turns and half a mile off
            let is_far = distance_m([0.0, 0.0], track.position) > 60.0 * METRES_PER_NM;
            let most_m = if is_far { 3.5 } else { 1.5 } * METRES_PER_NM;
            assert!(places.iter().any(|&place| distance_m(place, track.position) < most_m), "at {time_s} s: {track:?}");
        }
    }
}

/// COLT21 comes to Kobuleti by the overhead after 520 s, and lands at 755 s: one track, and each leg of the pattern once.
#[test]
fn the_break_of_the_sample_is_followed_leg_by_leg() {
    let runway = Runway { name: "07".into(), true_heading_deg: 69.0, length_ft: 7870.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
    let position = [-8.3, -18.6].map(|nm| nm * METRES_PER_NM);
    let kobuleti = Airfield { name: "Kobuleti".into(), code: "KBL".into(), position, elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Default::default() };
    let mut replay = replay_of(sample());
    let number = track_with_code(&replay.picture_at(300.0), 4256).number;
    let (mut before, mut legs) = (None, Vec::new());
    for second in 520..=750 {
        let picture = replay.picture_at(second as f64);
        let track = track_with_code(&picture, 4256);
        assert_eq!((track.number, track.coasting_s), (number, None), "at {second} s");
        let state = truth(replay.world(), "Colt 2-1", second as f64);
        assert!(distance_m(track.position, state.position) < 900.0, "at {second} s: {track:?}");
        before = pattern::place(&kobuleti, track, Some(BreakSide::Left), before);
        legs.extend(before.map(|place| place.leg));
    }
    legs.dedup();
    assert_eq!(legs, [Leg::Inbound, Leg::Initial, Leg::Break, Leg::Downwind, Leg::Base, Leg::Final]);
}

fn track_with_code(picture: &Picture, code: u16) -> &Track {
    picture.tracks.iter().find(|track| track.code == Some(code)).unwrap()
}

/// Everything about each aircraft that no radar gives is changed, the order of the recording included.
fn disguised(mut world: World) -> World {
    let carriers = ["E-3A", "55G6 EWR"];
    for object in world.recording.objects.iter_mut().filter(|object| !carriers.contains(&object.kind.as_str())) {
        object.id = ObjectId(0x9000 - object.id.0);
        object.pilot = format!("nobody {}", object.id.0);
        object.group = String::new();
        if object.squawks.is_empty() {
            object.side = Some(Side::Neutral);
        }
        // types of the same echo
        for (before, after) in [("F-16C_50", "F-16A"), ("Su-27", "J-11A"), ("MiG-29S", "MiG-29A"), ("Su-24M", "Su-24MR"), ("C-130", "KC130")] {
            if object.kind == before {
                object.kind = after.into();
            }
        }
    }
    world.recording.objects.sort_by_key(|object| object.id);
    world.recording.events.clear();
    world.recording.title.clear();
    world
}

#[test]
fn nothing_leaks_from_the_truth() {
    let (mut replay, mut in_disguise) = (replay_of(sample()), replay_of(disguised(sample())));
    for time_s in (0..=900).step_by(20) {
        assert_eq!(replay.picture_at(time_s as f64), in_disguise.picture_at(time_s as f64), "at {time_s} s");
    }
}

#[test]
fn a_jump_gives_the_picture_that_playing_gives() {
    let mut played = replay_of(sample());
    let mut jumped = replay_of(sample());
    let mut prepared = replay_of(sample());
    while !prepared.prepare(Duration::from_millis(1)) {}
    let moments_s = [42.2, 119.9, 300.0, 301.3, 899.0];
    let pictures: Vec<_> = (0..=9000)
        .map(|tenth| tenth as f64 / 10.0)
        .filter_map(|time_s| {
            let picture = played.picture_at(time_s);
            moments_s.contains(&time_s).then_some((time_s, picture))
        })
        .collect();
    assert_eq!(pictures.len(), moments_s.len());
    for index in [2, 0, 4, 3, 1, 2] {
        let (time_s, picture) = &pictures[index];
        assert_eq!(&jumped.picture_at(*time_s), picture, "at {time_s} s");
        assert_eq!(&prepared.picture_at(*time_s), picture, "at {time_s} s, prepared");
    }
    assert!(played.picture_at(f64::NAN).tracks.is_empty());
}

/// PLAN.md, section 3.
#[test]
fn what_draws_does_not_depend_on_what_knows() {
    for name in ["scope", "picture", "plugin", "wavectrl-plugin"] {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join(name).join("Cargo.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default();
            for secret in ["world", "feed", "radar", "wave"] {
                let is_named = line.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).any(|word| word == secret);
                assert!(!is_named, "{} names {secret}: {line}", manifest.display());
            }
        }
    }
}
