//! Computes what each shape sends back to a radar: README.md.

mod cells;
mod optics;
mod pack;
mod shape;
mod surface;
mod vector;

use cells::{BANDS, Cells, is_up_to_date, optics_key, result_path};
use shape::Shape;
use std::path::{Path, PathBuf};

fn main() {
    if let Err(reason) = run() {
        eprintln!("{reason}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let home = Path::new(env!("CARGO_MANIFEST_DIR"));
    let results = home.join("results");
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["optics", threads, chosen @ ..] => {
            let threads = threads.parse().map_err(|_| "how many threads?")?;
            std::fs::create_dir_all(&results).map_err(|error| error.to_string())?;
            for shape in read_shapes(home)?.iter().filter(|shape| chosen.is_empty() || chosen.contains(&shape.name.as_str())) {
                compute(shape, &results, threads)?;
            }
            Ok(())
        }
        ["check"] => {
            let shapes = read_shapes(home)?;
            for shape in &shapes {
                check_cavities(shape);
            }
            println!("{} shapes, {} types", shapes.len(), shapes.iter().map(|shape| shape.kinds.len()).sum::<usize>());
            Ok(())
        }
        ["pack"] => pack::pack(&read_shapes(home)?, &results, &home.join("../../crates/wave/data/bodies.bin")),
        ["cut", name, megahertz, elevation_deg, step_deg] => {
            let number = |text: &str| text.parse::<f64>().map_err(|_| format!("{text} is not a number"));
            let shape = Shape::read(&home.join("shapes").join(format!("{name}.txt")))?;
            let solver = optics::Solver::new(&shape, 299.792_458 / number(megahertz)?);
            let (elevation_deg, step_deg) = (number(elevation_deg)?, number(step_deg)?);
            for index in 0..=(180.0 / step_deg) as u32 {
                let azimuth_deg = f64::from(index) * step_deg;
                println!("{azimuth_deg:.3},{:.4}", cells::echo_m2(&solver, azimuth_deg, elevation_deg));
            }
            Ok(())
        }
        _ => Err("optics <threads> [shape...] | check | pack | cut <shape> <MHz> <elevation> <step>".into()),
    }
}

/// A cavity seen from nowhere is a mistake: its centre lies under the skin of its neighbour.
fn check_cavities(shape: &Shape) {
    let solver = optics::Solver::new(shape, 0.1);
    let count = solver.surface.cavities.len();
    for (index, (part, cavity)) in solver.surface.cavities.iter().enumerate() {
        let in_sight = solver.in_sight(cavity.axis);
        if !in_sight[in_sight.len() - count + index] {
            println!("{}: something hides {}", shape.name, solver.surface.part_names[*part]);
        }
    }
}

fn compute(shape: &Shape, results: &Path, threads: usize) -> Result<(), String> {
    if shape.flat_m2.is_some() {
        return Ok(());
    }
    let key = optics_key(shape);
    for (band, frequency_hz) in BANDS {
        let result = result_path(results, shape, band);
        if !is_up_to_date(&result, &key) {
            let start = std::time::Instant::now();
            Cells::compute(shape, frequency_hz, threads).write(&result, &key).map_err(|error| error.to_string())?;
            println!("{} {band}: {:.0} s", shape.name, start.elapsed().as_secs_f64());
        }
    }
    Ok(())
}

/// In the order of their names. A type of the simulator belongs to one shape only.
fn read_shapes(home: &Path) -> Result<Vec<Shape>, String> {
    let folder = std::fs::read_dir(home.join("shapes")).map_err(|error| error.to_string())?;
    let mut paths: Vec<PathBuf> = folder.filter_map(|entry| Some(entry.ok()?.path())).filter(|path| path.extension().is_some_and(|end| end == "txt")).collect();
    paths.sort();
    let shapes = paths.iter().map(|path| Shape::read(path)).collect::<Result<Vec<_>, _>>()?;
    let mut seen = std::collections::HashMap::new();
    for shape in &shapes {
        for (kind, _) in &shape.kinds {
            if let Some(other) = seen.insert(kind, &shape.name) {
                return Err(format!("{kind} is in {other} and in {}", shape.name));
            }
        }
    }
    Ok(shapes)
}
