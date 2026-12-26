//! Lines and names that the user puts over the chart: airspace, ranges, minimum altitudes. Read from GeoJSON, which map editors and
//! aviation authorities write (`docs/FORMATS.md`).

use crate::Flat;
use crate::chart::Chart;
use crate::geometry::METRES_PER_NM;
use serde_json::Value;

/// Places are `[longitude, latitude]` as in the file, and flat metres once `on` a chart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapFile {
    pub lines: Vec<MapLine>,
    pub names: Vec<MapName>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapLine {
    pub places: Vec<Flat>,
    /// None: that of the theme.
    pub color: Option<[u8; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapName {
    /// Its middle.
    pub place: Flat,
    pub text: String,
    /// Of its area, where the name is; none for a point.
    pub width_m: Option<f64>,
    pub color: Option<[u8; 3]>,
}

/// What is farther from the origin of a chart is of another part of the world, where no flat map means anything.
const WITHIN_M: f64 = 800.0 * METRES_PER_NM;

impl MapFile {
    pub fn read(text: &str) -> Result<MapFile, String> {
        // some editors of Windows begin a file with this
        let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let mut file = MapFile::default();
        match root["features"].as_array() {
            Some(features) => features.iter().for_each(|feature| file.add(&feature["geometry"], &feature["properties"])),
            None if root["type"] == "Feature" => file.add(&root["geometry"], &root["properties"]),
            None => file.add(&root, &Value::Null),
        }
        if file.lines.is_empty() && file.names.is_empty() { Err("no line, area or named point in this file".into()) } else { Ok(file) }
    }

    fn add(&mut self, geometry: &Value, properties: &Value) {
        let color = properties["stroke"].as_str().and_then(color_of);
        let text = match &properties["name"] {
            Value::String(name) => name.trim().to_string(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        };
        let coordinates = &geometry["coordinates"];
        let each = || coordinates.as_array().into_iter().flatten();
        let mut areas: Vec<Vec<Vec<Flat>>> = Vec::new();
        let mut name_place = None;
        match geometry["type"].as_str().unwrap_or_default() {
            "Point" => name_place = place(coordinates),
            "LineString" => self.lines.push(MapLine { places: places(coordinates), color }),
            "MultiLineString" => self.lines.extend(each().map(|line| MapLine { places: places(line), color })),
            "Polygon" => areas.push(each().map(places).collect()),
            "MultiPolygon" => areas.extend(each().map(|area| area.as_array().into_iter().flatten().map(places).collect())),
            "GeometryCollection" => geometry["geometries"].as_array().into_iter().flatten().for_each(|inner| self.add(inner, properties)),
            _ => {}
        }
        for rings in areas {
            if !text.is_empty() && let Some((place, width_m)) = middle_of(&rings) {
                self.names.push(MapName { place, text: text.clone(), width_m: Some(width_m), color });
            }
            self.lines.extend(rings.into_iter().map(|places| MapLine { places, color }));
        }
        if !text.is_empty() && let Some(place) = name_place {
            self.names.push(MapName { place, text, width_m: None, color });
        }
        self.lines.retain(|line| line.places.len() > 1);
    }

    /// Where the recording has them.
    pub fn on(&self, chart: &Chart) -> MapFile {
        let flat = |[longitude, latitude]: Flat| {
            let on_chart = chart.on_chart(latitude, longitude);
            on_chart.iter().all(|metres| metres.abs() < WITHIN_M).then(|| chart.placement.on_map(on_chart))
        };
        let line = |line: &MapLine| Some(MapLine { places: line.places.iter().map(|&place| flat(place)).collect::<Option<_>>()?, color: line.color });
        let name = |name: &MapName| Some(MapName { place: flat(name.place)?, ..name.clone() });
        MapFile { lines: self.lines.iter().filter_map(line).collect(), names: self.names.iter().filter_map(name).collect() }
    }
}

fn place(value: &Value) -> Option<Flat> {
    let (longitude, latitude) = (value[0].as_f64()?, value[1].as_f64()?);
    ((-180.0..=180.0).contains(&longitude) && (-90.0..=90.0).contains(&latitude)).then_some([longitude, latitude])
}

fn places(value: &Value) -> Vec<Flat> {
    value.as_array().into_iter().flatten().filter_map(place).collect()
}

/// "#8a8a40".
fn color_of(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([red, green, blue])
}

/// Where a name fits best at half the height of an area: the middle of its widest part there, holes left out, and
/// how wide that is in metres.
pub(crate) fn middle_of(rings: &[Vec<Flat>]) -> Option<(Flat, f64)> {
    let heights = rings.first()?.iter().map(|place| place[1]);
    let (lowest, highest) = heights.fold((f64::MAX, f64::MIN), |(low, high), height| (low.min(height), high.max(height)));
    // beside the exact half, where corners of rectangles are often
    let height = lowest + (highest - lowest) * 0.499;
    let sides = rings.iter().flat_map(|ring| ring.windows(2)).filter(|side| (side[0][1] > height) != (side[1][1] > height));
    let mut crossings: Vec<f64> = sides.map(|side| side[0][0] + (side[1][0] - side[0][0]) * (height - side[0][1]) / (side[1][1] - side[0][1])).collect();
    crossings.sort_by(f64::total_cmp);
    let widest = crossings.chunks_exact(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))?;
    Some(([(widest[0] + widest[1]) / 2.0, height], (widest[1] - widest[0]) * 60.0 * height.to_radians().cos() * METRES_PER_NM))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r##"{"type": "FeatureCollection", "features": [
        {"type": "Feature", "properties": {"name": "R-1", "stroke": "#8A8040"}, "geometry": {"type": "Polygon", "coordinates": [
            [[-116, 36], [-114, 36], [-114, 38], [-116, 38], [-116, 36]], [[-115.5, 36.5], [-114.1, 36.5], [-114.1, 37.5], [-115.5, 37.5], [-115.5, 36.5]]]}},
        {"type": "Feature", "properties": {"name": 91}, "geometry": {"type": "Point", "coordinates": [-115, 36.5, 600]}},
        {"type": "Feature", "properties": null, "geometry": {"type": "MultiLineString", "coordinates": [[[-115, 36], [-115, 37]], [[-115, 36]]]}},
        {"type": "Feature", "properties": {"name": "Far"}, "geometry": {"type": "LineString", "coordinates": [[40, 41], [41, 41]]}},
        {"type": "Feature", "properties": {}, "geometry": null}]}"##;

    #[test]
    fn a_file_gives_its_lines_and_its_names() {
        let file = MapFile::read(FILE).unwrap();
        assert_eq!(file.lines.iter().map(|line| (line.places.len(), line.color)).collect::<Vec<_>>(), [(5, Some([0x8a, 0x80, 0x40])), (5, Some([0x8a, 0x80, 0x40])), (2, None), (2, None)]);
        let [area, point] = &file.names[..] else { panic!("{:?}", file.names) };
        // between the west side and the hole
        assert!(area.text == "R-1" && (area.place[0] + 115.75).abs() < 1e-6 && (area.place[1] - 37.0).abs() < 0.01);
        assert!(area.width_m.is_some_and(|width_m| (width_m / METRES_PER_NM - 30.0 * 37f64.to_radians().cos()).abs() < 0.01) && point.width_m.is_none());
        assert_eq!((point.text.as_str(), point.place), ("91", [-115.0, 36.5]));
    }

    #[test]
    fn it_goes_on_a_chart_without_what_is_far_away() {
        let chart = Chart { origin_latitude: 36.0, origin_longitude: -115.0, ..Chart::default() };
        let file = MapFile::read(FILE).unwrap().on(&chart);
        assert_eq!((file.lines.len(), file.names.len()), (3, 2));
        let [south, north] = file.lines[2].places[..] else { panic!() };
        assert!(south[0].abs() < 1e-6 && (north[1] - 60.0 * METRES_PER_NM).abs() < 1e-3);
    }

    #[test]
    fn anything_else_is_refused_with_a_reason() {
        for text in ["", "{", "[]", "{\"type\": \"FeatureCollection\", \"features\": []}", "{\"type\": \"Polygon\", \"coordinates\": [[[1]]]}", "{\"type\": \"LineString\", \"coordinates\": [[900, 1], [901, 1]]}"] {
            assert!(MapFile::read(text).is_err_and(|reason| !reason.is_empty()), "{text}");
        }
    }
}
