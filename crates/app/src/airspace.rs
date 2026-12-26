//! The airspace of the theatres that the program holds (`tools/make_airspace.py`; NOTICE says whose data it is). The Sectors panel shows it
//! with the maps of the user.

use i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Only their names: their lines come from the map of DCS on this computer (`dcs_ranges`).
    Ranges,
    ClassB,
    Approaches,
    Restricted,
    MinimumAltitudes,
    Regions,
}

impl Kind {
    /// In the settings, whatever the language: it must not change.
    fn code(self) -> &'static str {
        match self {
            Kind::Ranges => "ranges",
            Kind::ClassB => "class_b",
            Kind::Approaches => "approaches",
            Kind::Restricted => "restricted",
            Kind::MinimumAltitudes => "minimum_altitudes",
            Kind::Regions => "regions",
        }
    }

    /// In the language of the user.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Ranges => tr!("Ranges"),
            Kind::ClassB => tr!("Class B"),
            Kind::Approaches => tr!("Approaches"),
            Kind::Restricted => tr!("Restricted areas"),
            Kind::MinimumAltitudes => tr!("Minimum altitudes"),
            Kind::Regions => tr!("Control regions"),
        }
    }

    /// Before the user chose. `has_ranges`: those of DCS are there, and most restricted areas would only double their lines.
    pub fn is_shown_at_first(self, has_ranges: bool) -> bool {
        match self {
            Kind::Restricted => !has_ranges,
            Kind::MinimumAltitudes => false,
            _ => true,
        }
    }
}

pub struct Layer {
    /// The name of its chart.
    pub theatre: &'static str,
    pub kind: Kind,
    /// GeoJSON.
    pub text: &'static str,
}

impl Layer {
    /// "Nevada/class_b": what the settings call it.
    pub fn key(&self) -> String {
        format!("{}/{}", self.theatre, self.kind.code())
    }
}

macro_rules! layer {
    ($theatre:literal, $kind:ident, $file:literal) => {
        Layer { theatre: $theatre, kind: Kind::$kind, text: include_str!(concat!("../data/airspace/", $file, ".geojson")) }
    };
}

/// Of each theatre, the highest first.
pub static LAYERS: [Layer; 28] = [
    layer!("Caucasus", Approaches, "caucasus/approaches"),
    layer!("Caucasus", Regions, "caucasus/regions"),
    layer!("Persian Gulf", Approaches, "persian_gulf/approaches"),
    layer!("Persian Gulf", Regions, "persian_gulf/regions"),
    layer!("Nevada", Ranges, "nevada/range_names"),
    layer!("Nevada", ClassB, "nevada/class_b"),
    layer!("Nevada", Approaches, "nevada/approaches"),
    layer!("Nevada", Restricted, "nevada/restricted"),
    layer!("Nevada", MinimumAltitudes, "nevada/minimum_altitudes"),
    layer!("Nevada", Regions, "nevada/regions"),
    layer!("Syria", Approaches, "syria/approaches"),
    layer!("Syria", Regions, "syria/regions"),
    layer!("Normandy and the Channel", Approaches, "normandy/approaches"),
    layer!("Normandy and the Channel", Regions, "normandy/regions"),
    layer!("Marianas", Approaches, "marianas/approaches"),
    layer!("Marianas", Restricted, "marianas/restricted"),
    layer!("Marianas", Regions, "marianas/regions"),
    layer!("Sinai", Approaches, "sinai/approaches"),
    layer!("Sinai", Regions, "sinai/regions"),
    layer!("Kola", Approaches, "kola/approaches"),
    layer!("Kola", Regions, "kola/regions"),
    layer!("Afghanistan", Approaches, "afghanistan/approaches"),
    layer!("Afghanistan", Regions, "afghanistan/regions"),
    layer!("Iraq", Approaches, "iraq/approaches"),
    layer!("Iraq", Regions, "iraq/regions"),
    layer!("South Atlantic", Regions, "south_atlantic/regions"),
    layer!("Germany Cold War", Approaches, "germany/approaches"),
    layer!("Germany Cold War", Regions, "germany/regions"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use picture::{Chart, MapFile};

    #[test]
    fn each_layer_has_a_code_of_its_own() {
        let codes: std::collections::BTreeSet<String> = LAYERS.iter().map(Layer::key).collect();
        assert!(codes.len() == LAYERS.len() && codes.contains("Nevada/class_b"));
    }

    #[test]
    fn every_layer_is_read_and_lies_on_its_theatre() {
        for layer in &LAYERS {
            let chart: Chart = crate::theatres::chart_called(layer.theatre).unwrap_or_else(|| panic!("no theatre is called {}", layer.theatre));
            let file = MapFile::read(layer.text).unwrap_or_else(|e| panic!("{}: {e}", layer.key()));
            let placed = file.on(&chart);
            assert!((placed.lines.len(), placed.names.len()) == (file.lines.len(), file.names.len()) && !file.names.is_empty(), "{}", layer.key());
        }
    }
}
