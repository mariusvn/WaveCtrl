//! A host of Tacview's real-time telemetry for tests and trials: it plays a recording as a running mission, whoever joins it and
//! whenever. Written apart from the client, from the same documentation, so that one checks the other.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(2);

struct Shared {
    /// Everything before the first frame.
    head: String,
    /// Each with its time and its text, the line of the time included.
    frames: Vec<(f64, String)>,
    /// Hashes of the password; empty: everybody may come in.
    accepted_hashes: Vec<String>,
    /// How far the mission is.
    now_s: Mutex<f64>,
    links: Mutex<Vec<TcpStream>>,
    /// What clients said of themselves: name and hash.
    guests: Mutex<Vec<(String, String)>>,
    is_open: AtomicBool,
}

pub struct Server {
    pub address: SocketAddr,
    shared: Arc<Shared>,
}

impl Server {
    /// On this computer only. Port 0: any free one. The mission does not begin before `play_until`.
    pub fn start(port: u16, recording: &str, accepted_hashes: &[String]) -> io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        listener.set_nonblocking(true)?;
        let recording = recording.trim_start_matches('\u{feff}');
        let (head, body) = recording.split_at(recording.find("\n#").map_or(recording.len(), |end| end + 1));
        let mut frames: Vec<(f64, String)> = Vec::new();
        for line in body.lines() {
            if let Some(time) = line.strip_prefix('#') {
                frames.push((time.parse().unwrap_or(0.0), String::new()));
            }
            if let Some((_, text)) = frames.last_mut() {
                text.push_str(line);
                text.push('\n');
            }
        }
        let shared = Arc::new(Shared {
            head: head.to_string(),
            frames,
            accepted_hashes: accepted_hashes.to_vec(),
            now_s: Mutex::new(f64::NEG_INFINITY),
            links: Mutex::default(),
            guests: Mutex::default(),
            is_open: AtomicBool::new(true),
        });
        let address = listener.local_addr()?;
        let host = shared.clone();
        std::thread::spawn(move || {
            while host.is_open.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((socket, _)) => {
                        let host = host.clone();
                        // a guest who leaves is no trouble
                        std::thread::spawn(move || drop(host.serve(socket)));
                    }
                    Err(_) => std::thread::sleep(POLL),
                }
            }
        });
        Ok(Server { address, shared })
    }

    /// The mission goes on to that second, and everybody there is told.
    pub fn play_until(&self, time_s: f64) {
        *self.shared.now_s.lock().unwrap() = time_s;
    }

    /// Hangs up on everybody. They may call again.
    pub fn cut(&self) {
        for link in self.shared.links.lock().unwrap().drain(..) {
            let _ = link.shutdown(Shutdown::Both);
        }
    }

    pub fn guests(&self) -> Vec<(String, String)> {
        self.shared.guests.lock().unwrap().clone()
    }

    pub fn ends_s(&self) -> f64 {
        self.shared.frames.last().map_or(0.0, |(time_s, _)| *time_s)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.is_open.store(false, Ordering::Relaxed);
        self.cut();
    }
}

impl Shared {
    fn now_s(&self) -> f64 {
        *self.now_s.lock().unwrap()
    }

    fn serve(&self, mut socket: TcpStream) -> io::Result<()> {
        // some systems give it the manners of its listener
        socket.set_nonblocking(false)?;
        socket.write_all(b"XtraLib.Stream.0\nTacview.RealTimeTelemetry.0\nFake Tacview\n\0")?;
        let guest = greeting_of(&mut socket)?;
        let hash = guest.1.clone();
        // before anybody is told that a guest came: whoever then lets the mission go on knows what this one will hear
        let joined_s = self.now_s();
        self.guests.lock().unwrap().push(guest);
        if !self.accepted_hashes.is_empty() && !self.accepted_hashes.contains(&hash) {
            return Ok(());
        }
        self.links.lock().unwrap().push(socket.try_clone()?);
        socket.write_all(self.head.as_bytes())?;
        let mut next = self.frames.partition_point(|(time_s, _)| *time_s <= joined_s);
        if next > 0 {
            socket.write_all(state_after(&self.frames[..next]).as_bytes())?;
        }
        while self.is_open.load(Ordering::Relaxed) {
            let now_s = self.now_s();
            while let Some((_, text)) = self.frames.get(next).filter(|(time_s, _)| *time_s <= now_s) {
                socket.write_all(text.as_bytes())?;
                next += 1;
            }
            std::thread::sleep(POLL);
        }
        Ok(())
    }
}

/// The name and the hash of a guest.
fn greeting_of(socket: &mut TcpStream) -> io::Result<(String, String)> {
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut greeting = Vec::new();
    let mut byte = [0];
    loop {
        socket.read_exact(&mut byte)?;
        if byte[0] == 0 {
            break;
        }
        greeting.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&greeting);
    let lines: Vec<&str> = text.split('\n').collect();
    match lines[..] {
        ["XtraLib.Stream.0", "Tacview.RealTimeTelemetry.0", name, hash] => Ok((name.to_string(), hash.to_string())),
        _ => Err(ErrorKind::InvalidData.into()),
    }
}

/// What somebody who joins now is told: one frame with every object as it is.
fn state_after(frames: &[(f64, String)]) -> String {
    let mut objects: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
    for line in frames.iter().flat_map(|(_, text)| text.lines()) {
        if let Some(id) = line.strip_prefix('-') {
            objects.remove(id);
        }
        // comments, times and events are of the past
        let Some((id, properties)) = line.split_once(',').filter(|(id, _)| *id != "0" && !id.starts_with(['#', '/', '-'])) else { continue };
        let object = objects.entry(id).or_default();
        for (key, value) in properties.split(',').filter_map(|property| property.split_once('=')) {
            match object.iter_mut().find(|(known, _)| *known == key) {
                Some((_, former)) if key == "T" => {
                    // an empty field is unchanged
                    let fields = value.split('|').zip(former.split('|')).map(|(field, former)| if field.is_empty() { former } else { field });
                    let merged = fields.collect::<Vec<_>>().join("|");
                    *former = merged;
                }
                Some((_, former)) => *former = value.to_string(),
                None => object.push((key, value.to_string())),
            }
        }
    }
    let time_s = frames.last().map_or(0.0, |(time_s, _)| *time_s);
    let mut text = format!("#{time_s}\n");
    for (id, properties) in objects {
        text.push_str(id);
        for (key, value) in properties {
            text.push_str(&format!(",{key}={value}"));
        }
        text.push('\n');
    }
    text
}
