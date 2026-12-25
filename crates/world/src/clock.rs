//! The time of a recording being played, or of a mission being followed. It knows nothing of the computer's clock: the caller says how
//! much real time went by.

use std::time::Duration;

/// How many times faster than reality a recording can be played.
pub const SPEEDS: [u32; 6] = [1, 2, 4, 8, 16, 32];

/// Following a mission, the clock goes a little faster than reality and waits at the end of what came: it never drifts away from it.
const FOLLOWING_RATE: f64 = 1.1;
/// Farther behind, it goes faster still: what it is behind by is halved in this many seconds, more or less.
const CATCH_UP_S: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    time_s: f64,
    duration_s: f64,
    speed: u32,
    is_playing: bool,
    /// The recording still grows: at its end, one waits for more.
    is_live: bool,
    /// Stays at the end of a recording that grows.
    is_following: bool,
}

impl Clock {
    /// Paused at the start.
    pub fn new(duration_s: f64) -> Clock {
        let duration_s = if duration_s.is_finite() { duration_s.max(0.0) } else { 0.0 };
        Clock { time_s: 0.0, duration_s, speed: SPEEDS[0], is_playing: false, is_live: false, is_following: false }
    }

    /// Of a mission that goes on: it follows its end.
    pub fn live(known_until_s: f64) -> Clock {
        let mut clock = Clock { is_live: true, ..Clock::new(known_until_s) };
        clock.follow();
        clock
    }

    /// More of the mission is known.
    pub fn grow(&mut self, known_until_s: f64) {
        if known_until_s.is_finite() {
            self.duration_s = self.duration_s.max(known_until_s);
        }
    }

    /// Back to the present of a mission, at once. Nothing for a recording.
    pub fn follow(&mut self) {
        if self.is_live {
            (self.time_s, self.speed) = (self.duration_s, SPEEDS[0]);
            (self.is_playing, self.is_following) = (true, true);
        }
    }

    pub fn is_following(&self) -> bool {
        self.is_following
    }

    /// The mission is over: from now on it is a recording, paused where one was.
    pub fn end_live(&mut self) {
        (self.is_live, self.is_following, self.is_playing) = (false, false, false);
    }

    pub fn time_s(&self) -> f64 {
        self.time_s
    }

    pub fn duration_s(&self) -> f64 {
        self.duration_s
    }

    pub fn speed(&self) -> u32 {
        self.speed
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    pub fn is_at_end(&self) -> bool {
        self.time_s >= self.duration_s
    }

    /// Playing from the end starts again from the beginning: nothing would move otherwise. In a mission that goes on, it follows it.
    pub fn play(&mut self) {
        if self.is_live && self.is_at_end() {
            return self.follow();
        }
        if self.is_at_end() {
            self.time_s = 0.0;
        }
        self.is_playing = self.duration_s > 0.0;
    }

    pub fn pause(&mut self) {
        (self.is_playing, self.is_following) = (false, false);
    }

    pub fn toggle(&mut self) {
        if self.is_playing { self.pause() } else { self.play() }
    }

    pub fn faster(&mut self) {
        self.set_speed(SPEEDS.into_iter().find(|&speed| speed > self.speed).unwrap_or(self.speed));
    }

    pub fn slower(&mut self) {
        self.set_speed(SPEEDS.into_iter().rev().find(|&speed| speed < self.speed).unwrap_or(self.speed));
    }

    /// A speed that is not one of `SPEEDS` becomes the fastest one below it. The present only goes at its own.
    pub fn set_speed(&mut self, speed: u32) {
        if self.is_following {
            return;
        }
        self.speed = SPEEDS.into_iter().rev().find(|&known| known <= speed).unwrap_or(SPEEDS[0]);
    }

    /// Goes to a moment, playing or not as before.
    pub fn jump(&mut self, time_s: f64) {
        if time_s.is_nan() {
            return;
        }
        self.time_s = time_s.clamp(0.0, self.duration_s);
        self.is_following = false;
        if self.is_live && self.is_playing && self.is_at_end() {
            self.follow();
        }
    }

    /// Lets real time go by, and stops at the end; or waits there, for the rest of a mission. Returns whether the time of the recording
    /// moved, hence whether to draw again.
    pub fn advance(&mut self, real_elapsed: Duration) -> bool {
        if !self.is_playing {
            return false;
        }
        let time_before_s = self.time_s;
        if self.is_following {
            let rate = ((self.duration_s - self.time_s) / CATCH_UP_S).max(FOLLOWING_RATE);
            self.time_s = (self.time_s + real_elapsed.as_secs_f64() * rate).min(self.duration_s);
        } else {
            self.jump(self.time_s + real_elapsed.as_secs_f64() * f64::from(self.speed));
        }
        if self.is_at_end() && !self.is_live {
            self.is_playing = false;
        }
        self.time_s != time_before_s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_plays_at_its_speed_and_stops_at_the_end() {
        let mut clock = Clock::new(100.0);
        assert!(!clock.advance(Duration::from_secs(1)));
        clock.play();
        assert!(clock.advance(Duration::from_secs(1)));
        clock.set_speed(32);
        clock.advance(Duration::from_millis(500));
        assert_eq!(clock.time_s(), 17.0);
        clock.advance(Duration::from_secs(1000));
        assert_eq!((clock.time_s(), clock.is_playing(), clock.is_following()), (100.0, false, false));
        clock.toggle();
        assert_eq!((clock.time_s(), clock.is_playing()), (0.0, true));
    }

    #[test]
    fn speeds_go_step_by_step_between_1_and_32() {
        let mut clock = Clock::new(10.0);
        clock.slower();
        assert_eq!(clock.speed(), 1);
        let going_up: Vec<u32> = (0..6).map(|_| { clock.faster(); clock.speed() }).collect();
        assert_eq!(going_up, [2, 4, 8, 16, 32, 32]);
        clock.slower();
        assert_eq!(clock.speed(), 16);
        clock.set_speed(5);
        assert_eq!(clock.speed(), 4);
        clock.set_speed(0);
        assert_eq!(clock.speed(), 1);
    }

    #[test]
    fn a_mission_is_followed_and_never_overtaken() {
        let mut clock = Clock::live(20.0);
        assert!(clock.is_playing() && clock.is_following() && clock.time_s() == 20.0);
        assert!(!clock.advance(Duration::from_secs(5)));
        // a frame every two seconds
        for end_s in [22.0, 24.0, 26.0, 28.0] {
            clock.grow(end_s);
            clock.advance(Duration::from_secs(2));
            assert_eq!(clock.time_s(), end_s);
        }
        // after a cut, it catches up
        clock.grow(88.0);
        (0..600).for_each(|_| { clock.advance(Duration::from_millis(50)); });
        assert_eq!(clock.time_s(), 88.0);
    }

    #[test]
    fn one_goes_back_in_a_mission_and_returns_to_the_present() {
        let mut clock = Clock::live(100.0);
        clock.set_speed(8);
        assert_eq!(clock.speed(), 1);
        clock.jump(40.0);
        assert!(clock.is_playing() && !clock.is_following());
        clock.set_speed(4);
        clock.grow(130.0);
        clock.advance(Duration::from_secs(10));
        assert_eq!(clock.time_s(), 80.0);
        // the present is reached: it goes at its own speed again
        clock.advance(Duration::from_secs(20));
        assert_eq!((clock.time_s(), clock.speed(), clock.is_following()), (130.0, 1, true));
        clock.pause();
        clock.grow(150.0);
        assert!(!clock.advance(Duration::from_secs(1)) && clock.time_s() == 130.0);
        clock.follow();
        assert_eq!((clock.time_s(), clock.is_playing()), (150.0, true));
        clock.end_live();
        assert!(!clock.is_playing() && !clock.is_following());
        clock.play();
        assert_eq!(clock.time_s(), 0.0);
    }

    #[test]
    fn jumps_stay_inside_the_recording() {
        let mut clock = Clock::new(10.0);
        for (asked_s, reached_s) in [(4.0, 4.0), (f64::NAN, 4.0), (-3.0, 0.0), (f64::INFINITY, 10.0)] {
            clock.jump(asked_s);
            assert_eq!(clock.time_s(), reached_s);
        }
        let mut empty = Clock::new(f64::NAN);
        empty.play();
        assert!(!empty.is_playing());
    }
}
