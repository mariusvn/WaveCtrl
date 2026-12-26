//! What a secondary radar gets of the aircraft that it asks.

mod support;

use std::time::Instant;
use support::approach;
use wave::Radar;
use wave::answer::{Answer, Asked, Reading, Reflection, answers, margins, transponder_delay_us};

const METRES_PER_NM: f64 = 1852.0;

fn asked(range_nm: f64) -> Asked {
    Asked {
        key: 1,
        slant_range_m: range_nm * METRES_PER_NM,
        bearing_deg: 0.0,
        elevation_deg: 2.0,
        heading_deg: 90.0,
        pitch_deg: 0.0,
        roll_deg: 0.0,
        path_db: 0.0,
        code: Some(0o4201),
        altitude_ft: Some(12_000.0),
        is_friend: true,
        has_top_antenna: false,
        delay_us: 0.0,
    }
}

fn all(radar: &Radar, aircraft: &[Asked]) -> Vec<Answer> {
    let mut found = Vec::new();
    answers(radar, None, aircraft, &mut found);
    found
}

/// Share of 4000 turns in which it holds.
fn share_of(aircraft: impl Fn(u64) -> Vec<Asked>, holds: impl Fn(&[Answer]) -> bool) -> f64 {
    let turns = 4000;
    (0..turns).filter(|&turn| holds(&all(&approach(), &aircraft(turn)))).count() as f64 / turns as f64
}

#[test]
fn both_ways_close_as_added_by_hand_and_lose_six_decibels_when_the_distance_doubles() {
    let of = |range_nm: f64| margins(&approach(), None, &asked(range_nm));
    let (near, far) = (of(60.0), of(120.0));
    assert!((near.up_db - far.up_db - 6.02).abs() < 0.01 && (near.down_db - far.down_db - 6.02).abs() < 0.01);
    // 2 kW, 27 dBi less 3 dB and 2.8 dB of elevation, 139.65 dB of empty space, -71 dBm; then 250 W, 140.15 dB, -85 dBm
    assert!((far.up_db - (63.0 + 24.0 - 2.8 - 139.65 + 71.0)).abs() < 0.1 && (far.down_db - (54.0 + 24.0 - 2.8 - 140.15 + 85.0)).abs() < 0.1, "{far:?}");
    assert!(of(250.0).up_db > 0.0, "the horizon ends it, not the power");
}

#[test]
fn an_aircraft_alone_is_heard_and_read_as_a_good_station_does() {
    let alone = |turn| vec![Asked { key: turn, ..asked(80.0) }];
    assert!(share_of(alone, |found| found[0].is_heard && found[0].is_friend) > 0.99);
    assert!(share_of(alone, |found| found[0].code == Reading::Valid(0o4201) && matches!(found[0].altitude, Reading::Valid(_))) > 0.99);
}

#[test]
fn only_what_has_something_to_say_answers_and_only_to_who_can_ask() {
    let (radar, friend) = (approach(), asked(40.0));
    let of = |radar: &Radar, aircraft: Asked| all(radar, &[aircraft])[0];
    let without_code = of(&radar, Asked { code: None, ..friend });
    assert!(without_code.is_heard && without_code.is_friend && without_code.code == Reading::Missing && without_code.altitude == Reading::Missing);
    assert!(!of(&radar, Asked { code: None, is_friend: false, ..friend }).is_heard);
    assert!(!of(&radar, Asked { is_friend: false, ..friend }).is_friend);
    assert!(!of(&radar, asked(121.0)).is_heard && !of(&Radar { transponder: None, ..radar.clone() }, friend).is_heard);
    assert!(!of(&radar, Asked { path_db: -45.0, ..friend }).is_heard, "behind a mountain");
}

#[test]
fn a_bank_hides_the_belly_from_a_far_radar_and_not_from_a_near_one() {
    // the radar is on its right: with the right wing down it shows its back
    let banked = |range_nm: f64, roll_deg: f64, heading_deg: f64| margins(&approach(), None, &Asked { roll_deg, heading_deg, ..asked(range_nm) });
    assert!(banked(120.0, 45.0, 90.0).chance < 0.01 && banked(20.0, 45.0, 90.0).chance > 0.9);
    assert_eq!(banked(120.0, -45.0, 90.0).body_db, 0.0);
    assert_eq!(banked(120.0, 45.0, 270.0).body_db, 0.0, "from the other side it shows its belly");
    let nose_on = |pitch_deg: f64| margins(&approach(), None, &Asked { pitch_deg, heading_deg: 180.0, ..asked(60.0) }).body_db;
    assert!(nose_on(-30.0) < -10.0 && nose_on(30.0) == 0.0, "in a dive towards the radar it shows its back");
    let both = Asked { roll_deg: 45.0, has_top_antenna: true, ..asked(120.0) };
    assert_eq!(margins(&approach(), None, &both).body_db, 0.0);
}

#[test]
fn the_first_hole_of_the_lobes_is_where_the_two_waves_are_opposed() {
    let sea = Reflection { height_m: 25.0, roughness_m: 0.3, part: 0.9 };
    let lobes_db = |elevation_deg: f64| margins(&approach(), Some(sea), &Asked { elevation_deg, ..asked(120.0) }).lobes_db;
    let steps = || (20..60).map(|step| f64::from(step) * 0.01);
    let hole_deg = steps().min_by(|a, b| lobes_db(*a).total_cmp(&lobes_db(*b))).unwrap();
    // half a wave over the height
    assert!((hole_deg - (299.792_458 / 1030.0 / 50.0f64).to_degrees()).abs() < 0.011, "{hole_deg}");
    assert!(lobes_db(hole_deg) < -8.0 && lobes_db(hole_deg / 2.0) > 4.0);
    assert_eq!(margins(&approach(), None, &asked(120.0)).lobes_db, 0.0);
}

#[test]
fn close_pairs_are_read_as_often_as_a_known_station_says() {
    // RSM 970 S: detected and valid, by difference of range and of bearing
    for (name, range_nm, bearing_deg, detected, valid) in [
        ("apart in bearing", (0.0, 2.0), (0.6, 2.3), 0.98, 0.98),
        ("in one direction", (0.05, 2.0), (0.0, 0.6), 0.98, 0.90),
        ("one on the other", (0.0, 0.05), (0.0, 0.6), 0.60, 0.30),
    ] {
        let pair = |turn: u64| {
            let part = |salt: u64| transponder_delay_us(turn.wrapping_mul(97).wrapping_add(salt)) + 0.5;
            let between = |(from, to): (f64, f64), part: f64| from + (to - from) * part;
            let first = Asked { key: 2 * turn, code: Some((part(1) * 4096.0) as u16), ..asked(50.0) };
            let away = Asked { key: 2 * turn + 1, code: Some((part(2) * 4096.0) as u16), bearing_deg: between(bearing_deg, part(3)), ..asked(50.0 + between(range_nm, part(4))) };
            vec![first, away]
        };
        let is_heard = share_of(pair, |found| found[1].is_heard);
        let is_valid = share_of(pair, |found| matches!(found[1].code, Reading::Valid(_))) / is_heard;
        println!("{name}: detected {is_heard:.3}, valid {is_valid:.3}");
        assert!(is_heard > detected && is_valid > valid, "{name}: {is_heard} {is_valid}");
    }
}

#[test]
fn without_monopulse_mixed_answers_are_never_trusted() {
    let mut radar = approach();
    radar.transponder.as_mut().unwrap().is_monopulse = false;
    // four places apart: the other's pulses fall among ours
    let behind = Asked { key: 9, code: Some(0o7777), slant_range_m: 50.0 * METRES_PER_NM + 4.0 * 1.45 * 149.896, ..asked(50.0) };
    let found = all(&radar, &[asked(50.0), behind]);
    assert!(found.iter().all(|answer| answer.is_heard) && matches!(found[0].code, Reading::Doubtful(code) if code != 0o4201), "{found:?}");
    // between two places nothing is lost
    let between = Asked { slant_range_m: 50.0 * METRES_PER_NM + 4.5 * 1.45 * 149.896, ..behind };
    assert!(all(&radar, &[asked(50.0), between]).iter().all(|answer| matches!(answer.code, Reading::Valid(_))));
}

#[test]
fn the_order_of_the_aircraft_changes_nothing() {
    let aircraft: Vec<Asked> = (0..6)
        .map(|index| Asked { key: 100 + index, bearing_deg: index as f64 * 0.1, code: Some(0o1000 + index as u16 * 3), ..asked(40.0 + index as f64 * 0.21) })
        .collect();
    let mut turned = aircraft.clone();
    turned.reverse();
    let mut back = all(&approach(), &turned);
    back.reverse();
    assert_eq!(all(&approach(), &aircraft), back);
}

#[test]
fn the_delay_of_a_transponder_moves_it_by_75_m_at_most_and_always_alike() {
    assert!((0..1000).all(|key| transponder_delay_us(key).abs() < 0.5));
    let late = |delay_us: f64| all(&approach(), &[Asked { delay_us, ..asked(50.0) }])[0].range_error_m;
    assert!((late(0.5) - late(0.0) - 74.95).abs() < 0.01);
}

#[test]
#[ignore = "a measure, to run in release"]
fn speed_of_an_answer() {
    for count in [1usize, 2, 4, 12] {
        let aircraft: Vec<Asked> =
            (0..count).map(|index| Asked { key: index as u64, bearing_deg: index as f64 * 0.1, code: Some(0o1234 + index as u16), ..asked(40.0 + index as f64 * 0.3) }).collect();
        let (radar, mut found, rounds) = (approach(), Vec::new(), 100_000 / count);
        let sea = Some(Reflection { height_m: 25.0, roughness_m: 0.3, part: 0.9 });
        let start = Instant::now();
        for _ in 0..rounds {
            answers(&radar, sea, std::hint::black_box(&aircraft), &mut found);
        }
        println!("{count} together: {:.0} ns each", start.elapsed().as_secs_f64() * 1e9 / (rounds * count) as f64);
    }
}
