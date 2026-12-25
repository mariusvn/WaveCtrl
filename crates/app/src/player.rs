//! Plays a recording on a thread of its own: the clock and the radars run there, and hand over finished pictures. The interface
//! never waits for them.

use picture::Picture;
use radar::{Hidden, Replay};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use world::{Clock, Side, World};

/// The picture changes once a second, as the clock of the window does; a radar turns in 4 s at best, so nothing is lost.
const PICTURE_STEP_S: f64 = 1.0;
/// At high speeds, no more pictures than this many a second.
const FASTEST_REFRESH: Duration = Duration::from_millis(33);
/// Longest calculation ahead before orders are read again.
const SLICE: Duration = Duration::from_millis(15);

enum Request {
    Play(bool),
    Speed(u32),
    Jump(f64),
}

/// What the thread last gave.
#[derive(Clone)]
pub struct Moment {
    pub picture: Arc<Picture>,
    /// Debrief only.
    pub hidden: Arc<Vec<Hidden>>,
    pub is_playing: bool,
    pub speed: u32,
    /// Changes with each new moment.
    pub number: u64,
}

pub struct Player {
    requests: Sender<Request>,
    moment: Arc<Mutex<Moment>>,
    pub world: Arc<World>,
}

impl Player {
    /// Starts paused at `start_s`; the first picture is ready when this returns. `repaint` is called from the thread at each new one.
    pub fn new(world: Arc<World>, side: Side, start_s: f64, repaint: impl Fn() + Send + 'static) -> Player {
        let mut replay = Replay::new(world.clone(), side);
        let mut clock = Clock::new(world.recording.duration_s);
        clock.jump(start_s);
        let first = Moment { picture: replay.picture_at(clock.time_s()), hidden: Arc::new(replay.hidden()), is_playing: false, speed: clock.speed(), number: 1 };
        let moment = Arc::new(Mutex::new(first));
        let (requests, received) = channel();
        let given = moment.clone();
        std::thread::Builder::new().name("radar".into()).spawn(move || run(&received, replay, clock, &given, repaint)).expect("starting the radar's thread");
        Player { requests, moment, world }
    }

    pub fn moment(&self) -> Moment {
        self.moment.lock().expect("the radar's thread does not panic").clone()
    }

    /// The number of the last moment, without copying it.
    pub fn moment_number(&self) -> u64 {
        self.moment.lock().expect("the radar's thread does not panic").number
    }

    pub fn play(&self, is_playing: bool) {
        // the thread only ends with the player
        let _ = self.requests.send(Request::Play(is_playing));
    }

    pub fn set_speed(&self, speed: u32) {
        let _ = self.requests.send(Request::Speed(speed));
    }

    pub fn jump(&self, time_s: f64) {
        let _ = self.requests.send(Request::Jump(time_s));
    }
}

fn set_playing(clock: &mut Clock, is_playing: bool) {
    if is_playing { clock.play() } else { clock.pause() }
}

fn run(requests: &Receiver<Request>, mut replay: Replay, mut clock: Clock, given: &Mutex<Moment>, repaint: impl Fn()) {
    let mut before = Instant::now();
    let mut is_prepared = false;
    let mut shown_second = clock.time_s();
    loop {
        let wait = if clock.is_playing() {
            let to_next_s = (shown_second.floor() + PICTURE_STEP_S - clock.time_s()).max(0.0) / clock.speed() as f64;
            Duration::from_secs_f64(to_next_s).max(FASTEST_REFRESH)
        } else {
            Duration::from_secs(3600)
        };
        // the time left is used to compute ahead, so that jumps are immediate
        let request = if is_prepared {
            requests.recv_timeout(wait)
        } else {
            let deadline = Instant::now() + wait;
            loop {
                match requests.try_recv() {
                    Ok(request) => break Ok(request),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break Err(RecvTimeoutError::Disconnected),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
                if is_prepared || Instant::now() >= deadline {
                    break requests.recv_timeout(deadline.saturating_duration_since(Instant::now()));
                }
                is_prepared = replay.prepare(SLICE);
            }
        };
        let now = Instant::now();
        clock.advance(now - before);
        before = now;
        let mut is_changed = clock.time_s() != shown_second;
        match request {
            Ok(Request::Play(is_playing)) => {
                set_playing(&mut clock, is_playing);
                is_changed = true;
            }
            Ok(Request::Speed(speed)) => {
                clock.set_speed(speed);
                is_changed = true;
            }
            Ok(Request::Jump(time_s)) => {
                clock.jump(time_s);
                is_changed = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // several jumps at once (a dragged timeline): only the last one is worth a picture
        while let Ok(request) = requests.try_recv() {
            match request {
                Request::Play(is_playing) => set_playing(&mut clock, is_playing),
                Request::Speed(speed) => clock.set_speed(speed),
                Request::Jump(time_s) => clock.jump(time_s),
            }
        }
        if !is_changed {
            continue;
        }
        // whole seconds while it plays: the same pictures whatever the moment it was started
        let time_s = if clock.is_playing() { clock.time_s().floor() } else { clock.time_s() };
        shown_second = clock.time_s();
        let picture = replay.picture_at(time_s);
        let hidden = Arc::new(replay.hidden());
        {
            let mut moment = given.lock().expect("the interface does not panic while reading");
            *moment = Moment { picture, hidden, is_playing: clock.is_playing(), speed: clock.speed(), number: moment.number + 1 };
        }
        repaint();
    }
}
