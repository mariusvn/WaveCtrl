//! Turns the text of a running mission into pieces of a recording, and tells until when each may be relied on.

use world::Recording;

use crate::acmi;

/// A line without an end this long is not telemetry; it would fill the memory.
const MAX_LINE_BYTES: usize = 1 << 20;

/// The present is looked at a little late: a position between two samples needs the second one. As late as the longest silence about an
/// aircraft in flight, within these limits.
const LEAST_DELAY_S: f64 = 1.0;
const MOST_DELAY_S: f64 = 5.0;
/// A silence counts for one to two times this long.
const PACE_WINDOW_S: f64 = 60.0;

/// What came since the last one. Times are seconds of the recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// For `Recording::add`.
    pub piece: Recording,
    /// Of the last whole frame.
    pub newest_s: f64,
    /// Until then nothing changes any more, but for lines that come very late. It never goes back.
    pub settled_s: f64,
}

/// The longest silence of late about an aircraft in flight.
#[derive(Default)]
struct Pace {
    window_start_s: f64,
    longest_s: f64,
    former_longest_s: f64,
}

impl Pace {
    fn delay_s(&mut self, time_s: f64, gap_s: f64) -> f64 {
        if time_s - self.window_start_s >= PACE_WINDOW_S {
            (self.window_start_s, self.former_longest_s, self.longest_s) = (time_s, self.longest_s, 0.0);
        }
        self.longest_s = self.longest_s.max(gap_s);
        self.longest_s.max(self.former_longest_s).clamp(LEAST_DELAY_S, MOST_DELAY_S)
    }
}

/// Of one mission, over as many connections as it takes.
#[derive(Default)]
pub struct Telemetry {
    stream: acmi::Stream,
    pace: Pace,
    /// Of the last batch.
    given_s: Option<f64>,
    settled_s: f64,
}

impl Telemetry {
    /// An error means that it is not telemetry.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.stream.push(bytes)?;
        if self.stream.unfinished_bytes() > MAX_LINE_BYTES { Err("a line without an end".into()) } else { Ok(()) }
    }

    /// The host sends nothing for now. It sends whole frames: the last one is complete, though no other follows it yet.
    pub fn pause(&mut self) {
        if self.stream.unfinished_bytes() == 0 {
            self.stream.reader.end_frame();
        }
    }

    /// Call it before what another connection to the same host says.
    pub fn begin_again(&mut self) {
        self.stream.begin_again();
    }

    /// The host plays another mission than the one followed so far, or the same one from its beginning.
    pub fn is_other_mission(&self) -> bool {
        self.stream.reader.is_other_mission()
    }

    /// None before the first whole frame, and when nothing came.
    pub fn take(&mut self) -> Option<Batch> {
        let reader = &mut self.stream.reader;
        let newest_s = reader.newest_whole_s()?;
        let has_advanced = self.given_s != Some(newest_s);
        if reader.is_other_mission() || reader.is_in_doubt() || !has_advanced && !reader.has_news() {
            return None;
        }
        reader.drop_missing();
        let piece = reader.take();
        let delay_s = self.pace.delay_s(newest_s, reader.take_longest_gap_s());
        self.settled_s = self.settled_s.max(newest_s - delay_s);
        self.given_s = Some(newest_s);
        Some(Batch { piece, newest_s, settled_s: self.settled_s })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "FileType=text/acmi/tacview\nFileVersion=2.2\n";
    const SAMPLE: &[u8] = include_bytes!("../../../../samples/senaki.acmi");

    fn aircraft(id: u32, time_s: f64) -> String {
        format!("{id:x},T=1|1|1000|0|0|90|{}|0|90,Type=Air+FixedWing\n", time_s * 200.0)
    }

    #[test]
    fn the_stream_gives_the_same_recording_as_the_file() {
        let file = crate::parse(SAMPLE).unwrap().recording;
        // cut anywhere, in the middle of lines and of letters
        for part_bytes in [977, 60_000] {
            let (mut telemetry, mut recording, mut settled_s) = (Telemetry::default(), Recording::default(), 0.0);
            for part in SAMPLE.chunks(part_bytes) {
                telemetry.push(part).unwrap();
                if let Some(batch) = telemetry.take() {
                    assert!(batch.settled_s >= settled_s && batch.settled_s <= batch.newest_s);
                    settled_s = batch.settled_s;
                    recording.add(batch.piece);
                }
            }
            telemetry.pause();
            let last = telemetry.take().unwrap();
            // a sample every two seconds: that is how late the present is looked at
            assert_eq!((last.newest_s, last.settled_s), (900.0, 898.0));
            recording.add(last.piece);
            assert!(recording == file, "in parts of {part_bytes} bytes");
            assert_eq!(telemetry.take(), None);
        }
    }

    #[test]
    fn a_batch_waits_for_a_whole_frame() {
        let mut telemetry = Telemetry::default();
        telemetry.push(format!("{HEAD}0,ReferenceTime=2026-12-24T06:00:00Z\n#3600.5\n{}", aircraft(1, 0.0)).as_bytes()).unwrap();
        assert_eq!(telemetry.take(), None);
        telemetry.pause();
        let batch = telemetry.take().unwrap();
        assert_eq!((batch.newest_s, batch.settled_s, batch.piece.objects.len()), (0.5, 0.0, 1));
        telemetry.push(b"#3601\n").unwrap();
        assert_eq!(telemetry.take(), None);
    }

    #[test]
    fn whoever_vanished_during_a_cut_left_when_it_began() {
        let (mut telemetry, mut recording) = (Telemetry::default(), Recording::default());
        let mut take = |telemetry: &mut Telemetry| {
            telemetry.pause();
            recording.add(telemetry.take().unwrap().piece);
            recording.clone()
        };
        telemetry.push(format!("{HEAD}#10\n{}{}#11\n{}{}", aircraft(1, 10.0), aircraft(2, 10.0), aircraft(1, 11.0), aircraft(2, 11.0)).as_bytes()).unwrap();
        take(&mut telemetry);
        telemetry.begin_again();
        telemetry.push(format!("{HEAD}#40\n{}#41\n{}", aircraft(1, 40.0), aircraft(1, 41.0)).as_bytes()).unwrap();
        let recording = take(&mut telemetry);
        assert!(!telemetry.is_other_mission());
        let ends_s: Vec<_> = recording.objects.iter().map(|object| (object.samples.len(), object.removed_s)).collect();
        assert_eq!(ends_s, [(4, None), (2, Some(1.0))]);
    }

    #[test]
    fn another_mission_is_recognised() {
        let first = format!("{HEAD}0,ReferenceTime=2026-12-24T06:00:00Z\n#500\n{}#501\n", aircraft(1, 0.0));
        let begun = || {
            let mut telemetry = Telemetry::default();
            telemetry.push(first.as_bytes()).unwrap();
            telemetry.take().unwrap();
            telemetry
        };
        // on the same connection, from its beginning; one damaged frame is not enough
        let mut telemetry = begun();
        telemetry.push(b"#0\n").unwrap();
        assert!(!telemetry.is_other_mission() && telemetry.take().is_none());
        telemetry.push(b"#1\n#2\n").unwrap();
        assert!(telemetry.is_other_mission() && telemetry.take().is_none());
        // at another date
        let mut telemetry = begun();
        telemetry.begin_again();
        telemetry.push(first.replace("24T", "25T").as_bytes()).unwrap();
        assert!(telemetry.is_other_mission());
    }

    #[test]
    fn what_is_not_telemetry_is_refused() {
        assert!(Telemetry::default().push(b"HTTP/1.1 200 OK\r\n").is_err());
        let mut telemetry = Telemetry::default();
        telemetry.push(HEAD.as_bytes()).unwrap();
        assert!((0..20).any(|_| telemetry.push(&[b'x'; 100_000]).is_err()));
    }
}
