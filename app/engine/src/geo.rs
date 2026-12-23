//! Small helpers for outlines given as [longitude, latitude] rings.

pub type Ring = Vec<[f64; 2]>;

/// Metres per degree of longitude at the equator, and per degree of latitude.
const EAST: f64 = 111_320.0;
const NORTH: f64 = 110_950.0;

/// Area in square metres (shoelace formula on a local flat map).
pub fn area(ring: &Ring) -> f64 {
    let Some(first) = ring.first() else { return 0.0 };
    let east = EAST * first[1].to_radians().cos();
    let twice: f64 = ring.windows(2).map(|p| (p[0][0] - first[0]) * (p[1][1] - first[1]) - (p[1][0] - first[0]) * (p[0][1] - first[1])).sum();
    (twice * east * NORTH / 2.0).abs()
}

pub fn contains(ring: &Ring, lon: f64, lat: f64) -> bool {
    ring.windows(2).filter(|p| (p[0][1] > lat) != (p[1][1] > lat) && lon < (p[1][0] - p[0][0]) * (lat - p[0][1]) / (p[1][1] - p[0][1]) + p[0][0]).count() % 2 == 1
}

/// Distance in metres from a point to the nearest edge of the outline; zero inside.
pub fn distance(ring: &Ring, lon: f64, lat: f64) -> f64 {
    if contains(ring, lon, lat) {
        return 0.0;
    }
    let east = EAST * lat.to_radians().cos();
    let flat = |p: &[f64; 2]| ((p[0] - lon) * east, (p[1] - lat) * NORTH);
    ring.windows(2)
        .map(|p| {
            let ((ax, ay), (bx, by)) = (flat(&p[0]), flat(&p[1]));
            let (dx, dy) = (bx - ax, by - ay);
            let t = if dx == 0.0 && dy == 0.0 { 0.0 } else { (-(ax * dx + ay * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0) };
            (ax + t * dx).hypot(ay + t * dy)
        })
        .fold(f64::INFINITY, f64::min)
}

pub fn centre(ring: &Ring) -> [f64; 2] {
    let n = ring.len().max(1) as f64;
    [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_of_a_thousandth_of_a_degree() {
        let square: Ring = vec![[0.0, 0.0], [0.001, 0.0], [0.001, 0.001], [0.0, 0.001], [0.0, 0.0]];
        assert!((12_000.0..12_500.0).contains(&area(&square)));
        assert!(contains(&square, 0.0005, 0.0005) && !contains(&square, 0.002, 0.0005));
        assert_eq!(distance(&square, 0.0005, 0.0005), 0.0);
        assert!((distance(&square, 0.002, 0.0005) - 111.3).abs() < 0.5);
    }
}
