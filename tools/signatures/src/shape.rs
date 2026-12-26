//! The description of a shape, `shapes/<name>.txt`: README.md says what each line means.

use crate::vector::{Vector, unit};

pub const CLASSES: [&str; 6] = ["fighter", "heavy", "light", "helicopter", "drone", "missile"];

#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub name: String,
    /// Changes with its parts, whatever the comments and the spaces. `full_wave.py` computes the same.
    pub key: String,
    /// Types of the simulator that share it, each with its own length.
    pub kinds: Vec<(String, f64)>,
    /// It stands for this class when a type is unknown.
    pub class: Option<usize>,
    pub length_m: f64,
    /// What the middle direction must give at least in L and S band, once the small details are added.
    pub median_m2: f64,
    /// The same in every direction: its geometry would not tell.
    pub flat_m2: Option<f64>,
    pub parts: Vec<Part>,
    pub rotors: Vec<Rotor>,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    pub form: Form,
}

#[derive(Clone, Debug)]
pub enum Form {
    /// Sections along x: x, height of the middle, half width, half height; round when the exponent is 2, squarer above.
    Tube { exponent: f64, side_m: f64, sections: Vec<[f64; 4]> },
    /// Leading edge at the root and at the tip; `side` mirrors it.
    Wing { thickness: f64, root: Vector, tip: Vector, root_chord_m: f64, tip_chord_m: f64, side: f64 },
    Cavity(Cavity),
}

#[derive(Clone, Copy, Debug)]
pub struct Cavity {
    pub centre: Vector,
    pub axis: Vector,
    pub area_m2: f64,
    pub diameter_m: f64,
    /// Share of the wave that comes back out. Under 1, it lies behind glass or a radome.
    pub return_share: f64,
    /// Blades that pass each second behind it, when it is an engine.
    pub blades_hz: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Rotor {
    pub centre: Vector,
    pub axis: Vector,
    pub radius_m: f64,
    pub blades: u32,
    pub chord_m: f64,
    pub thickness: f64,
    pub turns_per_s: f64,
}

impl Shape {
    pub fn read(path: &std::path::Path) -> Result<Shape, String> {
        let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut shape = Shape { name, key: key_of(&text), ..Shape::default() };
        for (index, line) in text.lines().enumerate() {
            shape.read_line(line.trim()).map_err(|reason| format!("{}, line {}: {reason}", path.display(), index + 1))?;
        }
        if shape.length_m <= 0.0 || shape.median_m2 <= 0.0 && shape.flat_m2.is_none() {
            return Err(format!("{}: no length_m, or neither median_m2 nor flat_m2", path.display()));
        }
        for (_, length_m) in &mut shape.kinds {
            if *length_m == 0.0 {
                *length_m = shape.length_m;
            }
        }
        Ok(shape)
    }

    fn read_line(&mut self, line: &str) -> Result<(), String> {
        let Some((key, rest)) = line.split_once(' ').filter(|(key, _)| !key.starts_with('#')) else { return Ok(()) };
        let words: Vec<&str> = rest.split_whitespace().collect();
        let first = || number(words.first().ok_or("nothing after the key")?);
        match key {
            "kinds" => {
                for kind in rest.split('|') {
                    // 0 until the length of the shape is known
                    let (kind, length_m) = kind.split_once('@').map_or(Ok((kind, 0.0)), |(kind, length_m)| number(length_m.trim()).map(|length_m| (kind, length_m)))?;
                    self.kinds.push((kind.trim().into(), length_m));
                }
            }
            "class" => self.class = Some(CLASSES.iter().position(|class| *class == rest).ok_or("no such class")?),
            // what follows the number says where it comes from
            "length_m" => self.length_m = first()?,
            "median_m2" => self.median_m2 = first()?,
            "flat_m2" => self.flat_m2 = Some(first()?),
            "tube" | "wing" | "cavity" | "rotor" => {
                let [name, mirror, words @ ..] = words.as_slice() else { return Err("a name and `m` or `-` are missing".into()) };
                match *mirror {
                    "-" => self.add_part(key, name, words, 1.0)?,
                    "m" => {
                        self.add_part(key, &format!("{name}_R"), words, 1.0)?;
                        self.add_part(key, &format!("{name}_L"), words, -1.0)?;
                    }
                    _ => return Err("`m` for a part on each side, or `-`".into()),
                }
            }
            _ => return Err(format!("what is {key}?")),
        }
        Ok(())
    }

    fn add_part(&mut self, key: &str, name: &str, words: &[&str], side: f64) -> Result<(), String> {
        let word = |index: usize| words.get(index).copied().ok_or(format!("word {} is missing", index + 3));
        let value = |index| number(word(index)?);
        let mirrored = |[x, y, z]: Vector| [x, y * side, z];
        let place = |index| Ok::<_, String>(mirrored(numbers(word(index)?)?));
        let form = match key {
            "tube" => {
                let (side_m, first_section) = match word(1)?.strip_prefix('y') {
                    Some(side_m) => (number(side_m)? * side, 2),
                    None => (0.0, 1),
                };
                let sections = words[first_section..].iter().map(|section| numbers(section)).collect::<Result<Vec<_>, _>>()?;
                if sections.len() < 2 || !sections.is_sorted_by(|a, b| a[0] < b[0]) {
                    return Err("sections must go aft, two at least".into());
                }
                Form::Tube { exponent: value(0)?, side_m, sections }
            }
            // its own side is kept apart, so that the outside of its surface is known
            "wing" => Form::Wing { thickness: value(0)?, root: numbers(word(1)?)?, tip: numbers(word(2)?)?, root_chord_m: value(3)?, tip_chord_m: value(4)?, side },
            "cavity" => {
                let blades_hz = words.get(5).map(|word| number(word)).transpose()?;
                Form::Cavity(Cavity { centre: place(0)?, axis: unit(place(1)?), area_m2: value(2)?, diameter_m: value(3)?, return_share: value(4)?, blades_hz })
            }
            _ => {
                let rotor = Rotor { centre: place(0)?, axis: unit(place(1)?), radius_m: value(2)?, blades: value(3)? as u32, chord_m: value(4)?, thickness: value(5)?, turns_per_s: value(6)? };
                self.rotors.push(rotor);
                return Ok(());
            }
        };
        self.parts.push(Part { name: name.into(), form });
        Ok(())
    }
}

fn key_of(text: &str) -> String {
    let is_solid = |line: &&str| ["tube ", "wing ", "cavity "].iter().any(|key| line.starts_with(key));
    let mut key = 0xcbf2_9ce4_8422_2325u64;
    for line in text.lines().map(str::trim).filter(is_solid) {
        for byte in line.split_whitespace().collect::<Vec<_>>().join(" ").bytes().chain([b'\n']) {
            key = (key ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
    format!("{key:016x}")
}

fn number(text: &str) -> Result<f64, String> {
    text.parse().map_err(|_| format!("{text} is not a number"))
}

fn numbers<const N: usize>(text: &str) -> Result<[f64; N], String> {
    let values = text.split(',').map(number).collect::<Result<Vec<_>, _>>()?;
    values.try_into().map_err(|_| format!("{text}: {N} numbers were expected"))
}
