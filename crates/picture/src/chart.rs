//! The published chart of a theatre: what is drawn under the traffic. Read from a data file (`crates/app/data/georgia.ron`, and
//! `theatres/*.ron` for the real ones).
//! Positions in the file are nautical miles east and north of the origin; `Chart::from_nautical` turns them into flat metres.

use crate::geometry::{METRES_PER_FOOT, METRES_PER_NM, distance_m, offset};
use crate::{BreakSide, Flat, Track};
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
    /// Closed polygons of the sea, without islands inside. They may overlap.
    pub sea: Vec<Vec<Flat>>,
    /// The parts of them that are a coast, drawn as lines.
    pub coast: Vec<Vec<Flat>>,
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
    /// The middle of the runway in use.
    pub position: Flat,
    pub elevation_ft: f64,
    /// The one in use.
    pub runway: Runway,
    /// Those that could be, the other end of the one in use first. Empty when the chart knows no other.
    #[serde(default)]
    pub other_runways: Vec<RunwayEnd>,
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
    /// Where the breaks go, whatever the runway, from the north of the map; `side` follows it. None: always `side`.
    pub break_towards_deg: Option<f64>,
}

impl Default for Pattern {
    fn default() -> Pattern {
        Pattern { height_ft: 1500.0, side: BreakSide::Left, initial_nm: 5.0, break_interval_s: 5.0, break_towards_deg: None }
    }
}

/// A runway that is not in use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunwayEnd {
    /// The middle of it: parallel runways are far apart.
    pub centre: Flat,
    pub runway: Runway,
}

/// One end of a runway, seen from its threshold.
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
    /// That to be over it at, as written under its name: "4,000", "9,500+".
    #[serde(default)]
    pub altitude: String,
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
        self.sea.iter_mut().chain(&mut self.coast).flatten().chain(&mut self.beacons).for_each(in_metres);
        for airfield in &mut self.airfields {
            airfield.other_runways.iter_mut().map(|end| &mut end.centre).chain([&mut airfield.position]).for_each(in_metres);
        }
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

    /// Where a latitude and a longitude are on the chart itself, before it is placed on a map.
    pub fn on_chart(&self, latitude: f64, longitude: f64) -> Flat {
        let across_deg = (longitude - self.origin_longitude + 180.0).rem_euclid(360.0) - 180.0;
        [across_deg * 60.0 * self.origin_latitude.to_radians().cos() * METRES_PER_NM, (latitude - self.origin_latitude) * 60.0 * METRES_PER_NM]
    }

    /// Latitude and longitude of a flat position, to be read by a person: nothing is computed from them.
    pub fn latitude_longitude(&self, position: Flat) -> [f64; 2] {
        let position = self.placement.on_chart(position);
        let latitude = self.origin_latitude + position[1] / METRES_PER_NM / 60.0;
        [latitude, self.origin_longitude + position[0] / METRES_PER_NM / (60.0 * self.origin_latitude.to_radians().cos())]
    }

    /// Where the recording has a place of the Earth.
    pub fn place_of(&self, [longitude, latitude]: [f64; 2]) -> Flat {
        self.placement.on_map(self.on_chart(latitude, longitude))
    }
}

/// A stronger wind across a runway makes pilots ask for another one.
const STRONGEST_CROSSWIND_KT: f64 = 15.0;
/// Under this, the wind chooses nothing.
const CALM_KT: f64 = 3.0;
/// Who is this near, this low, this slow and this well aligned comes to land.
const LANDING_WITHIN_M: f64 = 8.0 * METRES_PER_NM;
const LANDING_TURN_DEG: f64 = 15.0;
const LANDING_SPEED_KT: std::ops::RangeInclusive<f64> = 60.0..=250.0;
const LANDING_ABOVE_GLIDE_FT: f64 = 1000.0;

impl Airfield {
    /// Every end with the middle of its runway, the one in use first.
    pub fn runway_ends(&self) -> impl Iterator<Item = (Flat, &Runway)> {
        std::iter::once((self.position, &self.runway)).chain(self.other_runways.iter().map(|end| (end.centre, &end.runway)))
    }

    /// Puts another end in use, by its name. False when there is none, or when it is in use already.
    pub fn use_runway(&mut self, name: &str) -> bool {
        let Some(index) = self.other_runways.iter().position(|end| end.runway.name == name) else { return false };
        let chosen = self.other_runways.remove(index);
        let former = RunwayEnd { centre: self.position, runway: std::mem::replace(&mut self.runway, chosen.runway) };
        self.position = chosen.centre;
        if let Some(towards_deg) = self.pattern.break_towards_deg {
            self.pattern.side = crate::procedures::side_towards(towards_deg, self.runway.true_heading_deg);
        }
        // the other end of the one in use comes first
        let opposite_deg = self.runway.true_heading_deg + 180.0;
        self.other_runways.push(former);
        self.other_runways.sort_by_key(|end| distance_m(end.centre, self.position) > 1.0 || turn_deg(opposite_deg, end.runway.true_heading_deg).abs() > 5.0);
        true
    }

    /// The end to be used: by the wind when it is known, else that of the traffic seen landing, else the longest. `wind`: where it comes
    /// from, counted as the headings of the runways, and its speed in knots.
    pub fn runway_for(&self, wind: Option<(f64, f64)>, tracks: &[Track]) -> &str {
        let by_wind = wind.and_then(|(from_deg, speed_kt)| self.runway_for_wind(from_deg, speed_kt));
        let longest = || first_greatest(self.runway_ends(), |(_, runway)| runway.length_ft).map(|(_, runway)| runway.name.as_str());
        by_wind.or_else(|| self.runway_of_traffic(tracks)).or_else(longest).unwrap_or_default()
    }

    /// The longest of the ends that face the wind without too much of it across. None when it is calm.
    fn runway_for_wind(&self, from_deg: f64, speed_kt: f64) -> Option<&str> {
        if speed_kt < CALM_KT {
            return None;
        }
        let along_and_across_kt = |runway: &Runway| {
            let (sine, cosine) = (from_deg - runway.true_heading_deg).to_radians().sin_cos();
            (cosine * speed_kt, (sine * speed_kt).abs())
        };
        let is_good = |runway: &Runway| {
            let (along_kt, across_kt) = along_and_across_kt(runway);
            along_kt >= 0.0 && across_kt <= STRONGEST_CROSSWIND_KT
        };
        // both ends of one runway face a wind that is exactly across: a knot more on the nose is worth ten feet
        let good = first_greatest(self.runway_ends().filter(|(_, runway)| is_good(runway)), |(_, runway)| runway.length_ft + 10.0 * along_and_across_kt(runway).0);
        let best = good.or_else(|| first_greatest(self.runway_ends(), |(_, runway)| along_and_across_kt(runway).0));
        best.map(|(_, runway)| runway.name.as_str())
    }

    /// The end that most of the traffic is about to land on; the one in use when several are equal, none when nobody lands.
    pub fn runway_of_traffic(&self, tracks: &[Track]) -> Option<&str> {
        let mut landings = vec![0u32; 1 + self.other_runways.len()];
        for track in tracks {
            if distance_m(self.position, track.position) > LANDING_WITHIN_M + self.runway.length_ft * METRES_PER_FOOT || !track.has_velocity {
                continue;
            }
            if track.coasting_s.is_some() || !LANDING_SPEED_KT.contains(&track.speed_kt()) {
                continue;
            }
            // between two parallel runways, the one whose axis is nearer
            let mut nearest: Option<(usize, f64)> = None;
            for (index, (centre, runway)) in self.runway_ends().enumerate() {
                let [before_m, right_m] = before_and_right_of_final(centre, runway, track.position);
                let highest_ft = self.elevation_ft + before_m / METRES_PER_FOOT * runway.glide_path_deg.to_radians().tan() + LANDING_ABOVE_GLIDE_FT;
                let is_landing = (0.0..LANDING_WITHIN_M).contains(&before_m)
                    && right_m.abs() < 300.0 + before_m * 0.06
                    && turn_deg(runway.true_heading_deg, track.course_deg()).abs() < LANDING_TURN_DEG
                    && track.altitude_ft.is_none_or(|altitude_ft| altitude_ft < highest_ft);
                if is_landing && nearest.is_none_or(|(_, least_m)| right_m.abs() < least_m) {
                    nearest = Some((index, right_m.abs()));
                }
            }
            if let Some((index, _)) = nearest {
                landings[index] += 1;
            }
        }
        let (_, (_, runway)) = first_greatest(landings.iter().zip(self.runway_ends()).filter(|(count, _)| **count > 0), |(count, _)| f64::from(**count))?;
        Some(&runway.name)
    }

    /// Where a landing aircraft crosses the threshold.
    pub fn threshold(&self) -> Flat {
        threshold_of(self.position, &self.runway)
    }

    /// Metres before the threshold (negative once past it) and metres right of the axis, seen from the approaching pilot.
    pub fn along_and_right_of_final(&self, position: Flat) -> [f64; 2] {
        before_and_right_of_final(self.position, &self.runway, position)
    }
}

fn threshold_of(centre: Flat, runway: &Runway) -> Flat {
    offset(centre, runway.true_heading_deg + 180.0, runway.length_ft * METRES_PER_FOOT / 2.0)
}

fn before_and_right_of_final(centre: Flat, runway: &Runway, position: Flat) -> [f64; 2] {
    let threshold = threshold_of(centre, runway);
    let (sine, cosine) = runway.true_heading_deg.to_radians().sin_cos();
    let [east, north] = [position[0] - threshold[0], position[1] - threshold[1]];
    [-(east * sine + north * cosine), east * cosine - north * sine]
}

/// In -180..180.
fn turn_deg(from_deg: f64, to_deg: f64) -> f64 {
    (to_deg - from_deg + 180.0).rem_euclid(360.0) - 180.0
}

/// Of equal ones the first, where `Iterator::max_by` gives the last.
fn first_greatest<T>(items: impl Iterator<Item = T>, value_of: impl Fn(&T) -> f64) -> Option<T> {
    items.map(|item| (value_of(&item), item)).reduce(|best, other| if other.0 > best.0 { other } else { best }).map(|(_, item)| item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_of_the_final_is_the_pilots_right() {
        let runway = Runway { name: "09".into(), true_heading_deg: 90.0, length_ft: 0.0, glide_path_deg: 3.0, decision_altitude_ft: 200.0 };
        let airfield = Airfield { name: "Test".into(), code: "TST".into(), position: [1000.0, 0.0], elevation_ft: 0.0, runway, other_runways: Vec::new(), pattern: Pattern::default() };
        let [before, right] = airfield.along_and_right_of_final([0.0, -50.0]);
        assert!((before - 1000.0).abs() < 1e-6 && (right - 50.0).abs() < 1e-6);
    }

    /// Two parallel runways to the east and the west, 1,500 m apart, the southern one longer, and a short one across.
    fn large_airfield() -> Airfield {
        let runway = |name: &str, true_heading_deg, length_ft| Runway { name: name.into(), true_heading_deg, length_ft, glide_path_deg: 3.0, decision_altitude_ft: 200.0 };
        let end = |centre, runway| RunwayEnd { centre, runway };
        let north = [0.0, 1500.0];
        let other_runways = vec![
            end([0.0, 0.0], runway("27L", 270.0, 10_000.0)),
            end(north, runway("09L", 90.0, 8000.0)),
            end(north, runway("27R", 270.0, 8000.0)),
            end([500.0, 700.0], runway("18", 180.0, 6000.0)),
            end([500.0, 700.0], runway("36", 0.0, 6000.0)),
        ];
        Airfield { name: "Test".into(), code: "TST".into(), position: [0.0, 0.0], elevation_ft: 0.0, runway: runway("09R", 90.0, 10_000.0), other_runways, pattern: Pattern::default() }
    }

    #[test]
    fn the_runway_faces_the_wind_then_follows_the_traffic() {
        let airfield = large_airfield();
        assert_eq!(airfield.runway_for(Some((250.0, 12.0)), &[]), "27L");
        assert_eq!(airfield.runway_for(Some((80.0, 12.0)), &[]), "09R");
        // 30 kt from the north are too much across the long ones
        assert_eq!(airfield.runway_for(Some((10.0, 30.0)), &[]), "36");
        let track = |position, velocity_mps, altitude_ft| Track { position, velocity_mps, has_velocity: true, altitude_ft, ..Track::default() };
        let landing = track([10_000.0, 1520.0], [-70.0, 0.0], Some(1800.0));
        assert_eq!(airfield.runway_for(None, std::slice::from_ref(&landing)), "27R");
        assert_eq!(airfield.runway_for(Some((0.0, 1.0)), std::slice::from_ref(&landing)), "27R");
        // one that took off, one that passes high above, one that stands still: nobody lands
        let others = [track([10_000.0, 0.0], [90.0, 0.0], Some(1800.0)), track([10_000.0, 0.0], [-90.0, 0.0], Some(20_000.0)), track([3000.0, 0.0], [0.0, 0.0], None)];
        assert_eq!(airfield.runway_of_traffic(&others), None);
        assert_eq!(airfield.runway_for(None, &others), "09R");
    }

    #[test]
    fn another_runway_is_put_in_use_with_its_place() {
        let mut airfield = large_airfield();
        assert!(airfield.use_runway("27R") && !airfield.use_runway("27R") && !airfield.use_runway("13"));
        assert_eq!((airfield.runway.name.as_str(), airfield.position), ("27R", [0.0, 1500.0]));
        assert_eq!((airfield.other_runways.len(), airfield.other_runways[0].runway.name.as_str()), (5, "09L"));
        assert!(airfield.threshold()[0] > 1000.0);
        assert!(airfield.use_runway("09R"));
        assert_eq!((airfield.position, airfield.other_runways[0].runway.name.as_str()), ([0.0, 0.0], "27L"));
    }
}
