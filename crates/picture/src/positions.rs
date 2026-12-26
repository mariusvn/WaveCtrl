//! The posts that controllers hold when they work together, and the areas that some of them keep: read from a file of the program or of the
//! user's group (`docs/FORMATS.md`), then changed by the controllers themselves.

use crate::handover::PositionCode;
use crate::{Chart, Flat};
use serde::{Deserialize, Serialize};

/// What a position works with first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionKind {
    /// The ground and the circuit of a field.
    Airfield,
    /// Flights in an airspace.
    #[default]
    Radar,
    /// Areas, and the flights that are in them.
    Range,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Position {
    /// Two or three letters, for the labels: "BJ".
    pub code: PositionCode,
    /// "Blackjack".
    pub name: String,
    /// MHz, as written; empty until somebody says it. Several: "327.000, 132.550".
    pub frequency: String,
    pub kind: PositionKind,
    /// `chart::Airfield::name`; empty for the others.
    pub airfield: String,
}

impl Position {
    pub fn frequencies(&self) -> impl Iterator<Item = &str> {
        self.frequency.split([',', '/', ' ']).filter(|frequency| !frequency.is_empty())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AreaState {
    /// Nobody is there, or nobody should mind.
    #[default]
    Cold,
    Hot,
    /// Nobody may go in.
    Closed,
}

/// A range, a restricted area: something that is held, lent and given back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Area {
    pub name: String,
    /// Who decides of it now.
    pub holder: PositionCode,
    /// To whom it goes back; empty: to nobody else.
    pub owner: PositionCode,
    /// MHz, of those who work in it.
    pub frequency: String,
    /// In a file `(longitude, latitude)`, then flat metres. Empty when nobody drew it.
    pub limits: Vec<Flat>,
    pub state: AreaState,
    /// Second of the day.
    pub until_s: Option<u32>,
    pub floor_ft: Option<u32>,
    pub ceiling_ft: Option<u32>,
    pub note: String,
    /// The position that wants it.
    pub asked_by: Option<PositionCode>,
}

impl Area {
    pub fn contains(&self, place: Flat, altitude_ft: Option<f64>) -> bool {
        let is_between = |altitude_ft: f64| self.floor_ft.is_none_or(|floor| altitude_ft >= f64::from(floor)) && self.ceiling_ft.is_none_or(|ceiling| altitude_ft <= f64::from(ceiling));
        // of an unknown altitude nothing says that it is outside
        self.limits.len() > 2 && altitude_ft.is_none_or(is_between) && crate::geometry::is_inside(&self.limits, place)
    }

    /// Where its name fits.
    pub fn middle(&self) -> Option<Flat> {
        let mut ring = self.limits.clone();
        ring.push(*ring.first()?);
        crate::map_file::middle_of(&[ring]).map(|(place, _)| place)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Positions {
    pub positions: Vec<Position>,
    pub areas: Vec<Area>,
}

impl Positions {
    /// Lays the areas on the map of the chart; whoever has one at first is the one it goes back to.
    pub fn on(mut self, chart: &Chart) -> Positions {
        for area in &mut self.areas {
            area.limits.iter_mut().for_each(|place| *place = chart.place_of(*place));
            if area.owner.is_empty() {
                area.owner.clone_from(&area.holder);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_holds_what_is_between_its_levels() {
        let area = Area { limits: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], ceiling_ft: Some(18_000), ..Area::default() };
        assert!(area.contains([5.0, 5.0], Some(9000.0)) && area.contains([5.0, 5.0], None));
        assert!(!area.contains([5.0, 5.0], Some(19_000.0)) && !area.contains([15.0, 5.0], None));
        let middle = area.middle().unwrap();
        assert!((middle[0] - 5.0).abs() < 0.1 && (middle[1] - 5.0).abs() < 0.1);
        assert!(!Area::default().contains([0.0, 0.0], None));
    }
}
