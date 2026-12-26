//! Voices to the loudspeakers, and the controller's from the microphone. Everything is mono, 48,000 samples a second.

use crate::packet::Guid;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const RATE: u32 = 48_000;
/// Of a packet of SRS: 40 ms.
pub const FRAME: usize = 1920;
/// A voice waits this long before it is heard, so that packets that come irregularly do not break it.
const DELAY: usize = 3 * FRAME;
/// What waits longer is dropped, the oldest first: a voice must not lag behind the pilot.
const LONGEST_QUEUE: usize = 25 * FRAME;

/// What the user chose. A device by its identifier; none: the one the system uses.
#[derive(Clone, PartialEq, Debug)]
pub struct Sound {
    pub microphone: Option<String>,
    pub loudspeakers: Option<String>,
    /// 1 is as it comes.
    pub microphone_volume: f32,
    pub voices_volume: f32,
}

impl Default for Sound {
    fn default() -> Sound {
        Sound { microphone: None, loudspeakers: None, microphone_volume: 1.0, voices_volume: 1.0 }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Device {
    pub id: String,
    /// As the system calls it.
    pub name: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Devices {
    pub microphones: Vec<Device>,
    pub loudspeakers: Vec<Device>,
}

/// Asks the system, which may take a while: not from the interface's thread.
pub fn devices() -> Devices {
    let host = cpal::default_host();
    let described = |device: cpal::Device| Some(Device { id: device.id().ok()?.to_string(), name: device.description().ok()?.name().to_string() });
    Devices {
        microphones: host.input_devices().map(|devices| devices.filter_map(described).collect()).unwrap_or_default(),
        loudspeakers: host.output_devices().map(|devices| devices.filter_map(described).collect()).unwrap_or_default(),
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SoundProblem {
    /// None at all, or the one that was chosen is not there: another one is not taken for it.
    NoMicrophone,
    NoLoudspeakers,
    /// In the words of the system.
    System(String),
}

fn system(error: cpal::Error) -> SoundProblem {
    SoundProblem::System(error.to_string())
}

fn chosen(id: &str) -> Option<cpal::Device> {
    cpal::default_host().device_by_id(&id.parse::<DeviceId>().ok()?)
}

/// The voice of one client.
struct Line {
    speaker: Guid,
    samples: VecDeque<f32>,
    /// Still to wait before the first one is heard.
    wait: usize,
}

/// Voices that come together are added.
#[derive(Default)]
pub struct Mixer {
    lines: Vec<Line>,
}

impl Mixer {
    pub fn push(&mut self, speaker: Guid, samples: &[f32]) {
        let index = self.lines.iter().position(|line| line.speaker == speaker).unwrap_or_else(|| {
            self.lines.push(Line { speaker, samples: VecDeque::new(), wait: DELAY });
            self.lines.len() - 1
        });
        let queue = &mut self.lines[index].samples;
        queue.extend(samples);
        queue.drain(..queue.len().saturating_sub(LONGEST_QUEUE));
    }

    fn next(&mut self) -> f32 {
        let mut sum = 0.0;
        self.lines.retain_mut(|line| {
            if line.wait > 0 {
                line.wait -= 1;
                return true;
            }
            line.samples.pop_front().inspect(|sample| sum += sample).is_some()
        });
        sum.clamp(-1.0, 1.0)
    }
}

/// From one number of samples a second to another, along straight lines: enough for a voice.
struct Converter {
    /// Samples taken for each one given.
    step: f64,
    /// Between the last two taken.
    place: f64,
    ends: [f32; 2],
}

impl Converter {
    fn new(from: u32, to: u32) -> Converter {
        Converter { step: from as f64 / to as f64, place: 1.0, ends: [0.0; 2] }
    }

    /// None once `take` has nothing more: what was taken is kept for the next time.
    fn next(&mut self, mut take: impl FnMut() -> Option<f32>) -> Option<f32> {
        while self.place >= 1.0 {
            self.ends = [self.ends[1], take()?];
            self.place -= 1.0;
        }
        let sample = self.ends[0] + (self.ends[1] - self.ends[0]) * self.place as f32;
        self.place += self.step;
        Some(sample)
    }
}

/// Says that a device is gone, for it to be opened again.
fn on_error(is_broken: &Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    let is_broken = is_broken.clone();
    move |error| {
        if !matches!(error.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
            is_broken.store(true, Ordering::Relaxed);
        }
    }
}

pub struct Loudspeakers {
    _stream: Stream,
    pub mixer: Arc<Mutex<Mixer>>,
    is_broken: Arc<AtomicBool>,
}

impl Loudspeakers {
    pub fn open(id: Option<&str>) -> Result<Loudspeakers, SoundProblem> {
        let device = id.map_or_else(|| cpal::default_host().default_output_device(), chosen).ok_or(SoundProblem::NoLoudspeakers)?;
        let supported = device.default_output_config().map_err(system)?;
        let (mixer, is_broken) = (Arc::new(Mutex::new(Mixer::default())), Arc::default());
        let config = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => play::<f32>(&device, config, &mixer, &is_broken),
            SampleFormat::I16 => play::<i16>(&device, config, &mixer, &is_broken),
            SampleFormat::I32 => play::<i32>(&device, config, &mixer, &is_broken),
            other => return Err(SoundProblem::System(format!("{other:?}"))),
        };
        let stream = stream.and_then(|stream| stream.play().map(|()| stream)).map_err(system)?;
        Ok(Loudspeakers { _stream: stream, mixer, is_broken })
    }

    pub fn is_broken(&self) -> bool {
        self.is_broken.load(Ordering::Relaxed)
    }
}

fn play<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: StreamConfig, mixer: &Arc<Mutex<Mixer>>, is_broken: &Arc<AtomicBool>) -> Result<Stream, cpal::Error> {
    let mixer = mixer.clone();
    let mut converter = Converter::new(RATE, config.sample_rate);
    let fill = move |output: &mut [T], _: &_| {
        let mut mixer = mixer.lock().expect("nothing panics while it holds the mixer");
        for places in output.chunks_mut(config.channels.max(1) as usize) {
            places.fill(T::from_sample(converter.next(|| Some(mixer.next())).unwrap_or_default()));
        }
    };
    device.build_output_stream(config, fill, on_error(is_broken), None)
}

/// Listens only between `start` and `stop`: the system shows when a microphone is on, and it must be true.
pub struct Microphone {
    stream: Stream,
    is_broken: Arc<AtomicBool>,
}

impl Microphone {
    /// `heard` receives pieces of any length, from a thread of the system.
    pub fn open(id: Option<&str>, heard: impl FnMut(Vec<f32>) + Send + 'static) -> Result<Microphone, SoundProblem> {
        let device = id.map_or_else(|| cpal::default_host().default_input_device(), chosen).ok_or(SoundProblem::NoMicrophone)?;
        let supported = device.default_input_config().map_err(system)?;
        let is_broken = Arc::default();
        let config = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => record::<f32>(&device, config, heard, &is_broken),
            SampleFormat::I16 => record::<i16>(&device, config, heard, &is_broken),
            SampleFormat::I32 => record::<i32>(&device, config, heard, &is_broken),
            other => return Err(SoundProblem::System(format!("{other:?}"))),
        };
        Ok(Microphone { stream: stream.map_err(system)?, is_broken })
    }

    pub fn start(&self) -> Result<(), SoundProblem> {
        self.stream.play().map_err(system)
    }

    pub fn stop(&self) {
        // a device that is gone listens no more either
        let _ = self.stream.pause();
    }

    pub fn is_broken(&self) -> bool {
        self.is_broken.load(Ordering::Relaxed)
    }
}

fn record<T: SizedSample>(device: &cpal::Device, config: StreamConfig, mut heard: impl FnMut(Vec<f32>) + Send + 'static, is_broken: &Arc<AtomicBool>) -> Result<Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let mut converter = Converter::new(config.sample_rate, RATE);
    let channels = config.channels.max(1) as usize;
    let take = move |input: &[T], _: &_| {
        let mut mono = input.chunks(channels).map(|places| places.iter().map(|&place| f32::from_sample(place)).sum::<f32>() / channels as f32);
        heard(std::iter::from_fn(|| converter.next(|| mono.next())).collect());
    };
    device.build_input_stream(config, take, on_error(is_broken), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_waits_then_is_heard_whole_and_two_are_added() {
        let mut mixer = Mixer::default();
        mixer.push([b'A'; 22], &[0.25; FRAME]);
        mixer.push([b'B'; 22], &[0.5; 2 * FRAME]);
        let heard: Vec<f32> = (0..DELAY + 3 * FRAME).map(|_| mixer.next()).collect();
        assert!(heard[..DELAY].iter().all(|&sample| sample == 0.0));
        assert!(heard[DELAY..DELAY + FRAME].iter().all(|&sample| sample == 0.75));
        assert!(heard[DELAY + FRAME..DELAY + 2 * FRAME].iter().all(|&sample| sample == 0.5));
        assert!(heard[DELAY + 2 * FRAME..].iter().all(|&sample| sample == 0.0) && mixer.lines.is_empty());
    }

    #[test]
    fn a_voice_never_lags_far_behind() {
        let mut mixer = Mixer::default();
        (0..100).for_each(|_| mixer.push([b'A'; 22], &[0.1; FRAME]));
        assert_eq!(mixer.lines[0].samples.len(), LONGEST_QUEUE);
    }

    /// The pitch stays: a second of 440 Hz keeps its 440 waves, in pieces of any length.
    #[test]
    fn another_number_of_samples_is_the_same_sound() {
        for (from, to) in [(44_100, RATE), (RATE, 44_100), (16_000, RATE), (RATE, RATE)] {
            let wave: Vec<f32> = (0..from).map(|i| (i as f32 / from as f32 * 440.0 * std::f32::consts::TAU).sin()).collect();
            let mut converter = Converter::new(from, to);
            let mut converted = Vec::new();
            for piece in wave.chunks(441) {
                let mut piece = piece.iter().copied();
                converted.extend(std::iter::from_fn(|| converter.next(|| piece.next())));
            }
            assert!((converted.len() as i64 - to as i64).abs() <= 4, "{from} to {to}: {}", converted.len());
            let rises = converted.windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count();
            assert!((438..=440).contains(&rises), "{from} to {to}: {rises}");
        }
    }
}
