//! Flat metres for sources that only give latitude and longitude.
//!
//! The plane touches the WGS84 ellipsoid at an origin. A place is drawn at its true bearing from that origin, at the length of the
//! straight line to it: distances from the origin are short by 1 m at 100 km and 130 m at 500 km. This is not the map of the
//! simulator, so it only serves when the source gives no flat coordinates.

use world::Flat;

const EQUATOR_RADIUS_M: f64 = 6_378_137.0;
const ECCENTRICITY_SQUARED: f64 = 6.694_379_990_14e-3;

/// `[longitude, latitude]`, in degrees.
pub type Geographic = [f64; 2];

pub struct TangentPlane {
    origin_m: [f64; 3],
    longitude_sin_cos: (f64, f64),
    latitude_sin_cos: (f64, f64),
}

impl TangentPlane {
    pub fn new(origin: Geographic) -> TangentPlane {
        TangentPlane {
            origin_m: earth_centred_m(origin),
            longitude_sin_cos: origin[0].to_radians().sin_cos(),
            latitude_sin_cos: origin[1].to_radians().sin_cos(),
        }
    }

    pub fn flat_of(&self, place: Geographic) -> Flat {
        let place_m = earth_centred_m(place);
        let [x, y, z] = std::array::from_fn(|axis| place_m[axis] - self.origin_m[axis]);
        let (longitude_sin, longitude_cos) = self.longitude_sin_cos;
        let (latitude_sin, latitude_cos) = self.latitude_sin_cos;
        let east_m = y * longitude_cos - x * longitude_sin;
        let north_m = z * latitude_cos - (x * longitude_cos + y * longitude_sin) * latitude_sin;
        let on_plane_m = east_m.hypot(north_m);
        if on_plane_m == 0.0 {
            return [0.0, 0.0];
        }
        let stretch = (x * x + y * y + z * z).sqrt() / on_plane_m;
        [east_m * stretch, north_m * stretch]
    }
}

fn earth_centred_m(place: Geographic) -> [f64; 3] {
    let (longitude_sin, longitude_cos) = place[0].to_radians().sin_cos();
    let (latitude_sin, latitude_cos) = place[1].to_radians().sin_cos();
    let normal_m = EQUATOR_RADIUS_M / (1.0 - ECCENTRICITY_SQUARED * latitude_sin * latitude_sin).sqrt();
    [
        normal_m * latitude_cos * longitude_cos,
        normal_m * latitude_cos * longitude_sin,
        normal_m * (1.0 - ECCENTRICITY_SQUARED) * latitude_sin,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_degree_has_its_length_on_the_ellipsoid() {
        let plane = TangentPlane::new([41.0, 42.0]);
        assert_eq!(plane.flat_of([41.0, 42.0]), [0.0, 0.0]);
        let [east_m, north_m] = plane.flat_of([41.0, 43.0]);
        assert!(east_m.abs() < 0.01 && (north_m - 111_083.0).abs() < 3.0, "{east_m} {north_m}");
        let [east_m, _] = plane.flat_of([42.0, 42.0]);
        assert!((east_m - 82_850.0).abs() < 3.0, "{east_m}");
    }
}
