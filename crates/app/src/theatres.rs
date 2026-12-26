//! The real theatres of DCS, inside the program: coast, airfields, runways and heights (`tools/make_theatres.py`), laid on the flat map of
//! a recording by its anchors.

use crate::session::median;
use picture::chart::Airfield;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM, distance_m};
use picture::placement::Anchor;
use picture::{Chart, Flat, Placement};
use serde::Deserialize;
use world::{Mount, Object, Recording, Side, Terrain};

struct Theatre {
    /// West, south, east and north, as in `tools/make_theatres.py`.
    bounds_deg: [f64; 4],
    text: &'static str,
    /// A picture whose grey levels are the heights, the north first.
    heights: &'static [u8],
}

macro_rules! theatre {
    ($name:literal, $bounds_deg:expr) => {
        Theatre {
            bounds_deg: $bounds_deg,
            text: include_str!(concat!("../data/theatres/", $name, ".ron")),
            heights: include_bytes!(concat!("../data/theatres/", $name, ".png")),
        }
    };
}

static THEATRES: [Theatre; 12] = [
    theatre!("caucasus", [34.0, 40.5, 47.0, 46.0]),
    theatre!("persian_gulf", [50.0, 22.0, 61.0, 31.5]),
    theatre!("nevada", [-119.5, 33.5, -111.0, 39.5]),
    theatre!("syria", [30.0, 30.5, 43.0, 38.5]),
    theatre!("normandy", [-4.5, 47.5, 4.5, 52.5]),
    theatre!("marianas", [142.5, 11.5, 148.0, 21.0]),
    theatre!("sinai", [27.5, 25.5, 37.0, 33.0]),
    theatre!("kola", [10.0, 63.5, 43.0, 72.0]),
    theatre!("afghanistan", [59.5, 28.5, 75.5, 39.5]),
    theatre!("iraq", [38.0, 28.0, 50.0, 38.0]),
    theatre!("south_atlantic", [-76.0, -57.0, -56.0, -48.0]),
    theatre!("germany", [4.5, 48.5, 16.0, 55.5]),
];

/// What `tools/make_theatres.py` writes.
#[derive(Deserialize)]
struct TheatreFile {
    variation: Variation,
    heights: HeightsPlace,
    /// In nautical miles.
    chart: Chart,
}

/// How the magnetic variation changes around the origin of the chart, where `Chart::variation_deg` holds for `year`.
#[derive(Deserialize)]
struct Variation {
    year: i32,
    per_degree_east: f64,
    per_degree_north: f64,
    per_year: f64,
}

/// In the flat metres of the chart.
#[derive(Clone, Copy, Deserialize)]
struct HeightsPlace {
    west_m: f64,
    south_m: f64,
    cell_m: f64,
}

/// Added to the heights in the pictures, which hold no negative number.
const LIFT_M: f32 = 1000.0;
/// Of the cells of a theatre, once turned onto the map of a recording: with the curve of `HeightsPicture::height_m`, the ridges keep their
/// height. Cells as large as the first ones, with straight lines between them, would lose 0.15 degree on the skyline.
const FINER: f64 = 0.7;
/// Whoever is this near an airfield, and this near its height, is on it.
const ON_AIRFIELD_M: f64 = 5000.0;
const ON_AIRFIELD_HEIGHT_M: f64 = 60.0;
/// A side farther than this from any airfield works at sea, or from its radars.
const AIRFIELD_WITHIN_M: f64 = 100.0 * METRES_PER_NM;

/// A theatre on the flat map of a recording.
pub struct Located {
    /// Its airfields begin with the one that the side works from.
    pub chart: Chart,
    /// Where the scope looks first: that airfield, or the side itself far from any.
    pub centre: Flat,
    /// Metres between two heights of the theatre.
    pub cell_m: f64,
    heights: HeightsPlace,
    theatre: &'static Theatre,
}

/// The theatre where most of the recording happens; none elsewhere.
fn theatre_of(anchors: &[Anchor]) -> Option<&'static Theatre> {
    let place = median(anchors.iter().map(|(place, _)| *place))?;
    let rank = |theatre: &Theatre| {
        let [west, south, east, north] = theatre.bounds_deg;
        let count = anchors.iter().filter(|([longitude, latitude], _)| (west..=east).contains(longitude) && (south..=north).contains(latitude)).count();
        // several hold the same traffic: theatres overlap in the Near East
        let away_deg = (place[0] - (west + east) / 2.0).hypot(place[1] - (south + north) / 2.0);
        (count, -away_deg)
    };
    let (theatre, (count, _)) = THEATRES.iter().map(|theatre| (theatre, rank(theatre))).max_by(|(_, a), (_, b)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))?;
    // a damaged line may have put one aircraft anywhere
    (count * 2 > anchors.len()).then_some(theatre)
}

impl Theatre {
    fn read(&self) -> TheatreFile {
        let file: TheatreFile = ron::from_str(self.text).expect("the theatres are tested");
        TheatreFile { chart: file.chart.from_nautical(), ..file }
    }
}

impl Variation {
    /// At a place of the chart, for a recording that begins then.
    fn at(&self, chart: &Chart, on_chart: Flat, start_unix_s: i64) -> f64 {
        const SECONDS_PER_YEAR: f64 = 365.2425 * 86_400.0;
        let north_deg = on_chart[1] / METRES_PER_NM / 60.0;
        let east_deg = on_chart[0] / METRES_PER_NM / 60.0 / chart.origin_latitude.to_radians().cos();
        // a recording without a date begins at second 0
        let years = if start_unix_s == 0 { 0.0 } else { 1970.0 + start_unix_s as f64 / SECONDS_PER_YEAR - f64::from(self.year) };
        chart.variation_deg + east_deg * self.per_degree_east + north_deg * self.per_degree_north + years * self.per_year
    }
}

/// A flight of the side begins or ends there.
fn is_used_by(airfield: &Airfield, aircraft: &Object) -> bool {
    let elevation_m = airfield.elevation_ft * METRES_PER_FOOT;
    let ends = [aircraft.samples.first(), aircraft.samples.last()];
    ends.into_iter().flatten().any(|sample| distance_m(sample.position, airfield.position) < ON_AIRFIELD_M && (sample.altitude_m - elevation_m).abs() < ON_AIRFIELD_HEIGHT_M)
}

/// Around what the side has: its radars, else its aircraft as they were at first. Never the other side: where the scope opens would tell
/// where it is.
fn place_of_side(recording: &Recording, side: Side) -> Option<Flat> {
    let first_place = |object: &Object| object.samples.first().map(|sample| sample.position);
    let stations = radar::stations(recording, &[], side);
    let radars = stations.iter().filter_map(|station| match station.mount {
        Mount::Object { id, .. } => first_place(recording.object(id)?),
        Mount::Fixed { position, .. } => Some(position),
    });
    median(radars).or_else(|| median(recording.objects.iter().filter(|object| object.side == Some(side) && object.is_aircraft()).filter_map(first_place)))
}

/// None when the recording is in no theatre, or gives no place by longitude and latitude.
pub fn locate(recording: &Recording, side: Side) -> Option<Located> {
    let theatre = theatre_of(&recording.anchors)?;
    let file = theatre.read();
    let placement = Placement::fitted(&file.chart, &recording.anchors)?;
    let mut chart = placement.placed(&file.chart);

    let own_aircraft: Vec<&Object> = recording.objects.iter().filter(|object| object.side == Some(side) && object.is_aircraft() && !object.has_tag("Parachutist")).collect();
    let users_of = |airfield: &Airfield| own_aircraft.iter().filter(|aircraft| is_used_by(airfield, aircraft)).count();
    let busiest = chart.airfields.iter().map(|airfield| (users_of(airfield), airfield.position)).max_by_key(|(count, _)| *count);
    let centre = match busiest {
        Some((1.., position)) => position,
        // without the side there is nothing to look at: the middle of the theatre
        _ => place_of_side(recording, side).map_or_else(
            || placement.on_map([0.0, 0.0]),
            |place| {
                let nearest = chart.airfields.iter().map(|airfield| airfield.position).min_by(|a, b| distance_m(*a, place).total_cmp(&distance_m(*b, place)));
                nearest.filter(|&airfield| distance_m(airfield, place) < AIRFIELD_WITHIN_M).unwrap_or(place)
            },
        ),
    };
    chart.airfields.sort_by(|a, b| distance_m(a.position, centre).total_cmp(&distance_m(b.position, centre)));

    // both change much from one end of a theatre to the other: those of where one works
    let centre_on_chart = placement.on_chart(centre);
    chart.variation_deg = file.variation.at(&file.chart, centre_on_chart, recording.start_unix_s) + placement.turn_deg(centre_on_chart);
    chart.placement = placement;
    Some(Located { chart, centre, cell_m: file.heights.cell_m, heights: file.heights, theatre })
}

impl Located {
    /// The heights of the whole theatre on the map of the recording. Only part of it would do, but the edges of the relief would then tell
    /// where hidden aircraft go. Takes a fraction of a second: not for the thread of the interface.
    pub fn terrain(&self) -> Terrain {
        let picture = HeightsPicture::read(self.theatre.heights, self.heights);
        picture.on_map(&self.chart.placement, self.chart.placement.on_chart(self.centre))
    }
}

/// The heights under a chart that the host of a shared session sent: every program has them. None for a chart that is no theatre of ours.
pub fn terrain_of(chart: &Chart, centre: Flat) -> Option<(Terrain, f64)> {
    let start = format!("name: \"{}\"", chart.name);
    let theatre = THEATRES.iter().find(|theatre| theatre.text.contains(&start) && theatre.read().chart.name == chart.name)?;
    let heights = theatre.read().heights;
    Some((HeightsPicture::read(theatre.heights, heights).on_map(&chart.placement, chart.placement.on_chart(centre)), heights.cell_m))
}

struct HeightsPicture {
    columns: usize,
    rows: usize,
    place: HeightsPlace,
    /// Metres above `-LIFT_M`, row by row from the north, each from the west.
    levels: Vec<u16>,
}

/// Nodes between two places whose position on the chart is computed: in between, the two maps are straight to a few metres.
const LATTICE: usize = 16;

impl HeightsPicture {
    fn read(bytes: &[u8], place: HeightsPlace) -> HeightsPicture {
        let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).expect("the theatres are tested").into_luma16();
        HeightsPicture { columns: picture.width() as usize, rows: picture.height() as usize, place, levels: picture.into_raw() }
    }

    /// Catmull-Rom's curve through the heights around: a straight line between them would cut the ridges that it crosses. The sea outside.
    fn height_m(&self, on_chart: Flat) -> f32 {
        let x = (on_chart[0] - self.place.west_m) / self.place.cell_m;
        let y = (on_chart[1] - self.place.south_m) / self.place.cell_m;
        // a position that is not a number is outside too
        if !((0.0..=(self.columns - 1) as f64).contains(&x) && (0.0..=(self.rows - 1) as f64).contains(&y)) {
            return 0.0;
        }
        let (column, row) = (x as usize, y as usize);
        let weights = |u: f32| {
            let v = 1.0 - u;
            [-0.5 * u * v * v, 1.0 + u * u * (1.5 * u - 2.5), 1.0 + v * v * (1.5 * v - 2.5), -0.5 * v * u * u]
        };
        let (weights_x, weights_y) = (weights((x - column as f64) as f32), weights((y - row as f64) as f32));
        let mut sum = 0.0;
        for (i, weight_y) in weights_y.into_iter().enumerate() {
            // the first of the four is one before
            let row = (row + i).saturating_sub(1).min(self.rows - 1);
            let line = &self.levels[(self.rows - 1 - row) * self.columns..][..self.columns];
            let across: f32 = weights_x.iter().enumerate().map(|(j, weight_x)| weight_x * f32::from(line[(column + j).saturating_sub(1).min(self.columns - 1)])).sum();
            sum += weight_y * across;
        }
        sum - LIFT_M
    }

    /// West, south, east and north of what holds the theatre on the map. Around `centre_on_chart` alone when the map of the recording is
    /// known too badly to go to the other end of the theatre.
    fn bounds_on_map(&self, placement: &Placement, centre_on_chart: Flat) -> [f64; 4] {
        const SIDES: usize = 16;
        let HeightsPlace { west_m, south_m, cell_m } = self.place;
        let size_m = [(self.columns - 1) as f64 * cell_m, (self.rows - 1) as f64 * cell_m];
        let within = |reach_m: f64| {
            let low = [west_m.max(centre_on_chart[0] - reach_m), south_m.max(centre_on_chart[1] - reach_m)];
            let high = [(west_m + size_m[0]).min(centre_on_chart[0] + reach_m), (south_m + size_m[1]).min(centre_on_chart[1] + reach_m)];
            let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            for step in 0..=SIDES {
                let part = step as f64 / SIDES as f64;
                let [x, y] = [0, 1].map(|axis| low[axis] + (high[axis] - low[axis]) * part);
                for edge in [[x, low[1]], [x, high[1]], [low[0], y], [high[0], y]] {
                    let [east, north] = placement.on_map(edge);
                    bounds = [bounds[0].min(east), bounds[1].min(north), bounds[2].max(east), bounds[3].max(north)];
                }
            }
            // turned, a rectangle takes no more than the sum of its sides
            let longest_m = 1.3 * (high[0] - low[0] + high[1] - low[1]);
            let is_sane = (0.0..longest_m).contains(&(bounds[2] - bounds[0])) && (0.0..longest_m).contains(&(bounds[3] - bounds[1]));
            is_sane.then_some(bounds)
        };
        let [east, north] = placement.on_map(centre_on_chart);
        [f64::INFINITY, 600_000.0, 300_000.0, 100_000.0].into_iter().find_map(within).unwrap_or([east - cell_m, north - cell_m, east + cell_m, north + cell_m])
    }

    fn on_map(&self, placement: &Placement, centre_on_chart: Flat) -> Terrain {
        let cell_m = self.place.cell_m * FINER;
        let [west_m, south_m, east_m, north_m] = self.bounds_on_map(placement, centre_on_chart);
        // the sea all around: beyond its edge, a terrain goes on as it ends
        let (west_m, south_m) = (((west_m / cell_m).floor() - 1.0) * cell_m, ((south_m / cell_m).floor() - 1.0) * cell_m);
        let columns = ((east_m - west_m) / cell_m).ceil() as usize + 2;
        let rows = ((north_m - south_m) / cell_m).ceil() as usize + 2;

        let lattice_columns = columns.div_ceil(LATTICE) + 1;
        let lattice_rows = rows.div_ceil(LATTICE) + 1;
        let mut lattice: Vec<Flat> = Vec::with_capacity(lattice_columns * lattice_rows);
        for row in 0..lattice_rows {
            for column in 0..lattice_columns {
                let on_map = [west_m + (column * LATTICE) as f64 * cell_m, south_m + (row * LATTICE) as f64 * cell_m];
                // the neighbour, already found
                let neighbour = if column > 0 { lattice.last() } else { lattice.len().checked_sub(lattice_columns).map(|index| &lattice[index]) };
                let guess = neighbour.copied().unwrap_or(centre_on_chart);
                lattice.push(placement.on_chart_from(on_map, guess));
            }
        }

        let mut heights = vec![0i16; columns * rows];
        let threads = std::thread::available_parallelism().map_or(4, |count| count.get()).min(16);
        let rows_per_thread = rows.div_ceil(threads);
        std::thread::scope(|scope| {
            for (band_index, band) in heights.chunks_mut(rows_per_thread * columns).enumerate() {
                let lattice = &lattice;
                scope.spawn(move || {
                    for (row, line) in band.chunks_exact_mut(columns).enumerate() {
                        let row = band_index * rows_per_thread + row;
                        let v = (row % LATTICE) as f64 / LATTICE as f64;
                        let rows_around = &lattice[row / LATTICE * lattice_columns..][..2 * lattice_columns];
                        let between = |one: Flat, other: Flat, part: f64| [one[0] + (other[0] - one[0]) * part, one[1] + (other[1] - one[1]) * part];
                        let on_row = |index: usize| between(rows_around[index], rows_around[index + lattice_columns], v);
                        for (index, cells) in line.chunks_mut(LATTICE).enumerate() {
                            let (from, to) = (on_row(index), on_row(index + 1));
                            for (column, height) in cells.iter_mut().enumerate() {
                                *height = self.height_m(between(from, to, column as f64 / LATTICE as f64)).round() as i16;
                            }
                        }
                    }
                });
            }
        });
        Terrain::from_heights(columns, rows, west_m, south_m, cell_m, heights)
    }
}

/// As it is before any recording.
#[cfg(test)]
pub fn chart_called(name: &str) -> Option<Chart> {
    THEATRES.iter().map(|theatre| theatre.read().chart).find(|chart| chart.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::geometry::is_inside;
    use world::{ObjectId, Sample};

    /// Places of the map of DCS in the Caucasus, known both ways.
    const CAUCASUS: [Anchor; 3] = [([41.2, 43.0], [569_008.30, -204_557.87]), ([44.0, 42.7], [801_849.97, -211_556.14]), ([42.06, 42.24], [648_279.61, -281_770.78])];

    /// The number of the theatre, a place by longitude and latitude, its height and a margin in metres.
    const KNOWN: &[(usize, &str, [f64; 2], f64, f64)] = &[
        (0, "Elbrus", [42.4392, 43.3499], 5642.0, 130.0),
        (0, "Kazbek", [44.5183, 42.6997], 5054.0, 150.0),
        (0, "Kobuleti", [41.8629, 41.929], 18.0, 12.0),
        (0, "Senaki", [42.0507, 42.2402], 13.0, 10.0),
        (0, "Vaziani", [45.03, 41.628], 455.0, 30.0),
        (0, "Black Sea", [38.0, 43.0], 0.0, 0.0),
        (1, "Bandar Abbas", [56.3778, 27.2183], 7.0, 12.0),
        (1, "Jebel Jais", [56.1669, 25.9508], 1910.0, 200.0),
        (2, "Nellis", [-115.0342, 36.2362], 565.0, 30.0),
        (2, "Charleston Peak", [-115.6955, 36.2716], 3632.0, 130.0),
        (3, "Mount Hermon", [35.8573, 33.416], 2814.0, 120.0),
        (3, "Incirlik", [35.4259, 37.0021], 70.0, 15.0),
        (4, "Carpiquet", [-0.45, 49.1733], 76.0, 12.0),
        (5, "Andersen", [144.93, 13.584], 170.0, 30.0),
        (6, "Mount Catherine", [33.9553, 28.5097], 2629.0, 150.0),
        (6, "Cairo West", [30.9154, 30.1164], 170.0, 30.0),
        (7, "Banak", [24.9735, 70.0688], 6.0, 15.0),
        (7, "Kebnekaise", [18.5283, 67.9029], 2097.0, 250.0),
        (8, "Kabul", [69.2123, 34.5659], 1790.0, 25.0),
        (8, "Bagram", [69.265, 34.9461], 1490.0, 25.0),
        (9, "Baghdad", [44.2346, 33.2625], 35.0, 12.0),
        (9, "Halgurd", [44.864, 36.734], 3607.0, 250.0),
        (10, "Mount Pleasant", [-58.4472, -51.8228], 74.0, 15.0),
        (10, "Mount Usborne", [-58.837, -51.693], 705.0, 60.0),
        (11, "Brocken", [10.6156, 51.7992], 1141.0, 40.0),
        (11, "Frankfurt", [8.5706, 50.0333], 105.0, 20.0),
        (11, "North Sea", [6.0, 54.5], 0.0, 0.0),
    ];

    /// On a chart already turned into metres.
    fn on_chart(chart: &Chart, [longitude, latitude]: [f64; 2]) -> Flat {
        let minutes = [(longitude - chart.origin_longitude) * 60.0 * chart.origin_latitude.to_radians().cos(), (latitude - chart.origin_latitude) * 60.0];
        minutes.map(|minutes| minutes * METRES_PER_NM)
    }

    #[test]
    fn every_theatre_reads_with_its_airfields_and_heights() {
        for (index, theatre) in THEATRES.iter().enumerate() {
            let file = theatre.read();
            let chart = &file.chart;
            let picture = HeightsPicture::read(theatre.heights, file.heights);
            // the bounds are those of the script
            let [west, south, east, north] = theatre.bounds_deg;
            let (low, high) = (on_chart(chart, [west, south]), on_chart(chart, [east, north]));
            let HeightsPlace { west_m, south_m, cell_m } = file.heights;
            let top = [west_m + picture.columns as f64 * cell_m, south_m + picture.rows as f64 * cell_m];
            for (one, other) in [(low[0], west_m), (low[1], south_m), (high[0], top[0]), (high[1], top[1])] {
                assert!((one - other).abs() < 3.0 * cell_m, "{}: {one} instead of {other}", chart.name);
            }

            assert!(chart.airfields.len() >= 5 && chart.sectors.is_empty() && chart.airfield_radars.is_empty() && chart.variation_deg.abs() < 25.0);
            let mut codes: Vec<&str> = chart.airfields.iter().map(|airfield| airfield.code.as_str()).collect();
            codes.sort_unstable();
            codes.dedup();
            assert_eq!(codes.len(), chart.airfields.len(), "{}", chart.name);
            for airfield in &chart.airfields {
                let away_m = (f64::from(picture.height_m(airfield.position)) - airfield.elevation_ft * METRES_PER_FOOT).abs();
                assert!(away_m < 40.0, "{}: {away_m:.0} m from its elevation", airfield.name);
                let opposite = &airfield.other_runways[0];
                let turned_deg = (opposite.runway.true_heading_deg - airfield.runway.true_heading_deg).rem_euclid(360.0);
                assert!((turned_deg - 180.0).abs() < 0.2 && opposite.centre == airfield.position, "{}", airfield.name);
                assert!((2800.0..18_000.0).contains(&airfield.runway.length_ft), "{}", airfield.name);
            }
            for &(_, name, place, height_m, margin_m) in KNOWN.iter().filter(|(of, ..)| *of == index) {
                let found_m = f64::from(picture.height_m(on_chart(chart, place)));
                assert!((found_m - height_m).abs() <= margin_m, "{name}: {found_m:.0} m");
            }
        }
    }

    #[test]
    fn the_sea_of_every_theatre_is_cut_into_triangles() {
        for theatre in &THEATRES {
            let chart = theatre.read().chart;
            let start = std::time::Instant::now();
            scope::map::MapShapes::new(&chart);
            println!("{}: {:?}", chart.name, start.elapsed());
            assert!(chart.sea.iter().all(|piece| (3..=260).contains(&piece.len())), "{}", chart.name);
            for airfield in &chart.airfields {
                assert!(!chart.sea.iter().any(|piece| is_inside(piece, airfield.position)), "{} is in the sea", airfield.name);
            }
        }
        let is_sea = |index: usize, place| {
            let chart = THEATRES[index].read().chart;
            chart.sea.iter().any(|piece| is_inside(piece, on_chart(&chart, place)))
        };
        assert!(is_sea(0, [38.0, 43.0]) && is_sea(5, [144.0, 13.0]) && is_sea(10, [-61.0, -52.0]) && is_sea(3, [34.0, 34.0]));
        // Guam, Cyprus, the Falklands
        assert!(!is_sea(5, [144.80, 13.48]) && !is_sea(3, [33.0, 34.95]) && !is_sea(10, [-58.5, -51.8]));
    }

    fn parked(id: u64, side: Side, position: Flat, altitude_m: f64) -> Object {
        let samples = vec![Sample::new(0.0, position, altitude_m, 0.0)];
        Object { id: ObjectId(id), kind: "F-16C_50".into(), side: Some(side), tags: vec!["Air".into(), "FixedWing".into()], samples, ..Object::default() }
    }

    #[test]
    fn a_recording_of_dcs_gets_its_theatre_where_the_side_works() {
        let placement = Placement::fitted(&THEATRES[0].read().chart, &CAUCASUS).unwrap();
        let on_map = |place| placement.on_map(on_chart(&THEATRES[0].read().chart, place));
        // one at Kutaisi, and more of the others at Sukhumi
        let sukhumi = on_map([41.12, 42.86]);
        let objects = vec![parked(1, Side::Blue, on_map([42.48, 42.18]), 60.0), parked(2, Side::Red, sukhumi, 13.0), parked(3, Side::Red, sukhumi, 13.0)];
        // 1 June 2016
        let recording = Recording { objects, anchors: CAUCASUS.to_vec(), start_unix_s: 1_464_739_200, ..Recording::default() };
        let located = locate(&recording, Side::Blue).unwrap();
        let home = &located.chart.airfields[0];
        assert_eq!((located.chart.name.as_str(), home.name.as_str(), located.centre), ("Caucasus", "Kutaisi", home.position));
        assert_eq!(locate(&recording, Side::Red).unwrap().chart.airfields[0].name, "Sukhumi");
        // Senaki where DCS has it, but for its choice of a reference point
        let senaki = located.chart.airfields.iter().find(|airfield| airfield.name == "Senaki").unwrap();
        assert!(distance_m(senaki.position, [647_369.0, -281_713.0]) < 300.0, "{:?}", senaki.position);
        // the runway of Kutaisi is 80 degrees true; the north of DCS is there 6.4 degrees west of the true one, and the magnetic one 6.7 east
        assert!((home.runway.true_heading_deg - 73.7).abs() < 0.5, "{:?}", home.runway);
        assert!((located.chart.variation_deg - 0.3).abs() < 0.5, "{}", located.chart.variation_deg);
    }

    #[test]
    fn the_theatre_is_the_one_of_the_traffic() {
        let anchors = |place: [f64; 2]| vec![(place, [0.0, 0.0]); 3];
        assert!(locate(&Recording { anchors: anchors([2.0, 10.0]), ..Recording::default() }, Side::Blue).is_none());
        assert!(locate(&Recording::default(), Side::Blue).is_none());
        for (index, place) in [(3, [37.0, 35.5]), (6, [33.0, 30.0]), (9, [44.4, 33.3])] {
            assert!(std::ptr::eq(theatre_of(&anchors(place)).unwrap(), &THEATRES[index]), "{place:?}");
        }
    }

    #[test]
    fn the_mountains_of_dcs_hide_aircraft() {
        let recording = Recording { anchors: CAUCASUS.to_vec(), ..Recording::default() };
        let located = locate(&recording, Side::Blue).unwrap();
        let start = std::time::Instant::now();
        let terrain = located.terrain();
        println!("{} by {} heights in {:?}", terrain.columns(), terrain.rows(), start.elapsed());
        let chart = THEATRES[0].read().chart;
        let on_map = |place| located.chart.placement.on_map(on_chart(&chart, place));

        // Shkhara stands on the main ridge: the highest ground around is where its top should be
        let shkhara = on_map([43.1122, 43.0006]);
        let steps = (-12..=12).flat_map(|east| (-12..=12).map(move |north| [f64::from(east) * 100.0, f64::from(north) * 100.0]));
        let top = steps.map(|[east, north]| [shkhara[0] + east, shkhara[1] + north]).max_by(|a, b| terrain.height_m(*a).total_cmp(&terrain.height_m(*b))).unwrap();
        assert!(distance_m(top, shkhara) < 300.0 && terrain.height_m(top) > 4900.0, "{:.0} m away, {:.0} m high", distance_m(top, shkhara), terrain.height_m(top));

        // from Kutaisi, the Caucasus hides Nalchik up to 20,000 ft, and nothing hides Senaki
        let antenna = on_map([42.4826, 42.1767]);
        let antenna_m = terrain.height_m(antenna) + 25.0;
        let behind = radar::lowest_visible(&terrain, antenna, antenna_m, on_map([43.64, 43.51]));
        assert!(behind.lowest_visible_m > 6000.0 && behind.ridge.is_some_and(|ridge| ridge.ground_m > 2500.0), "{behind:?}");
        let in_the_plain = radar::lowest_visible(&terrain, antenna, antenna_m, on_map([42.0507, 42.2402]));
        assert!(in_the_plain.lowest_visible_m < 150.0, "{in_the_plain:?}");
        // the terrain ends in the sea
        assert_eq!(terrain.height_m([-1e7, 1e7]), 0.0);
    }

    #[test]
    fn a_radar_at_batumi_hears_the_real_sea_and_the_real_mountains() {
        let recording = Recording { anchors: CAUCASUS.to_vec(), ..Recording::default() };
        let located = locate(&recording, Side::Blue).unwrap();
        let heights = located.terrain();
        let start = std::time::Instant::now();
        let terrain = heights.with_sea(&located.chart.sea);
        println!("the sea in {:?}", start.elapsed());
        let chart = THEATRES[0].read().chart;
        let on_map = |place| located.chart.placement.on_map(on_chart(&chart, place));
        // off Batumi, off Kobuleti, off Sochi; then the two airfields, Senaki, and Kutaisi
        assert!([[41.45, 41.75], [41.65, 41.9], [39.5, 43.4]].into_iter().all(|place| terrain.is_sea(on_map(place))));
        assert!([[41.60, 41.61], [41.87, 41.93], [42.06, 42.24], [42.48, 42.18]].into_iter().all(|place| !terrain.is_sea(on_map(place))));
        // the plain by the sea, and the main ridge
        assert!(terrain.slope_deg(on_map([42.06, 42.24])) < 1.0 && terrain.slope_deg(on_map([43.1122, 43.0006])) > 10.0);

        let approach = wave::radar::radars_of("Approach").next().unwrap();
        let ground_at = |place| {
            let position = on_map(place);
            let antenna = radar::Antenna { position, altitude_m: terrain.height_m(position) + approach.mast_m, facing_deg: 0.0 };
            let stand = radar::Stand::shared(approach, antenna, false, &terrain, Default::default(), 208.0);
            let ground = stand.ground().unwrap();
            println!("{:.1} false plots a turn, {:.1} MB", ground.expected_false_plots(), ground.bytes() as f64 / 1e6);
            assert!((2.0..21.0).contains(&ground.expected_false_plots()));
            let hears = |bearing_deg: f64, range_m: f64| {
                let around = (-5..=5).map(|step| ground.level(bearing_deg + f64::from(step), range_m)).fold((0.0, 0.0), |(land, sea), level| (land + level.land, sea + level.sea));
                (around.0 > 0.0, around.1 > 0.0)
            };
            // land, then sea
            (hears(300.0, 12_000.0), hears(150.0, 12_000.0))
        };
        // the sea to the west and the mountains to the south-east, but for the runway side of the plain
        let (west, south_east) = ground_at([41.60, 41.61]);
        assert_eq!((west, south_east.1), ((false, true), false), "Batumi");
        // the airfield of Kobuleti is 8 km inland, behind hills of 130 m
        let kobuleti = on_map([41.87, 41.93]);
        let (east_part, north_part) = 300f64.to_radians().sin_cos();
        assert!(terrain.is_sea([kobuleti[0] + 12_000.0 * east_part, kobuleti[1] + 12_000.0 * north_part]));
        assert_eq!(ground_at([41.87, 41.93]).0, (false, false), "Kobuleti");
        let (west, _) = ground_at([42.06, 42.24]);
        assert!(!west.1, "the sea is past the horizon of Senaki");
    }
}
