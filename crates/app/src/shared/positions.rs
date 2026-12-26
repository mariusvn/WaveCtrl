//! The posts that a session proposes: those of the program for a theatre it knows, those of the user's group, else what the map has.

use crate::control::dcs_towers::Tower;
use picture::{Chart, Position, PositionKind, Positions, Procedures};

const NEVADA: &str = include_str!("../../data/positions/nevada.ron");
/// Airfields that get a tower and an approach, the nearest to the side first.
const AIRFIELDS: usize = 6;

/// `towers`: the frequencies of the airfields, when DCS is on this computer.
pub fn first_positions(chart: &Chart, procedures: Option<&Procedures>, towers: &[Tower]) -> Positions {
    let of_group = procedures.filter(|procedures| procedures.is_for(chart) && !procedures.positions.is_empty());
    let mut found = match of_group {
        Some(procedures) => Positions { positions: procedures.positions.clone(), areas: procedures.areas.clone() }.on(chart),
        None if chart.name == "Nevada" => ron::from_str::<Positions>(NEVADA).expect("the positions are tested").on(chart),
        None if !chart.sectors.is_empty() => of_sectors(chart),
        None => of_airfields(chart),
    };
    for position in found.positions.iter_mut().filter(|position| position.frequency.is_empty() && !position.airfield.is_empty()) {
        // the tower alone: nothing says which one is that of the others
        let is_tower = position.kind == PositionKind::Airfield && (position.code.ends_with('T') || position.name.ends_with("Tower"));
        if let Some(frequency) = towers.iter().find(|tower| is_tower && tower.name == position.airfield).and_then(|tower| tower.frequencies.first()) {
            position.frequency.clone_from(frequency);
        }
    }
    found
}

fn of_sectors(chart: &Chart) -> Positions {
    let airfield_of = |name: &str| chart.airfields.iter().find(|airfield| name.starts_with(&airfield.name)).map(|airfield| airfield.name.clone()).unwrap_or_default();
    let codes: Vec<String> = chart.sectors.iter().map(|sector| sector.code.clone()).collect();
    let position = |sector: &picture::chart::Sector| Position {
        code: sector.code.clone(),
        name: sector.name.clone(),
        frequency: sector.frequency.clone(),
        kind: if sector.name.contains("Tower") { PositionKind::Airfield } else { PositionKind::Radar },
        airfield: airfield_of(&sector.name),
        covered_by: codes.iter().filter(|code| **code != sector.code).cloned().collect(),
    };
    Positions { positions: chart.sectors.iter().map(position).collect(), areas: Vec::new() }
}

/// "Incirlik" is IN, else IC, IR… until one is free.
fn letters_of(name: &str, end: char, taken: &[Position]) -> String {
    let letters: Vec<char> = name.to_uppercase().chars().filter(char::is_ascii_alphabetic).collect();
    let first = letters.first().copied().unwrap_or('X');
    let free = |code: &String| !taken.iter().any(|position| position.code == *code);
    let short = std::iter::once(format!("{first}{end}")).chain(letters.iter().skip(1).map(|second| format!("{first}{second}{end}")));
    short.chain((1..=9).map(|number| format!("{first}{number}{end}"))).find(free).unwrap_or_else(|| format!("X{}{end}", taken.len() % 10))
}

fn of_airfields(chart: &Chart) -> Positions {
    let mut positions: Vec<Position> = Vec::new();
    let everywhere = ["CTR".to_string(), "AD".to_string()];
    for airfield in chart.airfields.iter().take(AIRFIELDS) {
        let approach = letters_of(&airfield.name, 'A', &positions);
        let tower = Position {
            code: letters_of(&airfield.name, 'T', &positions),
            name: format!("{} Tower", airfield.name),
            kind: PositionKind::Airfield,
            airfield: airfield.name.clone(),
            covered_by: vec![approach.clone(), everywhere[0].clone()],
            ..Position::default()
        };
        let approach = Position { code: approach, name: format!("{} Approach", airfield.name), airfield: airfield.name.clone(), covered_by: vec![everywhere[0].clone()], ..Position::default() };
        positions.extend([tower, approach]);
    }
    let centre = |code: &str, name: &str, kind, covered_by: &[String]| Position { code: code.into(), name: name.into(), kind, covered_by: covered_by.to_vec(), ..Position::default() };
    positions.push(centre("CTR", "Centre", PositionKind::Radar, &[]));
    positions.push(centre("RC", "Range Control", PositionKind::Range, &everywhere[..1]));
    positions.push(centre("AD", "Air Defence", PositionKind::Radar, &[]));
    Positions { positions, areas: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_posts_of_nevada_hold_together() {
        let chart = Chart { name: "Nevada".into(), origin_latitude: 36.24, origin_longitude: -115.03, ..Chart::default() };
        let Positions { positions, areas } = first_positions(&chart, None, &[]);
        let has = |code: &str| positions.iter().any(|position| position.code == code);
        assert!(positions.iter().all(|position| position.covered_by.iter().all(|code| has(code) && *code != position.code)));
        assert!(areas.len() == 55 && areas.iter().all(|area| has(&area.holder) && area.owner == area.holder && area.middle().is_some()));
        // Creech is where its ranges are, and not in those of the others
        let creech = chart.place_of([-115.673, 36.587]);
        assert!(!areas.iter().any(|area| area.name == "R-61A" && area.contains(creech, None)));
        let inside = |name: &str, longitude: f64, latitude: f64| areas.iter().find(|area| area.name == name).unwrap().contains(chart.place_of([longitude, latitude]), Some(20_000.0));
        assert!(inside("R-61A", -115.5, 37.15) && inside("COYOTE A", -115.6, 37.4) && !inside("COYOTE A", -115.5, 37.15));
    }

    #[test]
    fn any_map_has_posts_with_codes_of_their_own() {
        for theatre in ["Incirlik", "Akrotiri", "Beirut", "Aleppo", "Adana", "Abu"] {
            assert!(!letters_of(theatre, 'T', &[]).is_empty());
        }
        let airfield = |name: &str| picture::chart::Airfield {
            name: name.into(),
            code: String::new(),
            position: [0.0, 0.0],
            elevation_ft: 0.0,
            runway: picture::chart::Runway { name: "09".into(), true_heading_deg: 90.0, length_ft: 9000.0, glide_path_deg: 3.0, decision_altitude_ft: 200.0 },
            other_runways: Vec::new(),
            pattern: Default::default(),
        };
        let chart = Chart { airfields: ["Akrotiri", "Adana", "Aleppo", "Abu al-Duhur", "An Nasiriyah", "Al-Dumayr", "Beirut"].map(airfield).to_vec(), ..Chart::default() };
        let towers = [Tower { name: "Adana".into(), frequencies: vec!["250.300".into(), "121.100".into()] }];
        let Positions { positions, .. } = first_positions(&chart, None, &towers);
        let mut codes: Vec<&str> = positions.iter().map(|position| position.code.as_str()).collect();
        assert_eq!(codes.len(), 2 * AIRFIELDS + 3);
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), positions.len(), "{codes:?}");
        assert!(positions.iter().any(|position| position.name == "Adana Tower" && position.frequency == "250.300"));
        assert!(positions.iter().all(|position| position.covered_by.iter().all(|code| codes.contains(&code.as_str()))));
    }
}
