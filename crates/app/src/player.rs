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
    /// Whether what no radar sees is wanted too.
    Explain(bool),
}

/// What the thread last gave.
#[derive(Clone)]
pub struct Moment {
    pub picture: Arc<Picture>,
    /// Debrief only: empty unless `explain` was asked.
    pub hidden: Arc<Vec<Hidden>>,
    /// `hidden` was looked for.
    pub is_explained: bool,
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
        let first = Moment { picture: replay.picture_at(clock.time_s()), hidden: Arc::default(), is_explained: false, is_playing: false, speed: clock.speed(), number: 1 };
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

    /// Whether the next moments also hold the aircraft that no radar sees. The truth stays in the thread otherwise.
    pub fn explain(&self, is_wanted: bool) {
        let _ = self.requests.send(Request::Explain(is_wanted));
    }
}

/// Whole seconds while it plays: the same pictures whatever the moment it was started. But never before what was last shown, unless the
/// clock itself went back: orders given at 10.7 s would vanish until the eleventh second.
fn time_to_show(clock_s: f64, is_playing: bool, last_clock_s: f64, last_shown_s: f64) -> f64 {
    let time_s = if is_playing { clock_s.floor() } else { clock_s };
    if clock_s < last_clock_s { time_s } else { time_s.max(last_shown_s) }
}

fn set_playing(clock: &mut Clock, is_playing: bool) {
    if is_playing { clock.play() } else { clock.pause() }
}

fn run(requests: &Receiver<Request>, mut replay: Replay, mut clock: Clock, given: &Mutex<Moment>, repaint: impl Fn()) {
    let mut before = Instant::now();
    let mut is_prepared = false;
    let mut explains = false;
    // the clock when the last picture was made, and the time of that picture
    let (mut last_clock_s, mut last_shown_s) = (clock.time_s(), clock.time_s());
    loop {
        let wait = if clock.is_playing() {
            let to_next_s = (last_clock_s.floor() + PICTURE_STEP_S - clock.time_s()).max(0.0) / clock.speed() as f64;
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
        let mut is_changed = clock.time_s() != last_clock_s;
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
            Ok(Request::Explain(is_wanted)) => {
                explains = is_wanted;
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
                Request::Explain(is_wanted) => explains = is_wanted,
            }
        }
        if !is_changed {
            continue;
        }
        let time_s = time_to_show(clock.time_s(), clock.is_playing(), last_clock_s, last_shown_s);
        (last_clock_s, last_shown_s) = (clock.time_s(), time_s);
        let picture = replay.picture_at(time_s);
        let hidden = if explains { Arc::new(replay.hidden()) } else { Arc::default() };
        {
            let mut moment = given.lock().expect("the interface does not panic while reading");
            *moment = Moment { picture, hidden, is_explained: explains, is_playing: clock.is_playing(), speed: clock.speed(), number: moment.number + 1 };
        }
        repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::time_to_show;

    #[test]
    fn playing_again_does_not_go_back_in_time() {
        // paused at 10.7 s, played: 10 would take the last orders back
        assert_eq!(time_to_show(10.7, true, 10.7, 10.7), 10.7);
        assert_eq!(time_to_show(11.02, true, 10.7, 10.7), 11.0);
        assert_eq!(time_to_show(11.4, false, 11.02, 11.0), 11.4);
        // a jump back, and playing again from the end
        assert_eq!((time_to_show(5.6, true, 11.4, 11.4), time_to_show(0.0, true, 600.0, 600.0)), (5.0, 0.0));
    }
}
