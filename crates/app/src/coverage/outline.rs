//! The line around what a radar sees: its outer edge and the wide holes. The waves that the ground sends back cut thin gaps in it, which
//! stay a darker tint: a line on both sides of each would hide the edge that matters.

use picture::geometry::METRES_PER_NM;
use radar::inspection::ChanceMap;
use std::f64::consts::TAU;

/// A gap or a patch narrower than this has no line.
const LEAST_NM: f64 = 3.0;
/// Seen from there on: one turn in two.
pub const HALF: u8 = 128;

/// A picture for a line at one half, in the cells of the map.
pub fn outline(map: &ChanceMap) -> Vec<u8> {
    let cell_nm = map.range_m / map.cells as f64 / METRES_PER_NM;
    let mut is_seen: Vec<bool> = map.chance.iter().map(|&chance| chance >= HALF).collect();
    for bearing in is_seen.chunks_mut(map.cells) {
        close_gaps(bearing, (LEAST_NM / cell_nm) as usize);
    }
    drop_patches(&mut is_seen, map, cell_nm);
    let value = |index: usize| {
        let is_at_edge = neighbours(map, index).into_iter().flatten().any(|other| is_seen[other] != is_seen[index]);
        // beside the line the chances themselves say where it passes; elsewhere they would draw what was taken away
        if is_at_edge && (map.chance[index] >= HALF) == is_seen[index] { map.chance[index] } else { u8::from(is_seen[index]) * 255 }
    };
    (0..is_seen.len()).map(value).collect()
}

/// Between two cells that are seen, along one bearing.
fn close_gaps(bearing: &mut [bool], widest: usize) {
    let mut last_seen: Option<usize> = None;
    for cell in 0..bearing.len() {
        if !bearing[cell] {
            continue;
        }
        if let Some(last) = last_seen.filter(|last| cell - last - 1 <= widest) {
            bearing[last..cell].fill(true);
        }
        last_seen = Some(cell);
    }
}

/// What is seen, or not seen, over a small area only becomes as what is around it.
fn drop_patches(is_seen: &mut [bool], map: &ChanceMap, cell_nm: f64) {
    let area_nm2 = |index: usize| (index % map.cells) as f64 * cell_nm * TAU / map.bearings as f64 * cell_nm;
    let mut is_done = vec![false; is_seen.len()];
    let mut patch: Vec<usize> = Vec::new();
    for start in 0..is_seen.len() {
        if is_done[start] {
            continue;
        }
        is_done[start] = true;
        patch.clear();
        patch.push(start);
        let mut next = 0;
        while let Some(&index) = patch.get(next) {
            next += 1;
            for other in neighbours(map, index).into_iter().flatten() {
                if !is_done[other] && is_seen[other] == is_seen[start] {
                    is_done[other] = true;
                    patch.push(other);
                }
            }
        }
        if patch.len() < is_seen.len() && patch.iter().map(|&index| area_nm2(index)).sum::<f64>() < LEAST_NM * LEAST_NM {
            let around = !is_seen[start];
            patch.iter().for_each(|&index| is_seen[index] = around);
        }
    }
}

/// Nearer, farther, and on both sides: bearings go round.
fn neighbours(map: &ChanceMap, index: usize) -> [Option<usize>; 4] {
    let (cell, all) = (index % map.cells, map.cells * map.bearings);
    [(cell > 0).then(|| index - 1), (cell + 1 < map.cells).then_some(index + 1), Some((index + map.cells) % all), Some((index + all - map.cells) % all)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells of 1 NM, one bearing for each degree.
    fn map(chance: impl Fn(usize, usize) -> u8) -> ChanceMap {
        let (cells, bearings) = (60, 360);
        ChanceMap { cells, bearings, range_m: 60.0 * METRES_PER_NM, chance: (0..cells * bearings).map(|index| chance(index / cells, index % cells)).collect() }
    }

    #[test]
    fn a_thin_ring_has_no_line_and_a_wide_one_keeps_its_own() {
        let map = map(|_, cell| if (30..32).contains(&cell) || (40..46).contains(&cell) || cell >= 55 { 20 } else { 230 });
        let line = outline(&map);
        assert!(line[1..39].iter().all(|&value| value == 255), "{:?}", &line[..60]);
        // where a line passes, between two cells, both keep their chance
        assert_eq!([line[39], line[40], line[45], line[46], line[54], line[55]], [230, 20, 20, 230, 230, 20]);
        assert_eq!(line[59], 0);
    }

    #[test]
    fn a_small_patch_has_no_line_even_across_north() {
        let is_patch = |bearing: usize, cell: usize| !(2..358).contains(&bearing) && (50..52).contains(&cell);
        let line = outline(&map(|bearing, cell| if cell < 20 || is_patch(bearing, cell) { 255 } else { 0 }));
        assert!((0..360).all(|bearing| line[bearing * 60 + 51] == 0 && line[bearing * 60 + 10] == 255));
    }
}
