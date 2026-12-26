//! What a shape sends back in L and S band, by physical optics: surfaces, edges, cavities, and what bounces twice.
//! docs/radar/targets.md, 4.

use crate::shape::Shape;
use crate::surface::{Facet, Surface, Tree};
use crate::vector::*;
use std::f64::consts::PI;

#[derive(Clone, Copy, Default, Debug)]
pub struct Complex {
    pub real: f64,
    pub imaginary: f64,
}

impl Complex {
    /// Length 1.
    pub fn turned(angle: f64) -> Complex {
        let (imaginary, real) = angle.sin_cos();
        Complex { real, imaginary }
    }

    pub fn times(self, factor: f64) -> Complex {
        Complex { real: self.real * factor, imaginary: self.imaginary * factor }
    }

    /// A quarter of a turn ahead.
    fn ahead(self) -> Complex {
        Complex { real: -self.imaginary, imaginary: self.real }
    }

    pub fn add(&mut self, other: Complex) {
        self.real += other.real;
        self.imaginary += other.imaginary;
    }

    pub fn power(self) -> f64 {
        self.real * self.real + self.imaginary * self.imaginary
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-4 { 1.0 - x * x / 6.0 } else { x.sin() / x }
}

/// Edges are cut in pieces of this length, each hidden or not.
const EDGE_PIECE_M: f64 = 0.6;
/// How much of its strength an edge keeps when it lies on the far side. Assumed.
const FAR_EDGE: f64 = 0.2;
const CLEAR_OF_SURFACE_M: f64 = 4e-3;

pub struct Solver {
    pub surface: Surface,
    tree: Tree,
    wavelength_m: f64,
    wave_number: f64,
    middle: Vector,
    radius_m: f64,
}

/// In square metres.
pub struct Look {
    /// Of all surfaces and edges, with their phases.
    pub coherent: Complex,
    /// Of all cavities, whose phases say nothing.
    pub cavities_m2: f64,
    pub parts_m2: Vec<f64>,
}

impl Solver {
    pub fn new(shape: &Shape, wavelength_m: f64) -> Solver {
        let surface = Surface::new(shape, wavelength_m);
        let (mut least, mut most) = ([f64::MAX; 3], [f64::MIN; 3]);
        for corner in surface.facets.iter().flat_map(|facet| facet.corners) {
            for axis in 0..3 {
                (least[axis], most[axis]) = (least[axis].min(corner[axis]), most[axis].max(corner[axis]));
            }
        }
        let tree = Tree::new(&surface.facets);
        let (middle, radius_m) = (times(add(least, most), 0.5), norm(sub(most, least)) / 2.0);
        Solver { surface, tree, wavelength_m, wave_number: 2.0 * PI / wavelength_m, middle, radius_m }
    }

    /// What nothing hides from that direction: each facet, then each piece of edge, then each cavity. Good for looks a degree or two around.
    pub fn in_sight(&self, towards: Vector) -> Vec<bool> {
        let is_free = |from: Vector| self.tree.hit(from, towards, true).is_none();
        let facets = self.surface.facets.iter().map(|facet| dot(facet.normal, towards) > -0.12 && is_free(add(facet.centre, times(facet.normal, CLEAR_OF_SURFACE_M))));
        let mut in_sight: Vec<bool> = facets.collect();
        for edge in &self.surface.edges {
            in_sight.extend(pieces(edge.from, edge.to).map(|middle| is_free(add(middle, times(edge.outward, 0.03)))));
        }
        in_sight.extend(self.surface.cavities.iter().map(|(_, cavity)| {
            // behind glass or a radome, its own skin does not hide it
            let step_m = if cavity.return_share < 1.0 { 2.6 * cavity.diameter_m } else { 0.06 };
            is_free(add(cavity.centre, times(cavity.axis, step_m)))
        }));
        in_sight
    }

    pub fn look(&self, towards: Vector, in_sight: &[bool]) -> Look {
        let mut in_sight = in_sight.iter().copied();
        let mut is_seen = || in_sight.next().unwrap_or(false);
        let mut parts = vec![Complex::default(); self.surface.part_names.len()];
        let to_root_m2 = (4.0 * PI).sqrt() / self.wavelength_m;
        for facet in &self.surface.facets {
            if is_seen() && !facet.is_open && dot(facet.normal, towards) > 1e-3 {
                parts[facet.part].add(facet_integral(facet, towards, self.wave_number).times(to_root_m2));
            }
        }
        let horizontal = unit(cross([0.0, 0.0, 1.0], towards));
        let vertical = cross(towards, horizontal);
        for edge in &self.surface.edges {
            let line = sub(edge.to, edge.from);
            let length_m = norm(line);
            let unit_line = times(line, 1.0 / length_m);
            // radars of these bands are of both kinds, or circular: the mean of the two
            let along_the_field = ((dot(unit_line, horizontal).powi(2) + dot(unit_line, vertical).powi(2)) / 2.0).sqrt();
            // a round nose is already counted with the surface
            let sharpness = 1.0 / (1.0 + (self.wave_number * edge.radius_m / 0.6).powi(2)).sqrt();
            let side = if dot(edge.outward, towards) > 0.0 { 1.0 } else { FAR_EDGE };
            let piece_m = length_m / piece_count(length_m) as f64;
            let strength = along_the_field / PI.sqrt() * sharpness * side * piece_m * sinc(self.wave_number * piece_m * dot(unit_line, towards));
            for middle in pieces(edge.from, edge.to) {
                if is_seen() {
                    parts[edge.part].add(Complex::turned(2.0 * self.wave_number * dot(towards, middle)).times(strength).ahead());
                }
            }
        }
        let mut coherent = Complex::default();
        parts.iter().for_each(|&part| coherent.add(part));
        let mut parts_m2: Vec<f64> = parts.iter().map(|part| part.power()).collect();
        let mut cavities_m2 = 0.0;
        for (part, cavity) in &self.surface.cavities {
            let cosine = dot(cavity.axis, towards);
            if is_seen() && cosine > 0.0 {
                // no wave enters a duct narrower than that
                let enters = 1.0 / (1.0 + (0.586 * self.wavelength_m / cavity.diameter_m).powi(8));
                let cavity_m2 = 4.0 * cavity.return_share * cavity.area_m2 * cosine * cosine * enters;
                parts_m2[*part] += cavity_m2;
                cavities_m2 += cavity_m2;
            }
        }
        Look { coherent, cavities_m2, parts_m2 }
    }

    /// Rays thrown from the radar, and what they send back from their second bounce on: corners between fins, tail and body.
    pub fn twice_reflected(&self, towards: Vector) -> Complex {
        let step_m = (self.wavelength_m / 2.0).clamp(0.08, 0.12).max(self.radius_m / 200.0);
        let across = unit(cross(if towards[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }, towards));
        let along = cross(towards, across);
        let count = (self.radius_m / step_m).ceil() as i32;
        let start = add(self.middle, times(towards, self.radius_m + 1.0));
        let to_root_m2 = (4.0 * PI).sqrt() / self.wavelength_m;
        let mut sum = Complex::default();
        for row in -count..=count {
            for column in -count..=count {
                let mut from = add(start, add(times(across, (f64::from(row) + 0.37) * step_m), times(along, (f64::from(column) + 0.41) * step_m)));
                let mut heading = times(towards, -1.0);
                let mut footprint = [times(across, step_m), times(along, step_m)];
                let mut path_m = dot(from, heading);
                for bounce in 1..=3 {
                    let Some(hit) = self.tree.hit(from, heading, false) else { break };
                    let facet = &self.surface.facets[hit.facet];
                    let normal = facet.normal;
                    let into = dot(heading, normal);
                    // under the skin, or gone into a duct
                    if into >= 0.0 || facet.is_open {
                        break;
                    }
                    let place = add(from, times(heading, hit.distance_m));
                    path_m += hit.distance_m;
                    if bounce >= 2 && dot(normal, towards) > 0.02 && self.tree.hit(add(place, times(normal, CLEAR_OF_SURFACE_M)), towards, true).is_none() {
                        let on_surface = footprint.map(|side| sub(side, times(heading, dot(side, normal) / into)));
                        let area_m2 = norm(cross(on_surface[0], on_surface[1]));
                        let half_change = on_surface.map(|side| 0.5 * self.wave_number * dot(sub(towards, heading), side));
                        let strength = -to_root_m2 * area_m2 * 0.5 * (dot(normal, towards) - into) * sinc(half_change[0]) * sinc(half_change[1]);
                        sum.add(Complex::turned(self.wave_number * (dot(towards, place) - path_m)).times(strength));
                    }
                    let mirrored = |line: Vector| sub(line, times(normal, 2.0 * dot(line, normal)));
                    heading = mirrored(heading);
                    footprint = footprint.map(mirrored);
                    from = add(place, times(normal, 1e-6));
                }
            }
        }
        sum
    }
}

/// Of the phase over a flat facet, exact (Gordon, 1975): only its sides count.
fn facet_integral(facet: &Facet, towards: Vector, wave_number: f64) -> Complex {
    let cosine = dot(facet.normal, towards);
    let change = times(towards, 2.0 * wave_number);
    let along_surface = sub(change, times(facet.normal, dot(change, facet.normal)));
    let change_squared = dot(along_surface, along_surface);
    let [a, b, c, d] = facet.corners;
    if change_squared.sqrt() * norm(sub(c, a)) < 0.05 {
        let area_m2 = 0.5 * norm(cross(sub(c, a), sub(d, b)));
        return Complex::turned(dot(change, facet.centre)).times(area_m2 * cosine);
    }
    let mut sum = Complex::default();
    for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
        let side = sub(to, from);
        let strength = dot(along_surface, cross(side, facet.normal)) * sinc(0.5 * dot(along_surface, side));
        sum.add(Complex::turned(dot(change, times(add(from, to), 0.5))).times(strength));
    }
    // over i times the square of the change
    Complex { real: sum.imaginary, imaginary: -sum.real }.times(cosine / change_squared)
}

fn piece_count(length_m: f64) -> usize {
    (length_m / EDGE_PIECE_M).ceil() as usize
}

/// The middle of each.
fn pieces(from: Vector, to: Vector) -> impl Iterator<Item = Vector> {
    let line = sub(to, from);
    let count = piece_count(norm(line));
    (0..count).map(move |index| add(from, times(line, (index as f64 + 0.5) / count as f64)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAVELENGTH_M: f64 = 0.1;
    const CYLINDER: &str = "tube c - 2 0,0,.3,.3 .5,0,.3,.3 1,0,.3,.3 2,0,.3,.3";

    fn db_away(text: &str, towards: Vector, expected_m2: f64) -> f64 {
        let path = std::env::temp_dir().join(format!("signature_{}_{:?}.txt", std::process::id(), std::thread::current().id()));
        std::fs::write(&path, format!("length_m 1\nmedian_m2 1\n{text}")).unwrap();
        let solver = Solver::new(&Shape::read(&path).unwrap(), WAVELENGTH_M);
        std::fs::remove_file(&path).unwrap();
        let mut echo = solver.look(towards, &solver.in_sight(towards)).coherent;
        echo.add(solver.twice_reflected(towards));
        10.0 * (echo.power() / expected_m2).log10()
    }

    #[test]
    fn simple_shapes_give_what_textbooks_say() {
        let wave_number = 2.0 * PI / WAVELENGTH_M;
        let disc_m2 = 4.0 * PI * (PI * 0.09f64).powi(2) / WAVELENGTH_M.powi(2);
        assert!(db_away(CYLINDER, [-1.0, 0.0, 0.0], disc_m2).abs() < 0.2);
        assert!(db_away(CYLINDER, [0.0, 1.0, 0.0], wave_number * 0.3 * 4.0).abs() < 1.2);
        // one metre of sharp edge; the field lies along it for one of the two polarisations
        assert!(db_away("wing a - .0005 0,0,0 0,1,0 1 1", [-1.0, 0.0, 0.0], 0.5 / PI).abs() < 0.2);

        let ball: String = (0..=24).map(|step| PI * f64::from(step) / 24.0).map(|angle| format!(" {},0,{1},{1}", 1.0 - angle.cos(), angle.sin().max(1e-4))).collect();
        for (azimuth_deg, elevation_deg) in [(20.0, 10.0), (77.0, 20.0)] {
            assert!(db_away(&format!("tube ball - 2{ball}"), direction(azimuth_deg, elevation_deg), PI).abs() < 1.0);
        }
    }

    #[test]
    fn two_plates_at_a_right_angle_send_the_wave_back() {
        let plates = "wing a - .002 0,0,0 0,1,0 1 1\nwing b - .002 0,0,0 0,0,1 1 1";
        for elevation_deg in [30.0f64, 45.0] {
            let seen_m2 = 2.0 * elevation_deg.to_radians().sin();
            let expected_m2 = 4.0 * PI * seen_m2.powi(2) / WAVELENGTH_M.powi(2);
            assert!(db_away(plates, direction(90.0, elevation_deg), expected_m2).abs() < 1.0, "{elevation_deg}");
        }
    }
}
