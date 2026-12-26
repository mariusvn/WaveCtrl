pub type Vector = [f64; 3];

pub fn add(a: Vector, b: Vector) -> Vector {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn times(a: Vector, factor: f64) -> Vector {
    a.map(|part| part * factor)
}

pub fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn norm(a: Vector) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: Vector) -> Vector {
    let length = norm(a);
    if length > 0.0 { times(a, 1.0 / length) } else { a }
}

/// Towards a radar: x aft, y right, z up; azimuth 0 from the nose, 90 from the right; elevation above the plane of the wings.
pub fn direction(azimuth_deg: f64, elevation_deg: f64) -> Vector {
    let ((azimuth_sin, azimuth_cos), (elevation_sin, elevation_cos)) = (azimuth_deg.to_radians().sin_cos(), elevation_deg.to_radians().sin_cos());
    [-elevation_cos * azimuth_cos, elevation_cos * azimuth_sin, elevation_sin]
}
