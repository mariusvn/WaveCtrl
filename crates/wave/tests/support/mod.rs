//! Radars and grounds for the tests.
#![allow(dead_code)]

use wave::ground::{Flat, Site, Terrain};
use wave::radar::{Chain, Elevation, Interval, Interrogator, Polarisation, Radar, Reference, Scan};

/// Order of magnitude of what is lost on the way, to turn the power of a radar into a strength.
const LOSSES_DB: f64 = 9.0;

pub fn approach() -> Radar {
    Radar {
        kinds: vec!["Approach".into()],
        shown_as: "approach radar".into(),
        is_airborne: false,
        mast_m: 25.0,
        scan: Scan::Turning,
        turn_s: 4.8,
        frequency_mhz: 2800.0,
        polarisation: Polarisation::Vertical,
        average_power_w: 1180.0,
        cell_m: 137.0,
        intervals: vec![Interval { pulses: 10, rate_hz: 1250.0 }, Interval { pulses: 8, rate_hz: 972.0 }],
        chain: Chain::Filters,
        best_improvement_db: 48.0,
        noise_db: 4.1,
        gain_db: 34.0,
        beam_width_deg: 1.4,
        beam_height_deg: 4.8,
        tilt_deg: 2.0,
        elevation: Elevation::Fan,
        lowest_elevation_deg: -2.0,
        highest_elevation_deg: 30.0,
        reference: Reference { echo_m2: 1.0, range_nm: 60.0, chance: 0.9 },
        instrumented_range_nm: 60.0,
        ceiling_ft: 25_000.0,
        measures_altitude: false,
        measures_speed: false,
        error_range_m: 61.0,
        error_bearing_deg: 0.16,
        error_altitude_ft: 0.0,
        transponder: Some(Interrogator { range_nm: 120.0, has_mode_4: true, is_monopulse: true }),
    }
}

/// The metric early warning radar 1L13.
pub fn metric() -> Radar {
    Radar {
        turn_s: 10.0,
        frequency_mhz: 200.0,
        polarisation: Polarisation::Horizontal,
        average_power_w: 840.0,
        cell_m: 600.0,
        intervals: vec![Interval { pulses: 50, rate_hz: 300.0 }],
        chain: Chain::Canceller { delays: 2 },
        best_improvement_db: 45.0,
        noise_db: 5.0,
        gain_db: 25.0,
        beam_width_deg: 6.0,
        beam_height_deg: 14.0,
        tilt_deg: 5.0,
        instrumented_range_nm: 160.0,
        transponder: None,
        ..approach()
    }
}

/// The long range radar FPS-117, L band, pencil beams.
pub fn long_range() -> Radar {
    Radar {
        turn_s: 12.0,
        frequency_mhz: 1300.0,
        polarisation: Polarisation::Horizontal,
        average_power_w: 4500.0,
        cell_m: 190.0,
        intervals: vec![Interval { pulses: 12, rate_hz: 250.0 }],
        noise_db: 2.6,
        gain_db: 38.5,
        beam_width_deg: 2.2,
        beam_height_deg: 2.0,
        tilt_deg: 1.0,
        elevation: Elevation::Stacked,
        highest_elevation_deg: 20.0,
        instrumented_range_nm: 250.0,
        ..approach()
    }
}

/// The old P-19, whose canceller is poor.
pub fn old() -> Radar {
    Radar {
        turn_s: 10.0,
        frequency_mhz: 856.0,
        polarisation: Polarisation::Horizontal,
        average_power_w: 350.0,
        cell_m: 350.0,
        intervals: vec![Interval { pulses: 60, rate_hz: 500.0 }],
        chain: Chain::Canceller { delays: 1 },
        best_improvement_db: 28.0,
        noise_db: 6.0,
        gain_db: 28.0,
        beam_width_deg: 4.5,
        beam_height_deg: 10.0,
        tilt_deg: 3.0,
        instrumented_range_nm: 140.0,
        ..approach()
    }
}

/// A short range radar in X band.
pub fn short_range() -> Radar {
    Radar {
        turn_s: 2.0,
        frequency_mhz: 9500.0,
        average_power_w: 465.0,
        cell_m: 150.0,
        intervals: vec![Interval { pulses: 40, rate_hz: 10_000.0 }],
        best_improvement_db: 55.0,
        noise_db: 5.0,
        gain_db: 40.0,
        beam_width_deg: 1.7,
        beam_height_deg: 1.7,
        tilt_deg: 1.0,
        elevation: Elevation::Stacked,
        highest_elevation_deg: 55.0,
        instrumented_range_nm: 40.0,
        ..approach()
    }
}

/// One pulse sent back by 1 m² at 1 m, over the noise.
pub fn pulse_level_db(radar: &Radar) -> f64 {
    let pulse_j = radar.average_power_w / (radar.intervals.iter().map(|interval| interval.rate_hz).sum::<f64>() / radar.intervals.len() as f64);
    wave::to_db(pulse_j / (1.380_649e-23 * 290.0)) + 2.0 * radar.gain_db + 2.0 * wave::to_db(radar.wavelength_m())
        - 3.0 * wave::to_db(4.0 * std::f64::consts::PI)
        - radar.noise_db
        - LOSSES_DB
}

/// The sample of western Georgia, with the coast of its chart.
pub struct Sample {
    columns: usize,
    rows: usize,
    west_m: f64,
    south_m: f64,
    pub cell_m: f64,
    heights: Vec<i16>,
    slopes_deg: Vec<f32>,
    is_sea: Vec<bool>,
}

impl Sample {
    pub fn read() -> Sample {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let bytes = std::fs::read(format!("{root}/samples/senaki.terrain")).unwrap();
        let whole = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let real = |at: usize| f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let heights: Vec<i16> = bytes[40..].chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
        let (columns, rows, west_m, south_m, cell_m) = (whole(8), whole(12), real(16), real(24), real(32));

        let chart = std::fs::read_to_string(format!("{root}/crates/app/data/georgia.ron")).unwrap();
        let line = chart.lines().find(|line| line.trim_start().starts_with("sea:")).unwrap();
        let numbers: Vec<f64> = line.split(|letter: char| !(letter.is_ascii_digit() || "-.".contains(letter))).filter_map(|text| text.parse().ok()).collect();
        let coast: Vec<Flat> = numbers.chunks_exact(2).map(|pair| [pair[0] * 1852.0, pair[1] * 1852.0]).collect();

        let mut sample = Sample { columns, rows, west_m, south_m, cell_m, slopes_deg: vec![0.0; heights.len()], is_sea: vec![false; heights.len()], heights };
        for row in 0..rows {
            for column in 0..columns {
                let at = |row: usize, column: usize| f64::from(sample.heights[row.min(rows - 1) * columns + column.min(columns - 1)]);
                let east = at(row, column + 1) - at(row, column.saturating_sub(1));
                let north = at(row + 1, column) - at(row.saturating_sub(1), column);
                sample.slopes_deg[row * columns + column] = (east.hypot(north) / (2.0 * cell_m)).atan().to_degrees() as f32;
                sample.is_sea[row * columns + column] = is_inside(&coast, [west_m + column as f64 * cell_m, south_m + row as f64 * cell_m]);
            }
        }
        sample
    }

    fn nearest(&self, place: Flat) -> usize {
        let of = |metres: f64, first_m: f64, count: usize| (((metres - first_m) / self.cell_m).round().max(0.0) as usize).min(count - 1);
        of(place[1], self.south_m, self.rows) * self.columns + of(place[0], self.west_m, self.columns)
    }

    pub fn site(&self, radar: &Radar, position: Flat) -> Site {
        Site { position, antenna_altitude_m: self.height_m(position) + radar.mast_m, pulse_level_db: pulse_level_db(radar) }
    }
}

fn is_inside(polygon: &[Flat], place: Flat) -> bool {
    let sides = polygon.iter().zip(polygon.iter().cycle().skip(1));
    sides.filter(|(a, b)| (a[1] > place[1]) != (b[1] > place[1]) && place[0] < (b[0] - a[0]) * (place[1] - a[1]) / (b[1] - a[1]) + a[0]).count() % 2 == 1
}

impl Terrain for Sample {
    fn height_m(&self, place: Flat) -> f64 {
        let u = ((place[0] - self.west_m) / self.cell_m).max(0.0).min(self.columns as f64 - 1.001);
        let v = ((place[1] - self.south_m) / self.cell_m).max(0.0).min(self.rows as f64 - 1.001);
        let (column, row) = (u as usize, v as usize);
        let (u, v) = (u - column as f64, v - row as f64);
        let at = |index: usize| f64::from(self.heights[index]);
        let (low, high) = (row * self.columns + column, (row + 1) * self.columns + column);
        (at(low) * (1.0 - u) + at(low + 1) * u) * (1.0 - v) + (at(high) * (1.0 - u) + at(high + 1) * u) * v
    }

    fn slope_deg(&self, place: Flat) -> f64 {
        f64::from(self.slopes_deg[self.nearest(place)])
    }

    fn is_sea(&self, place: Flat) -> bool {
        self.is_sea[self.nearest(place)]
    }
}

/// Everywhere at the height of the sea.
pub struct Even {
    pub is_sea: bool,
}

impl Terrain for Even {
    fn height_m(&self, _: Flat) -> f64 {
        0.0
    }

    fn slope_deg(&self, _: Flat) -> f64 {
        0.0
    }

    fn is_sea(&self, _: Flat) -> bool {
        self.is_sea
    }
}
