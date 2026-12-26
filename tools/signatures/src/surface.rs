//! The surface of a shape as flat facets, its edges, and what a ray meets first.

use crate::shape::{Cavity, Form, Shape};
use crate::vector::*;
use std::f64::consts::PI;

pub struct Facet {
    /// Seen from outside, against the clock.
    pub corners: [Vector; 4],
    pub normal: Vector,
    pub centre: Vector,
    pub part: usize,
    /// A cavity opens there: it is counted as a cavity, not as a plate.
    pub is_open: bool,
}

pub struct Edge {
    pub from: Vector,
    pub to: Vector,
    /// Where it can be seen from.
    pub outward: Vector,
    /// Of the nose of the wing; 0 when it is sharp.
    pub radius_m: f64,
    pub part: usize,
}

#[derive(Default)]
pub struct Surface {
    pub facets: Vec<Facet>,
    pub edges: Vec<Edge>,
    pub cavities: Vec<(usize, Cavity)>,
    pub part_names: Vec<String>,
}

/// Curved surfaces leave their facets by no more than this part of a wavelength: the echo of a cylinder is then right within 1 dB.
const FACETS_A_WAVELENGTH: f64 = 50.0;

impl Surface {
    pub fn new(shape: &Shape, wavelength_m: f64) -> Surface {
        let mut surface = Surface::default();
        for (part, description) in shape.parts.iter().enumerate() {
            surface.part_names.push(description.name.clone());
            match &description.form {
                Form::Tube { exponent, side_m, sections } => surface.add_tube(sections, *exponent, *side_m, wavelength_m, part),
                Form::Wing { thickness, root, tip, root_chord_m, tip_chord_m, side } => {
                    surface.add_wing([*root, *tip], [*root_chord_m, *tip_chord_m], *thickness, *side, wavelength_m, part);
                }
                Form::Cavity(cavity) => surface.cavities.push((part, *cavity)),
            }
        }
        for facet in &mut surface.facets {
            facet.is_open = surface.cavities.iter().any(|(_, cavity)| {
                let away = sub(facet.centre, cavity.centre);
                let along_m = dot(away, cavity.axis);
                dot(cavity.axis, facet.normal) > 0.95 && along_m.abs() < 0.8 && norm(sub(away, times(cavity.axis, along_m))) < 0.8 * cavity.diameter_m
            });
        }
        surface
    }

    fn add_facet(&mut self, mut corners: [Vector; 4], outward: Vector, part: usize) {
        let mut normal = cross(sub(corners[2], corners[0]), sub(corners[3], corners[1]));
        if norm(normal) < 1e-9 {
            return;
        }
        if dot(normal, outward) < 0.0 {
            corners.reverse();
            normal = times(normal, -1.0);
        }
        let centre = times(add(add(corners[0], corners[1]), add(corners[2], corners[3])), 0.25);
        self.facets.push(Facet { corners, normal: unit(normal), centre, part, is_open: false });
    }

    fn add_tube(&mut self, sections: &[[f64; 4]], exponent: f64, side_m: f64, wavelength_m: f64, part: usize) {
        let rings = smooth_sections(sections, wavelength_m);
        let widest_m = sections.iter().map(|section| section[2].max(section[3])).fold(0.0, f64::max);
        let facet_m = (8.0 * widest_m * wavelength_m / FACETS_A_WAVELENGTH).sqrt();
        let around = ((2.0 * PI * widest_m / facet_m).ceil() as usize).clamp(12, 240) / 2 * 2;
        let point = |[x, middle_z, half_width, half_height]: [f64; 4], index: usize| -> Vector {
            let (sine, cosine) = (2.0 * PI * (index as f64 + 0.5) / around as f64).sin_cos();
            let squared = |part: f64| part.signum() * part.abs().powf(2.0 / exponent);
            [x, side_m + half_width * squared(cosine), middle_z + half_height * squared(sine)]
        };
        for pair in rings.windows(2) {
            for index in 0..around {
                let corners = [point(pair[0], index), point(pair[1], index), point(pair[1], index + 1), point(pair[0], index + 1)];
                let centre = times(add(add(corners[0], corners[1]), add(corners[2], corners[3])), 0.25);
                self.add_facet(corners, sub(centre, [centre[0], side_m, (pair[0][1] + pair[1][1]) / 2.0]), part);
            }
        }
        for (ring, outward) in [(rings[0], [-1.0, 0.0, 0.0]), (rings[rings.len() - 1], [1.0, 0.0, 0.0])] {
            for index in (0..around).step_by(2) {
                self.add_facet([[ring[0], side_m, ring[1]], point(ring, index), point(ring, index + 1), point(ring, index + 2)], outward, part);
            }
        }
    }

    /// A closed surface with the thickness of a common symmetric section, and its four edges but the root.
    fn add_wing(&mut self, [root, tip]: [Vector; 2], [root_chord_m, tip_chord_m]: [f64; 2], thickness: f64, side: f64, wavelength_m: f64, part: usize) {
        let mirrored = |[x, y, z]: Vector| [x, y * side, z];
        let span = [0.0, tip[1] - root[1], tip[2] - root[2]];
        let upward = unit(cross([1.0, 0.0, 0.0], span));
        let along = ((norm(span) / 0.5).ceil() as usize).max(3);
        let across = if wavelength_m < 0.5 { 14 } else { 8 };
        let half_thickness = |part: f64| 0.5 * thickness * (2.969 * part.sqrt() - 1.26 * part - 3.516 * part.powi(2) + 2.843 * part.powi(3) - 1.036 * part.powi(4));
        let point = |spanwise: usize, chordwise: usize, face: f64| {
            let span_part = spanwise as f64 / along as f64;
            // closer together near the nose, where it bends
            let chord_part = ((1.0 - (PI * chordwise as f64 / across as f64).cos()) / 2.0).powf(1.25);
            let chord_m = root_chord_m + (tip_chord_m - root_chord_m) * span_part;
            let nose = add(root, times(sub(tip, root), span_part));
            mirrored(add(add(nose, [chord_part * chord_m, 0.0, 0.0]), times(upward, face * half_thickness(chord_part).max(0.0) * chord_m)))
        };
        for spanwise in 0..along {
            for chordwise in 0..across {
                for face in [1.0, -1.0] {
                    let corners = [(0, 0), (0, 1), (1, 1), (1, 0)].map(|(step, chord_step)| point(spanwise + step, chordwise + chord_step, face));
                    self.add_facet(corners, mirrored(times(upward, face)), part);
                }
            }
        }
        let [nose_root, nose_tip] = [root, tip].map(mirrored);
        let [tail_root, tail_tip] = [(root, root_chord_m), (tip, tip_chord_m)].map(|(nose, chord_m)| mirrored(add(nose, [chord_m, 0.0, 0.0])));
        let across_the_edge = |from: Vector, to: Vector, x: f64| {
            let line = unit(sub(to, from));
            unit(sub([x, 0.0, 0.0], times(line, x * line[0])))
        };
        let nose_radius_m = 1.1 * thickness * thickness * (root_chord_m + tip_chord_m) / 2.0;
        self.edges.push(Edge { from: nose_root, to: nose_tip, outward: across_the_edge(nose_root, nose_tip, -1.0), radius_m: nose_radius_m, part });
        self.edges.push(Edge { from: tail_root, to: tail_tip, outward: across_the_edge(tail_root, tail_tip, 1.0), radius_m: 0.0, part });
        self.edges.push(Edge { from: nose_tip, to: tail_tip, outward: mirrored(unit(span)), radius_m: thickness * tip_chord_m * 0.3, part });
    }
}

/// Curves through the sections, without overshoot: equal sections stay equal.
fn smooth_sections(sections: &[[f64; 4]], wavelength_m: f64) -> Vec<[f64; 4]> {
    let last = sections.len() - 1;
    let slope_between = |index: usize, value: usize| (sections[index + 1][value] - sections[index][value]) / (sections[index + 1][0] - sections[index][0]);
    let slope_at = |index: usize, value: usize| match index {
        0 => slope_between(0, value),
        _ if index == last => slope_between(last - 1, value),
        _ => {
            let (before, after) = (slope_between(index - 1, value), slope_between(index, value));
            if before * after <= 0.0 { 0.0 } else { 2.0 * before * after / (before + after) }
        }
    };
    let mut rings = Vec::new();
    for index in 0..last {
        let length_m = sections[index + 1][0] - sections[index][0];
        let steps = ((length_m / (3.0 * wavelength_m).min(0.35)).ceil() as usize).max(2);
        for step in 0..steps {
            let part = step as f64 / steps as f64;
            let mut ring = [sections[index][0] + part * length_m, 0.0, 0.0, 0.0];
            for value in 1..4 {
                let (from, to) = (sections[index][value], sections[index + 1][value]);
                let (leaving, arriving) = (slope_at(index, value) * length_m, slope_at(index + 1, value) * length_m);
                let rest = 1.0 - part;
                ring[value] = (1.0 + 2.0 * part) * rest * rest * from + part * rest * rest * leaving + part * part * (3.0 - 2.0 * part) * to - part * part * rest * arriving;
            }
            rings.push(ring);
        }
    }
    rings.push(sections[last]);
    rings
}

struct Box3 {
    least: Vector,
    most: Vector,
    /// Of the triangles, for a leaf; the second child otherwise, the first one being the next box.
    start: u32,
    count: u32,
}

struct Triangle {
    corners: [Vector; 3],
    facet: u32,
}

/// Boxes within boxes: a ray looks only into those it crosses.
pub struct Tree {
    boxes: Vec<Box3>,
    triangles: Vec<Triangle>,
}

pub struct Hit {
    pub distance_m: f64,
    pub facet: usize,
}

impl Tree {
    pub fn new(facets: &[Facet]) -> Tree {
        let triangles_of = |(index, facet): (usize, &Facet)| {
            let [a, b, c, d] = facet.corners;
            [[a, b, c], [a, c, d]].map(|corners| Triangle { corners, facet: index as u32 })
        };
        let mut tree = Tree { boxes: Vec::new(), triangles: facets.iter().enumerate().flat_map(triangles_of).collect() };
        if !tree.triangles.is_empty() {
            tree.divide(0, tree.triangles.len());
        }
        tree
    }

    fn divide(&mut self, start: usize, end: usize) {
        let (mut least, mut most) = ([f64::MAX; 3], [f64::MIN; 3]);
        for corner in self.triangles[start..end].iter().flat_map(|triangle| triangle.corners) {
            for axis in 0..3 {
                (least[axis], most[axis]) = (least[axis].min(corner[axis]), most[axis].max(corner[axis]));
            }
        }
        let index = self.boxes.len();
        self.boxes.push(Box3 { least, most, start: start as u32, count: (end - start) as u32 });
        if end - start <= 4 {
            return;
        }
        let longest = (0..3).max_by(|&a, &b| (most[a] - least[a]).total_cmp(&(most[b] - least[b]))).unwrap_or(0);
        let middle = (start + end) / 2;
        let place = |triangle: &Triangle| triangle.corners.iter().map(|corner| corner[longest]).sum::<f64>();
        self.triangles[start..end].select_nth_unstable_by(middle - start, |a, b| place(a).total_cmp(&place(b)));
        self.divide(start, middle);
        (self.boxes[index].start, self.boxes[index].count) = (self.boxes.len() as u32, 0);
        self.divide(middle, end);
    }

    /// The nearest, or any of them when only being hidden matters.
    pub fn hit(&self, from: Vector, towards: Vector, is_any_enough: bool) -> Option<Hit> {
        let inverse = towards.map(|part| 1.0 / part);
        let (mut nearest_m, mut hit) = (1e9f64, None);
        let (mut waiting, mut waiting_count) = ([0u32; 64], usize::from(!self.boxes.is_empty()));
        while waiting_count > 0 {
            waiting_count -= 1;
            let index = waiting[waiting_count];
            let area = &self.boxes[index as usize];
            let (mut enters_m, mut leaves_m) = (0.0f64, nearest_m);
            for axis in 0..3 {
                let (one, other) = ((area.least[axis] - from[axis]) * inverse[axis], (area.most[axis] - from[axis]) * inverse[axis]);
                enters_m = enters_m.max(one.min(other) - 1e-9);
                leaves_m = leaves_m.min(one.max(other) + 1e-9);
            }
            if enters_m > leaves_m {
                continue;
            }
            if area.count == 0 {
                (waiting[waiting_count], waiting[waiting_count + 1]) = (index + 1, area.start);
                waiting_count += 2;
                continue;
            }
            for triangle in &self.triangles[area.start as usize..(area.start + area.count) as usize] {
                if let Some(distance_m) = triangle.distance_m(from, towards).filter(|&distance_m| distance_m < nearest_m) {
                    (nearest_m, hit) = (distance_m, Some(Hit { distance_m, facet: triangle.facet as usize }));
                    if is_any_enough {
                        return hit;
                    }
                }
            }
        }
        hit
    }
}

impl Triangle {
    fn distance_m(&self, from: Vector, towards: Vector) -> Option<f64> {
        let [a, b, c] = self.corners;
        let (first, second) = (sub(b, a), sub(c, a));
        let across = cross(towards, second);
        let volume = dot(first, across);
        if volume.abs() < 1e-14 {
            return None;
        }
        let away = sub(from, a);
        let u = dot(away, across) / volume;
        let turned = cross(away, first);
        let v = dot(towards, turned) / volume;
        let distance_m = dot(second, turned) / volume;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance_m > 1e-6).then_some(distance_m)
    }
}
