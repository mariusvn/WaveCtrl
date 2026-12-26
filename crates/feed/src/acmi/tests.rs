use std::path::Path;
use std::time::{Duration, Instant};

use world::Clock;

use super::*;

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.acmi");
const NM_M: f64 = 1852.0;

fn read_sample() -> Recording {
    let loaded = crate::read(Path::new(SAMPLE)).unwrap();
    assert!(loaded.damages.is_empty() && loaded.damage_count == 0, "{:?}", loaded.damages);
    loaded.recording
}

fn read_body(body: &str) -> Loaded {
    parse(format!("{HEADER}\nFileVersion=2.2\n{body}").as_bytes()).unwrap()
}

#[test]
fn the_sample_is_read_whole() {
    let recording = read_sample();
    assert_eq!(recording.title, "Senaki, morning traffic");
    assert_eq!((recording.start_unix_s, recording.duration_s), (1_798_105_038, 900.0));
    assert_eq!(recording.objects.len(), 23);
    assert_eq!(recording.objects.iter().filter(|object| object.is_aircraft()).count(), 20);
    assert_eq!(recording.objects.iter().filter(|object| object.is_rotorcraft()).count(), 3);

    let enfield = recording.object(ObjectId(0x101)).unwrap();
    assert_eq!((enfield.kind.as_str(), enfield.pilot.as_str(), enfield.group.as_str()), ("F-16C_50", "Enfield 1-1", "Enfield 1"));
    assert_eq!((enfield.side, enfield.squawks.as_slice()), (Some(Side::Blue), &[(0.0, Some(4201))][..]));
    let state = enfield.state_at(300.0).unwrap();
    assert!((state.position[0] + 15.0 * NM_M).abs() < 0.1 && (state.position[1] - 13.0 * NM_M).abs() < 0.1, "{state:?}");
    assert_eq!(state.heading_deg, 96.0);
    assert!((state.velocity_mps[0].hypot(state.velocity_mps[1]) - 430.0 * NM_M / 3600.0).abs() < 0.2);

    let helicopter = recording.object(ObjectId(0x204)).unwrap();
    assert_eq!((helicopter.kind.as_str(), helicopter.side, helicopter.squawk_at(300.0)), ("Mi-24P", Some(Side::Red), None));
    let bullseye = recording.bullseye(Side::Blue).unwrap();
    assert!((bullseye[0] + 86_379.4).abs() < 0.1 && recording.bullseye(Side::Red).is_none());
    assert!(recording.anchors.len() > 100, "{}", recording.anchors.len());

    let gudauta = recording.object(ObjectId(0x302)).unwrap();
    assert_eq!((gudauta.destroyed_s, gudauta.removed_s), (Some(42.0), Some(42.0)));
    assert!(gudauta.state_at(41.9).is_some() && gudauta.state_at(42.0).is_none());
    let events: Vec<_> = recording.events.iter().map(|event| (event.kind, event.objects.as_slice())).collect();
    assert_eq!(
        events,
        [
            (EventKind::Destroyed, &[ObjectId(0x302)][..]),
            (EventKind::Landed, &[ObjectId(0x104)][..]),
            (EventKind::Landed, &[ObjectId(0x105)][..]),
            (EventKind::Landed, &[ObjectId(0x106)][..]),
        ]
    );
}

#[test]
fn jumping_gives_the_same_states_as_playing() {
    let recording = read_sample();
    let mut playing = Clock::new(recording.duration_s);
    playing.set_speed(16);
    playing.play();
    while playing.advance(Duration::from_micros(16_667)) && playing.time_s() < 300.0 {}
    let mut jumping = Clock::new(recording.duration_s);
    jumping.jump(550.0);
    jumping.jump(playing.time_s());
    for object in &recording.objects {
        assert_eq!(object.state_at(playing.time_s()), object.state_at(jumping.time_s()));
    }
}

#[test]
fn damaged_lines_are_counted_and_skipped() {
    let body = "#1\n1,T=0|0|100|10|20,Name=Kept\nnonsense\nzz,T=0|0|0\n1,T=1|2\n1,T=NaN|0|0\n1,T=0|0|1e400\n\
                1,T=0|0|0|inf|0,Name=Lost\n1,Name\n#later\n1,T=0|0|100|99|99\n#3\n1,T=|||30|";
    let loaded = read_body(body);
    let lines: Vec<usize> = loaded.damages.iter().map(|damage| damage.line).collect();
    assert_eq!((lines, loaded.damage_count), (vec![5, 6, 7, 8, 9, 10, 11, 12], 8));
    let object = &loaded.recording.objects[0];
    assert_eq!(object.kind, "Kept");
    let places: Vec<_> = object.samples.iter().map(|sample| (sample.time_s, sample.position, sample.altitude_m)).collect();
    // the position of the frame without a time is no sample, but "unchanged" afterwards refers to it
    assert_eq!(places, [(0.0, [10.0, 20.0], 100.0), (2.0, [30.0, 99.0], 100.0)]);

    let many = read_body(&"nonsense\n".repeat(1000));
    assert_eq!((many.damages.len(), many.damage_count), (MAX_DAMAGES_KEPT, 1000));
}

#[test]
fn a_file_without_its_header_or_of_another_version_is_an_error() {
    for text in ["", "\u{feff}", "0,Title=x", "FileType=text/plain\nFileVersion=2.2", "FileType=text/acmi/tacview\nFileVersion=1.7"] {
        assert!(parse(text.as_bytes()).is_err(), "{text}");
    }
    assert!(parse(b"\xEF\xBB\xBFFileType=text/acmi/tacview\r\nFileVersion=2.1\r\n#0\r\n").is_ok());
}

#[test]
fn escapes_and_continued_lines_belong_to_the_value() {
    let loaded = read_body(
        "0,Title=One\\, two\\\r\nthree\r\n// comment \\\r\n1,T=0|0|0|1|2,Pilot=A\\,B,Group=C:\\\\,Name=X\r\n0,Event=Message|1|Hi\\, a|b\r\nbad\r\n",
    );
    let object = &loaded.recording.objects[0];
    assert_eq!(loaded.recording.title, "One, two\nthree");
    assert_eq!((object.pilot.as_str(), object.group.as_str(), object.kind.as_str()), ("A,B", "C:\\", "X"));
    let event = &loaded.recording.events[0];
    assert_eq!((event.text.as_str(), event.objects.as_slice()), ("Hi, a|b", &[ObjectId(1)][..]));
    assert_eq!(loaded.damages[0].line, 8);
}

#[test]
fn frames_out_of_order_are_sorted_and_the_last_one_wins() {
    let loaded = read_body("#4\n1,T=0|0|0|40|0\n#2\n1,T=|||20|\n#4\n1,T=|||41|\n#6\n-1\n");
    let object = &loaded.recording.objects[0];
    let places: Vec<_> = object.samples.iter().map(|sample| (sample.time_s, sample.position[0])).collect();
    assert_eq!(places, [(0.0, 20.0), (2.0, 41.0)]);
    assert_eq!((object.removed_s, loaded.recording.duration_s), (Some(4.0), 4.0));
}

/// A program that joins a server counts from the start of the mission, hours before.
#[test]
fn a_recording_begins_at_its_first_frame() {
    let loaded = read_body(
        "0,ReferenceTime=2026-12-24T06:00:00Z\n9,T=0|0|0|7|0\n#21600.5\n1,T=0|0|0|1|0\n0,Event=Destroyed|1|\n#21610.5\n1,T=0|0|0|2|0\n-1",
    );
    let recording = loaded.recording;
    assert_eq!((recording.start_unix_s, recording.duration_s), (parse_unix_s("2026-12-24T12:00:00Z").unwrap(), 10.5));
    let object = recording.object(ObjectId(1)).unwrap();
    assert_eq!((object.samples[0].time_s, object.destroyed_s, object.removed_s, recording.events[0].time_s), (0.5, Some(0.5), Some(10.5), 0.5));
    assert_eq!(recording.object(ObjectId(9)).unwrap().samples[0].time_s, 0.0);
}

#[test]
fn a_frame_lost_in_the_future_is_damage_and_a_real_silence_is_not() {
    let duration_s = |body: &str| {
        let loaded = read_body(body);
        (loaded.recording.duration_s, loaded.damage_count)
    };
    assert_eq!(duration_s("#0\n1,T=0|0|0|1|0\n#9000000\n1,T=0|0|0|2|0\n#4\n1,T=0|0|0|3|0"), (4.0, 1));
    assert_eq!(duration_s("#0\n1,T=0|0|0|1|0\n#90000\n1,T=0|0|0|2|0\n#90002\n1,T=0|0|0|3|0"), (90_002.0, 1));
}

#[test]
fn codes_keep_their_times_and_an_empty_one_is_silence() {
    let loaded = read_body("#0\n1,T=0|0|0|1|0,Squawk=1200\n#5\n1,Squawk=1200\n#8\n1,Squawk=9999\n#9\n1,Squawk=4201\n#20\n1,Squawk=");
    let object = &loaded.recording.objects[0];
    assert_eq!(object.squawks, [(0.0, Some(1200)), (9.0, Some(4201)), (20.0, None)]);
}

#[test]
fn anchors_tie_the_flat_map_to_the_earth() {
    let given = read_body("0,ReferenceLongitude=41\n0,ReferenceLatitude=42\n1,T=0.5|0.25|0|1000|2000\n1,T=0.501|||1080|\n2,T=1|1|0|40000|80000");
    assert_eq!(given.recording.anchors, [([41.5, 42.25], [1000.0, 2000.0]), ([42.0, 43.0], [40_000.0, 80_000.0])]);
    // without flat coordinates, those of our own plane
    let projected = read_body("0,ReferenceLongitude=41\n0,ReferenceLatitude=42\n1,T=0|0|0\n2,T=0.01|0|0\n3,T=0.1|0|0");
    assert_eq!(projected.recording.anchors.len(), 2);
    assert!((projected.recording.anchors[1].1[0] - 8285.0).abs() < 2.0, "{:?}", projected.recording.anchors);
}

#[test]
fn an_identifier_used_again_is_another_object() {
    let loaded = read_body(
        "#0\n1,T=0|0|0|1|0,Name=First\n#5\n-1\n#9\n1,T=0|0|0|2|0,Name=Second\n0,Event=Landed|1|\nffffffffffffffff,T=0|0|0|3|0",
    );
    let recording = loaded.recording;
    let names: Vec<_> = recording.objects.iter().map(|object| (object.id.0, object.kind.as_str())).collect();
    assert_eq!(names, [(1, "First"), (u64::MAX - 1, "Second"), (u64::MAX, "")]);
    assert_eq!(recording.events[0].objects, [ObjectId(u64::MAX - 1)]);
    assert!(recording.object(ObjectId(1)).unwrap().state_at(9.0).is_none());
}

#[test]
fn roll_and_pitch_are_kept_and_an_empty_one_is_unchanged() {
    let loaded = read_body(
        "0,QNH=1009.5\n#0\n1,T=0|0|500||-1.5|90|0|0|91\n#1\n1,T=|||||||200|\n#2\n1,T=|||-62.7||\n#3\n1,T=0.01|||600|0\n#4\n1,T=|||oops|3|\n2,T=1|1|1|5|5\n#5\n2,T=1|1|2",
    );
    assert_eq!((loaded.damage_count, loaded.recording.pressure_hpa), (0, Some(1009.5)));
    let attitudes = |index: usize| -> Vec<_> { loaded.recording.objects[index].samples.iter().map(|sample| sample.attitude.roll_deg().zip(sample.attitude.pitch_deg())).collect() };
    assert_eq!(attitudes(0), [(0.0, -1.5), (0.0, -1.5), (-62.7, -1.5), (-62.7, -1.5), (-62.7, 3.0)].map(Some));
    assert_eq!(attitudes(1), [None, None]);
}

#[test]
fn positions_without_flat_coordinates_are_projected_and_headings_follow_the_movement() {
    let loaded = read_body(
        "0,ReferenceLongitude=41\n0,ReferenceLatitude=42\n#0\n1,T=0|0|500\n#10\n1,T=0.01||\n#20\n1,T=|0.01|\n#30\n1,T=||900",
    );
    let samples = &loaded.recording.objects[0].samples;
    assert!((samples[1].position[0] - 828.5).abs() < 0.2 && samples[1].position[1].abs() < 0.2, "{samples:?}");
    assert!((samples[2].position[1] - 1110.7).abs() < 0.5, "{samples:?}");
    assert!((samples[0].heading_deg - 90.0).abs() < 0.1 && samples[3].heading_deg == samples[2].heading_deg);
    assert!(samples[2].heading_deg < 0.1 || samples[2].heading_deg > 359.9);
    assert_eq!(samples[3].altitude_m, 900.0);
}

#[test]
fn a_source_that_mixes_both_kinds_of_positions_stays_on_one_map() {
    let loaded = read_body("0,ReferenceLongitude=41\n0,ReferenceLatitude=42\n1,T=0.5|0.5|0|1000|2000\n2,T=0.5|0.5|0");
    let [flat, geographic] = &loaded.recording.objects[..] else { panic!("two objects") };
    assert_eq!(flat.samples[0].position, [1000.0, 2000.0]);
    let apart_m = [0, 1].map(|axis| geographic.samples[0].position[axis] - 1000.0 * (axis + 1) as f64);
    assert!(apart_m[0].hypot(apart_m[1]) < 1e-6);
}

#[test]
fn sides_and_codes_are_read_only_when_they_make_sense() {
    let body = "1,T=0|0|0,Color=Blue,Coalition=Enemies\n2,T=0|0|0,Coalition=Enemies\n3,T=0|0|0,Color=Grey,Coalition=Neutrals\n\
                4,T=0|0|0,Color=Violet\n1,Squawk=7700\n2,Squawk=1280\n3,Squawk=12345\n4,Squawk=-123";
    let loaded = read_body(body);
    assert_eq!(loaded.damage_count, 0);
    let known: Vec<_> = loaded.recording.objects.iter().map(|object| (object.side, object.squawk_at(0.0))).collect();
    assert_eq!(known, [(Some(Side::Blue), Some(7700)), (Some(Side::Red), None), (Some(Side::Neutral), None), (None, None)]);
}

#[test]
fn dates_become_seconds_since_1970() {
    assert_eq!(parse_unix_s("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_unix_s("2000-02-29T12:00:00.5Z"), Some(951_825_600));
    assert_eq!(parse_unix_s("1944-06-06T00:00:00Z"), Some(-806_976_000));
    for text in ["", "yesterday", "2026-13-01T00:00:00Z", "2026-01-01T25:00:00Z", "2026-01T00:00:00Z"] {
        assert_eq!(parse_unix_s(text), None, "{text}");
    }
}

/// Reproducible garbage (xorshift).
struct Garbage(u64);

impl Garbage {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }
}

#[test]
fn garbage_never_panics_and_what_is_kept_makes_sense() {
    const PIECES: [&str; 30] = [
        "\n", "\n", "\n#", "\n1,T=", "\n2,T=", "\n-1", "\n-2", "\n0,Event=Destroyed|1|", "\n0,ReferenceLongitude=", "|", "|", "|", "|", "|",
        ",", "=", "\\", "\r\n", "1", "7.5", "-90", "1e8", "1e-320", "1e999", "NaN", "inf", "ffffffffffffffff", "Name=é", "Type=Air++", "//",
    ];
    let sample = std::fs::read(SAMPLE).unwrap();
    let mut garbage = Garbage(0x5EED);
    for round in 0..600 {
        let mut bytes = format!("{HEADER}\n").into_bytes();
        match round % 3 {
            0 => bytes.extend((0..2000).map(|_| garbage.below(256) as u8)),
            1 => (0..400).for_each(|_| bytes.extend(PIECES[garbage.below(PIECES.len())].as_bytes())),
            _ => {
                bytes = sample[..8000].to_vec();
                for _ in 0..60 {
                    let index = 40 + garbage.below(bytes.len() - 40);
                    bytes[index] = garbage.below(256) as u8;
                }
            }
        }
        let recording = parse(&bytes).map(|loaded| loaded.recording).unwrap_or_default();
        assert!(recording.duration_s.is_finite());
        assert!(recording.objects.is_sorted_by(|a, b| a.id < b.id));
        for object in &recording.objects {
            assert!(object.samples.is_sorted_by(|a, b| a.time_s < b.time_s));
            for sample in &object.samples {
                if let Some(state) = object.state_at(sample.time_s) {
                    let numbers = [state.position[0], state.position[1], state.velocity_mps[0], state.climb_mps, state.heading_deg];
                    assert!(numbers.iter().all(|number| number.is_finite()), "{state:?}");
                }
            }
        }
    }
    let _ = crate::parse(&sample[1..]);
}

/// The target of PLAN.md, 2. By hand, in release: `cargo test --release -p feed -- --ignored --nocapture`.
#[test]
#[ignore = "a measure of speed, for a release build"]
fn a_hundred_megabytes_open_in_under_two_seconds() {
    let mut text = format!("{HEADER}\nFileVersion=2.2\n");
    for frame in 0..14_000 {
        text += &format!("#{}\n", f64::from(frame) * 0.25);
        for id in 1..=100 {
            let moved = f64::from(frame * id);
            text += &format!("{id:x},T={:.7}|0.5190934|5486.4|1.5|-0.2|96.0|{moved:.1}|31012.9|96.0\n", moved * 1e-7);
        }
    }
    let started = Instant::now();
    let loaded = parse(text.as_bytes()).unwrap();
    let elapsed = started.elapsed();
    println!("{} MB in {elapsed:?}", text.len() / 1_000_000);
    assert_eq!((loaded.recording.objects.len(), loaded.damage_count), (100, 0));
    assert!(elapsed < Duration::from_secs(2));
}
