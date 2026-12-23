//! Native planar and WGS84 geometry predicates with a spatial secondary index.
//! The geographic winding formula is an attributed, safe Rust translation;
//! no C/C++ geometry engine or foreign-function interface is used.
#[path = "geometry/bounds.rs"]
mod bounds;
#[path = "geometry/winding.rs"]
mod winding;
#[path = "geometry/wkt.rs"]
mod wkt;
use bounds::Bounds;
use geo::{Area, Coord, LineString, Point, Polygon, Relate, Validation};
use geographiclib_rs::{DirectGeodesic, Geodesic, InverseGeodesic, PolygonArea, Winding};
use rstar::{AABB, Envelope, RTree, RTreeNode, RTreeObject, SelectionFunction};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::{collections::BTreeSet, mem::size_of, sync::Arc};
type P = Coord<f64>;
#[derive(Debug)]
enum Kind {
    Empty,
    Point(P),
    Polygon(Polygon<f64>),
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Coordinates {
    Flat,
    #[default]
    Spherical,
}
impl Coordinates {
    pub fn name(self) -> &'static [u8] {
        match self {
            Self::Flat => b"FLAT",
            Self::Spherical => b"SPHERICAL",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Predicate {
    Contains = 1,
    Within = 2,
    Disjoint = 3,
    Intersects = 4,
}
impl Predicate {
    pub fn parse(raw: &[u8]) -> Option<Self> {
        [
            (b"CONTAINS".as_slice(), Self::Contains),
            (b"WITHIN", Self::Within),
            (b"DISJOINT", Self::Disjoint),
            (b"INTERSECTS", Self::Intersects),
        ]
        .into_iter()
        .find_map(|(name, value)| raw.eq_ignore_ascii_case(name).then_some(value))
    }
}

/// Parsed coordinates and their conservative geographic envelope are shared
/// by the document revision and its spatial tree entry.
pub(super) struct Shape {
    kind: Kind,
    coordinates: Coordinates,
    bounds: Option<Bounds>,
}
impl Shape {
    pub fn parse(raw: &[u8], coordinates: Coordinates) -> Result<Self, String> {
        let raw = std::str::from_utf8(raw).map_err(|_| "unknown geometry type".to_owned())?;
        let kind = wkt::parse(raw, coordinates == Coordinates::Spherical)?;
        let bounds = Bounds::new(&kind, coordinates);
        Ok(Self {
            kind,
            coordinates,
            bounds,
        })
    }
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + match &self.kind {
                Kind::Empty | Kind::Point(_) => 0,
                Kind::Polygon(polygon) => {
                    polygon.exterior().0.capacity() * size_of::<P>()
                        + std::mem::size_of_val(polygon.interiors())
                        + polygon
                            .interiors()
                            .iter()
                            .map(|ring| ring.0.capacity() * size_of::<P>())
                            .sum::<usize>()
                }
            }
    }
    fn matches(&self, predicate: Predicate, query: &Shape) -> bool {
        if self.coordinates != query.coordinates {
            return false;
        }
        let geographic = self.coordinates == Coordinates::Spherical;
        match (self.bounds, query.bounds) {
            (None, _) | (_, None) => predicate == Predicate::Disjoint,
            (Some(stored), Some(bound)) => match predicate {
                Predicate::Contains => {
                    stored.contains(bound) && within(&query.kind, &self.kind, geographic)
                }
                Predicate::Within => {
                    bound.contains(stored) && within(&self.kind, &query.kind, geographic)
                }
                Predicate::Intersects => {
                    stored.intersects(bound) && intersects(&self.kind, &query.kind, geographic)
                }
                Predicate::Disjoint => {
                    !stored.intersects(bound) || !intersects(&self.kind, &query.kind, geographic)
                }
            },
        }
    }
}

struct Entry {
    name: Vec<u8>,
    shape: Arc<Shape>,
}
impl RTreeObject for Entry {
    type Envelope = AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.shape.bounds.unwrap().envelope()
    }
}
#[derive(Default)]
pub(super) struct Index {
    tree: RTree<Entry>,
    empty: BTreeSet<Vec<u8>>,
}
impl Index {
    pub fn insert(&mut self, name: &[u8], shape: &Arc<Shape>) {
        if shape.bounds.is_some() {
            self.tree.insert(Entry {
                name: name.to_vec(),
                shape: Arc::clone(shape),
            });
        } else {
            self.empty.insert(name.to_vec());
        }
    }
    pub fn remove(&mut self, name: &[u8], shape: &Shape) {
        struct Remove<'a> {
            name: &'a [u8],
            envelope: AABB<[f64; 2]>,
        }
        impl SelectionFunction<Entry> for Remove<'_> {
            fn should_unpack_parent(&self, envelope: &AABB<[f64; 2]>) -> bool {
                envelope.intersects(&self.envelope)
            }
            fn should_unpack_leaf(&self, leaf: &Entry) -> bool {
                leaf.name == self.name
            }
        }
        if let Some(bounds) = shape.bounds {
            self.tree.remove_with_selection_function(Remove {
                name,
                envelope: bounds.envelope(),
            });
        } else {
            self.empty.remove(name);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.tree.size() == 0 && self.empty.is_empty()
    }
    pub fn query<'a, 'q>(
        &'a self,
        predicate: Predicate,
        query: &'q Shape,
    ) -> impl Iterator<Item = &'a [u8]> + 'q
    where
        'a: 'q,
    {
        struct Select<'a> {
            predicate: Predicate,
            query: &'a Shape,
        }
        impl SelectionFunction<Entry> for Select<'_> {
            fn should_unpack_parent(&self, envelope: &AABB<[f64; 2]>) -> bool {
                if self.predicate == Predicate::Disjoint {
                    return true;
                }
                self.query.bounds.is_some_and(|bounds| {
                    if self.predicate == Predicate::Contains {
                        envelope.contains_envelope(&bounds.envelope())
                    } else {
                        envelope.intersects(&bounds.envelope())
                    }
                })
            }
            fn should_unpack_leaf(&self, leaf: &Entry) -> bool {
                leaf.shape.matches(self.predicate, self.query)
            }
        }
        self.tree
            .locate_with_selection_function(Select { predicate, query })
            .map(|entry| entry.name.as_slice())
            .chain(
                self.empty
                    .iter()
                    .filter(move |_| predicate == Predicate::Disjoint)
                    .map(Vec::as_slice),
            )
    }
    /// Live tree objects and coordinate payloads; allocator bookkeeping and
    /// opaque spare capacity of the dependency's branch vectors are excluded.
    pub(super) fn bytes_with_work<const BOUNDED: bool>(
        &self,
        work: &mut super::statistics::StatisticsWork<BOUNDED>,
    ) -> std::io::Result<usize> {
        fn node<const BOUNDED: bool>(
            value: &RTreeNode<Entry>,
            work: &mut super::statistics::StatisticsWork<BOUNDED>,
        ) -> std::io::Result<usize> {
            work.charge(1)?;
            Ok(match value {
                RTreeNode::Leaf(entry) => {
                    if let Kind::Polygon(polygon) = &entry.shape.kind {
                        work.charge(polygon.interiors().len())?;
                    }
                    size_of::<RTreeNode<Entry>>()
                        + entry.name.capacity()
                        + entry.shape.bytes()
                        + 2 * size_of::<usize>()
                }
                RTreeNode::Parent(parent) => {
                    let mut bytes = size_of::<RTreeNode<Entry>>();
                    for child in parent.children() {
                        bytes += node(child, work)?;
                    }
                    bytes
                }
            })
        }
        work.charge(self.empty.len())?;
        let mut bytes = size_of::<Self>();
        for child in self.tree.root().children() {
            bytes += node(child, work)?;
        }
        Ok(bytes
            + self
                .empty
                .iter()
                .map(|name| {
                    size_of::<Vec<u8>>()
                        + name.capacity()
                        + size_of::<Shape>()
                        + 2 * size_of::<usize>()
                })
                .sum::<usize>())
    }
}
fn geoid() -> &'static Geodesic {
    static EARTH: OnceLock<Geodesic> = OnceLock::new();
    EARTH.get_or_init(Geodesic::wgs84)
}

fn validate_polygon(polygon: &mut Polygon<f64>, geographic: bool) -> Result<(), String> {
    use geo::{
        Kernel, Orientation,
        algorithm::{kernels::RobustKernel, validation::InvalidPolygon},
    };
    let invalid = |message: &str| format!("invalid geometry: {message}");
    for ring in std::iter::once(polygon.exterior()).chain(polygon.interiors()) {
        if ring.0.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err(invalid("Geometry has point(s) with invalid coordinate(s)"));
        }
        let mut vertices = ring.0.clone();
        vertices.dedup_by(|a, b| {
            if geographic {
                winding::equal(*a, *b)
            } else {
                a == b
            }
        });
        if vertices.len() < 4 {
            return Err(invalid("Geometry has too few points"));
        }
        if geographic && vertices.iter().any(|p| p.y.abs() > 90.) {
            return Err(invalid("Geometry has wrong orientation"));
        }
        for i in 1..vertices.len() {
            let a = vertices[i - 1];
            let b = vertices[i % (vertices.len() - 1)];
            let c = vertices[(i + 1) % (vertices.len() - 1)];
            let spike = if geographic {
                // The shortest geodesic between antipodes is not unique.
                // Its zero side does not establish a collinear spike.
                let antipodal = |a: P, b: P| {
                    (a.y + b.y).abs() <= f64::EPSILON
                        && ((a.x - b.x).abs() % 360. - 180.).abs() <= f64::EPSILON
                };
                !antipodal(a, b)
                    && !antipodal(b, c)
                    && !antipodal(a, c)
                    && winding::side(a, b, c) == 0
                    && (!on_arc(a, c, b) || winding::equal(a, c))
            } else {
                RobustKernel::orient2d(a, b, c) == Orientation::Collinear
                    && (a == c
                        || b.x < a.x.min(c.x)
                        || b.x > a.x.max(c.x)
                        || b.y < a.y.min(c.y)
                        || b.y > a.y.max(c.y))
            };
            if spike {
                return Err(invalid(&format!(
                    "Geometry has spikes. A spike point was found with apex at ({}, {})",
                    b.x, b.y
                )));
            }
        }
    }
    if !geographic {
        polygon.check_validation().map_err(|error| {
            invalid(match error {
                InvalidPolygon::TooFewPointsInRing(_) => "Geometry has too few points",
                InvalidPolygon::NonFiniteCoord(..) => {
                    "Geometry has point(s) with invalid coordinate(s)"
                }
                InvalidPolygon::InteriorRingNotContainedInExteriorRing(_) => {
                    "Geometry has interior rings defined outside the outer boundary"
                }
                _ => "Geometry has invalid self-intersections",
            })
        })?;
        if polygon.unsigned_area() == 0. {
            return Err(invalid("Geometry has wrong orientation"));
        }
        return Ok(());
    }
    let geoid = geoid();
    fn correct(ring: &mut LineString<f64>, geoid: &Geodesic, clockwise: bool) {
        let mut area = PolygonArea::new(geoid, Winding::Clockwise);
        for p in &ring.0 {
            area.add_point(p.y, p.x);
        }
        let (_, area, _) = area.compute(true);
        if (area > 0.) != clockwise {
            ring.0.reverse();
        }
    }
    polygon.exterior_mut(|ring| correct(ring, geoid, true));
    polygon.interiors_mut(|rings| {
        rings
            .iter_mut()
            .for_each(|ring| correct(ring, geoid, false))
    });
    for ring in std::iter::once(polygon.exterior()).chain(polygon.interiors()) {
        for i in 0..ring.0.len() - 1 {
            for j in i + 2..ring.0.len() - 1 {
                if i == 0 && j + 1 == ring.0.len() - 1 {
                    continue;
                }
                if intersection(ring.0[i], ring.0[i + 1], ring.0[j], ring.0[j + 1]) == 2 {
                    return Err(invalid("Geometry has invalid self-intersections"));
                }
            }
        }
    }
    let exterior = polygon.exterior();
    for (i, ring) in polygon.interiors().iter().enumerate() {
        if ring
            .0
            .iter()
            .any(|point| winding::ring(*point, &exterior.0) < 0)
        {
            return Err(invalid(
                "Geometry has interior rings defined outside the outer boundary",
            ));
        }
        for other in std::iter::once(exterior).chain(&polygon.interiors()[..i]) {
            for a in ring.0.windows(2) {
                for b in other.0.windows(2) {
                    let cross = intersection(a[0], a[1], b[0], b[1]);
                    let overlap = cross == 1
                        && winding::side(a[0], a[1], b[0]) == 0
                        && winding::side(a[0], a[1], b[1]) == 0
                        && (on_arc(a[0], a[1], midpoint(b[0], b[1]))
                            || on_arc(b[0], b[1], midpoint(a[0], a[1])));
                    if cross == 2 || overlap {
                        return Err(invalid("Geometry has invalid self-intersections"));
                    }
                }
            }
        }
        for other in &polygon.interiors()[..i] {
            if ring.0.iter().any(|p| winding::ring(*p, &other.0) > 0)
                || other.0.iter().any(|p| winding::ring(*p, &ring.0) > 0)
            {
                return Err(invalid("Geometry has nested interior rings"));
            }
        }
    }
    Ok(())
}

fn position(p: P, poly: &Polygon<f64>) -> i32 {
    let exterior = winding::ring(p, &poly.exterior().0);
    if exterior != 1 {
        return exterior;
    }
    for ring in poly.interiors() {
        let code = winding::ring(p, &ring.0);
        if code != -1 {
            return -code;
        }
    }
    1
}
fn edges(poly: &Polygon<f64>) -> impl Iterator<Item = (P, P)> + '_ {
    std::iter::once(poly.exterior())
        .chain(poly.interiors())
        .flat_map(|r| r.0.windows(2).map(|p| (p[0], p[1])))
}
fn midpoint(a: P, b: P) -> P {
    let geoid = geoid();
    let (distance, azimuth, _, _): (f64, f64, f64, f64) = geoid.inverse(a.y, a.x, b.y, b.x);
    let (lat, lon): (f64, f64) = geoid.direct(a.y, a.x, azimuth, distance / 2.0);
    P { x: lon, y: lat }
}
fn unit(p: P) -> [f64; 3] {
    let (s, c) = p.y.to_radians().sin_cos();
    let (l, k) = p.x.to_radians().sin_cos();
    [c * k, c * l, s]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn on_arc(a: P, b: P, p: P) -> bool {
    let geoid = geoid();
    let d: f64 = geoid.inverse(a.y, a.x, b.y, b.x);
    let d1: f64 = geoid.inverse(a.y, a.x, p.y, p.x);
    let d2: f64 = geoid.inverse(p.y, p.x, b.y, b.x);
    (d1 + d2 - d).abs() <= 1e-7
}
/// 0 disjoint, 1 touch/overlap, 2 cross.
fn intersection(a: P, b: P, c: P, d: P) -> i32 {
    for (p, x, y) in [(a, c, d), (b, c, d), (c, a, b), (d, a, b)] {
        if winding::equal(p, x)
            || winding::equal(p, y)
            || winding::side(x, y, p) == 0 && on_arc(x, y, p)
        {
            return 1;
        }
    }
    let ac = winding::side(a, b, c);
    let ad = winding::side(a, b, d);
    let ca = winding::side(c, d, a);
    let cb = winding::side(c, d, b);
    if ac * ad >= 0 || ca * cb >= 0 {
        return 0;
    }
    let (au, bu, cu, du) = (unit(a), unit(b), unit(c), unit(d));
    let n1 = cross(au, bu);
    let n2 = cross(cu, du);
    let p = cross(n1, n2);
    for direction in [1.0, -1.0] {
        let p = p.map(|v| v * direction);
        if dot(cross(au, p), n1) >= 0.0
            && dot(cross(p, bu), n1) >= 0.0
            && dot(cross(cu, p), n2) >= 0.0
            && dot(cross(p, du), n2) >= 0.0
        {
            return 2;
        }
    }
    0
}
fn within(a: &Kind, b: &Kind, geographic: bool) -> bool {
    let Kind::Polygon(b) = b else {
        return false;
    };
    if !geographic {
        return match a {
            Kind::Empty => false,
            Kind::Point(p) => Point(*p).relate(b).is_within(),
            Kind::Polygon(a) => a.relate(b).is_within(),
        };
    }
    match a {
        Kind::Empty => false,
        Kind::Point(p) => position(*p, b) == 1,
        Kind::Polygon(a) => {
            if a == b {
                return true;
            }
            if a.exterior().0.iter().any(|p| position(*p, b) < 0) {
                return false;
            }
            for (x, y) in edges(a) {
                let shared = edges(b).any(|(z, w)| {
                    (winding::equal(x, z) && winding::equal(y, w))
                        || (winding::equal(x, w) && winding::equal(y, z))
                });
                if !shared && position(midpoint(x, y), b) < 0 {
                    return false;
                }
                if edges(b).any(|(z, w)| intersection(x, y, z, w) == 2) {
                    return false;
                }
            }
            for hole in b.interiors() {
                if hole.0.iter().any(|p| position(*p, a) == 1) {
                    return false;
                }
            }
            true
        }
    }
}
fn intersects(a: &Kind, b: &Kind, geographic: bool) -> bool {
    if !geographic {
        return match (a, b) {
            (Kind::Empty, _) | (_, Kind::Empty) => false,
            (Kind::Point(a), Kind::Point(b)) => a == b,
            (Kind::Point(p), Kind::Polygon(b)) | (Kind::Polygon(b), Kind::Point(p)) => {
                Point(*p).relate(b).is_intersects()
            }
            (Kind::Polygon(a), Kind::Polygon(b)) => a.relate(b).is_intersects(),
        };
    }
    match (a, b) {
        (Kind::Empty, _) | (_, Kind::Empty) => false,
        (Kind::Point(a), Kind::Point(b)) => winding::equal(*a, *b),
        (Kind::Point(p), Kind::Polygon(b)) | (Kind::Polygon(b), Kind::Point(p)) => {
            position(*p, b) >= 0
        }
        (Kind::Polygon(a), Kind::Polygon(b)) => {
            a.exterior().0.iter().any(|p| position(*p, b) >= 0)
                || b.exterior().0.iter().any(|p| position(*p, a) >= 0)
                || edges(a).any(|(x, y)| edges(b).any(|(z, w)| intersection(x, y, z, w) != 0))
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/native/search/geometry/tests.rs"]
mod tests;
