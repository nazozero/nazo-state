//! Geographic coordinates share Redis sorted-set scores.
use super::{Native, NativeBackend, ZAddOptions, invalid};
use std::io;
const LAT: f64 = 85.05112878;
const SCALE: f64 = 67108864.;
pub const EARTH_METERS: f64 = 6372797.560856;

#[derive(Clone, Copy)]
pub struct GeoPoint {
    pub longitude: f64,
    pub latitude: f64,
}
impl GeoPoint {
    /// Number of meters per Redis GEO distance unit.
    pub fn meters_per_unit(unit: &[u8]) -> Option<f64> {
        if unit.eq_ignore_ascii_case(b"m") {
            Some(1.)
        } else if unit.eq_ignore_ascii_case(b"km") {
            Some(1000.)
        } else if unit.eq_ignore_ascii_case(b"mi") {
            Some(1609.34)
        } else if unit.eq_ignore_ascii_case(b"ft") {
            Some(0.3048)
        } else {
            None
        }
    }

    pub fn new(longitude: f64, latitude: f64) -> io::Result<Self> {
        if !(-180. ..=180.).contains(&longitude) || !(-LAT..=LAT).contains(&latitude) {
            return Err(invalid("ERR invalid longitude,latitude pair"));
        }
        Ok(Self {
            longitude,
            latitude,
        })
    }
    pub fn score(self) -> f64 {
        interleave(
            ((self.latitude + LAT) / (LAT * 2.) * SCALE) as u32,
            ((self.longitude + 180.) / 360. * SCALE) as u32,
        ) as f64
    }
    pub fn decode(score: f64) -> Self {
        // Scores can also be written through ZADD. Decode all 64 interleaved
        // bits before clamping coordinates, rather than dropping their high
        // bits. Keep conversion defined for every accepted floating score.
        let bits = if score < 0. {
            (score as i64) as u64
        } else if score >= 18_446_744_073_709_551_616. {
            0
        } else {
            score as u64
        };
        let mut lat = 0u32;
        let mut lon = 0u32;
        for i in 0..32 {
            lat |= (((bits >> (i * 2)) & 1) as u32) << i;
            lon |= (((bits >> (i * 2 + 1)) & 1) as u32) << i;
        }
        let latitude = ((f64::from(lat) / SCALE * (2. * LAT) - LAT)
            + ((f64::from(lat) + 1.) / SCALE * (2. * LAT) - LAT))
            * 0.5;
        let longitude = ((f64::from(lon) / SCALE * 360. - 180.)
            + ((f64::from(lon) + 1.) / SCALE * 360. - 180.))
            * 0.5;
        Self {
            longitude: longitude.clamp(-180., 180.),
            latitude: latitude.clamp(-LAT, LAT),
        }
    }
    pub fn geohash(self) -> [u8; 11] {
        const ABC: &[u8; 32] = b"0123456789bcdefghjkmnpqrstuvwxyz";
        let score = interleave(
            ((self.latitude + 90.) / 180. * SCALE) as u32,
            ((self.longitude + 180.) / 360. * SCALE) as u32,
        );
        let mut result = [b'0'; 11];
        for (i, letter) in result[..10].iter_mut().enumerate() {
            *letter = ABC[((score >> (52 - (i + 1) * 5)) & 31) as usize]
        }
        result
    }
    pub fn distance(self, other: Self) -> f64 {
        let radians = std::f64::consts::PI / 180.;
        let a = self.latitude * radians;
        let b = other.latitude * radians;
        let longitude = ((other.longitude * radians - self.longitude * radians) * 0.5).sin();
        if longitude == 0. {
            return EARTH_METERS * (b - a).abs();
        }
        let latitude = ((b - a) * 0.5).sin();
        let h = latitude * latitude + a.cos() * b.cos() * longitude * longitude;
        2. * EARTH_METERS * h.sqrt().asin()
    }
    pub fn within_box(self, other: Self, width: f64, height: f64) -> bool {
        let lat =
            EARTH_METERS * ((other.latitude - self.latitude) * std::f64::consts::PI / 180.).abs();
        let lon = other.distance(Self {
            longitude: self.longitude,
            latitude: other.latitude,
        });
        lat <= height * 0.5 && lon <= width * 0.5
    }

    /// Ordered score intervals for a geographic query. The center and adjacent
    /// grid cells form a conservative cover; the caller must still check the
    /// exact distance. `height = None` describes a radius in meters.
    pub fn query_ranges(self, width: f64, height: Option<f64>) -> [Option<(f64, f64)>; 9] {
        let radians = std::f64::consts::PI / 180.;
        let (half_width, half_height, mut radius) =
            height.map_or((width, width, width), |height| {
                (
                    width * 0.5,
                    height * 0.5,
                    ((width * 0.5).powi(2) + (height * 0.5).powi(2)).sqrt(),
                )
            });
        let latitude_delta = (half_height / EARTH_METERS) / radians;
        let edge = self.latitude
            + if self.latitude < 0. {
                -latitude_delta
            } else {
                latitude_delta
            };
        let longitude_delta = (half_width / EARTH_METERS / (edge * radians).cos()) / radians;
        let bounds = [
            self.longitude - longitude_delta,
            self.latitude - latitude_delta,
            self.longitude + longitude_delta,
            self.latitude + latitude_delta,
        ];
        let mut step = if radius == 0. {
            26
        } else {
            let mut step = 1_i32;
            while radius < 20_037_726.37 {
                radius *= 2.;
                step += 1;
            }
            step -= 2;
            step -= i32::from(self.latitude.abs() > 66.) + i32::from(self.latitude.abs() > 80.);
            step.clamp(1, 26) as u32
        };
        let cell = |step: u32| {
            let scale = f64::from(1_u32 << step);
            (
                ((self.longitude + 180.) / 360. * scale) as u32,
                ((self.latitude + LAT) / (2. * LAT) * scale) as u32,
            )
        };
        let area = |(x, y): (u32, u32), step: u32| {
            let scale = f64::from(1_u32 << step);
            [
                f64::from(x) / scale * 360. - 180.,
                f64::from(y) / scale * (2. * LAT) - LAT,
                (f64::from(x) + 1.) / scale * 360. - 180.,
                (f64::from(y) + 1.) / scale * (2. * LAT) - LAT,
            ]
        };
        let neighbor = |(x, y): (u32, u32), step: u32, dx: i32, dy: i32| {
            let mask = (1 << step) - 1;
            (
                if dx == 0 {
                    x
                } else {
                    x.wrapping_add_signed(dx) & mask
                },
                if dy == 0 {
                    y
                } else {
                    y.wrapping_add_signed(dy) & mask
                },
            )
        };
        let initial = cell(step);
        if step > 1
            && (area(neighbor(initial, step, 0, 1), step)[3] < bounds[3]
                || area(neighbor(initial, step, 0, -1), step)[1] > bounds[1]
                || area(neighbor(initial, step, 1, 0), step)[2] < bounds[2]
                || area(neighbor(initial, step, -1, 0), step)[0] > bounds[0])
        {
            step -= 1;
        }
        let center = cell(step);
        let center_area = area(center, step);
        let mut ranges = [None; 9];
        for (i, (dx, dy)) in [
            (0, 0),
            (0, 1),
            (0, -1),
            (1, 0),
            (-1, 0),
            (1, 1),
            (-1, 1),
            (1, -1),
            (-1, -1),
        ]
        .into_iter()
        .enumerate()
        {
            if step >= 2
                && (dy < 0 && center_area[1] < bounds[1]
                    || dy > 0 && center_area[3] > bounds[3]
                    || dx < 0 && center_area[0] < bounds[0]
                    || dx > 0 && center_area[2] > bounds[2])
            {
                continue;
            }
            let (x, y) = neighbor(center, step, dx, dy);
            let prefix = interleave(y, x);
            let range = (
                (prefix << (52 - step * 2)) as f64,
                ((prefix + 1) << (52 - step * 2)) as f64,
            );
            if !ranges[..i].contains(&Some(range)) {
                ranges[i] = Some(range);
            }
        }
        ranges
    }
}
fn interleave(lat: u32, lon: u32) -> u64 {
    let mut value = 0;
    for i in 0..32 {
        value |= u64::from((lat >> i) & 1) << (i * 2);
        value |= u64::from((lon >> i) & 1) << (i * 2 + 1)
    }
    value
}
impl<B: NativeBackend> Native<B> {
    pub fn geoadd(
        &self,
        key: &[u8],
        members: &[(GeoPoint, &[u8])],
        options: ZAddOptions,
    ) -> io::Result<(usize, usize)> {
        let entries: Vec<_> = members.iter().map(|(p, m)| (p.score(), *m)).collect();
        self.zadd_options(key, &entries, options)
            .map(|(added, changed, _)| (added, changed))
    }
    pub fn geopos(&self, key: &[u8], member: &[u8]) -> io::Result<Option<GeoPoint>> {
        self.zscore(key, member).map(|s| s.map(GeoPoint::decode))
    }
}
