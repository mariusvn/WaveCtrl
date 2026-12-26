//! Twelve centres for each shape, one byte for each cell and band: what the program carries (crates/wave/src/body/shapes.rs reads it).

use crate::cells::{AZIMUTHS, BANDS, CELL_AZIMUTH_DEG, CELL_ELEVATION_DEG, Cells, ELEVATIONS, is_up_to_date, optics_key, result_path};
use crate::shape::{Form, Shape};
use crate::vector::*;
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"WBODIES1";
/// The last one holds the small details that no shape describes.
const CENTRES: usize = 12;
/// A byte counts steps of this many decibels from the lowest.
const STEP_DB: f64 = 0.4;
const LOWEST_DB: f64 = -60.0;

/// Never less than this part of what the middle direction must give: no aircraft is as smooth as its description. Assumed.
const LEAST_DETAILS: f64 = 0.1;
/// Cells on each side of the horizon that make the middle direction.
const LEVEL_ELEVATIONS: std::ops::Range<usize> = 7..11;

/// Where a centre is, and half its extent.
type Place = [Vector; 2];

pub fn pack(shapes: &[Shape], results: &Path, into: &Path) -> Result<(), String> {
    let mut bytes = MAGIC.to_vec();
    let mut packed = 0u16;
    let mut body = Vec::new();
    for shape in shapes {
        match centres_of(shape, results) {
            Ok((places, tables)) => {
                write_shape(&mut body, shape, &places, &tables);
                packed += 1;
            }
            Err(reason) => eprintln!("{} is left out: {reason}", shape.name),
        }
    }
    bytes.extend(packed.to_le_bytes());
    bytes.extend(&body);
    std::fs::write(into, &bytes).map_err(|error| format!("{}: {error}", into.display()))?;
    println!("{packed} shapes, {} bytes", bytes.len());
    Ok(())
}

/// By band, elevation, azimuth, then centre.
fn centres_of(shape: &Shape, results: &Path) -> Result<(Vec<Place>, Vec<u8>), String> {
    let details = [[0.0; 3], [0.25 * shape.length_m, 0.2 * shape.length_m, 0.05 * shape.length_m]];
    let cell_count = AZIMUTHS * ELEVATIONS;
    if let Some(flat_m2) = shape.flat_m2 {
        let mut places = vec![[[0.0; 3]; 2]; CENTRES];
        places[CENTRES - 1] = details;
        let cell: Vec<u8> = (0..CENTRES).map(|centre| if centre + 1 == CENTRES { byte_of(flat_m2) } else { 0 }).collect();
        return Ok((places, cell.repeat(BANDS.len() * cell_count)));
    }
    let mut bands = Vec::new();
    for (band, _) in BANDS {
        let path = result_path(results, shape, band);
        if !is_up_to_date(&path, &optics_key(shape)) {
            return Err(format!("{} is missing or old", path.display()));
        }
        bands.push(Cells::read(&path)?);
    }
    let full_wave = results.join(format!("{}.full.csv", shape.name));
    if !is_up_to_date(&full_wave, &shape.key) {
        return Err(format!("{} is missing or old", full_wave.display()));
    }
    correct_by_full_wave(&mut bands[0], &full_wave)?;

    let part_count = bands[0].parts.len();
    let share = |part: usize| -> f64 {
        let cells = bands.iter().flat_map(|band| &band.means_m2);
        cells.map(|cell| cell[part] / cell.iter().sum::<f64>().max(1e-9)).sum()
    };
    let mut kept: Vec<usize> = (0..part_count).collect();
    kept.sort_by(|&a, &b| share(b).total_cmp(&share(a)));
    kept.truncate(CENTRES - 1);
    kept.sort_unstable();
    let all_places = places_of(shape);
    // a part left out gives its strength to the nearest one kept
    let heir = |part: usize| {
        let distance_m = |&&other: &&usize| norm(sub(all_places[other][0], all_places[part][0]));
        kept.iter().position(|&other| other == part).unwrap_or_else(|| {
            let nearest = kept.iter().min_by(|a, b| distance_m(a).total_cmp(&distance_m(b)));
            kept.iter().position(|other| Some(other) == nearest).unwrap_or(0)
        })
    };
    let heirs: Vec<usize> = (0..part_count).map(heir).collect();

    let mut table = Vec::with_capacity(BANDS.len() * cell_count * CENTRES);
    for (band_index, band) in bands.iter().enumerate() {
        // too small for metric waves
        let details_m2 = if band_index == 0 { 0.0 } else { details_m2(shape, band) };
        for cell in &band.means_m2 {
            let mut centres_m2 = [0.0; CENTRES];
            cell.iter().zip(&heirs).for_each(|(part_m2, &centre)| centres_m2[centre] += part_m2);
            centres_m2[CENTRES - 1] = details_m2;
            table.extend(centres_m2.map(byte_of));
        }
    }
    let mut places: Vec<Place> = kept.iter().map(|&part| all_places[part]).collect();
    places.resize(CENTRES - 1, [[0.0; 3]; 2]);
    places.push(details);
    Ok((places, table))
}

fn details_m2(shape: &Shape, band: &Cells) -> f64 {
    let level = band.means_m2[LEVEL_ELEVATIONS.start * AZIMUTHS..LEVEL_ELEVATIONS.end * AZIMUTHS].iter();
    let mut sums_m2: Vec<f64> = level.map(|cell| cell.iter().sum()).collect();
    sums_m2.sort_by(f64::total_cmp);
    (shape.median_m2 - sums_m2[sums_m2.len() / 2]).max(LEAST_DETAILS * shape.median_m2)
}

/// Optics fail when the wave is as long as the body: they only keep the share of each part, and `full_wave.py` gives the sum.
fn correct_by_full_wave(cells: &mut Cells, path: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let looks: Vec<[f64; 5]> = text.lines().filter(|line| !line.starts_with('#')).filter_map(|line| {
        let values: Vec<f64> = line.split(',').filter_map(|value| value.parse().ok()).collect();
        values.try_into().ok()
    }).collect();
    for (index, cell) in cells.means_m2.iter_mut().enumerate() {
        let (azimuth_deg, elevation_deg) = (((index % AZIMUTHS) as f64 + 0.5) * CELL_AZIMUTH_DEG, ((index / AZIMUTHS) as f64 + 0.5) * CELL_ELEVATION_DEG - 90.0);
        // lobes are wider than a cell there: a few looks make a mean only over the cells around
        let around: Vec<&[f64; 5]> = looks.iter().filter(|look| (look[0] - azimuth_deg).abs() < 6.0 && (look[1] - elevation_deg).abs() < 6.0).collect();
        if around.is_empty() {
            return Err(format!("{} does not cover every direction", path.display()));
        }
        // a grid rings at some frequencies: the middle one of three does not
        let mut means_m2 = [2, 3, 4].map(|frequency| around.iter().map(|look| look[frequency]).sum::<f64>() / around.len() as f64);
        means_m2.sort_by(f64::total_cmp);
        let mean_m2 = means_m2[1];
        let optics_m2: f64 = cell.iter().sum();
        // no part is quite dark in such a wave
        let least_m2 = 0.03 * optics_m2 + 1e-9;
        let sum_m2 = optics_m2 + least_m2 * cell.len() as f64;
        cell.iter_mut().for_each(|part_m2| *part_m2 = (*part_m2 + least_m2) * mean_m2 / sum_m2);
    }
    Ok(())
}

/// Counted from the middle of the length. The last one is where fins, tail and body make corners.
fn places_of(shape: &Shape) -> Vec<Place> {
    let middle = [shape.length_m / 2.0, 0.0, 0.0];
    let mut places: Vec<Place> = shape.parts.iter().map(|part| {
        let [centre, half] = match &part.form {
            Form::Cavity(cavity) => [cavity.centre, [0.0; 3]],
            Form::Tube { side_m, sections, .. } => {
                // weighted by the surface of each length
                let slices = sections.windows(2).map(|pair| {
                    let [from, to] = [pair[0], pair[1]];
                    ((to[0] - from[0]) * (from[2] + from[3] + to[2] + to[3]), [(from[0] + to[0]) / 2.0, *side_m, (from[1] + to[1]) / 2.0])
                });
                let slices: Vec<_> = slices.collect();
                let sum: f64 = slices.iter().map(|(weight, _)| weight).sum();
                let centre = slices.iter().fold([0.0; 3], |mean, (weight, place)| add(mean, times(*place, weight / sum)));
                let length_m = sections[sections.len() - 1][0] - sections[0][0];
                [centre, [0.29 * length_m, 0.0, 0.0]]
            }
            Form::Wing { root, tip, root_chord_m, tip_chord_m, side, .. } => {
                let [root, tip] = [(root, root_chord_m), (tip, tip_chord_m)].map(|(nose, chord_m)| [nose[0] + chord_m / 2.0, nose[1] * side, nose[2]]);
                let part = (root_chord_m + 2.0 * tip_chord_m) / (3.0 * (root_chord_m + tip_chord_m));
                [add(root, times(sub(tip, root), part)), times(sub(tip, root), 0.29)]
            }
        };
        [sub(centre, middle), half]
    }).collect();
    places.push([[0.25 * shape.length_m, 0.0, 0.0], [0.15 * shape.length_m, 0.03 * shape.length_m, 0.0]]);
    places
}

fn byte_of(mean_m2: f64) -> u8 {
    ((10.0 * mean_m2.max(1e-6).log10() - LOWEST_DB) / STEP_DB).round().clamp(0.0, 255.0) as u8
}

fn write_shape(into: &mut Vec<u8>, shape: &Shape, places: &[Place], table: &[u8]) {
    let text = |into: &mut Vec<u8>, text: &str| {
        into.push(text.len() as u8);
        into.extend(text.as_bytes());
    };
    let floats = |into: &mut Vec<u8>, values: &[f64]| values.iter().for_each(|&value| into.extend((value as f32).to_le_bytes()));
    let from_middle = |place: Vector| sub(place, [shape.length_m / 2.0, 0.0, 0.0]);
    text(into, &shape.name);
    into.push(shape.kinds.len() as u8);
    for (kind, length_m) in &shape.kinds {
        text(into, kind);
        floats(into, &[*length_m]);
    }
    into.push(shape.class.map_or(u8::MAX, |class| class as u8));
    floats(into, &[shape.length_m]);
    into.push(shape.rotors.len() as u8);
    for rotor in &shape.rotors {
        floats(into, &from_middle(rotor.centre));
        floats(into, &rotor.axis);
        floats(into, &[rotor.radius_m, rotor.chord_m, rotor.thickness, f64::from(rotor.blades), rotor.turns_per_s]);
    }
    let engines = || shape.parts.iter().filter_map(|part| match &part.form {
        Form::Cavity(cavity) => Some((cavity, cavity.blades_hz?)),
        _ => None,
    });
    into.push(engines().count() as u8);
    for (cavity, blades_hz) in engines() {
        floats(into, &from_middle(cavity.centre));
        floats(into, &cavity.axis);
        floats(into, &[cavity.area_m2, blades_hz]);
    }
    for [centre, half] in places {
        floats(into, centre);
        floats(into, half);
    }
    into.extend(table);
}
