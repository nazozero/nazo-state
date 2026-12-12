# Native geometry predicates

The native spatial index stores parsed WKT shapes in a pure Rust `rstar` tree.
Planar topology uses `geo`; WGS84 geodesic distances and polygon areas use
`geographiclib-rs`. All three crates use their own packaged licenses.

`winding.rs` is a safe Rust translation of the geographic winding and Andoyer
azimuth formulas in Boost.Geometry 1.88.0, commit
`c12caf96084766105f9da53ac11efec6ba0e5e73`:

- `include/boost/geometry/strategies/spherical/point_in_poly_winding.hpp`
- `include/boost/geometry/strategies/geographic/side.hpp`
- `include/boost/geometry/formulas/andoyer_inverse.hpp`

Copyright (c) 2007-2012 Barend Gehrels, Amsterdam, the Netherlands.
Copyright (c) 2013-2017 and 2018-2023 Adam Wulkiewicz, Lodz, Poland.
Modifications copyright (c) 2013-2024 Oracle and/or its affiliates.
Contributed or modified by Vissarion Fysikopoulos and Adam Wulkiewicz on behalf
of Oracle. Parts are redesigned from Geodan's Geographic Library (geolib/GGL),
copyright (c) 1995-2010 Geodan, Amsterdam, the Netherlands.
The translation is distributed under the accompanying Boost Software License
1.0, in `LICENSE-BOOST`. Source: <https://github.com/boostorg/geometry>.

Geographic bounds retain circular longitude intervals and widen wrapped
intervals only for tree traversal. Exact leaf predicates do not depend on tree
layout. Empty points have deterministic empty-geometry semantics rather than
uninitialized coordinates. Diagnostics report actual native memory usage.
