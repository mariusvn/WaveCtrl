//! The published chart of a theatre: what is drawn under the traffic. Read from a data file (`crates/app/data/georgia.ron`).
//! Positions in the file are nautical miles east and north of the origin; `Chart::from_nautical` turns them into flat metres.

use crate::{BreakSide, Flat};
use crate::geometry::METRES_PER_NM;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub name: String,
    /// Latitude and longitude of the flat origin, to display coordinates only.
    pub origin_latitude: f64,
    pub origin_longitude: f64,
    /// East is positive: a magnetic bearing is the true one minus this.
    pub variation_deg: f64,
    pub bullseye: Option<Flat>,
    /// What pilots call it, when it has a name of its own.
    pub bullseye_name: String,
    /// Closed polygon of the sea.
    pub sea: Vec<Flat>,
    /// The part of it that is a coast, drawn as a line.
    pub coast: Vec<Flat>,
    pub airfields: Vec<Airfield>,
    pub points: Vec<Point>,
    pub beacons: Vec<Flat>,
    /// Pairs of names of `points`.
    pub airways: Vec<(String, String)>,
    pub sectors: Vec<Sector>,
    /// Areas and the lowest level a controller may give there, in hundreds of feet.
    pub minimum_areas: Vec<MinimumArea>,
    /// Radars of airfields, which are not objects of a recording.
    pub airfield_radars: Vec<AirfieldRadar>,
    /// Where the recording has it; not in the file.
    #[serde(skip)]
    pub placement: crate::Placement,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Airfield {
    pub name: String,
    /// "KBL".
    pub code: String,
    pub position: Flat,
    pub elevation_ft: f64,
    pub runway: Runway,
    /// Usual one when the file says nothing.
    #[serde(default)]
    pub pattern: Pattern,
}

/// The military overhead pattern of the runway in use (`crate::pattern`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pattern {
    /// Above the airfield.
    pub height_ft: f64,
    pub side: BreakSide,
    /// From the threshold back to the initial point.
    pub initial_nm: f64,
    /// Between two aircraft of one formation.
    pub break_interval_s: f64,
}

impl Default for Pattern {
    fn default() -> Pattern {
        Pattern { height_ft: 1500.0, side: BreakSide::Left, initial_nm: 5.0, break_interval_s: 5.0 }
    }
}

/// The runway in use, seen from its threshold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Runway {
    /// "07".
    pub name: String,
    pub true_heading_deg: f64,
    pub length_ft: f64,
    pub glide_path_deg: f64,
    pub decision_altitude_ft: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub name: String,
    pub position: Flat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sector {
    /// "Senaki Approach".
    pub name: String,
    /// Two letters for the labels: "KC".
    pub code: String,
    /// MHz, as written: "132.000".
    pub frequency: String,
    /// Empty for a neighbour whose limits are not drawn.
    pub limits: Vec<Flat>,
    pub name_position: Flat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MinimumArea {
    pub level: u16,
    pub limits: Vec<Flat>,
    pub label_position: Flat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AirfieldRadar {
    pub name: String,
    pub position: Flat,
    pub mast_m: f64,
}

impl Chart {
    /// From the nautical miles of the data file to flat metres.
    pub fn from_nautical(mut self) -> Chart {
        let in_metres = |position: &mut Flat| *position = position.map(|nm| nm * METRES_PER_NM);
        self.bullseye.iter_mut().for_each(in_metres);
        self.sea.iter_mut().chain(&mut self.coast).chain(&mut self.beacons).for_each(in_metres);
        self.airfields.iter_mut().for_each(|airfield| in_metres(&mut airfield.position));
        self.points.iter_mut().for_each(|point| in_metres(&mut point.position));
        self.airfield_radars.iter_mut().for_each(|radar| in_metres(&mut radar.position));
        for sector in &mut self.sectors {
            sector.limits.iter_mut().chain([&mut sector.name_position]).for_each(in_metres);
        }
        for area in &mut self.minimum_areas {
            area.limits.iter_mut().chain([&mut area.label_position]).for_each(in_metres);
        }
        self
    }

    pub fn point(&self, name: &str) -> Option<Flat> {
        let of_airfield = self.airfields.iter().find(|airfield| airfield.code == name || airfield.name == name).map(|airfield| airfield.position);
        self.points.iter().find(|point| point.name == name).map(|point| point.position).or(of_airfield)
    }

    pub fn sector(&self, code: &str) -> Option<&Sector> {
        self.sectors.iter().find(|sector| sector.code == code)
    }

    /// Latitude and longitude of a flat position, to be read by a person: nothing is computed from them.
    pub fn latitude_longitude(&self, position: Flat) -> [f64; 2] {
        let position = self.placement.on_chart(position);
        let latitude = self.origin_latitude + position[1] / METRES_PER_NM / 60.0;
        [latitude, self.origin_longitude + position[0] / METRES_PER_NM / (60.0 * self.origin_latitude.to_radians().cos())]
    }
}

impl Airfield {
    /// Where a landing aircraft crosses the threshold.
    pub fn threshold(&self) -> Flat {
        crate::geometry::offset(self.position, self.runway.true_heading_deg + 180.0, self.runway.length_ft * crate::geometry::METRES_PER_FOOT / 2.0)
    }

    /// Metres before the threshold (negative once past it) and metres right of the axis, seen from the approaching pilot.
    pub fn along_and_right_of_final(&self, position: Flat) -> [f64; 2] {
        let threshold = self.threshold();
        let (sine, cosine) = self.runway.true_heading_deg.to_radians().sin_cos();
        let [east, north] = [position[0] - threshold[0], position[1] - threshold[1]];
        [-(east * sine + north * cosine), east * cosine - north * sine]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_of_the_final_is_the_pilots_right() {
        let runway = Runway { name: "09".into(), true_heading_deg: 90.0, length_ft: 0.0, glide_path_deg: 3.0, decision_altitude_ft: 200.0 };
        let airfield = Airfield { name: "Test".into(), code: "TST".into(), position: [1000.0, 0.0], elevation_ft: 0.0, runway, pattern: Pattern::default() };
        let [before, right] = airfield.along_and_right_of_final([0.0, -50.0]);
        assert!((before - 1000.0).abs() < 1e-6 && (right - 50.0).abs() < 1e-6);
    }
}
