//! The shapes that the program carries: `data/bodies.bin`, written by `tools/signatures`.

use std::sync::OnceLock;

const BODIES: &[u8] = include_bytes!("../../data/bodies.bin");
const MAGIC: &[u8] = b"WBODIES1";

pub const CENTRES: usize = 12;
pub const AZIMUTHS: usize = 36;
pub const ELEVATIONS: usize = 18;
pub const BAND_COUNT: usize = 3;
/// A byte of the tables counts steps from the lowest strength.
pub const STEP_DB: f32 = 0.4;
pub const LOWEST_DB: f32 = -60.0;

/// What stands for a type that nobody described.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Fighter,
    Heavy,
    Light,
    Helicopter,
    Drone,
    Missile,
}

#[derive(Debug)]
pub struct Shape {
    pub name: String,
    /// Each with its own length, in metres.
    kinds: Vec<(String, f32)>,
    class: Option<u8>,
    pub length_m: f32,
    pub rotors: Vec<Rotor>,
    pub engines: Vec<Engine>,
    /// By axis, then the fore half of each centre, then their aft half: from the middle of the length, aft, right and up.
    pub points: [[f32; 2 * CENTRES]; 3],
    /// By band, elevation, azimuth, then centre.
    table: &'static [u8],
}

/// Of a helicopter, or a propeller.
#[derive(Debug)]
pub struct Rotor {
    pub centre: [f32; 3],
    pub axis: [f32; 3],
    pub radius_m: f32,
    pub chord_m: f32,
    /// Over the chord.
    pub thickness: f32,
    pub blades: u32,
    pub turns_per_s: f32,
}

/// Blades seen through an intake or a nozzle.
#[derive(Debug)]
pub struct Engine {
    pub centre: [f32; 3],
    pub axis: [f32; 3],
    pub area_m2: f32,
    pub blades_hz: f32,
}

impl Class {
    pub fn from_tags(tags: &[String]) -> Class {
        let classes = [("Rotorcraft", Class::Helicopter), ("Missile", Class::Missile), ("Drone", Class::Drone), ("Heavy", Class::Heavy), ("Light", Class::Light)];
        classes.into_iter().find(|(tag, _)| tags.iter().any(|known| known == tag)).map_or(Class::Fighter, |(_, class)| class)
    }

    /// Typical ones. Assumed.
    pub fn length_m(self) -> f32 {
        match self {
            Class::Fighter => 16.0,
            Class::Heavy => 35.0,
            Class::Light => 9.0,
            Class::Helicopter => 15.0,
            Class::Drone => 8.0,
            Class::Missile => 4.0,
        }
    }
}

impl Shape {
    pub fn cell(&self, band: usize, elevation: usize, azimuth: usize) -> &[u8; CENTRES] {
        let start = ((band * ELEVATIONS + elevation) * AZIMUTHS + azimuth) * CENTRES;
        self.table[start..start + CENTRES].try_into().expect("twelve bytes")
    }
}

/// With the length of that type.
pub fn shape_of(kind: &str) -> Option<(&'static Shape, f32)> {
    shapes().iter().find_map(|shape| shape.kinds.iter().find(|(known, _)| known == kind).map(|(_, length_m)| (shape, *length_m)))
}

/// Its own, or the nearest that is described.
pub fn shape_of_class(class: Class) -> &'static Shape {
    let of = |class: Class| shapes().iter().find(|shape| shape.class == Some(class as u8));
    of(class).or_else(|| of(Class::Fighter)).unwrap_or(&shapes()[0])
}

/// Those that have a shape of their own, or share one.
pub fn known_kinds() -> impl Iterator<Item = &'static str> {
    shapes().iter().flat_map(|shape| shape.kinds.iter().map(|(kind, _)| kind.as_str()))
}

fn shapes() -> &'static [Shape] {
    static SHAPES: OnceLock<Vec<Shape>> = OnceLock::new();
    SHAPES.get_or_init(|| read(BODIES).expect("a test reads data/bodies.bin"))
}

fn read(bytes: &'static [u8]) -> Option<Vec<Shape>> {
    let mut reader = Reader(bytes.strip_prefix(MAGIC)?);
    let count = u16::from_le_bytes(reader.take(2)?.try_into().ok()?);
    let shapes = (0..count).map(|_| reader.shape()).collect::<Option<Vec<_>>>()?;
    (reader.0.is_empty() && !shapes.is_empty()).then_some(shapes)
}

struct Reader(&'static [u8]);

impl Reader {
    fn take(&mut self, count: usize) -> Option<&'static [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn text(&mut self) -> Option<String> {
        let length = self.byte()?;
        String::from_utf8(self.take(usize::from(length))?.to_vec()).ok()
    }

    fn floats<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = f32::from_le_bytes(self.take(4)?.try_into().ok()?);
        }
        Some(values)
    }

    fn shape(&mut self) -> Option<Shape> {
        let name = self.text()?;
        let kind_count = self.byte()?;
        let kinds = (0..kind_count).map(|_| Some((self.text()?, self.floats::<1>()?[0]))).collect::<Option<_>>()?;
        let class = Some(self.byte()?).filter(|&class| class != u8::MAX);
        let [length_m] = self.floats()?;
        let rotor_count = self.byte()?;
        let rotors = (0..rotor_count).map(|_| self.rotor()).collect::<Option<_>>()?;
        let engine_count = self.byte()?;
        let engines = (0..engine_count).map(|_| self.engine()).collect::<Option<_>>()?;
        let mut points = [[0.0; 2 * CENTRES]; 3];
        for centre in 0..CENTRES {
            let (middle, half): ([f32; 3], [f32; 3]) = (self.floats()?, self.floats()?);
            for axis in 0..3 {
                points[axis][centre] = middle[axis] - super::POINT_PART * half[axis];
                points[axis][centre + CENTRES] = middle[axis] + super::POINT_PART * half[axis];
            }
        }
        let table = self.take(BAND_COUNT * ELEVATIONS * AZIMUTHS * CENTRES)?;
        Some(Shape { name, kinds, class, length_m, rotors, engines, points, table })
    }

    fn rotor(&mut self) -> Option<Rotor> {
        let (centre, axis) = (self.floats()?, self.floats()?);
        let [radius_m, chord_m, thickness, blades, turns_per_s] = self.floats()?;
        Some(Rotor { centre, axis, radius_m, chord_m, thickness, blades: blades as u32, turns_per_s })
    }

    fn engine(&mut self) -> Option<Engine> {
        let (centre, axis) = (self.floats()?, self.floats()?);
        let [area_m2, blades_hz] = self.floats()?;
        Some(Engine { centre, axis, area_m2, blades_hz })
    }
}
