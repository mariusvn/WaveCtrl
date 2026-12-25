//! Plays a recording as a mission that runs, for WaveCtrl (or Tacview) to join:
//!
//! `cargo run -p feed --example fake_tacview -- samples/senaki.acmi 42674 [--password word] [--from seconds] [--speed 1] [--cut-every seconds]`
//!
//! Then, in WaveCtrl, connect to 127.0.0.1. It is only open to this computer.

mod server;

use std::time::{Duration, Instant};

const USAGE: &str = "usage: fake_tacview recording.acmi [port] [--password word] [--from seconds] [--speed 1] [--cut-every seconds]";

fn run() -> Result<(), String> {
    let (mut path, mut port, mut password, mut from_s, mut speed, mut cut_every_s) = (None, feed::live::DEFAULT_PORT, String::new(), 0.0, 1.0, f64::INFINITY);
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("{word}: value expected"));
        let number = |text: String| text.parse::<f64>().map_err(|e| format!("{text}: {e}"));
        match word.as_str() {
            "--password" => password = value()?,
            "--from" => from_s = number(value()?)?,
            "--speed" => speed = number(value()?)?,
            "--cut-every" => cut_every_s = number(value()?)?,
            _ if path.is_none() => path = Some(word),
            _ => port = word.parse().map_err(|_| USAGE)?,
        }
    }
    let path = path.ok_or(USAGE)?;
    let recording = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let hashes = if password.is_empty() { Vec::new() } else { feed::live::handshake::password_hashes(&password).to_vec() };
    let server = server::Server::start(port, &recording, &hashes).map_err(|e| format!("port {port}: {e}"))?;
    println!("{path} on {}, {speed}× from {from_s} s to {} s. Ctrl+C to stop.", server.address, server.ends_s());
    let started = Instant::now();
    let (mut guests, mut cuts) = (0, 1.0);
    loop {
        let elapsed_s = started.elapsed().as_secs_f64();
        server.play_until(from_s + elapsed_s * speed);
        for (name, hash) in server.guests().into_iter().skip(guests) {
            println!("{name} came, with the hash {hash}");
            guests += 1;
        }
        if elapsed_s >= cuts * cut_every_s {
            println!("everybody was cut off");
            server.cut();
            cuts += 1.0;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn main() -> std::process::ExitCode {
    if let Err(e) = run() {
        eprintln!("fake_tacview: {e}");
    }
    std::process::ExitCode::FAILURE
}
