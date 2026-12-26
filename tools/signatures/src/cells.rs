//! The mean echo of each part in each cell of the sphere of directions, for one band, and the file that keeps it.

use crate::optics::{Complex, Solver};
use crate::shape::Shape;
use crate::vector::direction;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};

pub const AZIMUTHS: usize = 36;
pub const ELEVATIONS: usize = 18;
pub const CELL_AZIMUTH_DEG: f64 = 5.0;
pub const CELL_ELEVATION_DEG: f64 = 10.0;

/// VHF, L and S: (name, frequency in Hz). In VHF this only shares out between the parts what `full_wave.py` finds.
pub const BANDS: [(&str, f64); 3] = [("vhf", 200e6), ("l", 1.3e9), ("s", 3e9)];

const LOOKS: usize = 64;
/// Costly, and broad in angle.
const LOOKS_TWICE_REFLECTED: usize = 4;
/// What hides what is found once for each of these parts of a cell.
const PATCHES: [usize; 2] = [4, 2];

/// Of a cell: the mean echo of each part, then that of what bounces twice, in square metres.
pub type Cell = Vec<f64>;

pub struct Cells {
    pub parts: Vec<String>,
    /// By elevation, then azimuth.
    pub means_m2: Vec<Cell>,
}

pub fn result_path(folder: &Path, shape: &Shape, band: &str) -> PathBuf {
    folder.join(format!("{}.{band}.csv", shape.name))
}

pub fn optics_key(shape: &Shape) -> String {
    format!("{} {METHOD}", shape.key)
}

/// Add one when the calculation changes: what was computed before is then done again.
const METHOD: u32 = 2;

/// The key is on the first line of every result.
pub fn is_up_to_date(path: &Path, key: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.lines().next() == Some(&format!("# {key}")))
}

impl Cells {
    pub fn compute(shape: &Shape, frequency_hz: f64, threads: usize) -> Cells {
        let solver = Solver::new(shape, 299_792_458.0 / frequency_hz);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let work = || {
            let mut done = Vec::new();
            loop {
                let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if index >= AZIMUTHS * ELEVATIONS {
                    return done;
                }
                done.push((index, mean_of_cell(&solver, index)));
            }
        };
        let mut done: Vec<(usize, Cell)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            workers.into_iter().flat_map(|worker| worker.join().expect("a thread that computes does not panic")).collect()
        });
        done.sort_by_key(|(index, _)| *index);
        let mut parts = solver.surface.part_names.clone();
        parts.push("twice".into());
        Cells { parts, means_m2: done.into_iter().map(|(_, cell)| cell).collect() }
    }

    pub fn write(&self, path: &Path, key: &str) -> std::io::Result<()> {
        let mut text = format!("# {key}\n{}\n", self.parts.join(","));
        for cell in &self.means_m2 {
            text += &cell.iter().map(|mean_m2| format!("{mean_m2:.5}")).collect::<Vec<_>>().join(",");
            text.push('\n');
        }
        // whole or not at all: the calculation may be stopped at any moment
        let unfinished = path.with_extension("part");
        std::fs::write(&unfinished, text)?;
        std::fs::rename(unfinished, path)
    }

    pub fn read(path: &Path) -> Result<Cells, String> {
        let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut lines = text.lines().skip(1);
        let parts = lines.next().unwrap_or("").split(',').map(String::from).collect();
        let values = |line: &str| line.split(',').map(str::parse).collect::<Result<Cell, _>>();
        let means_m2 = lines.map(values).collect::<Result<Vec<_>, _>>().map_err(|error| format!("{}: {error}", path.display()))?;
        if means_m2.len() != AZIMUTHS * ELEVATIONS {
            return Err(format!("{} is not whole", path.display()));
        }
        Ok(Cells { parts, means_m2 })
    }
}

fn mean_of_cell(solver: &Solver, index: usize) -> Cell {
    let (from_azimuth_deg, from_elevation_deg) = ((index % AZIMUTHS) as f64 * CELL_AZIMUTH_DEG, (index / AZIMUTHS) as f64 * CELL_ELEVATION_DEG - 90.0);
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ (index as u64 + 1).wrapping_mul(0x2545_f491_4f6c_dd1d));
    let mut cell = vec![0.0; solver.surface.part_names.len() + 1];
    let patches = PATCHES[0] * PATCHES[1];
    for patch in 0..patches {
        let (column, row) = ((patch % PATCHES[0]) as f64, (patch / PATCHES[0]) as f64);
        let towards = |across: f64, up: f64| {
            let azimuth_deg = from_azimuth_deg + (column + across) / PATCHES[0] as f64 * CELL_AZIMUTH_DEG;
            direction(azimuth_deg, from_elevation_deg + (row + up) / PATCHES[1] as f64 * CELL_ELEVATION_DEG)
        };
        let in_sight = solver.in_sight(towards(0.5, 0.5));
        for _ in 0..LOOKS / patches {
            let look = solver.look(towards(dice.roll(), dice.roll()), &in_sight);
            cell.iter_mut().zip(&look.parts_m2).for_each(|(mean_m2, part_m2)| *mean_m2 += part_m2 / LOOKS as f64);
        }
    }
    for look in 0..LOOKS_TWICE_REFLECTED {
        let azimuth_deg = from_azimuth_deg + (look as f64 + dice.roll()) / LOOKS_TWICE_REFLECTED as f64 * CELL_AZIMUTH_DEG;
        let towards = direction(azimuth_deg, from_elevation_deg + dice.roll() * CELL_ELEVATION_DEG);
        *cell.last_mut().expect("one more than the parts") += solver.twice_reflected(towards).power() / LOOKS_TWICE_REFLECTED as f64;
    }
    cell
}

/// One look after the other, for `main cut`: the echo with all its fading.
pub fn echo_m2(solver: &Solver, azimuth_deg: f64, elevation_deg: f64) -> f64 {
    let towards = direction(azimuth_deg, elevation_deg);
    let look = solver.look(towards, &solver.in_sight(towards));
    let mut echo = look.coherent;
    echo.add(solver.twice_reflected(towards));
    // the phase of the cavities is any
    echo.add(Complex::turned(azimuth_deg * 1e3 % (2.0 * PI)).times(look.cavities_m2.sqrt()));
    echo.power()
}

/// The same directions at each run.
struct Dice(u64);

impl Dice {
    /// From 0 to 1.
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}
