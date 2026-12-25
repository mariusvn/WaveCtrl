//! The letters of the labels as one picture of signed distances: sharp at any size and any scale factor from a single picture.

use std::sync::OnceLock;
use ttf_parser::{Face, OutlineBuilder};

/// Every letter of B612 Mono is that wide.
pub const ADVANCE_EM: f32 = 0.65;

/// Fine enough for a letter of 60 points, coarse enough to stay smooth at 10.
pub const TEXELS_PER_EM: f32 = 64.0;

/// Texels on each side of an outline over which the distance is kept: antialiasing needs half a pixel, which is 4 texels in a text of
/// 8 pixels.
pub const DISTANCE_RANGE: f32 = 6.0;

/// Every letter of the picture has its cell. The pen stands in it at `PEN_X`, `BASELINE`.
const CELL_WIDTH: usize = 60;
const CELL_HEIGHT: usize = 93;
const PEN_X: f32 = 8.0;
const BASELINE: f32 = 70.0;
const CELLS_PER_ROW: usize = 34;

/// Top of every glyph, the same for all: the renderer finds the baseline from it and puts it on a whole pixel.
pub const TOP_EM: f32 = -BASELINE / TEXELS_PER_EM;

const REGULAR: &[u8] = include_bytes!("../assets/fonts/B612Mono-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../assets/fonts/B612Mono-Bold.ttf");

/// Drawn for a character the font does not have: a small box.
const FALLBACK: char = '\u{fffd}';

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glyph {
    /// Left, top, right, bottom from the pen on the baseline, y down, padding included.
    pub bounds_em: [f32; 4],
    /// The same rectangle in the picture, 0 to 1.
    pub atlas: [f32; 4],
}

/// One byte per texel: 128 on the outline, more inside; `DISTANCE_RANGE` texels away: 255 or 1.
pub struct Atlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

struct Font {
    atlas: Atlas,
    /// Regular, then bold.
    weights: [Weight; 2],
}

struct Weight {
    /// The fallback first.
    glyphs: Vec<Glyph>,
    /// Indexes in `glyphs` of the first 256 characters: nearly all the text there is.
    latin: [u16; 256],
    /// The others, in order.
    others: Vec<(char, u16)>,
}

/// None for what has no ink: spaces.
pub fn glyph(character: char, is_bold: bool) -> Option<&'static Glyph> {
    if character.is_whitespace() || character.is_control() {
        return None;
    }
    let weight = &font().weights[is_bold as usize];
    let index = match weight.latin.get(character as usize) {
        Some(&index) => index,
        None => weight.others.binary_search_by_key(&character, |&(other, _)| other).map_or(0, |found| weight.others[found].1),
    };
    weight.glyphs.get(index as usize)
}

pub fn atlas() -> &'static Atlas {
    &font().atlas
}

fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(build)
}

/// A piece of outline in the texels of a cell, y down: from x, y to x, y.
type Segment = [f32; 4];

fn build() -> Font {
    let mut outlines: Vec<Vec<Segment>> = Vec::new();
    let weights = [REGULAR, BOLD].map(|file| {
        let face = Face::parse(file, 0).expect("the font is part of the program");
        let first_cell = outlines.len();
        let mut weight = Weight { glyphs: Vec::new(), latin: [0; 256], others: Vec::new() };
        for character in characters() {
            let Some(outline) = outline(&face, character) else { continue };
            let index = weight.glyphs.len() as u16;
            match weight.latin.get_mut(character as usize) {
                Some(place) => *place = index,
                None => weight.others.push((character, index)),
            }
            weight.glyphs.push(glyph_of(&outline, first_cell + index as usize));
            outlines.push(outline);
        }
        weight.others.sort_unstable();
        weight
    });
    let (width, height) = (CELLS_PER_ROW * CELL_WIDTH, outlines.len().div_ceil(CELLS_PER_ROW) * CELL_HEIGHT);
    let mut font = Font { atlas: Atlas { width: width as u32, height: height as u32, pixels: rasterize(&outlines, width, height) }, weights };
    // known only now: how high the picture is
    for glyph in font.weights.iter_mut().flat_map(|weight| &mut weight.glyphs) {
        let [left, top, right, bottom] = glyph.atlas;
        glyph.atlas = [left / width as f32, top / height as f32, right / width as f32, bottom / height as f32];
    }
    font
}

fn characters() -> impl Iterator<Item = char> {
    [FALLBACK].into_iter().chain('!'..='~').chain('\u{a1}'..='\u{ff}').chain("ŒœŸ‘’“”€▲▼↑↓→←…–—•✓−≤≥".chars())
}

/// `atlas` is still in texels.
fn glyph_of(outline: &[Segment], cell: usize) -> Glyph {
    let xs = outline.iter().flat_map(|segment| [segment[0], segment[2]]);
    let left = (xs.clone().fold(f32::MAX, f32::min) - DISTANCE_RANGE).floor().max(0.0);
    let right = (xs.fold(f32::MIN, f32::max) + DISTANCE_RANGE).ceil().min(CELL_WIDTH as f32);
    let lowest = outline.iter().flat_map(|segment| [segment[1], segment[3]]).fold(f32::MIN, f32::max);
    let bottom = (lowest + DISTANCE_RANGE).ceil().min(CELL_HEIGHT as f32);
    let (cell_x, cell_y) = ((cell % CELLS_PER_ROW * CELL_WIDTH) as f32, (cell / CELLS_PER_ROW * CELL_HEIGHT) as f32);
    Glyph {
        bounds_em: [(left - PEN_X) / TEXELS_PER_EM, TOP_EM, (right - PEN_X) / TEXELS_PER_EM, (bottom - BASELINE) / TEXELS_PER_EM],
        atlas: [cell_x + left, cell_y, cell_x + right, cell_y + bottom],
    }
}

// ---------------- outlines ----------------

/// None when the font has no ink for it.
fn outline(face: &Face, character: char) -> Option<Vec<Segment>> {
    let mut outline = Outline { segments: Vec::new(), texels_per_unit: TEXELS_PER_EM / face.units_per_em() as f32, start: [0.0; 2], pen: [0.0; 2] };
    // the font has no ▲ and its ▼ has another size
    match character {
        '▲' => outline.polygon(&[[0.325, 0.576], [0.565, 0.168], [0.085, 0.168]]),
        '▼' => outline.polygon(&[[0.325, 0.096], [0.085, 0.504], [0.565, 0.504]]),
        FALLBACK => {
            outline.polygon(&[[0.1, 0.0], [0.1, 0.7], [0.55, 0.7], [0.55, 0.0]]);
            // the other way round: a hole
            outline.polygon(&[[0.17, 0.07], [0.48, 0.07], [0.48, 0.63], [0.17, 0.63]]);
        }
        _ => {
            face.outline_glyph(face.glyph_index(character)?, &mut outline)?;
        }
    }
    (!outline.segments.is_empty()).then_some(outline.segments)
}

struct Outline {
    segments: Vec<Segment>,
    texels_per_unit: f32,
    start: [f32; 2],
    pen: [f32; 2],
}

impl Outline {
    fn texel(&self, x: f32, y: f32) -> [f32; 2] {
        [PEN_X + x * self.texels_per_unit, BASELINE - y * self.texels_per_unit]
    }

    fn draw_to(&mut self, to: [f32; 2]) {
        if to != self.pen {
            self.segments.push([self.pen[0], self.pen[1], to[0], to[1]]);
            self.pen = to;
        }
    }

    /// Corners in ems, y up.
    fn polygon(&mut self, corners_em: &[[f32; 2]]) {
        let to_texel = |[x, y]: [f32; 2]| [PEN_X + x * TEXELS_PER_EM, BASELINE - y * TEXELS_PER_EM];
        self.pen = to_texel(corners_em[corners_em.len() - 1]);
        corners_em.iter().for_each(|&corner| self.draw_to(to_texel(corner)));
    }

    /// Follows the curve `at`, from 0 to 1. `bend`: how far its control points are from a straight line, in texels.
    fn curve(&mut self, bend: f32, at: impl Fn(f32) -> [f32; 2]) {
        // stays within 0.05 texel of it: far below what 8 bits hold
        let steps = (bend / 0.2).sqrt().ceil().clamp(1.0, 16.0) as usize;
        (1..=steps).for_each(|i| self.draw_to(at(i as f32 / steps as f32)));
    }
}

fn bend(from: [f32; 2], control: [f32; 2], to: [f32; 2]) -> f32 {
    (from[0] - 2.0 * control[0] + to[0]).hypot(from[1] - 2.0 * control[1] + to[1])
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.texel(x, y);
        self.pen = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.draw_to(self.texel(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (from, control, to) = (self.pen, self.texel(x1, y1), self.texel(x, y));
        self.curve(bend(from, control, to), |t| {
            let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            [0, 1].map(|axis| a * from[axis] + b * control[axis] + c * to[axis])
        });
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (from, first, second, to) = (self.pen, self.texel(x1, y1), self.texel(x2, y2), self.texel(x, y));
        self.curve(3.0 * bend(from, first, second).max(bend(first, second, to)), |t| {
            let s = 1.0 - t;
            let (a, b, c, d) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            [0, 1].map(|axis| a * from[axis] + b * first[axis] + c * second[axis] + d * to[axis])
        });
    }

    fn close(&mut self) {
        self.draw_to(self.start);
    }
}

// ---------------- distances ----------------

fn rasterize(outlines: &[Vec<Segment>], width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0; width * height];
    let rows = height / CELL_HEIGHT;
    let threads = std::thread::available_parallelism().map_or(4, |count| count.get()).clamp(1, rows);
    let rows_per_thread = rows.div_ceil(threads);
    std::thread::scope(|scope| {
        let bands = pixels.chunks_mut(rows_per_thread * CELL_HEIGHT * width).zip(outlines.chunks(rows_per_thread * CELLS_PER_ROW));
        for (band, outlines) in bands {
            scope.spawn(move || {
                let mut cell = Cell::default();
                for (i, outline) in outlines.iter().enumerate() {
                    cell.measure(outline);
                    let corner = i / CELLS_PER_ROW * CELL_HEIGHT * width + i % CELLS_PER_ROW * CELL_WIDTH;
                    for (y, row) in cell.distances.chunks_exact(CELL_WIDTH).enumerate() {
                        for (texel, distance) in band[corner + y * width..].iter_mut().zip(row) {
                            *texel = (128.0 + distance / DISTANCE_RANGE * 127.0).round() as u8;
                        }
                    }
                }
            });
        }
    });
    pixels
}

/// Working memory for one letter after the other.
#[derive(Default)]
struct Cell {
    /// Texels to the outline, positive inside.
    distances: Vec<f32>,
    /// Where the outline crosses a row of texels, and whether it goes down there.
    crossings: Vec<(f32, bool)>,
}

impl Cell {
    fn measure(&mut self, outline: &[Segment]) {
        self.distances.clear();
        self.distances.resize(CELL_WIDTH * CELL_HEIGHT, DISTANCE_RANGE * DISTANCE_RANGE);
        // squares of distances first, each segment only where it can matter
        for &[x0, y0, x1, y1] in outline {
            let columns = texels_near(x0, x1, CELL_WIDTH);
            let (along_x, along_y) = (x1 - x0, y1 - y0);
            let square_length = along_x * along_x + along_y * along_y;
            for y in texels_near(y0, y1, CELL_HEIGHT) {
                let from_y = y as f32 + 0.5 - y0;
                let row = &mut self.distances[y * CELL_WIDTH..][..CELL_WIDTH];
                for x in columns.clone() {
                    let from_x = x as f32 + 0.5 - x0;
                    let walked = ((from_x * along_x + from_y * along_y) / square_length).clamp(0.0, 1.0);
                    let (away_x, away_y) = (from_x - walked * along_x, from_y - walked * along_y);
                    row[x] = row[x].min(away_x * away_x + away_y * away_y);
                }
            }
        }
        for (y, row) in self.distances.chunks_exact_mut(CELL_WIDTH).enumerate() {
            let middle = y as f32 + 0.5;
            self.crossings.clear();
            self.crossings.extend(outline.iter().filter(|segment| (segment[1] <= middle) != (segment[3] <= middle)).map(|&[x0, y0, x1, y1]| {
                (x0 + (middle - y0) / (y1 - y0) * (x1 - x0), y1 > y0)
            }));
            self.crossings.sort_unstable_by(|one, other| one.0.total_cmp(&other.0));
            let (mut passed, mut winding) = (0, 0);
            for (x, distance) in row.iter_mut().enumerate() {
                while let Some(&(_, goes_down)) = self.crossings.get(passed).filter(|crossing| crossing.0 <= x as f32 + 0.5) {
                    winding += if goes_down { 1 } else { -1 };
                    passed += 1;
                }
                *distance = if winding != 0 { distance.sqrt() } else { -distance.sqrt() };
            }
        }
    }
}

fn texels_near(one: f32, other: f32, count: usize) -> std::ops::Range<usize> {
    let first = (one.min(other) - DISTANCE_RANGE).floor().max(0.0) as usize;
    let end = (one.max(other) + DISTANCE_RANGE).ceil().max(0.0) as usize;
    first..end.min(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the outline of `character` has ink there; ems from the pen, y up.
    fn is_ink(character: char, x_em: f32, y_em: f32) -> bool {
        let (atlas, glyph) = (atlas(), glyph(character, false).unwrap());
        let texel = |from: f32, em: f32, size: u32| (from * size as f32 + em * TEXELS_PER_EM) as usize;
        let x = texel(glyph.atlas[0], x_em - glyph.bounds_em[0], atlas.width);
        let y = texel(glyph.atlas[1], -y_em - glyph.bounds_em[1], atlas.height);
        atlas.pixels[y * atlas.width as usize + x] > 128
    }

    #[test]
    fn every_character_of_the_interface_is_there_and_has_ink() {
        let atlas = atlas();
        assert_eq!(atlas.pixels.len(), (atlas.width * atlas.height) as usize);
        assert!(atlas.width <= 2048 && atlas.height <= 2048);
        for is_bold in [false, true] {
            let fallback = glyph(FALLBACK, is_bold).unwrap();
            for character in ('!'..='~').chain("ÀÂÆÇÈÉÊËÎÏÔŒÙÛÜŸàâæçèéêëîïôœùûüÿ«»▲▼↑↓→←…–—°·×½•✓".chars()) {
                let glyph = glyph(character, is_bold).unwrap();
                assert_ne!(glyph, fallback, "{character}");
                let [left, top, right, bottom] = [0, 1, 2, 3].map(|i| (glyph.atlas[i] * [atlas.width, atlas.height][i % 2] as f32).round() as usize);
                let ink = (top..bottom).flat_map(|y| &atlas.pixels[y * atlas.width as usize..][left..right]).filter(|&&texel| texel > 128).count();
                assert!(ink > 20, "{character}: {ink}");
            }
            assert_eq!(glyph('漢', is_bold), Some(fallback));
            assert!([' ', '\u{a0}', '\n'].iter().all(|&space| glyph(space, is_bold).is_none()));
        }
    }

    #[test]
    fn inside_and_outside_are_told_apart() {
        // across the middle of an O: out, stroke, hole, stroke, out
        let middle: Vec<bool> = (0..65).map(|i| is_ink('O', i as f32 / 100.0, 0.38)).collect();
        let changes = middle.windows(2).filter(|pair| pair[0] != pair[1]).count();
        assert!(changes == 4 && !middle[0] && !middle[32] && !middle[64], "{middle:?}");
        assert!(is_ink('▲', 0.325, 0.3) && !is_ink('▲', 0.12, 0.5) && is_ink('▼', 0.325, 0.3));
        assert!(!is_ink(FALLBACK, 0.325, 0.35) && is_ink(FALLBACK, 0.13, 0.35));
    }

    #[test]
    fn no_letter_touches_the_edge_of_its_cell() {
        let atlas = atlas();
        for (i, row) in atlas.pixels.chunks_exact(atlas.width as usize).enumerate() {
            let is_edge = [0, CELL_HEIGHT - 1].contains(&(i % CELL_HEIGHT));
            // a trace of the distance is allowed: the graphics card takes it for nothing
            assert!(!is_edge || row.iter().all(|&texel| texel < 20), "row {i}");
            assert!(row.chunks_exact(CELL_WIDTH).all(|cell| cell[0] < 20 && cell[CELL_WIDTH - 1] < 20), "row {i}");
        }
    }
}
