//! Joins a real server and says what it hears, for a minute:
//! `cargo run -p srs --example radio_check -- 127.0.0.1 "251, 127" [password]`. With SPEAK=1 it also opens the microphone, from the 5th to the 10th second.

use srs::{Channel, DEFAULT_PORT, Hand, Heard, Options, Radio, Step, Tuning};
use std::time::{Duration, Instant};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let mut next = |default: &str| arguments.next().unwrap_or(default.into());
    let (address, frequencies, password) = (next("127.0.0.1"), next("251"), next(""));
    let channels: Vec<Channel> = frequencies.split(',').filter_map(Tuning::parse).map(|tuning| Channel { tuning, is_listening: true, is_transmitting: true, volume: 1.0 }).collect();
    let radio = Radio::connect(Options { address, port: DEFAULT_PORT, password, name: "WaveCtrl".into(), sound: Default::default() }, channels.clone(), || {});
    let start = Instant::now();
    let mut last = String::new();
    let speaks = std::env::var("SPEAK").is_ok();
    while start.elapsed() < Duration::from_secs(60) {
        let status = radio.status();
        if speaks {
            radio.talk(Hand::Mouse, (5..10).contains(&start.elapsed().as_secs()));
        }
        let speaking: Vec<String> = channels.iter().filter_map(|channel| match radio.heard(&channel.tuning) {
            Heard::Voice(pilot) => Some(format!("{} MHz: {} in {:?}", channel.tuning.frequency_hz / 1e6, pilot.name, pilot.unit)),
            Heard::Quiet(_) => None,
        }).collect();
        let pilots: Vec<_> = radio.pilots().into_iter().map(|pilot| (pilot.name, pilot.unit, pilot.unit_id, pilot.coalition, pilot.transponder)).collect();
        let now = format!("{:?}, talking {}, sound {:?}, pilots {pilots:?}, heard {speaking:?}", status.step, status.is_talking, status.sound_problem);
        if now != last {
            println!("{:5.1} s {now}", start.elapsed().as_secs_f32());
            last = now;
        }
        if matches!(status.step, Step::Ended(_)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
