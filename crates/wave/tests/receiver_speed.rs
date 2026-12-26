//! `cargo test --release -p wave --test receiver_speed -- --ignored --nocapture`

mod receiver_common;
use receiver_common::*;
use std::time::Instant;
use wave::Radar;
use wave::receiver::{Ground, Receiver, Return, Video, Workspace};

/// Best of many short runs, in microseconds: other programs may be running.
fn best_us(count: u64, mut one: impl FnMut(u64)) -> f64 {
    const RUN: u64 = 20;
    let mut best = f64::MAX;
    for run in 0..(3 * count).div_ceil(RUN) {
        let indices: Vec<u64> = (0..RUN.min(count)).map(|index| (run * RUN + index) % count).collect();
        let start = Instant::now();
        for &index in &indices {
            one(index);
        }
        best = best.min(start.elapsed().as_secs_f64() * 1e6 / indices.len() as f64);
    }
    best
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn looks_and_video() {
    let (mut all, mut all_on_ground) = (0.0, 0.0);
    for radar in Radar::all() {
        let built_ms = best_us(1, |_| drop(Receiver::new(radar))) / 1e3;
        let receiver = Receiver::new(radar);
        let mut workspace = Workspace::default();
        let strength = receiver.strength(radar.reference.echo_m2, radar.reference.range_nm * 1852.0);
        let echoes: Vec<Return> = (0..200).map(|index| echo(&receiver, index, strength, usual_speed_mps(index))).collect();
        let ground = |_: f64, _: i64, land: &mut [f32], _: &mut [f32]| land.fill(1e3);
        let mut time =
            |ground: Option<Ground>| best_us(200, |index| look(&receiver, index, &echoes[index as usize..][..1], ground, &mut workspace));
        let (clear_us, ground_us) = (time(None), time(Some(&ground)));
        (all, all_on_ground) = (all + clear_us, all_on_ground + ground_us);
        println!("{:14} built in {built_ms:5.1} ms, a look {clear_us:5.1} us, over the ground {ground_us:5.1} us", radar.shown_as);
    }
    let count = Radar::all().len() as f64;
    println!("mean {:.1} and {:.1} us", all / count, all_on_ground / count);

    let receiver = Receiver::new(approach());
    let ground = |_: f64, first: i64, land: &mut [f32], _: &mut [f32]| {
        (first..).zip(land).for_each(|(cell, level)| *level = 1e5 / (cell.max(0) as f32 + 1.0))
    };
    let (mut workspace, mut video) = (Workspace::default(), Video::default());
    let lines = receiver.lines_per_turn();
    let echoes: Vec<Return> = (0..100).map(|index| echo(&receiver, index, 100.0, usual_speed_mps(index))).collect();
    let turn_ms = best_us(1, |_| {
        (0..lines / 32).for_each(|sector| {
            receiver.video(5, 3, sector * 32..(sector + 1) * 32, 960, &echoes, Some(&ground), &mut workspace, &mut video)
        })
    }) / 1e3;
    println!("raw video of a whole turn of {:.1} s, 960 cells, ground everywhere: {turn_ms:.0} ms", approach().turn_s);
    let chances_us = best_us(300, |index| {
        std::hint::black_box(receiver.chance_to_see(10.0, Default::default(), Some(index as f64)));
    });
    println!("chance to be seen at a speed: {chances_us:.1} us");
}
