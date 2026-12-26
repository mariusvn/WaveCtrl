//! Radars and grounds for the tests.
#![allow(dead_code)]

use wave::ground::{Flat, Site, Terrain};
use wave::radar::{Radar, Reference, radars_of};

pub fn radar_of(kind: &str) -> Radar {
    radars_of(kind).next().unwrap().clone()
}

pub fn approach() -> Radar {
    radar_of("Approach")
}

/// One pulse sent back by 1 m² at 1 m, over the noise: such that the radar sees its reference.
pub fn pulse_level_db(radar: &Radar) -> f64 {
    /// Of the filters, of the shape of the beam, of a sum that is not in phase: order of magnitude.
    const LOST_AFTER_DB: f64 = 4.0;
    let Reference { echo_m2, range_nm, chance } = radar.reference;
    let needed = 1e-6f64.ln() / chance.ln() - 1.0;
    let cycle_s: f64 = radar.intervals.iter().map(|interval| f64::from(interval.pulses) / interval.rate_hz).sum();
    let pulses = radar.intervals.iter().map(|interval| f64::from(interval.pulses)).sum::<f64>() * radar.dwell_s() / cycle_s;
    wave::to_db(needed / pulses / echo_m2) + 4.0 * wave::to_db(range_nm * 1852.0) + LOST_AFTER_DB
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
    pub fn get() -> &'static Sample {
        static SAMPLE: std::sync::OnceLock<Sample> = std::sync::OnceLock::new();
        SAMPLE.get_or_init(Sample::read)
    }

    fn read() -> Sample {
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
