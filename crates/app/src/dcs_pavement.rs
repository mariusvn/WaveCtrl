//! The ground of the airports as DCS itself draws it: pavement, its edges and every painted line, read from the map installed on this
//! computer and never copied into the program.
//!
//! `surface/<map>.surface5`, little-endian: the size of a description at byte 8, the description, then the numbers it speaks of, whose
//! places are counted from the end of the description. The description is a tree of which only this is read: tiles, each with a
//! 4 by 4 matrix whose last row is its place, the finest ones first; in each, meshes: for each of their columns its name, its size and its
//! place, and then the names of their material and of their category ("Runway" for anything of an airport). After the tiles come the
//! looks: a corner of a mesh has the number of one, and it gives the texture, by its place in lists of names. Oil stains and tyre tracks
//! are painted as the lines are, and only the name of their texture tells them apart. On the older maps, such as Nevada, a corner has the
//! number of its texture, in a list that comes after the names of its mesh.

use crate::dcs_ground::Reader;
use picture::Flat;
use picture::geometry::distance_m;
use picture::surface::{Line, Pavement};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// No airport is larger, from its middle.
const WITHIN_M: f64 = 6000.0;
/// From the middle of a tile to what it may hold.
const TILE_REACH_M: f64 = 8000.0;
/// Far beyond any map: it keeps a damaged file from asking for all the memory.
const MOST_DESCRIPTION_BYTES: u64 = 2_000_000_000;
const MOST_VERTICES: usize = 4_000_000;
/// Wider, it is a piece of the concrete and not the band along its edge.
const WIDEST_EDGE_M: f64 = 1.0;
/// In the names of the textures of what is not a sign.
const WEAR: [&str; 8] = ["oil", "tire", "track", "stain", "dirt", "crack", "patch", "debris"];
/// The names of the textures of a mesh take less.
const MOST_TEXTURES_BYTES: usize = 3000;
/// Where the count of the finest tiles is.
const TILE_COUNT_AT: usize = 0x4c;

/// Reads the airports one after the other on a thread of its own, as one looks at them.
pub struct Pavements {
    asked: Sender<Flat>,
    read: Receiver<(usize, Arc<Pavement>)>,
    /// Those already asked, by their place; none until they are read.
    airports: Vec<(Flat, Option<Arc<Pavement>>)>,
}

impl Pavements {
    /// `map`: the folder of a map of DCS.
    pub fn new(map: PathBuf) -> Pavements {
        let (asked, places) = channel::<Flat>();
        let (sender, read) = channel();
        std::thread::spawn(move || {
            let mut source = None;
            for (index, place) in places.iter().enumerate() {
                let source = source.get_or_insert_with(|| Source::open(&map));
                let pavement = source.as_mut().map(|source| source.around(place)).unwrap_or_default();
                if sender.send((index, Arc::new(pavement))).is_err() {
                    return;
                }
            }
        });
        Pavements { asked, read, airports: Vec::new() }
    }

    /// That of the airport there, once it is read; asks for it the first time. Whether to look again soon.
    pub fn at(&mut self, airport: Flat) -> (Option<Arc<Pavement>>, bool) {
        for (index, pavement) in self.read.try_iter() {
            self.airports[index].1 = Some(pavement);
        }
        match self.airports.iter().find(|(place, _)| *place == airport) {
            Some((_, pavement)) => (pavement.clone().filter(|pavement| !pavement.is_empty()), pavement.is_none()),
            None => {
                let is_asked = self.asked.send(airport).is_ok();
                self.airports.push((airport, None));
                (None, is_asked)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Pavement,
    Paint,
}

/// Where the numbers of a mesh are.
#[derive(Clone, PartialEq, Debug)]
struct Mesh {
    role: Role,
    /// Of its tile: east and north.
    tile: Flat,
    vertex_count: usize,
    vertices_at: u64,
    corners_at: u64,
    corner_count: usize,
    /// The number of its look for each vertex, for paint only.
    looks_at: Option<u64>,
    /// On the older maps, instead of the looks of the whole map: for each texture of this mesh, whether it is wear.
    own_wear: Option<Vec<bool>>,
}

struct Source {
    file: File,
    meshes: Vec<Mesh>,
    /// For each look, whether it is wear and no sign.
    wear: Vec<bool>,
    numbers_at: u64,
}

impl Source {
    fn open(map: &Path) -> Option<Source> {
        let Description { file, bytes: description, numbers_at } = open(map, "surface", "surface5", b"Surface5File")?;
        let tile_count = number_at(&description, TILE_COUNT_AT)?;
        // one more: what follows the finest ones are the same places again, coarser
        let mut tiles: Vec<(usize, Flat)> = tiles(&description).take(tile_count + 1).collect();
        let end = tiles.get(tile_count).map_or(description.len(), |&(at, _)| at);
        tiles.truncate(tile_count);
        let wear = wear(&description[end..]).unwrap_or_default();
        Some(Source { file, meshes: meshes(&description[..end], &tiles), wear, numbers_at })
    }

    fn around(&mut self, airport: Flat) -> Pavement {
        let near = |mesh: &&Mesh| (0..2).all(|axis| (mesh.tile[axis] - airport[axis]).abs() < TILE_REACH_M + WITHIN_M);
        let wanted: Vec<Mesh> = self.meshes.iter().filter(near).cloned().collect();
        let mut pavement = Pavement::default();
        for mesh in wanted {
            if let Some(triangles) = self.triangles(&mesh) {
                let is_inside = |triangle: &&[Flat; 3]| distance_m(triangle[0], airport) < WITHIN_M;
                add(&mut pavement, mesh.role, &triangles.iter().filter(is_inside).copied().collect::<Vec<_>>());
            }
        }
        pavement.outline = outline(&pavement.surface);
        pavement
    }

    fn triangles(&mut self, mesh: &Mesh) -> Option<Vec<[Flat; 3]>> {
        let vertices = self.read(mesh.vertices_at, mesh.vertex_count * 12)?;
        let corners = self.read(mesh.corners_at, mesh.corner_count * 4)?;
        let real = |at: usize| Some(f64::from(f32::from_le_bytes(vertices.get(at..at + 4)?.try_into().ok()?))).filter(|value| value.is_finite());
        // north, height, east
        let vertex = |index: usize| Some([mesh.tile[0] + real(index * 12 + 8)?, mesh.tile[1] + real(index * 12)?]);
        let corner = |index: usize| number_at(&corners, index * 4);
        let looks = mesh.looks_at.and_then(|at| self.read(at, mesh.vertex_count * 4)).unwrap_or_default();
        let wear = mesh.own_wear.as_ref().unwrap_or(&self.wear);
        let is_wear = |vertex: usize| number_at(&looks, vertex * 4).and_then(|look| wear.get(look)).is_some_and(|&is_wear| is_wear);
        let all = (0..mesh.corner_count / 3).map(|index| Some([corner(index * 3)?, corner(index * 3 + 1)?, corner(index * 3 + 2)?]));
        let wanted = all.filter(|triangle| !triangle.is_some_and(|[first, ..]| is_wear(first)));
        wanted.map(|triangle| triangle.and_then(|[a, b, c]| Some([vertex(a)?, vertex(b)?, vertex(c)?]))).collect()
    }

    fn read(&mut self, at: u64, byte_count: usize) -> Option<Vec<u8>> {
        column_bytes(&mut self.file, self.numbers_at.checked_add(at)?, byte_count)
    }
}

/// The beginning of a file of a map of DCS, which says where the numbers that follow it are.
pub struct Description {
    pub file: File,
    pub bytes: Vec<u8>,
    /// The places of the numbers are counted from there.
    pub numbers_at: u64,
}

/// The file with this extension in a folder of a map. `kind`: a part of the name that it begins with.
pub fn open(map: &Path, folder: &str, extension: &str, kind: &[u8]) -> Option<Description> {
    let inside = |folder: &Path, is_it: &dyn Fn(&Path) -> bool| std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path()).find(|path| is_it(path));
    // "Map" for some maps and "map" for others: outside Windows they differ
    let folder = inside(map, &|path| path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(folder)))?;
    let mut file = File::open(inside(&folder, &|path| path.extension().is_some_and(|other| other.eq_ignore_ascii_case(extension)))?).ok()?;
    let mut bytes = Vec::new();
    (&mut file).take(TILE_COUNT_AT as u64 + 4).read_to_end(&mut bytes).ok()?;
    let numbers_at = u64::from_le_bytes(bytes.get(8..16)?.try_into().ok()?);
    if numbers_at > MOST_DESCRIPTION_BYTES || !bytes.windows(kind.len()).any(|name| name == kind) {
        return None;
    }
    (&mut file).take(numbers_at.saturating_sub(bytes.len() as u64)).read_to_end(&mut bytes).ok()?;
    Some(Description { file, bytes, numbers_at })
}

/// Of a file: `byte_count` bytes there, or none.
pub fn column_bytes(file: &mut File, at: u64, byte_count: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut bytes = Vec::new();
    file.take(byte_count as u64).read_to_end(&mut bytes).ok()?;
    (bytes.len() == byte_count).then_some(bytes)
}

pub fn number_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

const MATRIX_BYTES: usize = 64;

/// Where each begins in the description, and its place on the map.
pub fn tiles(description: &[u8]) -> impl Iterator<Item = (usize, Flat)> {
    (0..description.len().saturating_sub(MATRIX_BYTES)).filter_map(|at| Some((at, tile_at(description, at)?)))
}

/// The place of a tile, if its matrix begins there: tiles are moved, never turned.
fn tile_at(description: &[u8], at: usize) -> Option<Flat> {
    const ONE: [u8; 4] = 1f32.to_le_bytes();
    let matrix = description.get(at..at + MATRIX_BYTES)?;
    // asked of every byte: what is rare comes first
    if matrix[3] != ONE[3] || matrix[2] != ONE[2] {
        return None;
    }
    let value = |index: usize| -> [u8; 4] { [0, 1, 2, 3].map(|byte| matrix[index * 4 + byte]) };
    let is_unit = (0..12).chain([15]).all(|index| value(index) == if index % 5 == 0 { ONE } else { [0; 4] });
    let place = [14, 12].map(|index| f64::from(f32::from_le_bytes(value(index))));
    (is_unit && place.iter().all(|metres| metres.is_finite())).then_some(place)
}

const CATEGORY: &[u8] = b"\x06\0\0\0Runway";

fn meshes(description: &[u8], tiles: &[(usize, Flat)]) -> Vec<Mesh> {
    let is_category = |&at: &usize| description[at + 4] == b'R' && description[at..].starts_with(CATEGORY);
    let places = (0..description.len().saturating_sub(CATEGORY.len())).filter(is_category);
    places.filter_map(|at| {
        let next_tile = tiles.partition_point(|&(tile_at, _)| tile_at < at);
        mesh(description, at, tiles[next_tile.checked_sub(1)?].1)
    })
    .collect()
}

/// A mesh is its columns, then its names: from those of an airport one goes back to what they are the names of. `category_at`: after the
/// name of the material, whose length comes before it, as for every text.
fn mesh(description: &[u8], category_at: usize, tile: Flat) -> Option<Mesh> {
    let material_at = text_before(description, category_at)?;
    let material = &description[material_at + 4..category_at];
    let role = match () {
        // "RunwayOnlay5.0" on the older maps, such as Nevada
        () if material.windows(11).any(|part| part == b"RunwayOnlay") => Role::Paint,
        // "OnlayMarks": the wear of the concrete and the rubber of the tyres
        () if material.windows(5).any(|part| part == b"Onlay") => return None,
        () => Role::Pavement,
    };
    // two numbers between the columns and the names
    let columns = columns_before(description, material_at.checked_sub(8)?)?;
    let (vertices_bytes, vertices_at) = *columns.get(&b"P"[..]).or_else(|| columns.get(&b"parametricUVW"[..]))?;
    let (corners_bytes, corners_at) = *columns.get(&b"TRI"[..])?;
    let (vertex_count, corner_count) = (vertices_bytes as usize / 12, corners_bytes as usize / 4);
    let is_sound = vertex_count <= MOST_VERTICES && corner_count <= 6 * MOST_VERTICES;
    let place_of = |column: &[u8]| columns.get(column).map(|&(_, at)| at).filter(|_| role == Role::Paint);
    let (looks_at, own_wear) = match place_of(b"materialParamsIndex") {
        Some(at) => (Some(at), None),
        None => (place_of(b"fabricTextureIndex"), own_wear(&description[category_at..])),
    };
    is_sound.then_some(Mesh { role, tile, vertex_count, vertices_at, corners_at, corner_count, looks_at, own_wear })
}

/// The size and the place of each column of a mesh, by its name. `end`: where they end.
pub fn columns_before(description: &[u8], mut end: usize) -> Option<HashMap<&[u8], (u64, u64)>> {
    let mut columns: HashMap<&[u8], (u64, u64)> = HashMap::new();
    // of each: a number, its name, eight bytes, its size, its place in six bytes
    while let Some(name_at) = end.checked_sub(COLUMN_BYTES).and_then(|name_end| text_before(description, name_end)) {
        let name_end = end - COLUMN_BYTES;
        let size = u64::from_le_bytes(description[name_end + 8..name_end + 16].try_into().ok()?);
        let mut place = [0; 8];
        place[..6].copy_from_slice(&description[name_end + 16..end]);
        columns.insert(&description[name_at + 4..name_end], (size, u64::from_le_bytes(place)));
        end = name_at.checked_sub(4)?;
        if columns.len() > 40 {
            return None;
        }
    }
    Some(columns)
}

/// "fabricTexture", then "!fabric:fabric.default.tif|fabric.afbmarking.tif". `description`: from the category of the mesh.
fn own_wear(description: &[u8]) -> Option<Vec<bool>> {
    const LIST: &[u8] = b"\x0d\0\0\0fabricTexture";
    let near = &description[..description.len().min(MOST_TEXTURES_BYTES)];
    let at = near.windows(LIST.len()).position(|part| part == LIST)?;
    let mut file = Reader(&description[at + LIST.len()..]);
    file.take(8)?;
    let names = file.text()?;
    Some(names.split_once(':')?.1.split('|').map(is_wear_name).collect())
}

fn is_wear_name(texture: &str) -> bool {
    WEAR.iter().any(|word| texture.to_lowercase().contains(word))
}

/// For each look, whether its texture is wear. `description`: what follows the finest tiles. None when nothing there reads as looks.
fn wear(description: &[u8]) -> Option<Vec<bool>> {
    // the end of the materials, how many looks there are, and the two numbers that each begins with
    const FIRST: [u8; 8] = [1, 0, 0, 0, 0, 0, 0, 0];
    // a map has thousands of looks: one alone is something else
    let is_beginning = |window: &[u8]| window[8] == 1 && window[..4] == [0xff; 4] && window[8..] == FIRST && number_at(window, 4) > Some(1);
    let places = description.windows(16).enumerate().filter(|(_, window)| is_beginning(window)).map(|(at, _)| at + 4);
    places.into_iter().find_map(|at| {
        let mut file = Reader(&description[at..]);
        let looks = file.list(|file| {
            file.take(8)?;
            // colours, reals, whole numbers
            file.skip_list(16)?;
            file.skip_list(4)?;
            file.skip_list(4)?;
            // of each texture: a number, which list, its place there, and three numbers
            let textures = file.list(|file| {
                let (_, list, place) = (file.number()?, file.number()?, file.number()?);
                file.take(12)?;
                Some((list, place))
            })?;
            file.skip_list(4)?;
            file.take(4)?;
            Some(textures.first().copied())
        })?;
        let textures = file.list(|file| {
            file.take(4)?;
            let _name = file.text()?;
            let names = file.list(Reader::text)?;
            file.take(4)?;
            Some(names)
        })?;
        let is_wear = |look: &Option<(usize, usize)>| {
            let name = look.and_then(|(list, place)| textures.get(list)?.get(place));
            name.is_some_and(|name| is_wear_name(name))
        };
        (!textures.is_empty()).then(|| looks.iter().map(is_wear).collect())
    })
}

/// After the name of a column.
const COLUMN_BYTES: usize = 22;

/// Where the text that ends there begins, its length first; none when there is no text.
pub fn text_before(description: &[u8], end: usize) -> Option<usize> {
    let is_text = |at: usize| description[at + 4..end].iter().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, b'.' | b'_' | b' '));
    (1..40).filter_map(|length| end.checked_sub(length + 4)).find(|&at| number_at(description, at) == Some(end - at - 4) && is_text(at))
}

fn add(pavement: &mut Pavement, role: Role, triangles: &[[Flat; 3]]) {
    let mut rest = triangles;
    while let Some((first, others)) = rest.split_first() {
        // a stripe is two triangles
        let stripe = others.first().and_then(|second| stripe(first, second));
        let taken = if stripe.is_some() { 2 } else { 1 };
        match (role, stripe) {
            (Role::Paint, Some(line)) => pavement.paint.push(line),
            (Role::Paint, None) => pavement.signs.push(*first),
            (Role::Pavement, Some(line)) if line.width_m < WIDEST_EDGE_M => pavement.edges.push(line),
            (Role::Pavement, _) => pavement.surface.extend(&rest[..taken]),
        }
        rest = &rest[taken..];
    }
}

/// The middle line of the rectangle that two triangles make, if they do.
fn stripe(first: &[Flat; 3], second: &[Flat; 3]) -> Option<Line> {
    let lone = |one: &[Flat; 3], other: &[Flat; 3]| {
        let mut alone = one.iter().filter(|corner| !other.contains(corner));
        alone.next().copied().filter(|_| alone.next().is_none())
    };
    let (a, c) = (lone(first, second)?, lone(second, first)?);
    let mut shared = first.iter().filter(|corner| **corner != a).copied();
    let (b, d) = (shared.next()?, shared.next()?);
    let middle = |one: Flat, other: Flat| [0, 1].map(|axis| (one[axis] + other[axis]) / 2.0);
    // the corners in order: a, b, c, d
    let (ab, bc, cd, da) = (distance_m(a, b), distance_m(b, c), distance_m(c, d), distance_m(d, a));
    let is_even = |one: f64, other: f64| (one - other).abs() < 0.25 * one.max(other) + 0.05;
    let line = if ab + cd < bc + da {
        is_even(ab, cd).then(|| Line { from: middle(a, b), to: middle(c, d), width_m: (ab + cd) / 2.0 })
    } else {
        is_even(bc, da).then(|| Line { from: middle(b, c), to: middle(d, a), width_m: (bc + da) / 2.0 })
    };
    line.filter(|line| line.width_m > 0.01)
}

/// The sides that belong to one triangle only.
fn outline(triangles: &[[Flat; 3]]) -> Vec<[Flat; 2]> {
    let key = |place: Flat| place.map(|metres| (metres * 20.0).round() as i64);
    let mut sides: HashMap<[[i64; 2]; 2], ([Flat; 2], usize)> = HashMap::new();
    for triangle in triangles {
        for [from, to] in [[triangle[0], triangle[1]], [triangle[1], triangle[2]], [triangle[2], triangle[0]]] {
            let mut ends = [key(from), key(to)];
            ends.sort_unstable();
            sides.entry(ends).or_insert(([from, to], 0)).1 += 1;
        }
    }
    let mut alone: Vec<[Flat; 2]> = sides.into_values().filter(|(_, count)| *count == 1).map(|(side, _)| side).collect();
    // the same order at each run
    alone.sort_by(|a, b| a.as_flattened().iter().zip(b.as_flattened()).map(|(a, b)| a.total_cmp(b)).find(|order| order.is_ne()).unwrap_or(std::cmp::Ordering::Equal));
    alone
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file in the manner of DCS's: two tiles in the same place, the second one coarser, and in the first one a pavement and a stripe.
    fn file() -> Vec<u8> {
        let mut description = vec![0; 0x20];
        let number = |bytes: &mut Vec<u8>, value: u32| bytes.extend(value.to_le_bytes());
        let text = |bytes: &mut Vec<u8>, value: &str| {
            number(bytes, value.len() as u32);
            bytes.extend(value.as_bytes());
        };
        text(&mut description, "landscape5::Surface5File");
        [5, 4, 0, 0, 1].into_iter().for_each(|value| number(&mut description, value));
        assert_eq!(description.len(), TILE_COUNT_AT + 4);
        let tile = |bytes: &mut Vec<u8>| {
            let matrix = [1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 200_000.0, 0.0, -30_000.0, 1.0];
            matrix.into_iter().for_each(|value| bytes.extend(value.to_le_bytes()));
        };
        let mut numbers = Vec::new();
        tile(&mut description);
        // 100 m by 40 m, a stripe of 20 cm along it, two stains that pass for paint, the second as on older maps, and the wear of the concrete
        for (material, half_width_m, look) in [("Runway5.1", 20.0f32, 0), ("OldRunwayOnlay5.1", 0.1, 0), ("RunwayOnlay5.1", 3.0, 1), ("RunwayOnlay5.0", 5.0, 1), ("OnlayMarks5.1", 4.0, 0)] {
            [5, 2, 4, 3].into_iter().for_each(|value| number(&mut description, value));
            let vertices: Vec<u8> = [[0.0, -half_width_m], [0.0, half_width_m], [100.0, half_width_m], [100.0, -half_width_m]].iter().flat_map(|[north_m, east_m]| [*north_m, 55.0, *east_m]).flat_map(f32::to_le_bytes).collect();
            let corners: Vec<u8> = [0u32, 1, 2, 2, 3, 0].into_iter().flat_map(u32::to_le_bytes).collect();
            let looks: Vec<u8> = [look; 4].into_iter().flat_map(u32::to_le_bytes).collect();
            let is_old = material.ends_with("5.0");
            for (name, column) in [("P", vertices), (if is_old { "fabricTextureIndex" } else { "materialParamsIndex" }, looks), ("TRI", corners)] {
                number(&mut description, 1);
                text(&mut description, name);
                description.extend([0; 8]);
                description.extend((column.len() as u64).to_le_bytes());
                description.extend(&(numbers.len() as u64).to_le_bytes()[..6]);
                numbers.extend(column);
            }
            [0, 2].into_iter().for_each(|value| number(&mut description, value));
            text(&mut description, material);
            text(&mut description, "Runway");
            if is_old {
                text(&mut description, "fabricTexture");
                [0, 1].into_iter().for_each(|value| number(&mut description, value));
                text(&mut description, "!fabric:fabric.afbmarking.tif|fabric.concrete_dirtmask_01.tif");
            }
            // three numbers, two bytes, a box, a number
            description.extend([0; 12 + 2 + 24 + 4]);
        }
        tile(&mut description);
        text(&mut description, "Runway5.1");
        text(&mut description, "Runway");
        description.extend([0; 200]);
        // the end of the materials, then two looks: one texture each, the first and the second of the first list
        [u32::MAX, 2].into_iter().for_each(|value| number(&mut description, value));
        for place in [0, 1] {
            [1, 0, 0, 0, 0, 1, 2, 0, place, 1, 0, u32::MAX, 0, 32].into_iter().for_each(|value| number(&mut description, value));
        }
        [1, 1].into_iter().for_each(|value| number(&mut description, value));
        text(&mut description, "!fabric");
        number(&mut description, 2);
        ["fabric.afb_marking.tif", "fabric.afb_oil_stains.tif"].into_iter().for_each(|name| text(&mut description, name));
        number(&mut description, 0);
        let size = description.len() as u64;
        description[8..16].copy_from_slice(&size.to_le_bytes());
        description.extend(numbers);
        description
    }

    fn read(name: &str, bytes: &[u8]) -> Option<Pavement> {
        let map = std::env::temp_dir().join(format!("wavectrl-{}-{name}", std::process::id()));
        std::fs::create_dir_all(map.join("surface")).unwrap();
        std::fs::write(map.join("surface/test.surface5"), bytes).unwrap();
        let read = Source::open(&map).map(|mut source| source.around([-30_000.0, 200_000.0]));
        std::fs::remove_dir_all(map).unwrap();
        read
    }

    #[test]
    fn a_map_gives_its_pavement_and_its_lines() {
        let pavement = read("whole", &file()).unwrap();
        assert_eq!((pavement.surface.len(), pavement.outline.len(), pavement.signs.len()), (2, 4, 0));
        let [line] = pavement.paint[..] else { panic!("{:?}", pavement.paint) };
        let along = if line.from[1] < line.to[1] { [line.from, line.to] } else { [line.to, line.from] };
        assert_eq!(along.map(|place| place.map(f64::round)), [[-30_000.0, 200_000.0], [-30_000.0, 200_100.0]]);
        assert!((line.width_m - 0.2).abs() < 0.01);
    }

    #[test]
    fn a_damaged_map_gives_less_and_never_fails() {
        let whole = file();
        for length in (0..whole.len()).step_by(37) {
            let pavement = read("cut", &whole[..length]).unwrap_or_default();
            assert!(pavement.surface.len() <= 2);
        }
    }

    /// `cargo test --release -p wavectrl pavements_installed -- --ignored --nocapture`
    #[test]
    #[ignore = "needs DCS on this computer"]
    fn the_pavements_installed_here() {
        for (map, place) in [("Syria", [-35_240.0, 221_208.0]), ("Caucasus", [647_300.0, -281_700.0]), ("Nevada", [-17_300.0, -398_200.0])] {
            for folder in crate::control::dcs_towers::installations() {
                let start = std::time::Instant::now();
                let Some(mut source) = Source::open(&folder.join("Mods/terrains").join(map)) else { continue };
                let opened = start.elapsed();
                let pavement = source.around(place);
                println!("{map}: {} meshes in {opened:?}, then {:?}: {} triangles, {} sides, {} edges, {} lines, {} signs", source.meshes.len(), start.elapsed() - opened, pavement.surface.len(), pavement.outline.len(), pavement.edges.len(), pavement.paint.len(), pavement.signs.len());
                assert!(!pavement.is_empty() && !pavement.paint.is_empty());
            }
        }
    }
}
