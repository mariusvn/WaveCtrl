//! The frequencies of airfields, as DCS itself has them: read from the maps installed on this computer, never copied into the program.
//! Without DCS there is nothing to propose.

use picture::{Chart, geometry};
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

/// An airfield and the frequencies that most aircraft can tune, in MHz.
#[derive(Clone, PartialEq, Debug)]
pub struct Tower {
    pub name: String,
    /// UHF, then VHF.
    pub frequencies: Vec<String>,
}

/// One entry of a radio file.
#[derive(Debug, PartialEq)]
struct Entry {
    /// The name of the airfield, then what pilots call it: they differ now and then.
    names: Vec<String>,
    frequencies: Vec<String>,
}

/// Those of the map of this chart, the nearest to its main airfield first. Reads files: not from the interface's thread.
pub fn of_chart(chart: &Chart) -> Vec<Tower> {
    let maps = installations().into_iter().flat_map(|folder| std::fs::read_dir(folder.join("Mods/terrains")).into_iter().flatten().flatten());
    let files = maps.filter_map(|map| radio_file(&map.path()));
    // the names of the maps are not ours: that which has the airfields of the chart is the right one
    let read = files.map(|text| entries(&text));
    let best = read.max_by_key(|entries| entries.iter().filter(|entry| airfield_of(chart, entry).is_some()).count());
    towers(chart, best.unwrap_or_default())
}

/// "Radio.lua" or "radio.lua", from one map to another.
fn radio_file(map: &Path) -> Option<String> {
    let mut files = std::fs::read_dir(map).ok()?.flatten();
    let file = files.find(|file| file.file_name().eq_ignore_ascii_case("radio.lua"))?;
    Some(String::from_utf8_lossy(&std::fs::read(file.path()).ok()?).into_owned())
}

/// A chart of ours has the names of the real world, DCS its own spelling of them.
fn plain(name: &str) -> String {
    name.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn airfield_of<'a>(chart: &'a Chart, entry: &Entry) -> Option<&'a picture::chart::Airfield> {
    let names: Vec<String> = entry.names.iter().map(|name| plain(name)).filter(|name| !name.is_empty()).collect();
    chart.airfields.iter().find(|airfield| names.contains(&plain(&airfield.name)))
}

fn towers(chart: &Chart, entries: Vec<Entry>) -> Vec<Tower> {
    let main = chart.airfields.first().map(|airfield| airfield.position);
    let mut placed: Vec<(f64, Tower)> = Vec::new();
    for entry in entries.into_iter().filter(|entry| !entry.frequencies.is_empty()) {
        let airfield = airfield_of(chart, &entry);
        // those that the chart does not know come last, by name
        let distance_m = airfield.zip(main).map_or(f64::INFINITY, |(airfield, main)| geometry::distance_m(airfield.position, main));
        let name = airfield.map_or_else(|| entry.names[0].replace('_', " "), |airfield| airfield.name.clone());
        match placed.iter_mut().find(|(_, tower)| tower.name == name) {
            // some have several radios
            Some((_, tower)) => entry.frequencies.into_iter().for_each(|frequency| {
                if !tower.frequencies.contains(&frequency) {
                    tower.frequencies.push(frequency);
                }
            }),
            None => placed.push((distance_m, Tower { name, frequencies: entry.frequencies })),
        }
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    placed.into_iter().map(|(_, tower)| tower).collect()
}

/// Reads what it needs of the Lua: `radioId`, a name in `callsign`, and `[UHF] = {MODULATIONTYPE_AM, 250000000.0}` in `frequency`. The name of
/// the airfield is in the comment above.
fn entries(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut parts = text.split("radioId");
    let mut before = parts.next().unwrap_or_default();
    for part in parts {
        let comment = before.lines().rev().find_map(|line| line.trim().strip_prefix("--")).map(|name| name.trim().to_string());
        let callsign = part.split_once("_(\"").and_then(|(_, rest)| rest.split_once('"')).map(|(name, _)| name.to_string());
        let names: Vec<String> = comment.into_iter().chain(callsign).filter(|name| !name.is_empty()).collect();
        let bands = part.split_once("frequency").and_then(|(_, rest)| rest.split_once(';')).map_or("", |(bands, _)| bands);
        let frequency = |band: &str| {
            let (_, rest) = bands.split_once(&format!("[{band}]"))?;
            let (_, number) = rest.split_once('{')?.1.split_once('}')?.0.rsplit_once(',')?;
            let mhz = number.trim().parse::<f64>().ok()? / 1e6;
            (1.0..=1000.0).contains(&mhz).then(|| format!("{mhz:.3}"))
        };
        // HF and the low VHF of helicopters are typed by who needs them
        let frequencies = ["UHF", "VHF_HI"].into_iter().filter_map(frequency).collect();
        if !names.is_empty() {
            entries.push(Entry { names, frequencies });
        }
        before = part;
    }
    entries
}

/// Where the user says that DCS is: nowhere else is looked at then.
static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Only there from now on; none: where it usually is.
pub fn look_in(folder: Option<PathBuf>) {
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = folder;
}

/// Where the user says that it is, else where DCS says it is, then where it usually is.
pub fn installations() -> Vec<PathBuf> {
    if let Some(chosen) = &*CHOSEN.read().unwrap_or_else(PoisonError::into_inner) {
        return Some(chosen.clone()).filter(|folder| folder.is_dir()).into_iter().collect();
    }
    let mut folders: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        folders.extend(["DCS World", "DCS World OpenBeta", "DCS World Server"].into_iter().filter_map(registered));
        folders.extend([r"C:\Program Files\Eagle Dynamics\DCS World", r"C:\Program Files (x86)\Steam\steamapps\common\DCSWorld"].map(PathBuf::from));
    }
    folders.retain(|folder| folder.is_dir());
    folders.dedup();
    folders
}

#[cfg(windows)]
fn registered(product: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(&format!(r"Software\Eagle Dynamics\{product}")), wide("Path"));
    let mut path = [0u16; 1024];
    let mut length_bytes = size_of_val(&path) as u32;
    // SAFETY: both names end with a zero, and `length_bytes` is the room there is in `path`
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), path.as_mut_ptr().cast(), &mut length_bytes) };
    let length = path.iter().position(|&unit| unit == 0)?;
    (result == 0 && length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..length])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::chart::{Airfield, Pattern, Runway};

    /// In the manner of DCS's files, with names of our own.
    const FILE: &str = r#"
radio = {
	{
		-- Far_Field
		radioId = 'airfield1_0';
		callsign = {{["common"] = {_("Farfield"), "Farfield"}}};
		frequency = {[HF] = {MODULATIONTYPE_AM, 4025000.000000}, [UHF] = {MODULATIONTYPE_AM, 250500000.000000}, [VHF_HI] = {MODULATIONTYPE_AM, 122200000.000000}};
	};
	{
		-- Home
		radioId = 'airfield2_0';
		callsign = {{["nato"] = {_("Homeplate"), "Homeplate"}}};
		frequency = {[UHF] = {MODULATIONTYPE_AM, 360100000.000000}, [VHF_LOW] = {MODULATIONTYPE_AM, 38700000.000000}};
	};
	{
		-- Home
		radioId = 'airfield2_1';
		callsign = {{["nato"] = {_("Homeplate"), "Homeplate"}}};
		frequency = {[VHF_HI] = {MODULATIONTYPE_AM, 122100000.000000}, [UHF] = {MODULATIONTYPE_AM, 360100000.000000}};
	};
	{
		-- Unknown_Strip
		radioId = 'airfield3_0';
		callsign = {{["common"] = {_("Strip"), "Strip"}}};
		frequency = {[UHF] = {MODULATIONTYPE_AM, 251000000.000000}};
	};
	{
		-- Silent
		radioId = 'airfield4_0';
		frequency = {[UHF] = {MODULATIONTYPE_AM
"#;

    fn chart() -> Chart {
        let airfield = |name: &str, east_m: f64| Airfield {
            name: name.into(),
            code: String::new(),
            position: [east_m, 0.0],
            elevation_ft: 0.0,
            runway: Runway { name: "05".into(), true_heading_deg: 50.0, length_ft: 9000.0, glide_path_deg: 3.0, decision_altitude_ft: 200.0 },
            other_runways: Vec::new(),
            pattern: Pattern::default(),
        };
        Chart { airfields: vec![airfield("Home", 0.0), airfield("Far-Field", 90_000.0)], ..Chart::default() }
    }

    #[test]
    fn the_main_airfield_comes_first_with_all_its_frequencies() {
        let towers = towers(&chart(), entries(FILE));
        let shown: Vec<(&str, Vec<&str>)> = towers.iter().map(|tower| (tower.name.as_str(), tower.frequencies.iter().map(String::as_str).collect())).collect();
        assert_eq!(shown, [("Home", vec!["360.100", "122.100"]), ("Far-Field", vec!["250.500", "122.200"]), ("Unknown Strip", vec!["251.000"])]);
    }

    #[test]
    fn what_is_no_radio_file_gives_nothing() {
        for text in ["", "radioId", "radioId radioId = frequency [UHF] = {;", "frequency"] {
            assert!(towers(&chart(), entries(text)).is_empty(), "{text}");
        }
    }

    /// `cargo test -p wavectrl installed -- --ignored --nocapture`
    #[test]
    #[ignore = "needs DCS on this computer"]
    fn the_maps_installed_here() {
        for theatre in ["syria", "caucasus"] {
            let text = std::fs::read_to_string(format!("{}/data/theatres/{theatre}.ron", env!("CARGO_MANIFEST_DIR"))).unwrap();
            #[derive(serde::Deserialize)]
            struct Theatre {
                chart: Chart,
            }
            let chart = ron::from_str::<Theatre>(&text).unwrap().chart.from_nautical();
            let towers = of_chart(&chart);
            let known = towers.iter().filter(|tower| chart.airfields.iter().any(|airfield| airfield.name == tower.name)).count();
            println!("{theatre}: {} airfields, {known} of the {} of the chart; first {:?}", towers.len(), chart.airfields.len(), towers.iter().take(3).collect::<Vec<_>>());
            println!("  not found: {:?}", towers.iter().filter(|tower| !chart.airfields.iter().any(|airfield| airfield.name == tower.name)).map(|tower| tower.name.as_str()).collect::<Vec<_>>());
        }
    }
}
