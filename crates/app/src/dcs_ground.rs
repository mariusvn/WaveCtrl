//! The plans of the airports, as DCS itself has them: runways, taxiways and numbered stands, read from the maps installed on this
//! computer, never copied into the program. Without DCS there is no plan, and the runways of the chart remain.
//!
//! `AirfieldsTaxiways/<airport>.rn5`, little-endian. After a header of 47 bytes: a version, the names of the kinds of roads, those of the
//! kinds of nodes, the roads, the nodes. A text is its length and its letters; a list is its length and its items.

use crate::control::dcs_towers::installations;
use picture::geometry::{distance_m, offset};
use picture::surface::{Plan, RunwayAxis, Stand, Strip, USUAL_RUNWAY_WIDTH_M};
use picture::{Chart, Flat};
use std::path::{Path, PathBuf};

const HEADER_BYTES: usize = 0x2f;
/// The oldest maps do not say how wide their taxiways are.
const USUAL_TAXIWAY_WIDTH_M: f64 = 18.0;
/// The points where runways begin are this far inside.
const RUNWAY_MARGIN_M: f64 = 60.0;
/// An airport of the map and one of the chart are the same.
const SAME_AIRPORT_M: f64 = 3000.0;

/// Those of the map this chart is of, and the folder of that map. Reads many files: not from the interface's thread.
pub fn of_chart(chart: &Chart) -> Option<(PathBuf, Vec<Plan>)> {
    let maps = installations().into_iter().flat_map(|folder| std::fs::read_dir(folder.join("Mods/terrains")).into_iter().flatten().flatten());
    let read = maps.map(|map| (map.path(), plans_in(&map.path().join("AirfieldsTaxiways"))));
    // every map counts its metres from its own origin: that whose airports are where the chart has them is the right one
    let known_count = |plans: &[Plan]| chart.airfields.iter().filter(|airfield| plans.iter().any(|plan| is_near(plan, airfield.position))).count();
    let counted = read.map(|(map, plans)| (known_count(&plans), map, plans));
    let best = counted.max_by_key(|(count, ..)| *count).filter(|(count, ..)| *count * 3 > chart.airfields.len());
    best.map(|(_, map, plans)| (map, plans))
}

fn is_near(plan: &Plan, place: Flat) -> bool {
    plan.runways.iter().any(|axis| distance_m(axis.threshold, place) < SAME_AIRPORT_M)
}

fn plans_in(folder: &Path) -> Vec<Plan> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let wanted = files.filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("rn5")));
    wanted.filter_map(|path| parse(&std::fs::read(path).ok()?)).collect()
}

/// Reads what it is asked, and nothing past the end.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    pub fn number(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize)
    }

    fn real(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?)).filter(|value| value.is_finite())
    }

    pub fn text(&mut self) -> Option<String> {
        // no name is that long: it is no text
        let length = self.number().filter(|&length| length < 1000)?;
        Some(String::from_utf8_lossy(self.take(length)?).into_owned())
    }

    /// Of items that all have this size.
    pub fn skip_list(&mut self, item_bytes: usize) -> Option<()> {
        let bytes = self.number()?.checked_mul(item_bytes)?;
        self.take(bytes).map(|_| ())
    }

    pub fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.number()?;
        (0..count).map(|_| item(self)).collect()
    }
}

/// None when it is not such a file, or a damaged one.
fn parse(bytes: &[u8]) -> Option<Plan> {
    let mut file = Reader(bytes);
    file.take(HEADER_BYTES)?.windows(7).find(|name| *name == b"rn5file")?;
    let _version = file.number()?;
    let road_kinds = file.list(Reader::text)?;
    let node_kinds = file.list(Reader::text)?;
    let mut ends = Vec::new();
    let mut strips = file.list(|file| {
        let (_, _, kind) = (file.number()?, file.number()?, file.number()?);
        // the two nodes it joins, by which side of each, and nothing
        let [from, _, to, _, _] = [file.number()?, file.number()?, file.number()?, file.number()?, file.number()?];
        // north, height, east
        let line = file.list(|file| {
            let (north_m, _, east_m) = (file.real()?, file.real()?, file.real()?);
            Some([east_m, north_m])
        })?;
        // the same curve in polynomials, then lengths along it
        file.skip_list(64)?;
        file.take(4)?;
        file.skip_list(20)?;
        file.take(12)?;
        let kind = road_kinds.get(kind)?;
        let is_runway = kind.starts_with("runway") || kind == "vpp";
        ends.push([from, to]);
        Some(Strip { line, joins: [false; 2], width_m: width_m(kind).unwrap_or(if is_runway { USUAL_RUNWAY_WIDTH_M } else { USUAL_TAXIWAY_WIDTH_M }), is_runway })
    })?;
    let mut road_counts = Vec::new();
    let nodes = file.list(|file| {
        let (_, _, kind) = (file.number()?, file.number()?, file.number()?);
        road_counts.push(file.number()?);
        file.take(road_counts.last()?.checked_mul(4)?)?;
        // from the axes of the node to those of the map; the last of its four rows is where it is
        file.take(12 * 8)?;
        let (north_m, _, east_m, _) = (file.real()?, file.real()?, file.real()?, file.real()?);
        // the way back
        file.take(16 * 8)?;
        let name = file.text()?;
        // how far each runway is
        file.skip_list(8)?;
        Some((node_kinds.get(kind)?.as_str(), name, [east_m, north_m]))
    })?;
    for (strip, nodes) in strips.iter_mut().zip(ends) {
        strip.joins = nodes.map(|node| road_counts.get(node).is_some_and(|&count| count > 1));
    }
    let is_runway_end = |kind: &str| kind.starts_with("rwy_point") || kind.starts_with("stand_vpp");
    let (ends, others): (Vec<_>, Vec<_>) = nodes.into_iter().filter(|(_, name, _)| !name.is_empty()).partition(|(kind, ..)| is_runway_end(kind));
    // "1#05" is the first of several ways onto runway 05
    let ends: Vec<(String, Flat)> = ends.into_iter().map(|(_, name, place)| (name.rsplit('#').next().unwrap_or_default().to_string(), place)).collect();
    let runway_width_m = strips.iter().filter(|strip| strip.is_runway).map(|strip| strip.width_m).fold(0.0, f64::max);
    Some(Plan {
        runways: runways(&ends, if runway_width_m > 0.0 { runway_width_m } else { USUAL_RUNWAY_WIDTH_M }),
        stands: others.into_iter().map(|(_, name, position)| Stand { name, position }).collect(),
        strips,
    })
}

/// "taxiway_12_5m" is 12.5 m wide.
fn width_m(kind: &str) -> Option<f64> {
    let (_, size) = kind.split_once('_')?;
    let size = size.split_once('m').map(|(size, _)| size)?;
    size.replace('_', ".").parse().ok().filter(|width_m| (3.0..200.0).contains(width_m))
}

fn runways(ends: &[(String, Flat)], width_m: f64) -> Vec<RunwayAxis> {
    let mut axes: Vec<RunwayAxis> = Vec::new();
    for (name, place) in ends {
        let Some(opposite) = opposite_of(name) else { continue };
        let others = ends.iter().filter(|(other, _)| *other == opposite).map(|(_, there)| *there);
        let Some(there) = others.min_by(|a, b| distance_m(*a, *place).total_cmp(&distance_m(*b, *place))) else { continue };
        if axes.iter().any(|axis| axis.name == *name) {
            continue;
        }
        let bearing_deg = picture::geometry::bearing_deg(*place, there);
        axes.push(RunwayAxis { name: name.clone(), threshold: offset(*place, bearing_deg, -RUNWAY_MARGIN_M), end: offset(there, bearing_deg, RUNWAY_MARGIN_M), width_m });
    }
    axes
}

/// "05L" is "23R" from the other end.
fn opposite_of(name: &str) -> Option<String> {
    let digits = name.trim_end_matches(|letter: char| !letter.is_ascii_digit());
    let number: u32 = digits.parse().ok().filter(|number| (1..=36).contains(number))?;
    let side = match &name[digits.len()..] {
        "L" => "R",
        "R" => "L",
        other => other,
    };
    Some(format!("{:02}{side}", (number + 17) % 36 + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small file in the manner of DCS's: a runway from west to east, and a stand north of it.
    fn file() -> Vec<u8> {
        let mut bytes = vec![0; 0x24];
        bytes.extend(b"t5::rn5file");
        let number = |bytes: &mut Vec<u8>, value: u32| bytes.extend(value.to_le_bytes());
        let text = |bytes: &mut Vec<u8>, value: &str| {
            bytes.extend((value.len() as u32).to_le_bytes());
            bytes.extend(value.as_bytes());
        };
        number(&mut bytes, 0);
        for kinds in [["runway_65m", "taxiway_12_5m"], ["rwy_point_takeoff_landing", "stand_22x26m"]] {
            number(&mut bytes, 2);
            kinds.iter().for_each(|kind| text(&mut bytes, kind));
        }
        number(&mut bytes, 2);
        for (kind, places) in [(0, [[10.0, 0.0], [10.0, 3000.0]]), (1, [[10.0, 1500.0], [400.0, 1500.0]])] {
            [0, 0, kind, 0, 0, 0, 0, 0, 2].into_iter().for_each(|value| number(&mut bytes, value));
            places.iter().flat_map(|[north_m, east_m]| [*north_m, 55.0, *east_m]).for_each(|value: f64| bytes.extend(value.to_le_bytes()));
            number(&mut bytes, 1);
            bytes.extend([0; 64 + 4]);
            number(&mut bytes, 1);
            bytes.extend([0; 20 + 12]);
        }
        number(&mut bytes, 3);
        for (kind, name, place) in [(0, "1#09", [10.0, 0.0]), (0, "27", [10.0, 3000.0]), (1, "49", [400.0, 1500.0])] {
            [0, 0, kind, 1, 7].into_iter().for_each(|value| number(&mut bytes, value));
            bytes.extend([0; 12 * 8]);
            [place[0], 55.0, place[1], 1.0].into_iter().for_each(|value: f64| bytes.extend(value.to_le_bytes()));
            bytes.extend([0; 16 * 8]);
            text(&mut bytes, name);
            number(&mut bytes, 1);
            bytes.extend([0; 8]);
        }
        bytes
    }

    #[test]
    fn a_file_gives_its_runways_taxiways_and_stands() {
        let plan = parse(&file()).unwrap();
        assert_eq!(plan.strips.iter().map(|strip| (strip.width_m, strip.is_runway, strip.line[1])).collect::<Vec<_>>(), [(65.0, true, [3000.0, 10.0]), (12.5, false, [1500.0, 400.0])]);
        assert_eq!(plan.stands, [Stand { name: "49".into(), position: [1500.0, 400.0] }]);
        let axes: Vec<(&str, f64, f64)> = plan.runways.iter().map(|axis| (axis.name.as_str(), axis.threshold[0].round(), axis.end[0].round())).collect();
        assert_eq!(axes, [("09", -60.0, 3060.0), ("27", 3060.0, -60.0)]);
    }

    #[test]
    fn a_damaged_file_gives_nothing() {
        let whole = file();
        assert!((0..whole.len()).all(|length| parse(&whole[..length]).is_none()));
        let mut absurd = whole.clone();
        absurd[HEADER_BYTES + 4..HEADER_BYTES + 8].fill(0xff);
        assert!(parse(&absurd).is_none());
    }

    #[test]
    fn a_runway_has_another_name_from_its_other_end() {
        let names = ["05", "18", "36", "09L", "27R", "01C", "X", "40"].map(opposite_of);
        assert_eq!(names, ["23", "36", "18", "27R", "09L", "19C", "", ""].map(|name| (!name.is_empty()).then(|| name.to_string())));
    }

    /// `cargo test -p wavectrl plans_installed -- --ignored --nocapture`
    #[test]
    #[ignore = "needs DCS on this computer"]
    fn the_plans_installed_here() {
        for map in installations().into_iter().flat_map(|folder| std::fs::read_dir(folder.join("Mods/terrains")).unwrap().flatten()) {
            let folder = map.path().join("AirfieldsTaxiways");
            let start = std::time::Instant::now();
            let file_count = std::fs::read_dir(&folder).unwrap().flatten().filter(|file| file.path().extension().is_some_and(|extension| extension == "rn5")).count();
            let plans = plans_in(&folder);
            let count = |of: fn(&Plan) -> usize| plans.iter().map(of).sum::<usize>();
            println!("{:?}: {} of {file_count} files in {:?}, {} runway ends, {} stands", map.file_name(), plans.len(), start.elapsed(), count(|plan| plan.runways.len()), count(|plan| plan.stands.len()));
            assert_eq!(plans.len(), file_count);
        }
    }
}
