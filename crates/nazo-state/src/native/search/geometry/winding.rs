// Geographic point-in-ring winding and Andoyer azimuth, derived from
// Boost.Geometry 1.88.0. Original copyright notices:
// Copyright (c) 2007-2012 Barend Gehrels, Amsterdam, the Netherlands.
// Copyright (c) 2013-2017, 2018-2023 Adam Wulkiewicz, Lodz, Poland.
// Modifications copyright (c) 2013-2024 Oracle and/or its affiliates.
// Contributed and/or modified by Vissarion Fysikopoulos and Adam Wulkiewicz,
// on behalf of Oracle. Parts are redesigned from Geodan's Geographic Library
// (geolib/GGL), copyright (c) 1995-2010 Geodan, Amsterdam, the Netherlands.
// Distributed under the Boost Software License, Version 1.0; see LICENSE-BOOST.
use geo::Coord;
use std::f64::consts::PI;

pub type P = Coord<f64>;
fn eq(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= f64::EPSILON * a.abs().max(b.abs()).max(1.0)
}
fn sign(a: f64) -> i32 {
    if a > 0.0 {
        1
    } else if a < 0.0 {
        -1
    } else {
        0
    }
}
fn lon(a: f64, b: f64) -> f64 {
    let mut value = (b - a) % 360.0;
    if value > 180.0 {
        value -= 360.0;
    }
    if value <= -180.0 {
        value += 360.0;
    }
    value
}
fn leq(a: f64, b: f64) -> bool {
    eq(lon(a, b), 0.0)
}
pub(super) fn at_pole(p: P) -> bool {
    eq(p.y.abs(), 90.)
}
pub fn equal(a: P, b: P) -> bool {
    eq(a.y, b.y) && (at_pole(a) || leq(a.x, b.x))
}
pub fn azimuth(p: P, q: P) -> f64 {
    let (l1, l2) = (p.y.to_radians(), q.y.to_radians());
    let (sin1, cos1) = l1.sin_cos();
    let (sin2, cos2) = l2.sin_cos();
    let (sind, cosd) = (q.x - p.x).to_radians().sin_cos();
    let cos_dist = (sin1 * sin2 + cos1 * cos2 * cosd).clamp(-1.0, 1.0);
    let dist = cos_dist.acos();
    let sin_dist = dist.sin();
    if eq(sin_dist, 0.0) {
        return if cos_dist >= 0.0 || !eq(sin1, 1.0) {
            0.0
        } else {
            PI
        };
    }
    let f = 1.0 / 298.257223563;
    let (a, u) = if eq(cos2, 0.0) {
        (if sin2 < 0.0 { PI } else { 0.0 }, 0.0)
    } else {
        let a = sind.atan2(cos1 * (sin2 / cos2) - sin1 * cosd);
        (a, f / 2.0 * cos1 * cos1 * (2.0 * a).sin())
    };
    let v = if eq(cos1, 0.0) {
        0.0
    } else {
        let b = sind.atan2(cos2 * (sin1 / cos1) - sin2 * cosd);
        f / 2.0 * cos2 * cos2 * (2.0 * b).sin()
    };
    let da = v * dist / sin_dist - u;
    let result = a - da;
    if a >= 0.0 {
        result.clamp(0.0, PI)
    } else {
        result.clamp(-PI, 0.0)
    }
}
pub fn side(a: P, b: P, p: P) -> i32 {
    if equal(a, p) || equal(b, p) || equal(a, b) {
        return 0;
    }
    let mut d = (azimuth(a, p) - azimuth(a, b)) % (2.0 * PI);
    if d > PI {
        d -= 2.0 * PI;
    }
    if d <= -PI {
        d += 2.0 * PI;
    }
    if eq(d, 0.0) || eq(d, PI) || eq(d, -PI) {
        0
    } else if d > 0.0 {
        -1
    } else {
        1
    }
}

/// -1 outside, 0 boundary, +1 inside. Input ring is closed.
pub fn ring(p: P, points: &[P]) -> i32 {
    let (mut count, mut south, mut raw, mut anti) = (0, 0, 0, 0);
    for ends in points.windows(2) {
        let (a, b) = (ends[0], ends[1]);
        let strict1 = leq(a.x, p.x);
        let strict2 = leq(b.x, p.x);
        let anti_p = p.x + if p.x <= 0.0 { 180.0 } else { -180.0 };
        let anti1 = !strict1 && leq(a.x, anti_p);
        let anti2 = !strict2 && leq(b.x, anti_p);
        let (mut eq1, mut eq2) = (strict1 || anti1, strict2 || anti2);
        let antipodal = eq(lon(a.x, b.x), 180.0);
        if antipodal {
            eq1 = eq1 || eq2;
            eq2 = eq1;
            if eq(p.y.abs(), 90.0) {
                eq1 = true;
                eq2 = true;
            }
        }
        if lon(b.x, p.x) == 0.0 && eq(a.y.abs(), 90.0) {
            if if a.y < 0.0 { b.y > p.y } else { b.y < p.y } {
                return 0;
            }
            continue;
        }
        if lon(a.x, p.x) == 0.0 && eq(b.y.abs(), 90.0) {
            if if b.y < 0.0 { a.y > p.y } else { a.y < p.y } {
                return 0;
            }
            continue;
        }
        if eq1 && eq2 {
            if !antipodal {
                if ((a.y <= p.y && b.y >= p.y) || (b.y <= p.y && a.y >= p.y)) && (!anti1 || !anti2)
                {
                    return 0;
                }
            } else if a.y + b.y >= 0.0 {
                if (strict1 && a.y <= p.y) || (strict2 && b.y <= p.y) || eq(p.y, 90.0) {
                    return 0;
                }
                if !strict1 && !strict2 && eq(p.y, -90.0) {
                    continue;
                }
            } else {
                if (strict1 && a.y >= p.y) || (strict2 && b.y >= p.y) || eq(p.y, -90.0) {
                    return 0;
                }
                if !strict1 && !strict2 && eq(p.y, 90.0) {
                    continue;
                }
            }
            continue;
        }
        let (apole, bpole) = (eq(a.y.abs(), 90.0), eq(b.y.abs(), 90.0));
        if apole && bpole {
            continue;
        }
        let arbitrary = if p.x != 0.0 { 0.0 } else { 1.0 };
        let x1 = if apole { arbitrary } else { a.x };
        let x2 = if bpole { arbitrary } else { b.x };
        let distance = lon(x1, x2);
        let to_p = lon(x1, p.x);
        let (n, is_anti): (i32, bool) = if antipodal {
            (if to_p < 0.0 { -2 } else { 2 }, false)
        } else if eq1 || eq2 {
            (
                if distance < 0.0 { -1 } else { 1 },
                leq(p.x + 180.0, if eq1 { x1 } else { x2 }),
            )
        } else if sign(to_p) == sign(distance) && to_p.abs() < distance.abs() {
            (if distance < 0.0 { -2 } else { 2 }, false)
        } else {
            let to_anti = lon(x1, p.x + 180.0);
            if sign(to_anti) == sign(distance) && to_anti.abs() < distance.abs() {
                (if distance < 0.0 { -2 } else { 2 }, true)
            } else {
                (0, false)
            }
        };
        if n == 0 {
            continue;
        }
        if is_anti {
            south -= n;
            anti -= n;
            continue;
        }
        let side = if n.abs() == 1 {
            let endpoint = if eq1 { a } else { b };
            if eq(p.y, endpoint.y) {
                0
            } else {
                side(
                    endpoint,
                    P {
                        x: endpoint.x + if n > 0 { 1.0 } else { -1.0 },
                        y: endpoint.y,
                    },
                    p,
                )
            }
        } else if antipodal {
            sign(n as f64) * if a.y + b.y >= 0.0 { -1 } else { 1 }
        } else {
            side(a, b, p)
        };
        if side == 0 {
            return 0;
        }
        if side * n > 0 {
            count += n;
        }
        raw += n;
    }
    let total = if raw != 0 && anti != 0 && raw > 0 {
        count + south
    } else {
        count
    };
    if total == 0 { -1 } else { 1 }
}
