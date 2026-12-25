//! Bearings and distances on the simulator's flat map: what the cockpit shows (PLAN.md, 3).

/// Flat metres of the simulator's own map: `[east, north]`.
pub type Flat = [f64; 2];

pub const METRES_PER_NM: f64 = 1852.0;
pub const METRES_PER_FOOT: f64 = 0.3048;
pub const MPS_PER_KNOT: f64 = 1852.0 / 3600.0;

pub fn distance_m(from: Flat, to: Flat) -> f64 {
    (to[0] - from[0]).hypot(to[1] - from[1])
}

pub fn distance_nm(from: Flat, to: Flat) -> f64 {
    distance_m(from, to) / METRES_PER_NM
}

/// From true north, clockwise, in 0..360.
pub fn bearing_deg(from: Flat, to: Flat) -> f64 {
    (to[0] - from[0]).atan2(to[1] - from[1]).to_degrees().rem_euclid(360.0)
}

/// The point `distance_m` away from `from` in the direction `bearing_deg`.
pub fn offset(from: Flat, bearing_deg: f64, distance_m: f64) -> Flat {
    let (sine, cosine) = bearing_deg.to_radians().sin_cos();
    [from[0] + sine * distance_m, from[1] + cosine * distance_m]
}

/// "324/17.4": bearing and nautical miles, as a controller reads them.
pub fn bearing_and_range_text(from: Flat, to: Flat, variation_deg: f64) -> String {
    let bearing = (bearing_deg(from, to) - variation_deg).rem_euclid(360.0).round() as u32;
    // north is said 360, never 000
    format!("{:03}/{:.1}", if bearing == 0 { 360 } else { bearing }, distance_nm(from, to))
}

pub fn is_inside(polygon: &[Flat], point: Flat) -> bool {
    let mut inside = false;
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if (a[1] > point[1]) != (b[1] > point[1]) && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearings_turn_clockwise_from_north() {
        let origin = [0.0, 0.0];
        assert_eq!([[0.0, 1.0], [1.0, 0.0], [0.0, -1.0], [-1.0, 0.0]].map(|to| bearing_deg(origin, to)), [0.0, 90.0, 180.0, 270.0]);
        let there = offset(origin, 324.0, 17.4 * METRES_PER_NM);
        assert_eq!(bearing_and_range_text(origin, there, 0.0), "324/17.4");
        assert_eq!(bearing_and_range_text(origin, [0.0, 1852.0], 0.2), "360/1.0");
        assert_eq!(bearing_and_range_text(origin, there, 6.0), "318/17.4");
    }

    #[test]
    fn inside_a_polygon() {
        let l_shape = [[0.0, 0.0], [4.0, 0.0], [4.0, 1.0], [1.0, 1.0], [1.0, 4.0], [0.0, 4.0]];
        assert!(is_inside(&l_shape, [0.5, 3.0]) && is_inside(&l_shape, [3.0, 0.5]) && !is_inside(&l_shape, [3.0, 3.0]));
    }
}
