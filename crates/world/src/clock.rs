//! The time of a recording being played. It knows nothing of the computer's clock: the caller says how much real time went by.

use std::time::Duration;

/// How many times faster than reality a recording can be played.
pub const SPEEDS: [u32; 6] = [1, 2, 4, 8, 16, 32];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    time_s: f64,
    duration_s: f64,
    speed: u32,
    is_playing: bool,
}

impl Clock {
    /// Paused at the start.
    pub fn new(duration_s: f64) -> Clock {
        let duration_s = if duration_s.is_finite() { duration_s.max(0.0) } else { 0.0 };
        Clock { time_s: 0.0, duration_s, speed: SPEEDS[0], is_playing: false }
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

    /// Playing from the end starts again from the beginning: nothing would move otherwise.
    pub fn play(&mut self) {
        if self.is_at_end() {
            self.time_s = 0.0;
        }
        self.is_playing = self.duration_s > 0.0;
    }

    pub fn pause(&mut self) {
        self.is_playing = false;
    }

    pub fn toggle(&mut self) {
        if self.is_playing { self.pause() } else { self.play() }
    }

    pub fn faster(&mut self) {
        self.speed = SPEEDS.into_iter().find(|&speed| speed > self.speed).unwrap_or(self.speed);
    }

    pub fn slower(&mut self) {
        self.speed = SPEEDS.into_iter().rev().find(|&speed| speed < self.speed).unwrap_or(self.speed);
    }

    /// A speed that is not one of `SPEEDS` becomes the fastest one below it.
    pub fn set_speed(&mut self, speed: u32) {
        self.speed = SPEEDS.into_iter().rev().find(|&known| known <= speed).unwrap_or(SPEEDS[0]);
    }

    /// Goes to a moment, playing or not as before.
    pub fn jump(&mut self, time_s: f64) {
        if !time_s.is_nan() {
            self.time_s = time_s.clamp(0.0, self.duration_s);
        }
    }

    /// Lets real time go by, and stops at the end. Returns whether the time of the recording moved, hence whether to draw again.
    pub fn advance(&mut self, real_elapsed: Duration) -> bool {
        if !self.is_playing {
            return false;
        }
        let time_before_s = self.time_s;
        self.jump(self.time_s + real_elapsed.as_secs_f64() * f64::from(self.speed));
        if self.is_at_end() {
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
        assert_eq!((clock.time_s(), clock.is_playing()), (100.0, false));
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
