//! The tracker against what a real radar gives it: false plots, missed turns, answers hidden or mixed, aircraft that cross.

use picture::Track;
use picture::geometry::{MPS_PER_KNOT, bearing_deg, distance_m, offset};
use radar::{Answer, Detector, Findings, Look, OurModel, Plot, Reason, Replay, Reply, Sweep};
use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::sync::Arc;
use world::{Flat, Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

/// What becomes of the answer of an aircraft; none when it is heard as it is.
type Fate = fn(&Look) -> Option<Reply>;

/// A radar of a few rules: it is the tracker that is tried here, and what it is given must be known.
struct Plain;

impl Detector for Plain {
    fn examine(&self, look: &Look) -> Answer {
        let Look { model, antenna, state, .. } = *look;
        let distance_m = distance_m(antenna.position, state.position);
        let elevation_deg = (state.altitude_m - antenna.altitude_m).atan2(distance_m).to_degrees();
        let is_in_beam = elevation_deg > model.lowest_elevation_deg && elevation_deg < model.highest_elevation_deg;
        let away_mps = (0..2).map(|axis| state.velocity_mps[axis] * (state.position[axis] - antenna.position[axis]) / distance_m).sum::<f64>();
        let needed_kt = 40.0;
        let radial_kt = away_mps.abs() / MPS_PER_KNOT;
        let echo = if !is_in_beam || distance_m > model.echo_range_m() {
            Err(Reason::AboveBeam)
        } else if radial_kt < needed_kt {
            Err(Reason::TooSlow { radial_kt, needed_kt, is_hovering: false, is_crossing: true })
        } else {
            Ok(())
        };
        let has_transponder = look.squawk().is_some() || look.is_friend_in_mode_4();
        Answer { echo, has_answered: has_transponder && is_in_beam && model.transponder_range_m().is_some_and(|range_m| distance_m < range_m) }
    }
}

/// The same, and everything that goes wrong around it.
#[derive(Clone)]
struct Harsh {
    /// Of an aircraft that the rules let through to be seen, at each turn.
    chance: f64,
    false_per_turn: u64,
    /// Where they come from: middle and radius.
    ridges: Vec<(Flat, f64)>,
    fate: Fate,
}

impl Default for Harsh {
    fn default() -> Harsh {
        Harsh { chance: 1.0, false_per_turn: 0, ridges: Vec::new(), fate: |_| None }
    }
}

fn mix(words: &[u64]) -> u64 {
    words.iter().fold(0x1234_5678_9abc_def0, |state: u64, word| {
        let mut state = (state ^ word).wrapping_add(0x9E37_79B9_7F4A_7C15);
        state = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        state = (state ^ (state >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        state ^ (state >> 31)
    })
}

/// In 0..1.
fn chance_of(words: &[u64]) -> f64 {
    (mix(words) >> 11) as f64 / (1u64 << 53) as f64
}

/// Five ridges, 20 to 60 km from the middle.
fn ridges() -> Vec<(Flat, f64)> {
    (0..5).map(|index| (offset([0.0, 0.0], index as f64 * 72.0 + 20.0, 20_000.0 + index as f64 * 10_000.0), 6000.0)).collect()
}

impl Detector for Harsh {
    fn examine(&self, look: &Look) -> Answer {
        Plain.examine(look)
    }

    fn observe(&self, looks: &[Look], findings: &mut Findings) {
        Plain.observe(looks, findings);
        let Some(first) = looks.first() else { return };
        findings.plots.retain(|_| chance_of(&[first.radar as u64, first.turn, first.entropy, 1]) < self.chance);
        for plot in &mut findings.plots {
            plot.chance = self.chance as f32;
            // the plot of an aircraft alone, or the one that says its code
            let look = looks.iter().find(|look| plot.code().is_none() || look.squawk() == plot.code()).unwrap_or(first);
            if let Some(reply) = (self.fate)(look) && plot.reply != Reply::NotExpected {
                (plot.reply, plot.height) = (reply, plot.height.filter(|height| !height.is_mode_c));
            }
        }
        findings.plots.retain(|plot| plot.has_echo || !matches!(plot.reply, Reply::Silence | Reply::NotExpected));
    }

    fn false_plots(&self, sweep: &Sweep, plots: &mut Vec<Plot>) {
        for index in 0..self.false_per_turn {
            let draw = |what: u64| chance_of(&[sweep.radar as u64, sweep.turn, index, 10 + what]);
            let (middle, radius_m) = self.ridges[(index as usize) % self.ridges.len()];
            let place = offset(middle, draw(0) * 360.0, radius_m * draw(1).sqrt());
            let bearing_deg = bearing_deg(sweep.antenna.position, place);
            let ahead_deg = (bearing_deg - sweep.from_deg).rem_euclid(360.0);
            if ahead_deg >= sweep.to_deg - sweep.from_deg {
                continue;
            }
            let distance_m = distance_m(sweep.antenna.position, place);
            let (east, north) = bearing_deg.to_radians().sin_cos();
            plots.push(Plot {
                time_s: sweep.from_s + (sweep.to_s - sweep.from_s) * ahead_deg / (sweep.to_deg - sweep.from_deg),
                radar: sweep.radar,
                antenna: sweep.antenna,
                slant_range_m: distance_m,
                outwards: [east, north],
                error_along_m: sweep.model.error_range_m,
                error_across_m: sweep.model.error_bearing_deg.to_radians() * distance_m,
                height: None,
                away: None,
                reply: if sweep.model.transponder_range_nm.is_some() { Reply::Silence } else { Reply::NotExpected },
                has_echo: true,
                chance: 0.5,
                false_per_m2: 0.0,
            });
        }
    }

    fn false_plots_per_m2(&self, radar: &Sweep, slant_range_m: f64, outwards: Flat) -> f64 {
        let place = [0, 1].map(|axis| radar.antenna.position[axis] + outwards[axis] * slant_range_m);
        let of_one = |radius_m: f64| self.false_per_turn as f64 / self.ridges.len() as f64 / (PI * radius_m * radius_m);
        self.ridges.iter().filter(|(middle, radius_m)| distance_m(*middle, place) < radius_m + 500.0).map(|(_, radius_m)| of_one(*radius_m)).sum()
    }
}

fn station(kind: &str, position: Flat) -> Station {
    Station { name: format!("{kind} {}", position[0]), kind: kind.into(), mount: Mount::Fixed { position, mast_m: 25.0 }, side: Side::Blue }
}

/// The same radars, whose beams were elsewhere at second 0: that is drawn from where they stand, to the metre. A test looks at several, for
/// none to pass by a lucky one.
fn at_another_start(stations: &[Station], start: usize) -> Vec<Station> {
    let moved = |station: &Station| {
        let Mount::Fixed { position: [east_m, north_m], mast_m } = station.mount else { return station.clone() };
        Station { mount: Mount::Fixed { position: [east_m + start as f64, north_m], mast_m }, ..station.clone() }
    };
    stations.iter().map(moved).collect()
}

fn aircraft(id: u64, squawk: Option<u16>, duration_s: f64, altitude_m: f64, position_at: impl Fn(f64) -> Flat) -> Object {
    let sample = |second: u32| {
        let time_s = second as f64;
        let heading_deg = bearing_deg(position_at(time_s - 0.5), position_at(time_s + 0.5));
        Sample::new(time_s, position_at(time_s), altitude_m, heading_deg)
    };
    Object {
        id: ObjectId(id),
        kind: "Su-24M".into(),
        side: Some(Side::Red),
        tags: vec!["Air".into(), "FixedWing".into()],
        squawks: vec![(0.0, squawk)],
        samples: (0..=duration_s as u32).map(sample).collect(),
        ..Object::default()
    }
}

fn replay(stations: Vec<Station>, objects: Vec<Object>, duration_s: f64, detector: impl Detector + 'static) -> Replay {
    let recording = Recording { duration_s, objects, ..Recording::default() };
    Replay::with_detector(Arc::new(World { recording, terrain: Terrain::flat(), stations, airports: Vec::new() }), Side::Blue, Box::new(detector))
}

/// Turns of the approach radar and of the early warning radar, in seconds.
const APPROACH_TURN_S: f64 = 4.8;
const EWR_TURN_S: f64 = 10.0;

#[test]
fn nothing_is_made_of_false_plots() {
    let detector = || Harsh { false_per_turn: 20, ridges: ridges(), ..Harsh::default() };
    let alone = |kind: &str| vec![station(kind, [0.0, 0.0])];
    let together = vec![station("Approach", [0.0, 0.0]), station("55G6 EWR", [15_000.0, 0.0]), station("Approach", [30_000.0, 0.0])];
    let mut false_tracks = BTreeSet::new();
    for (index, stations) in [alone("Approach"), alone("55G6 EWR"), together].into_iter().enumerate() {
        let mut replay = replay(stations, Vec::new(), 3600.0, detector());
        for step in 0..900 {
            false_tracks.extend(replay.picture_at(step as f64 * 4.0).tracks.iter().map(|track| (index, track.number)));
        }
    }
    // in three hours
    assert!(false_tracks.len() <= 1, "{false_tracks:?}");
}

#[test]
fn a_flight_is_followed_through_misses_and_false_plots() {
    const DURATION_S: u32 = 300;
    let mut lost_flights = 0;
    let (mut flight_count, mut followed_s) = (0, 0);
    for (run, chance) in (0..24).map(|run| (run, [0.6, 0.7, 0.8, 0.95][run % 4])) {
        // over the ridges of the approach radar, on any course
        let speed_mps = 150.0 + run as f64 * 5.0;
        let path = move |time_s: f64| offset(ridges()[run % 3].0, run as f64 * 77.0, (time_s - 150.0) * speed_mps);
        let detector = Harsh { chance, false_per_turn: 20, ridges: ridges(), ..Harsh::default() };
        let flights = vec![aircraft(1, None, DURATION_S as f64, 5000.0, path)];
        let mut replay = replay(at_another_start(&[station("Approach", [0.0, 0.0])], run), flights, DURATION_S as f64, detector);
        let mut numbers = BTreeSet::new();
        for second in 0..DURATION_S {
            let picture = replay.picture_at(second as f64);
            let gap_m = |track: &Track| distance_m(track.position, path(second as f64));
            if let Some(track) = picture.tracks.iter().min_by(|a, b| gap_m(a).total_cmp(&gap_m(b))).filter(|track| gap_m(track) < 3000.0) {
                numbers.insert(track.number);
                followed_s += 1;
            }
        }
        flight_count += 1;
        lost_flights += u32::from(numbers.len() != 1);
    }
    // those that cross the beam where false plots are thickest
    assert!(lost_flights <= 3, "{lost_flights} of {flight_count} changed number");
    let followed = followed_s as f64 / (flight_count * DURATION_S) as f64;
    assert!(followed > 0.92, "{followed}");
}

#[test]
fn an_answer_is_shown_at_once_and_an_echo_at_its_second_turn() {
    let path = |time_s: f64| [20_000.0 + 200.0 * time_s, 20_000.0];
    let first_shown_s = |kind: &str, squawk: Option<u16>| {
        let mut replay = replay(vec![station(kind, [0.0, 0.0])], vec![aircraft(1, squawk, 60.0, 5000.0, path)], 60.0, Harsh::default());
        (0..600).map(|tenth| tenth as f64 / 10.0).find(|&time_s| !replay.picture_at(time_s).tracks.is_empty()).unwrap()
    };
    // what a beam found is known a moment after it went by
    assert!(first_shown_s("Approach", Some(4201)) < APPROACH_TURN_S + 1.0);
    let (approach_s, ewr_s) = (first_shown_s("Approach", None), first_shown_s("55G6 EWR", None));
    assert!((APPROACH_TURN_S..2.0 * APPROACH_TURN_S + 1.0).contains(&approach_s), "{approach_s}");
    assert!((EWR_TURN_S..2.0 * EWR_TURN_S + 1.0).contains(&ewr_s), "{ewr_s}");
}

/// Level at 170 m/s, then half a turn from `break_s`.
fn overhead_break(load_g: f64, break_s: f64) -> impl Fn(f64) -> Flat {
    const SPEED_MPS: f64 = 170.0;
    let rate = 9.81 * (load_g * load_g - 1.0).sqrt() / SPEED_MPS;
    let radius_m = SPEED_MPS / rate;
    move |time_s: f64| {
        let angle = ((time_s - break_s) * rate).clamp(0.0, PI);
        let (before_m, after_m) = (SPEED_MPS * time_s.min(break_s), SPEED_MPS * (time_s - break_s - PI / rate).max(0.0));
        [-20_000.0 + before_m + radius_m * angle.sin() - after_m, 25_000.0 + radius_m * (1.0 - angle.cos())]
    }
}

/// The antenna is under the belly, and the belly away.
fn silent_in_turns(look: &Look) -> Option<Reply> {
    let [before, after] = [-1.0, 1.0].map(|seconds| look.aircraft.state_at(look.time_s + seconds));
    let turned_deg = before.zip(after).map_or(0.0, |(before, after)| (after.heading_deg - before.heading_deg + 540.0).rem_euclid(360.0) - 180.0);
    (turned_deg.abs() > 4.0).then_some(Reply::Silence)
}

#[test]
fn a_flight_that_hides_its_antenna_in_a_break_keeps_its_track_and_its_name() {
    let radars = [station("Approach", [0.0, 0.0]), station("Approach", [30_000.0, 10_000.0])];
    for (load_g, radar_count, sixth) in [2.0, 3.5].into_iter().flat_map(|load_g| (0..12).map(move |index| (load_g, 1 + index % 2, index / 2))) {
        // the beams come at any moment of the turn
        let path = overhead_break(load_g, 100.0 + sixth as f64 * 0.8);
        // with a code, or as DCS gives them, without
        for squawk in [Some(4256), None] {
            let mut flight = aircraft(1, squawk, 240.0, 500.0, &path);
            if squawk.is_none() {
                (flight.side, flight.squawks) = (Some(Side::Blue), Vec::new());
            }
            let radars = at_another_start(&radars[..radar_count], sixth);
            let mut replay = replay(radars, vec![flight], 240.0, Harsh { fate: silent_in_turns, ..Harsh::default() });
            for second in 10..240 {
                let picture = replay.picture_at(second as f64);
                let shown: Vec<_> = picture.tracks.iter().map(|track| (track.number, track.code)).collect();
                assert_eq!(shown, [(4001, squawk)], "{load_g} g, {radar_count} radars, {sixth}/6 of a turn later, at {second} s");
                // it goes straight on while nothing is seen of it, and without a height its distance is not well known either
                let gap_m = distance_m(picture.tracks[0].position, path(second as f64));
                assert!(gap_m < if squawk.is_some() { 1500.0 } else { 2700.0 }, "{load_g} g, {radar_count} radars, {squawk:?}, at {second} s: {gap_m:.0} m");
            }
        }
    }
}

/// The physics itself: its echo fades and blinks, and its antenna hides when it banks.
#[test]
fn a_break_before_two_real_radars_is_one_track() {
    let radars = [station("Approach", [0.0, 0.0]), station("Approach", [30_000.0, 10_000.0])];
    for (index, squawk) in [Some(4256), None, Some(4256), None].into_iter().enumerate() {
        let path = overhead_break(3.5, 100.0 + index as f64 * 1.2);
        let mut replay = replay(at_another_start(&radars, index), vec![aircraft(1, squawk, 240.0, 500.0, &path)], 240.0, OurModel);
        for second in 40..240 {
            let picture = replay.picture_at(second as f64);
            let shown: Vec<_> = picture.tracks.iter().map(|track| (track.number, track.code)).collect();
            assert_eq!(shown, [(4001, squawk)], "break {index}, at {second} s");
            assert!(distance_m(picture.tracks[0].position, path(second as f64)) < 2500.0, "break {index}, at {second} s");
        }
    }
}

/// Rule 1. A flight and a silent aircraft cross at every angle and distance, near enough to be mixed for some turns.
#[test]
fn a_silent_aircraft_that_crosses_a_flight_does_not_leave_with_its_name() {
    let often_silent: Fate = |look| (chance_of(&[look.radar as u64, look.turn, look.entropy, 7]) < 0.3).then_some(Reply::Silence);
    let often_mixed: Fate = |look| (look.squawk().is_some() && chance_of(&[look.radar as u64, look.turn, look.entropy, 7]) < 0.5).then_some(Reply::Doubtful);
    let radars = [station("Approach", [0.0, 0.0]), station("55G6 EWR", [40_000.0, -20_000.0])];
    for (what, fate, most_wrong) in [("answers", (|_| None) as Fate, 0), ("often silent", often_silent, 1), ("often mixed", often_mixed, 1)] {
        let mut wrong = Vec::new();
        for run in 0..60 {
            let (chance, false_per_turn) = [(1.0, 0), (0.8, 0), (0.8, 20)][run % 3];
            let ours = |time_s: f64| [30_000.0 + 180.0 * (time_s - 120.0), 20_000.0];
            let theirs = |time_s: f64| offset([30_000.0, 20_000.0 + (run % 7) as f64 * 100.0], run as f64 * 6.0, 200.0 * (time_s - 120.0));
            let flights = vec![aircraft(1, Some(4201), 240.0, 5000.0, ours), aircraft(2, None, 240.0, 5000.0, theirs)];
            let detector = Harsh { chance, false_per_turn, ridges: ridges(), fate };
            let mut replay = replay(at_another_start(&radars[..1 + run % 2], run), flights, 240.0, detector);
            let is_elsewhere = |track: &Track, time_s: f64| track.code.is_some() && (track.code != Some(4201) || distance_m(track.position, ours(time_s)) > 1500.0);
            if let Some(second) = (15..240).find(|&second| replay.picture_at(second as f64).tracks.iter().any(|track| is_elsewhere(track, second as f64))) {
                wrong.push((run, second));
            }
        }
        assert!(wrong.len() <= most_wrong, "{what}: runs and seconds {wrong:?}");
    }
}

#[test]
fn a_doubtful_code_never_names_anybody() {
    let path = |time_s: f64| [10_000.0 + 200.0 * time_s, 30_000.0];
    let shown = |fate: Fate| {
        let mut flight = aircraft(1, Some(4201), 120.0, 5000.0, path);
        flight.side = Some(Side::Blue);
        let mut replay = replay(vec![station("Approach", [0.0, 0.0])], vec![flight], 120.0, Harsh { fate, ..Harsh::default() });
        (0..120).flat_map(|second| replay.picture_at(second as f64).tracks.clone()).collect::<Vec<Track>>()
    };
    let never_read = shown(|_| Some(Reply::Doubtful));
    assert!(never_read.len() > 100, "its echo is still seen");
    assert!(never_read.iter().all(|track| (track.number, track.code, track.is_friend, track.altitude_ft) == (4001, None, false, None)));
    // read once, the name stays for as long as the echo is followed, and gets old
    let read_once = shown(|look| (look.turn != 3).then_some(Reply::Doubtful));
    let last = read_once.last().unwrap();
    assert_eq!((last.number, last.code, last.is_friend), (4001, Some(4201), false));
    assert!(last.code_age_s > 90.0 && last.coasting_s.is_none());
}

/// Each measures along its ray, and together they could tell the height: it is not theirs to say.
#[test]
fn radars_that_measure_no_height_give_none() {
    let path = |time_s: f64| [-20_000.0 + 200.0 * time_s, 25_000.0];
    let radars = [station("Approach", [40_000.0, -20_000.0]), station("Approach", [0.0, 0.0])];
    assert!(!radar::radar_model("Approach").unwrap().measures_altitude);
    let mean_gap_m = |radars: &[Station]| {
        let mut replay = replay(radars.to_vec(), vec![aircraft(1, None, 240.0, 9000.0, path)], 240.0, Harsh::default());
        let gaps_m: Vec<f64> = (60..240)
            .map(|second| {
                let picture = replay.picture_at(second as f64);
                assert_eq!(picture.tracks.len(), 1, "at {second} s");
                assert_eq!((picture.tracks[0].altitude_ft, picture.tracks[0].climb_fpm), (None, None));
                distance_m(picture.tracks[0].position, path(second as f64))
            })
            .collect();
        gaps_m.iter().sum::<f64>() / gaps_m.len() as f64
    };
    let (alone_m, together_m) = (mean_gap_m(&radars[1..]), mean_gap_m(&radars));
    assert!(together_m < 500.0 && together_m < alone_m, "{alone_m} m with one radar, {together_m} m with two");
}

#[test]
fn silent_aircraft_in_formation_keep_their_tracks() {
    let radars = [station("Approach", [0.0, 0.0]), station("55G6 EWR", [40_000.0, -20_000.0]), station("Approach", [15_000.0, 34_000.0])];
    let abreast = |rank: usize, time_s: f64| [-15_000.0 + 180.0 * time_s, 28_000.0 + rank as f64 * 1200.0];
    let in_trail = |rank: usize, time_s: f64| [-15_000.0 - rank as f64 * 1500.0 + 200.0 * time_s, 28_000.0];
    let formations: [(&str, usize, &dyn Fn(usize, f64) -> Flat); 2] = [("abreast", 2, &abreast), ("in trail", 4, &in_trail)];
    for (what, count, place) in formations {
        for (radar_count, start) in [2, 3].into_iter().flat_map(|radar_count| (0..5).map(move |start| (radar_count, start))) {
            let flights = (0..count).map(|rank| aircraft(rank as u64 + 1, None, 240.0, 6000.0, |time_s| place(rank, time_s))).collect();
            let mut replay = replay(at_another_start(&radars[..radar_count], start), flights, 240.0, Harsh::default());
            let mut numbers = BTreeSet::new();
            for second in 0..240 {
                let picture = replay.picture_at(second as f64);
                numbers.extend(picture.tracks.iter().map(|track| track.number));
                let is_alone = |rank: usize| !picture.tracks.iter().any(|track| distance_m(track.position, place(rank, second as f64)) < 1100.0);
                assert!(second < 30 || !(0..count).any(is_alone), "{what}, {radar_count} radars, start {start}, at {second} s");
            }
            assert_eq!(numbers.len(), count, "{what}, {radar_count} radars, start {start}");
        }
    }
}

/// Of the picture before an early warning radar of 12 s and one that does not part neighbours, from `from_s` on: the most tracks at once, how
/// many there are on average, and the share of those still followed that are farther from every aircraft than it flies in a turn, and a mile.
fn tracks_of_silent_ones(count: usize, from_s: u32, duration_s: u32, place: &dyn Fn(usize, f64) -> Flat) -> (usize, f64, f64) {
    let radars = vec![station("FPS-117", [0.0, 0.0]), station("p-19 s-125 sr", [8_000.0, -5_000.0])];
    let flights = (0..count).map(|rank| aircraft(rank as u64 + 1, None, duration_s as f64, 7000.0, |time_s| place(rank, time_s))).collect();
    let mut replay = replay(radars, flights, duration_s as f64, OurModel);
    let (mut most, mut shown, mut far) = (0, 0, 0);
    for second in from_s..duration_s {
        let picture = replay.picture_at(second as f64);
        let is_far = |track: &&Track| {
            let is_near = |rank: usize| distance_m(track.position, place(rank, second as f64)) < 1852.0 + 12.0 * 250.0;
            track.coasting_s.is_none() && !(0..count).any(is_near)
        };
        most = most.max(picture.tracks.len());
        shown += picture.tracks.len();
        far += picture.tracks.iter().filter(is_far).count();
    }
    (most, shown as f64 / (duration_s - from_s) as f64, far as f64 / shown.max(1) as f64)
}

#[test]
fn a_radar_follows_more_silent_aircraft_than_it_has_seeds() {
    const NM_M: f64 = 1852.0;
    let from = |rank: u64| offset([0.0, 0.0], rank as f64 * 137.5, (15.0 + (rank % 60) as f64) * NM_M);
    let going = |rank: u64| move |time_s: f64| [from(rank)[0] + 150.0 * time_s, from(rank)[1] + 100.0 * time_s];
    let flights = (0..300).map(|rank| aircraft(rank + 1, None, 110.0, 7000.0, going(rank))).collect();
    let mut replay = replay(vec![station("FPS-117", [0.0, 0.0])], flights, 110.0, OurModel);
    let count = replay.picture_at(100.0).tracks.len();
    assert!((275..=300).contains(&count), "{count} tracks for 300 aircraft");
}

#[test]
fn a_silent_formation_that_turns_back_together_makes_no_ghosts() {
    const SPEED_MPS: f64 = 220.0;
    const TURN_S: f64 = 240.0;
    // half a turn of 5 km of radius, 120 km away, where the four are in one beam: they are fewer echoes than aircraft
    let place = |rank: usize, time_s: f64| {
        let angle = ((time_s - TURN_S) * SPEED_MPS / 5000.0).clamp(0.0, PI);
        let after_m = SPEED_MPS * (time_s - TURN_S - PI * 5000.0 / SPEED_MPS).max(0.0);
        let north_m = 140_000.0 - SPEED_MPS * time_s.min(TURN_S) - 5000.0 * angle.sin() + after_m;
        [20_000.0 + rank as f64 * 1200.0 + 5000.0 * (1.0 - angle.cos()), north_m]
    };
    let (most, mean, far) = tracks_of_silent_ones(4, 60, 480, &place);
    assert!(most <= 4 && far < 0.08, "{most} at most, {mean:.1} on average, {:.1} % far away", 100.0 * far);
}

#[test]
fn a_dogfight_of_silent_aircraft_makes_few_ghosts() {
    const SPEED_MPS: f64 = 250.0;
    // 4 g each, on circles that cross, one way and the other
    let radius_m = SPEED_MPS * SPEED_MPS / (4.0 * 9.81);
    let place = |rank: usize, time_s: f64| {
        let side = if rank % 2 == 0 { 1.0 } else { -1.0 };
        let (sine, cosine) = (side * time_s * SPEED_MPS / radius_m + rank as f64).sin_cos();
        [10_000.0 + rank as f64 * 1500.0 + radius_m * cosine, 100_000.0 + (rank / 2) as f64 * 2000.0 + radius_m * sine]
    };
    let (most, mean, far) = tracks_of_silent_ones(4, 30, 300, &place);
    assert!(mean <= 5.0 && far < 0.15, "{most} at most, {mean:.1} on average, {:.1} % far away", 100.0 * far);
}
