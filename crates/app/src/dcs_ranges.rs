//! The ranges of the NTTR as the F10 map of DCS draws them, read from the Nevada map installed on this computer and never copied into the
//! program. No other map of DCS is known to have airspace.
//!
//! `Map/<map>.sup5` is made as the file of the ground is (`dcs_pavement`): tiles with their place, then meshes, of which the columns come
//! first and the names after. Here the material is "Map4.0", the category says what is drawn, and a colour by its number follows. The map
//! has each line several times, whole or cut by its tiles.

use crate::dcs_pavement::{Description, column_bytes, columns_before, number_at, open, text_before};
use picture::map_file::{MapFile, MapLine};
use std::collections::BTreeSet;
use std::path::Path;

/// Of the boundaries of the ranges, among the grids.
const CATEGORY: &[u8] = b"\x04\0\0\0MGRS";
const COLOR_INDEX: &[u8] = b"\x0a\0\0\0colorIndex";
const RANGES_COLOR: &[u8] = b"\x02\0\0\x0010";
/// Between the name of a colour and its value.
const VALUE_AFTER: usize = 8;
const COLOR: [u8; 3] = [0x9a, 0x93, 0x48];
/// No map has that many: it keeps a damaged file from taking all the memory.
const MOST_BYTES: usize = 10_000_000;

/// In the flat metres of the map, which are those of a recording. None without lines. `map`: its folder. Reads a large file: not from the
/// interface's thread.
pub fn read(map: &Path) -> Option<MapFile> {
    let Description { mut file, bytes, numbers_at } = open(map, "map", "sup5", b"sup5File")?;
    let tiles: Vec<_> = crate::dcs_pavement::tiles(&bytes).collect();
    let mut lines = BTreeSet::new();
    for at in bytes.windows(CATEGORY.len()).enumerate().filter(|(_, window)| window[4] == b'M' && *window == CATEGORY).map(|(at, _)| at) {
        if !has_the_color(&bytes, at) {
            continue;
        }
        let mut mesh = || {
            let columns = columns_before(&bytes, text_before(&bytes, at)?.checked_sub(8)?)?;
            let (&(places_bytes, places_at), &(ends_bytes, ends_at)) = (columns.get(&b"P"[..])?, columns.get(&b"LINELIST"[..])?);
            let tile = tiles[tiles.partition_point(|&(tile_at, _)| tile_at < at).checked_sub(1)?].1;
            let places = column_bytes(&mut file, numbers_at.checked_add(places_at)?, usize::try_from(places_bytes).ok().filter(|&bytes| bytes < MOST_BYTES)?)?;
            let ends = column_bytes(&mut file, numbers_at.checked_add(ends_at)?, usize::try_from(ends_bytes).ok().filter(|&bytes| bytes < MOST_BYTES)?)?;
            let real = |at: usize| Some(f64::from(f32::from_le_bytes(places.get(at..at + 4)?.try_into().ok()?))).filter(|metres| metres.is_finite());
            // north, height, east; to the metre, so that the same line is the same
            let place = |index: usize| Some([(tile[0] + real(index.checked_mul(12)? + 8)?).round() as i64, (tile[1] + real(index * 12)?).round() as i64]);
            (0..ends.len() / 8).map(|line| Some([place(number_at(&ends, line * 8)?)?, place(number_at(&ends, line * 8 + 4)?)?])).collect::<Option<Vec<_>>>()
        };
        lines.extend(mesh().unwrap_or_default().into_iter().map(|[from, to]| if from < to { [from, to] } else { [to, from] }));
    }
    let lines: Vec<MapLine> = lines.into_iter().map(|ends| MapLine { places: ends.map(|place| place.map(|metres| metres as f64)).to_vec(), color: Some(COLOR) }).collect();
    (!lines.is_empty()).then(|| MapFile { lines, names: Vec::new() })
}

/// Whether the colour of a mesh is that of the ranges. `category_at`: where its category is.
fn has_the_color(description: &[u8], category_at: usize) -> bool {
    // how many colours there are is between both
    let name_at = category_at + CATEGORY.len() + 4;
    let value_at = name_at + COLOR_INDEX.len() + VALUE_AFTER;
    description.get(name_at..).is_some_and(|rest| rest.starts_with(COLOR_INDEX)) && description.get(value_at..).is_some_and(|rest| rest.starts_with(RANGES_COLOR))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map with a grid and, twice, the same line of a range.
    fn file() -> Vec<u8> {
        let mut description = vec![0; 0x20];
        let number = |bytes: &mut Vec<u8>, value: u32| bytes.extend(value.to_le_bytes());
        let text = |bytes: &mut Vec<u8>, value: &str| {
            number(bytes, value.len() as u32);
            bytes.extend(value.as_bytes());
        };
        text(&mut description, "landscape5::sup5File");
        description.extend([0; 40]);
        let matrix = [1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -300_000.0, 0.0, -80_000.0, 1.0];
        matrix.into_iter().for_each(|value| description.extend(value.to_le_bytes()));
        let mut numbers = Vec::new();
        for (color, east_m) in [("9", 0.0f32), ("10", 500.0), ("10", 500.0)] {
            [5, 2, 2].into_iter().for_each(|value| number(&mut description, value));
            let places: Vec<u8> = [0.0f32, 0.0, east_m, 1000.0, 0.0, east_m].into_iter().flat_map(f32::to_le_bytes).collect();
            let ends: Vec<u8> = [1u32, 0].into_iter().flat_map(u32::to_le_bytes).collect();
            for (name, column) in [("P", places), ("LINELIST", ends)] {
                number(&mut description, 1);
                text(&mut description, name);
                description.extend([0; 8]);
                description.extend((column.len() as u64).to_le_bytes());
                description.extend(&(numbers.len() as u64).to_le_bytes()[..6]);
                numbers.extend(column);
            }
            [0, 2].into_iter().for_each(|value| number(&mut description, value));
            text(&mut description, "Map4.0");
            text(&mut description, "MGRS");
            number(&mut description, 2);
            text(&mut description, "colorIndex");
            [0, 1].into_iter().for_each(|value| number(&mut description, value));
            text(&mut description, color);
        }
        let size = description.len() as u64;
        description[8..16].copy_from_slice(&size.to_le_bytes());
        description.extend(numbers);
        description
    }

    fn read_file(name: &str, bytes: &[u8]) -> Option<MapFile> {
        let map = std::env::temp_dir().join(format!("wavectrl-ranges-{}-{name}", std::process::id()));
        std::fs::create_dir_all(map.join("Map")).unwrap();
        std::fs::write(map.join("Map/test.sup5"), bytes).unwrap();
        let found = read(&map);
        std::fs::remove_dir_all(map).unwrap();
        found
    }

    #[test]
    fn a_line_of_the_ranges_comes_once_and_the_grid_never() {
        let found = read_file("whole", &file()).unwrap();
        assert_eq!(found.lines.iter().map(|line| line.places.clone()).collect::<Vec<_>>(), [vec![[-79_500.0, -300_000.0], [-79_500.0, -299_000.0]]]);
    }

    #[test]
    fn a_damaged_map_gives_less_and_never_fails() {
        let whole = file();
        for length in (0..whole.len()).step_by(41) {
            assert!(read_file("cut", &whole[..length]).is_none_or(|found| found.lines.len() <= 1));
        }
    }

    /// `cargo test --release -p wavectrl ranges_installed -- --ignored --nocapture`
    #[test]
    #[ignore = "needs DCS and its Nevada map on this computer"]
    fn the_ranges_installed_here() {
        for folder in crate::control::dcs_towers::installations() {
            let start = std::time::Instant::now();
            let found = read(&folder.join("Mods/terrains/Nevada")).unwrap();
            println!("{} lines in {:?}", found.lines.len(), start.elapsed());
            assert!(found.lines.len() > 150);
        }
    }
}
