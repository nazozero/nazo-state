use super::{Coordinates, Kind, P, edges, geoid, position};
use geo::CoordsIter;
use geographiclib_rs::InverseGeodesic;
use rstar::AABB;

/// Longitude is a circular interval in geographic mode. A dateline-spanning
/// interval uses a conservative full-longitude R-tree envelope; its exact
/// interval is retained for leaf checks, preventing layout-dependent pruning.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    low: [f64; 2],
    high: [f64; 2],
    circular: bool,
}
fn longitude(value: f64) -> f64 {
    let mut value = value % 360.;
    if value > 180. {
        value -= 360.;
    }
    if value <= -180. {
        value += 360.;
    }
    value
}
impl Bounds {
    pub fn new(shape: &Kind, coordinates: Coordinates) -> Option<Self> {
        let circular = coordinates == Coordinates::Spherical;
        match shape {
            Kind::Empty => None,
            Kind::Point(point) => {
                // Longitude is undefined at a pole. Keep both the parent
                // envelope and leaf test conservative for winding::equal.
                if circular && super::winding::at_pole(*point) {
                    return Some(Self {
                        low: [-180., point.y.next_down()],
                        high: [180., point.y.next_up()],
                        circular,
                    });
                }
                let x = if circular {
                    longitude(point.x)
                } else {
                    point.x
                };
                Some(Self {
                    low: [x.next_down(), point.y.next_down()],
                    high: [x.next_up(), point.y.next_up()],
                    circular,
                })
            }
            Kind::Polygon(polygon) => {
                let mut low = [f64::INFINITY; 2];
                let mut high = [f64::NEG_INFINITY; 2];
                for point in polygon.exterior().coords_iter() {
                    low[0] = low[0].min(point.x);
                    low[1] = low[1].min(point.y);
                    high[0] = high[0].max(point.x);
                    high[1] = high[1].max(point.y);
                }
                if circular {
                    let mut longitudes: Vec<_> = polygon
                        .exterior()
                        .coords_iter()
                        .map(|p| longitude(p.x))
                        .collect();
                    longitudes.sort_unstable_by(f64::total_cmp);
                    longitudes.dedup();
                    let mut gap = -1.;
                    let mut start = 0;
                    for i in 0..longitudes.len() {
                        let next = (i + 1) % longitudes.len();
                        let distance =
                            longitudes[next] + if next == 0 { 360. } else { 0. } - longitudes[i];
                        if distance > gap {
                            gap = distance;
                            start = next;
                        }
                    }
                    low[0] = longitudes[start];
                    high[0] = low[0] + 360. - gap;
                    for (a, b) in edges(polygon) {
                        let (_, azimuth, reverse, distance): (f64, f64, f64, f64) =
                            geoid().inverse(a.y, a.x, b.y, b.x);
                        if distance > 150. || !distance.is_finite() {
                            low[1] = -90.;
                            high[1] = 90.;
                            continue;
                        }
                        let north_start = azimuth.to_radians().cos();
                        let north_end = reverse.to_radians().cos();
                        if north_start * north_end < 0. {
                            let beta = ((1. - 1. / 298.257223563) * a.y.to_radians().tan()).atan();
                            let vertex = (beta.cos() * azimuth.to_radians().sin())
                                .abs()
                                .clamp(0., 1.)
                                .acos();
                            let latitude = (vertex.tan() / (1. - 1. / 298.257223563))
                                .atan()
                                .to_degrees();
                            if north_start > 0. {
                                high[1] = high[1].max(latitude.next_up());
                            } else {
                                low[1] = low[1].min((-latitude).next_down());
                            }
                        }
                    }
                    if position(P { x: 0., y: 90. }, polygon) >= 0 {
                        high[1] = 90.;
                        low[0] = -180.;
                        high[0] = 180.;
                    }
                    if position(P { x: 0., y: -90. }, polygon) >= 0 {
                        low[1] = -90.;
                        low[0] = -180.;
                        high[0] = 180.;
                    }
                }
                Some(Self {
                    low,
                    high,
                    circular,
                })
            }
        }
    }
    pub fn envelope(self) -> AABB<[f64; 2]> {
        let (mut low, mut high) = (self.low, self.high);
        if self.circular && (low[0] < -180. || high[0] > 180.) {
            low[0] = -180.;
            high[0] = 180.;
        }
        AABB::from_corners(low, high)
    }
    pub fn contains(self, other: Self) -> bool {
        if self.low[1] > other.low[1] || self.high[1] < other.high[1] {
            return false;
        }
        if !self.circular {
            return self.low[0] <= other.low[0] && self.high[0] >= other.high[0];
        }
        if self.high[0] - self.low[0] >= 360. {
            return true;
        }
        [-360., 0., 360.].into_iter().any(|shift| {
            self.low[0] <= other.low[0] + shift && self.high[0] >= other.high[0] + shift
        })
    }
    pub fn intersects(self, other: Self) -> bool {
        if self.low[1] > other.high[1] || other.low[1] > self.high[1] {
            return false;
        }
        if !self.circular {
            return self.low[0] <= other.high[0] && other.low[0] <= self.high[0];
        }
        if self.high[0] - self.low[0] >= 360. || other.high[0] - other.low[0] >= 360. {
            return true;
        }
        [-360., 0., 360.].into_iter().any(|shift| {
            self.low[0] <= other.high[0] + shift && other.low[0] + shift <= self.high[0]
        })
    }
}
