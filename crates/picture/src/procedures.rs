//! What a group agreed on for the airports it flies from: its points, its ways in and out, its circuits and its radio channels. Read from
//! a file of the user's (`docs/FORMATS.md`) and added to the chart: such documents are often private, and none is in the program.

use crate::chart::{Chart, Point};
use crate::geometry::{METRES_PER_NM, distance_m, offset};
use crate::{Area, BreakSide, Flat, Position};
use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Procedures {
    pub name: String,
    /// Of the radials, east is positive: that of the stations, which charts keep for years.
    pub variation_deg: f64,
    pub stations: Vec<Beacon>,
    pub points: Vec<Fix>,
    /// Ways from point to point, by their names.
    pub routes: Vec<Vec<String>>,
    pub circuits: Vec<Circuit>,
    pub channels: Vec<Channel>,
    /// Those who work together, instead of the program's own list; empty: that one.
    pub positions: Vec<Position>,
    /// Same, for the areas that they hold.
    pub areas: Vec<Area>,
}

/// A place that radials are counted from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Beacon {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fix {
    pub name: String,
    /// The name of a station.
    pub from: String,
    /// Magnetic.
    pub radial_deg: f64,
    pub distance_nm: f64,
    /// As it is written under the name: "4,000", "9,500+".
    #[serde(default)]
    pub altitude: String,
}

/// Of an overhead pattern.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circuit {
    /// "KLSV".
    pub airfield: String,
    /// Above the sea.
    pub altitude_ft: f64,
    pub initial_nm: f64,
    /// Where the breaks go, whatever the runway: 270 for the west.
    pub break_towards_deg: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    /// On the pilots' radios: "push 4".
    pub number: u8,
    pub name: String,
    /// MHz, UHF first.
    pub frequencies: Vec<String>,
}

/// A file about airports farther than this from those of the chart is for another map.
const SAME_PLACE_M: f64 = 10.0 * METRES_PER_NM;

impl Procedures {
    pub fn read(text: &str) -> Result<Procedures, String> {
        let procedures: Procedures = ron::from_str(text).map_err(|e| e.to_string())?;
        for fix in &procedures.points {
            if !procedures.stations.iter().any(|station| station.name == fix.from) {
                return Err(format!("{}: no station is called {}", fix.name, fix.from));
            }
        }
        for name in procedures.routes.iter().flatten() {
            if !procedures.points.iter().any(|fix| fix.name == *name) {
                return Err(format!("no point is called {name}"));
            }
        }
        Ok(procedures)
    }

    /// Whether they are about this map.
    pub fn is_for(&self, chart: &Chart) -> bool {
        let is_near = |station: &Beacon| chart.airfields.iter().any(|airfield| distance_m(airfield.position, place_of(chart, station)) < SAME_PLACE_M);
        self.stations.iter().any(is_near)
    }

    /// Adds them to a chart that is where the recording has it. Twice does no more than once.
    pub fn apply(&self, chart: &mut Chart) {
        if !self.is_for(chart) {
            return;
        }
        for fix in &self.points {
            let Some(station) = self.stations.iter().find(|station| station.name == fix.from) else { continue };
            // radials are those of the Earth, not of the flat map
            let turn_deg = chart.placement.turn_deg(chart.on_chart(station.latitude, station.longitude));
            let position = offset(place_of(chart, station), fix.radial_deg + self.variation_deg + turn_deg, fix.distance_nm * METRES_PER_NM);
            chart.points.retain(|point| point.name != fix.name);
            chart.points.push(Point { name: fix.name.clone(), position, altitude: fix.altitude.clone() });
        }
        for leg in self.routes.iter().flat_map(|route| route.windows(2)) {
            let leg = (leg[0].clone(), leg[1].clone());
            if !chart.airways.contains(&leg) {
                chart.airways.push(leg);
            }
        }
        for circuit in &self.circuits {
            for airfield in chart.airfields.iter_mut().filter(|airfield| airfield.code == circuit.airfield) {
                airfield.pattern.height_ft = (circuit.altitude_ft - airfield.elevation_ft).max(500.0);
                airfield.pattern.initial_nm = circuit.initial_nm;
                airfield.pattern.break_towards_deg = Some(circuit.break_towards_deg);
                airfield.pattern.side = side_towards(circuit.break_towards_deg, airfield.runway.true_heading_deg);
            }
        }
    }
}

fn place_of(chart: &Chart, station: &Beacon) -> Flat {
    chart.placement.on_map(chart.on_chart(station.latitude, station.longitude))
}

/// Which way to turn from this heading to break towards there.
pub(crate) fn side_towards(towards_deg: f64, heading_deg: f64) -> BreakSide {
    if (towards_deg - heading_deg).rem_euclid(360.0) < 180.0 { BreakSide::Right } else { BreakSide::Left }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Airfield, Pattern, Runway, RunwayEnd};
    use crate::geometry::distance_nm;

    /// With names of our own: a station at the origin of the chart, 10 degrees of variation.
    const FILE: &str = r#"(
        name: "Test group",
        variation_deg: 10.0,
        stations: [(name: "HOM", latitude: 36.0, longitude: -115.0)],
        points: [(name: "NORTH", from: "HOM", radial_deg: 350.0, distance_nm: 12.0, altitude: "9,500+"), (name: "EAST", from: "HOM", radial_deg: 80.0, distance_nm: 5.0)],
        routes: [["NORTH", "EAST"]],
        circuits: [(airfield: "KHOM", altitude_ft: 3500.0, initial_nm: 4.0, break_towards_deg: 270.0)],
        channels: [(number: 4, name: "Home Tower", frequencies: ["327.000", "132.550"])],
    )"#;

    /// What `docs/FORMATS.md` shows is what people copy.
    #[test]
    fn the_example_of_the_page_can_be_read() {
        let page = include_str!("../../../docs/FORMATS.md").replace('\r', "");
        let example = page.split("## Local procedures").nth(1).unwrap().split("```").nth(1).unwrap();
        let read = Procedures::read(example.trim_start_matches("text")).unwrap();
        assert_eq!((read.positions.len(), read.positions[0].frequencies().count(), read.areas[0].holder.as_str()), (2, 2, "RC"));
    }

    fn chart(origin_longitude: f64) -> Chart {
        let runway = |name: &str, true_heading_deg| Runway { name: name.into(), true_heading_deg, length_ft: 10_000.0, glide_path_deg: 3.0, decision_altitude_ft: 200.0 };
        let airfield = Airfield {
            name: "Home".into(),
            code: "KHOM".into(),
            position: [0.0, 0.0],
            elevation_ft: 1870.0,
            runway: runway("03", 41.0),
            other_runways: vec![RunwayEnd { centre: [0.0, 0.0], runway: runway("21", 221.0) }],
            pattern: Pattern::default(),
        };
        Chart { origin_latitude: 36.0, origin_longitude, airfields: vec![airfield], ..Chart::default() }
    }

    #[test]
    fn points_ways_and_circuits_go_on_the_chart_once() {
        let procedures = Procedures::read(FILE).unwrap();
        let mut chart = chart(-115.0);
        procedures.apply(&mut chart);
        procedures.apply(&mut chart);
        assert_eq!((chart.points.len(), chart.airways.len()), (2, 1));
        // magnetic 350 is the true north here
        let north = &chart.points[0];
        assert!(distance_nm(north.position, [0.0, 12.0 * METRES_PER_NM]) < 0.01, "{north:?}");
        assert!(distance_nm(chart.points[1].position, [5.0 * METRES_PER_NM, 0.0]) < 0.01);
        let airfield = &mut chart.airfields[0];
        assert_eq!((airfield.pattern.height_ft, airfield.pattern.initial_nm, airfield.pattern.side), (1630.0, 4.0, BreakSide::Left));
        // still towards the west from the other end
        airfield.use_runway("21");
        assert_eq!(airfield.pattern.side, BreakSide::Right);
    }

    #[test]
    fn they_leave_other_maps_alone() {
        let mut elsewhere = chart(41.0);
        Procedures::read(FILE).unwrap().apply(&mut elsewhere);
        assert_eq!(elsewhere, chart(41.0));
    }

    #[test]
    fn a_wrong_name_is_told() {
        assert!(Procedures::read(&FILE.replace("from: \"HOM\", radial_deg: 80", "from: \"HUM\", radial_deg: 80")).unwrap_err().contains("HUM"));
        assert!(Procedures::read(&FILE.replace("[\"NORTH\", \"EAST\"]", "[\"NORTH\", \"WEST\"]")).unwrap_err().contains("WEST"));
    }
}
