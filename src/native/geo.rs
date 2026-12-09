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
        let bits = score as u64;
        let mut lat = 0u32;
        let mut lon = 0u32;
        for i in 0..26 {
            lat |= (((bits >> (i * 2)) & 1) as u32) << i;
            lon |= (((bits >> (i * 2 + 1)) & 1) as u32) << i;
        }
        let latitude = ((f64::from(lat) / SCALE * (2. * LAT) - LAT)
            + (f64::from(lat + 1) / SCALE * (2. * LAT) - LAT))
            * 0.5;
        let longitude = ((f64::from(lon) / SCALE * 360. - 180.)
            + (f64::from(lon + 1) / SCALE * 360. - 180.))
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
