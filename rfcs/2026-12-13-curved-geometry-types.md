- Feature Name: `curved-geometry-types`
- Start Date: 2026-12-13
- Status: draft, for discussion on [#1671]

# Summary

A types-only sketch of the SQL/MM Part 3 curve types (`CircularString`, `CompoundCurve`,
`CurvePolygon`, `MultiCurve`, `MultiSurface`) in `geo_types::curve`. No algorithms, no
`Geometry` variants, and no geo-traits changes. Its purpose is to list the design problems
before anyone commits to an API.

Where SQL/MM leaves a choice open, the sketch follows GEOS. GEOS and PostGIS are the two
mature open-source implementations, and their source was read for this note (see "Prior
art"). GEOS is the closer model: it is a geometry library, not a database; it validates in
constructors; and its algorithms that do not support curves reject them instead of
linearising them. Where the two libraries differ, this note says so.

The sketch is in `geo-types/src/geometry/curve.rs`. Each pitfall below that can be shown in
code has a unit test there. A property-based suite in `geo-types/tests/curve_properties.rs`
checks the invariants and the agreement with GEOS (see "Testing").

# What the sketch contains

| Type | Representation | Invariant (checked by `try_new`) |
|---|---|---|
| `CircularArc` | `{ start, mid, end }`, public fields | none (cf. `Line`) |
| `Finite<G>` | private `G`, for `G` = `LineString` or `Polygon` | every coordinate finite |
| `CircularString` | private `Vec<Coord>` of control points | 0 or odd ≥ 3 points; every coordinate finite |
| `CompoundCurveSegment` | enum: `LineString(Finite<LineString>)` \| `CircularString` | – |
| `CompoundCurve` | private `Vec<CompoundCurveSegment>` | non-empty segments, a `LineString` segment has ≥ 2 points; segment *i* starts exactly where *i − 1* ends |
| `Curve` | enum: `LineString(Finite<LineString>)` \| `CircularString` \| `CompoundCurve` | – |
| `CurvePolygon` | private `{ exterior: Curve, interiors: Vec<Curve> }` | empty, or every ring non-empty and closed; no one-point `LineString` ring |
| `Surface` | enum: `Polygon(Finite<Polygon>)` \| `CurvePolygon` | – |
| `MultiCurve`, `MultiSurface` | private `Vec<Curve>`, `Vec<Surface>` | none of their own |

Every coordinate of every value is finite (decision 8). Only the leaf constructors check it:
`CircularString::try_new` and `Finite::try_new`. Every other type is built from values that
already passed, so it has nothing to check. `MultiCurve` and `MultiSurface` have no invariant
of their own, but their fields are private too, unlike `MultiLineString`. A later invariant
or cache, such as the arc-aware envelope of P7, can then be added without a breaking
change.

GEOS enforces the structural rules in its constructors (`CircularString::validateConstruction`,
`CompoundCurve::validateConstruction`, `Surface::validateConstruction`), and reports errors in
the same order (decision 9). GEOS does not check for finite coordinates.

Also included:

- `CurveError`, a separate error type;
- WKT-style `Debug`;
- serde support that goes through `try_new`;
- conversions: `From` where the source is already checked (`CircularString` or
  `CompoundCurve` → `Curve`, `CurvePolygon` → `Surface`, `Finite<_>` → its variant), and
  `TryFrom` from the linear types, which are not (`LineString` → `Curve`, `Polygon` →
  `Surface` or `CurvePolygon`, `MultiLineString` → `MultiCurve`, `MultiPolygon` →
  `MultiSurface`). See decision 8 and P10;
- variant-unwrapping `TryFrom`, which does not linearise;
- `has_curved_components()`, the GEOS distinction between a curved *type* and a geometry
  that contains an arc (P8);
- `map_control_points`, so that geo can implement `MapCoords` without access to private
  fields. It returns a `Result` (decision 8).

# Prior art: GEOS and PostGIS

Read at `libgeos/geos@3d5edaa` and `postgis/postgis@d452739`; the `LineString` and WKT reader
rules in decision 9 at `libgeos/geos@7ad6260`. JTS has no curve types; its
Oracle reader rejects arcs (`OraReader.java:88`).

| Concern | GEOS | PostGIS |
|---|---|---|
| Structural checks | Always, in constructors; throws | Depends on parser flags; hex WKB through `geometry_in` is not checked (`lwgeom_inout.c:138`); `lwcircstring_construct` only logs a notice |
| Compound junctions | Exact (`CompoundCurve.cpp:505-527`) | Absolute 1e-12 when building; not checked when read from WKB |
| Ring closure | Exact; empty shell only without holes (`Surface.cpp:292-316`) | Exact in the WKT parser (flag-gated); curve-polygon rings read from WKB are not checked |
| Empty curve closed? | No (`SimpleCurve.cpp:322`) | – |
| Envelope | Includes the arc's extent, computed at construction (`CircularArcs.cpp:244`) | Includes the arc's extent, serialised as the gbox (`gbox.c:473`) |
| Collinear arc | Radius not finite; no tolerance (`CircularArc::isLinear`) | Absolute, unscaled 1e-8 (`lwalgorithm.c:238-295`) |
| Full-circle direction | Collinear orientation, treated as clockwise | Counter-clockwise (`lwgeom.c:240`, `lwstroke.c:520`) |
| Linearisation | Always independent of direction; 4° default step or maximum deviation (`CircularArc.cpp:339-381`) | Independent of direction only with the `SYMMETRIC` flag; the implicit default (32 per quadrant, no flags) is not |
| Algorithms on curves | Opt-in; about 40 entry points throw `UnsupportedOperationException` (`util.h:67-92`); overlay, distance, length and area accept curves | Length, distance and point-in-ring use the arcs; everything sent to GEOS is stroked at 32 per quadrant, including curve-polygon area |
| Coordinate transforms | Control points only (`GEOSGeom_transformXY`) | Control points only (`lwgeom_affine`, `lwgeom_transform`) |
| GML | – | Reads `ArcString` only; `Arc`, `Circle`, `CircleByCenterPoint` segments are dropped without an error (`lwgeom_in_gml.c:1345`) |
| Other curve types | – | `NURBSCurve` since 3.7 (WKB type 21) |

# Decisions the sketch makes

1. **The types are not part of `Geometry`.** New variants break `geo-types` (0.7 → 0.8). They
   also make every `geo` algorithm implemented for `Geometry` handle curves: about 86 impls
   and match sites in `geo/src`. See P8.
2. **The types are not re-exported at the crate root.** `geo` re-exports
   `geo_types::geometry::*`, so root exports named `Curve` and `Surface` would reach every
   `use geo::*` user. The types are at `geo_types::curve::…` and `geo::curve::…`.
3. **The arc type is `CircularArc`, not `Arc`.** `Arc` clashes with `std::sync::Arc` for
   users who glob-import both. GEOS uses the same name.
4. **Fields are private and constructors are fallible**, unlike the rest of geo-types but as
   in GEOS (P6).
5. **`CurveError` is a separate error type.** `geo_types::Error` is not `#[non_exhaustive]`, so
   a new variant in it is a breaking change.
6. **The new enums are `#[non_exhaustive]`.** Removing the attribute later is not breaking;
   adding it is. The set of curve kinds grows: PostGIS 3.7 added `NURBSCurve` as a member of
   compound curves, curve polygons and multi-curves, and ISO 19107 and GML also define Bézier,
   B-spline, clothoid and geodesic segments. Downstream matches need a wildcard arm.
7. **Control points are not called coordinates.** The API has `control_points()`, not
   `coords()`. There is no `From<CircularString> for LineString` and no `LineStringTrait`
   impl. See P1.
8. **Every coordinate is finite.** Here the sketch departs from GEOS, which accepts NaN and
   infinite coordinates. The reasons:
   - No `geo` algorithm can give a useful answer for a geometry with a NaN coordinate, and an
     error at construction is easier to find than a wrong answer later.
   - The structural invariants are defined by exact equality: a junction must equal the
     previous end, and a ring's end must equal its start. NaN equals nothing, so with NaN
     these invariants cannot be decided. The curve types are the only geo-types types whose
     constructors validate, and NaN defeats that validation. This is why the rule applies to
     these types and not, so far, to `LineString` and `Polygon`.
   - An infinite coordinate makes the arc maths give NaN at the first computation (the
     centre and radius contain ∞ − ∞). Infinities are rejected with NaN.

   The rule has these consequences:
   - **`Finite<G>`.** Enum variants cannot be private, so anyone can write
     `Curve::LineString(ls)` without a constructor. The linear variants therefore hold a
     `Finite<LineString>` or `Finite<Polygon>`, whose field is private. It derefs to the
     geometry, so `ls.0` still reaches the coordinates. `Finite::try_new` is generic over a
     sealed trait, so `Finite::try_new(ls)` needs no type annotation.
   - **`From` or `TryFrom`, not both.** The standard library implements `TryFrom<U> for T`
     wherever `U: Into<T>`, so a type cannot have both a `From` and a `TryFrom` from the same
     source. A conversion is `From` when its source is already checked, and `TryFrom` when it
     is not.
   - **`map_control_points` returns a `Result`.** A map can give a non-finite coordinate for
     finite input, also a similarity: scaling `CIRCULARSTRING(1e308 1e308,-1e308 -1e308,1e308
     1e308)` by 2 and rotating it by 45° gives ∞ − ∞ = NaN.
   - **No `control_points_mut`.** It could write NaN into a valid value. Use `into_inner`,
     change the points, and call `try_new` again.
   - **Errors and serde.** `CurveError::NonFiniteCoordinate` reports the failure. Serde goes
     through the same constructors. JSON cannot carry NaN or infinities, so a serde round trip
     of a valid value cannot fail for that reason.
9. **Errors follow GEOS in kind and order.** `CompoundCurve::try_new` checks every segment for
   emptiness before it checks any junction, as `CompoundCurve::validateConstruction` does. A
   `CurvePolygon` with an empty exterior and an empty hole reports the unclosed hole
   (`UnclosedRing`), as `Surface::validateConstruction` does. A one-point `LineString` ring is
   rejected (`DegenerateRing`): GEOS reads an untagged CURVEPOLYGON ring as a `LineString`
   (`WKTReader::readCurveText`), and a `LineString` needs 0 or > 1 points
   (`LineString::validateConstruction`). GEOS accepts closed rings of 2 and 3 points, `(A,A)`
   and `(A,B,A)`, and so does the sketch.

# Pitfalls

Approximately in order of how likely they are to give wrong results without an error.

## P1. Control points are not vertices

Arc *i* of a `CircularString` runs through `p[2i]`, `p[2i+1]`, `p[2i+2]`. The middle point is
any point on the arc, not the apex and not necessarily the midpoint. Code that treats the
control points as a polyline gets plausible but wrong answers. For example, the arc through
(1, 0), (0.6, 0.8), (−1, 0) is the upper unit semicircle:

- **Bounding box.** The arc reaches y = 1 at (0, 1), but the largest control-point y is 0.8
  (test `control_points_understate_extent`). GEOS and PostGIS both add the axis extremes of
  the circle that the arc sweeps through.
- **Convex hull.** Each arc bulges outside the chord between its control points, so the curve
  is partly outside the hull of its control points. The GEOS `ConvexHull` throws on curves.
- **`rstar` envelopes.** An envelope built from control points is too small, so `rstar`
  queries miss intersections. See P7.
- **Orientation and area.** A full-circle ring (`p0, p1, p0`) has a control polygon of zero
  area. PostGIS orients curve rings by their exact signed area, including the circular
  segments. GEOS orients a closed `CircularString` from its control points when it normalises
  it (`CircularString.cpp:141`), which is the same error.

GEOS returns control points from `getCoordinates()`, as for a `LineString`, and protects its
algorithms at run time: each one supports curves or throws. In Rust the protection can be
static. Generic linear code gets no access to the control points: no `CoordsIter` or
`LineStringTrait`, and no implicit conversion to `LineString`. A `geo` algorithm then accepts
a curve only when it is implemented for curves.

## P2. `MapCoords` and reprojection are correct only for similarity transforms

The issue suggests "`MapCoords` over control points". The image of a circle under a map is a
circle only for similarities (translation, rotation, reflection, uniform scale) and, more
generally, Möbius transformations. Under non-uniform scale, shear, or almost any map
projection or CRS transform, the arc through the mapped control points is a different curve
from the mapped arc.

Example (test `non_similarity_map_changes_the_curve`): stretch y by 2. The true image of the
semicircle is half an ellipse with its top at (0, 2). The arc through the mapped control
points (1, 0), (0.6, 1.6), (−1, 0) has centre (0, 0.6) and radius √1.36, so its top is at
y ≈ 1.766. The error is approximately 12 % of the radius.

The same applies to XPlanGML reprojected from ETRS89/UTM (EPSG:25832) to WGS 84 lon/lat
(EPSG:4326). At 52° N a degree of longitude is approximately 0.62 of a degree of latitude,
which is a non-uniform scale.

**Neither GEOS nor PostGIS addresses this.** `GEOSGeom_transformXY`, PostGIS `ST_Affine` and
`ST_Transform` map the control points without a warning. Here the sketch departs from GEOS:
the operation is `map_control_points`, and its documentation says that it is correct only for
similarities. The `Transform` and proj integration in `geo` must linearise curves first, or
reject them.

Even a reflection is not fully correct for a full circle. It keeps the point set but not the
direction, because the full-circle convention (P5) treats every full circle as clockwise.

## P3. Round-trip fidelity depends on the representation

The issue requires that "arcs … must survive a round trip unchanged". The three-point form
(WKB, WKT, `gml:Arc`, `gml:ArcString`) can be stored verbatim, and the sketch does so: it does
not move the middle point, merge segments or close rings. Some GML forms have no three-point
equivalent without new coordinates:

- `gml:Circle` is three distinct, non-collinear points on a circle (GML 3.2 schema). SQL/MM
  writes a full circle as `p0, p_opposite, p0` or as two arcs; both forms need a computed,
  rounded point. GDAL reads `gml:Circle` and `gml:CircleByCenterPoint` as a
  `CircularString` (RFC 49).
- `gml:CircleByCenterPoint` and `gml:ArcByCenterPoint` (centre, radius, angles) need
  trigonometry to become three points.

**PostGIS loses data here.** `ST_GeomFromGML` reads only `gml:ArcString` and
`LineStringSegment`. It drops `gml:Arc`, `gml:Circle` and `gml:CircleByCenterPoint` segments
inside `gml:segments` without an error, and fails only if no usable segment remains.

GEOS has a partial answer to the centre–radius question: a `CircularArc` can be constructed
with an explicit centre, radius and orientation "to avoid lossy re-computation". That is a
transient object, not a stored type; Q6 stays open.

## P4. Linearisation must be deterministic and independent of direction

Linearisation is not in this sketch, but the type design must allow it. Adjacent parcels in
planning or cadastral data often share an arc boundary, traversed in opposite directions. If
the linearisation of an arc is not exactly the reverse of the linearisation of the reversed
arc, the two polygons get slivers or gaps.

**Use the GEOS method** (`CircularArc::addLinearizedPoints`, `CircularArc.cpp:339-381`):

- compute the centre with the control points in a canonical (counter-clockwise) order, so that
  a reversed arc gets a bit-identical centre and radius (`CircularArc::getCenter`);
- walk the arc counter-clockwise from its canonical start, whatever its stored direction, and
  emit the vertices in stored order;
- divide the sweep into equal steps: `n = max(ceil(angle / step), 2)`;
- keep the start and end points of the arc. Do not keep the middle control point: it breaks
  the equal spacing;
- for a straight (collinear) arc, emit the control points;
- take the tolerance as an explicit parameter: a maximum angular step (GEOS default 4°), a
  maximum deviation *d*, or both. A deviation becomes a step of `2·acos(1 − d / r)` (GEOS
  `CurveToLineParams::getStepSizeDegrees`).

PostGIS gives the same result with the `SYMMETRIC` flag of `ST_CurveToLine`. Its default (32
segments per quadrant, no flags, a shorter last segment) depends on direction, and PostGIS
uses that default before each GEOS call and for curve-polygon area. Algorithms must not use a
hidden default.

## P5. Degenerate arcs and numerics

The sketch follows `CircularArcs::getCenter` and `CircularArc` in GEOS:

- **Full circle** (`start == end`, exact). The circumcentre formula divides by zero; the
  centre is the midpoint of `start` and `mid`. Three points cannot show whether the circle
  runs clockwise or counter-clockwise. Convention (GEOS): the orientation of the arc is
  collinear, and code that needs a direction treats it as clockwise. PostGIS treats it as
  counter-clockwise. The difference affects only signed results; the GEOS ring area is an
  absolute value. The convention is documented on `CircularArc`.
- **Collinear control points.** GEOS uses no tolerance. The circumcentre (Graphics Gems III
  formula) divides by zero, and an arc is straight when its radius is not finite. PostGIS uses
  an absolute, unscaled 1e-8 on the cross product, so small arcs (sides of approximately 1e-4)
  are straight and large, nearly flat arcs never are. Do not copy it. Near-collinear points
  still give a large, noisy radius. GEOS has a double-double version of the centre
  computation, but does not use it.
- **Coincident points** (`start == mid` or `mid == end`). There is no unique circle. For these
  zero-length arcs the GEOS envelope code returns the box of the control points.
- **Integer coordinates.** geo-types is generic over `CoordNum`, which includes integers. An
  integer arc can be stored, but its centre and radius need `T: CoordFloat`.

The sketch does not reject these cases. Rejection belongs to `Validation` in `geo` (GEOS
`isValid` currently throws on curves).

## P6. Invariants, and public fields in geo-types

`LineString(pub Vec<Coord>)` has no invariant, so its field is public. Curve types have
invariants, and GEOS enforces them in each constructor. PostGIS shows the alternative: its
checks depend on flags and input paths, so an even-count `CIRCULARSTRING` can be stored and
fails only later, in length or distance code.

- Fields are private, unlike the rest of geo-types. There is no mutable access: a slice from
  `control_points_mut` could not break the count, but it could write a non-finite coordinate
  (decision 8). `CompoundCurve` has no `segments_mut()`.
- **A derived `Deserialize` or `Arbitrary` bypasses `try_new`.** The sketch routes serde
  through `try_from` (test `serde_enforces_invariants`). The `arbitrary` and `approx` impls
  are not written. The `arbitrary` impl must generate only valid shapes, with finite
  coordinates.
- **Junctions and closure are compared exactly**, as in GEOS. PostGIS uses an absolute 1e-12
  when it builds compound curves, and does not check WKB input. Snapping gaps in input data is
  the caller's responsibility.
- **Equal floats can map to unequal values.** `0.0 == -0.0`, but `f(0.0)` and `f(-0.0)` can
  differ (for example `signum`). `map_control_points` applies `f` to both stored copies of a
  junction or a ring's start. If the images are unequal, the later copy takes the value of
  the earlier one, so contiguity and closure hold (tests
  `compound_map_keeps_junctions_identical`, `curve_polygon_map_keeps_rings_closed`). If they
  are equal, each copy keeps its own value, so the identity map returns its input bit for
  bit. Maps then compose up to `==`, not bit for bit: a copy can differ in the sign of
  zero.
- **Caches.** If arc centres are cached (GEOS caches `CircularArc`s), each mutation must
  invalidate the cache. GEOS clears its cache in `apply_rw`, because callers need not call
  `geometryChanged()`.
- An alternative design removes the contiguity check: one flat `Vec<Coord>` plus
  `(kind, end_index)` per segment, so that junctions are shared. WKB stores each junction
  twice, so a reader must drop the duplicates and reject gaps. GEOS and PostGIS both store
  segments separately, as the sketch does.

## P7. Location of the arc maths

geo-types holds data; algorithms are in geo. But `BoundingRect`, `rstar` envelopes and
validation helpers need the arc centre and sweep. GEOS (`algorithm::CircularArcs`) and
PostGIS (liblwgeom) both keep that maths in the core geometry library, and both compute the
arc-aware envelope eagerly. For geo-types the options are:

- a small, float-only arc-maths module (centre, extent) in geo-types, ported from
  `CircularArcs::getCenter` and `expandEnvelope` in GEOS; or
- no `rstar` support for curves in geo-types, unlike every other geometry type.

## P8. `Geometry`, geo-traits and semver

- **Use the GEOS roll-out order.** GEOS 3.13 added the curve types with create, read and write
  support only. GEOS 3.15 then added curve support to selected operations: overlay, distance,
  noding, polygonising, length, area. Other operations throw `UnsupportedOperationException`
  (`util::ensureNoCurvedTypes`). The equivalent here is to release the types first and then
  implement `geo` traits for them one at a time. In Rust, an algorithm that is not implemented
  for curves is a compile error, not a run-time exception.
- **Curved types and curved components.** GEOS distinguishes `hasCurvedTypes()` (is or
  contains a curve type) from `hasCurvedComponents()` (contains an arc). A `CompoundCurve` of
  `LineString` segments only is the first but not the second, and linear algorithms can
  accept it after an exact conversion with no tolerance. The sketch has
  `has_curved_components()` (test `curved_types_vs_curved_components`).
- **Robustness fallbacks.** Curved overlay in GEOS has no snapping or snap-rounding fallback:
  `OverlayNGRobust` rethrows when an input has arcs. A port has the same gap.
- **geo-types 0.8.** New `Geometry` variants split the ecosystem: crates built on 0.7 and 0.8
  cannot exchange geometries. If `Geometry` becomes `#[non_exhaustive]` in the same release,
  later additions are not breaking. A separate `CurvedGeometry` enum (a superset of
  `Geometry`) avoids the break, and existing algorithms continue to accept only linear
  geometry. GEOS can put both in one class hierarchy only because it checks at run time.
- **geo-traits.** `GeometryTrait` has ten associated types, and `GeometryType` has ten type
  parameters. Rust has no stable associated-type defaults. Five curve types make every
  implementor (wkb, wkt, geoarrow, …) add five `Unimplemented*` types, and break every
  exhaustive match on `GeometryType`. The alternative is standalone traits
  (`CircularStringTrait`, …) plus a separate `CurvedGeometryTrait`, with no change to
  `GeometryTrait`.

## P9. Same shape, different type

In Simple Features, `LineString` *is a* `Curve` and `Polygon` *is a* `Surface`. Rust has no
subtyping, so these are distinct values with the same point set:

- `MultiLineString`, and a `MultiCurve` of `LineString`s;
- `Curve::LineString`, and a `CompoundCurve` with one `LineString` segment.

`PartialEq` is structural, so these compare unequal. So do two `CircularString`s that trace
the same arc through different middle points. GEOS `equalsExact` and PostGIS
`ST_OrderingEquals` (a byte comparison) are also structural. Readers must keep the type that
they read, or round trips change the type code.

## P10. Empty geometries and smaller points

- **Empty curves are not closed** (GEOS). `geo_types::LineString::is_closed` returns `true` for
  an empty line string. `Curve::is_closed` follows GEOS, also for its `LineString` variant.
- **Empty `CurvePolygon`.** As in GEOS, its exterior is an empty curve (here an empty
  `Curve::LineString`, as in `Polygon`). An empty exterior with a non-empty interior is
  rejected (`EmptyExteriorWithInteriors`), and so is an empty interior ring, because it is not
  closed. `Polygon` in geo-types accepts both, so `Polygon → CurvePolygon` is `TryFrom`, not
  `From` (test `polygon_conversion`). A `Polygon` built with `Polygon::new` has closed rings;
  a deserialised one need not, because the derived `Deserialize` does not close them, and the
  conversion then fails.
- **`Debug` does not identify an empty `CurvePolygon`.** `CurvePolygon::empty()` and a
  `CurvePolygon` with an empty `CircularString` exterior both print `CURVEPOLYGON EMPTY`, but
  they compare unequal, and only the second has curved components. GEOS behaves the same, and
  its WKT reader reads `CURVEPOLYGON EMPTY` back with a linear exterior. A WKT round trip
  loses the difference.
- **No automatic closing.** `Polygon::new` closes rings by appending the first coordinate.
  GEOS and PostGIS do not close curve rings, and `CurvePolygon::try_new` cannot close a
  `CircularString` (one extra point makes the count even) or a `CompoundCurve` (it adds a
  segment that the data does not contain).
- **Z and M.** geo-types is 2-D, so curved Z/M WKB loses dimensions. GEOS and PostGIS both
  interpolate Z and M along the arc, piecewise by angle through the middle control point.
- **The `wkt!` macro** does not parse `CIRCULARSTRING` and the other curve types.
- **`Debug` output** follows the WKT convention: `LineString` and `Polygon` members of
  `COMPOUNDCURVE`, `CURVEPOLYGON`, `MULTICURVE` and `MULTISURFACE` have no tag.

# Testing

`geo-types/tests/curve_properties.rs` uses [Hegel] (`hegeltest`) to draw values and shrink
failures to minimal counterexamples, which print as WKT through `Debug`. Each property runs
2000 cases for `f64`, `f32` and `i32` coordinates. Raw input coordinates come from the whole
domain, NaN and infinities included, with extra weight on signed zeros, subnormals and
neighbouring floats. Junctions and ring ends are often the same value with a different sign
of zero. The properties:

- **Construction.** Each constructor agrees with a model of the GEOS rules, including the
  error and its index; the other entry points (`TryFrom`, serde) agree with it; and an
  accepted value stores its input unchanged.
- **Accessors.** `Curve` methods agree with the inner type; the arcs rebuild the control
  points; `has_curved_components` agrees with a walk of the value; variants round-trip, and
  a mismatched unwrap names both types.
- **`map_control_points`.** The identity map is exact; the result is valid, or the map fails
  only for a non-finite result; maps compose; each mapped point is `f` of the original except
  for the documented copies; and under a similarity, arcs map to the image arcs.
- **`Debug` and serde.** `Debug` of a curve type made from a linear type equals the linear
  type's `Debug` with the tag changed; serde round-trips every value; a scale probe builds
  values with 500 000 control points.

The suite found these problems in the first version of the sketch, all fixed above:

- a `CompoundCurve` and an empty-exterior `CurvePolygon` reported a different error from GEOS
  (decision 9);
- a one-point `LineString` ring was accepted (decision 9);
- a map that returned NaN made a `CompoundCurve` or `CurvePolygon` that its own constructor
  rejects, and `Polygon → CurvePolygon` failed for a ring that starts with NaN, contrary to
  its documentation (decision 8);
- the identity map changed `-0.0` at a junction to `0.0` (P6).

It also found that serde_json's default float parser does not round-trip every `f64`
(`1801439850948199.0` reads back as `1801439850948199.3`). The tests enable serde_json's
`float_roundtrip` feature. Users who store geometries as JSON need the same feature.

# Open questions for maintainers

- Q1. Do these types belong in geo-types, possibly behind an `experimental-curves` feature,
  or in a separate crate built on geo-types and geo-traits until the API is stable?
- Q2. `Geometry` variants in a future 0.8, or a separate `CurvedGeometry` enum?
- Q3. ~~Exact junction equality or a tolerance?~~ Exact, as in GEOS.
- Q4. Shared-junction (flat) or per-segment (WKB-like) storage for `CompoundCurve`? GEOS and
  PostGIS both use per-segment storage, as the sketch does.
- Q5. ~~Direction of a full circle?~~ The GEOS convention (collinear orientation, treated as
  clockwise), documented because PostGIS differs.
- Q6. Is a centre–radius arc type necessary for lossless `gml:CircleByCenterPoint`?
- Q7. Does the arc maths (P7) belong in geo-types or geo?
- Q8. Should `Finite` (decision 8) be used more widely in geo-types, for example by geo
  algorithms that cannot handle non-finite input?

# References

- [#1671]: the feature request.
- georust/wkt#6 (2015): lists the SQL/MM types as unsupported. It is the only earlier georust
  reference found, and it has no visible design discussion.
- ISO/IEC 13249-3, *SQL multimedia and application packages — Part 3: Spatial* (SQL/MM).
- ISO 19107:2019, *Geographic information — Spatial schema*.
- OGC 07-036, *Geography Markup Language (GML) Encoding Standard* 3.2.1.
- GEOS source, [libgeos/geos] at `3d5edaa`: `include/geos/geom/CircularArc.h`,
  `src/algorithm/CircularArcs.cpp`,
  `src/geom/{CircularString,CompoundCurve,LineString,Surface,SimpleCurve}.cpp`,
  `src/io/WKTReader.cpp`,
  `include/geos/algorithm/CurveToLineParams.h`, `include/geos/util.h`.
- PostGIS source, [postgis/postgis] at `d452739`:
  `liblwgeom/{lwalgorithm,lwstroke,gbox,lwcompound,lwcircstring,lwgeom}.c`,
  `postgis/lwgeom_in_gml.c`.
- [GEOS 3.13 release notes][geos313] and [GEOS NEWS][geosnews] (3.15 curve operations).
- [GDAL RFC 49: Curve geometries][rfc49] (`hasCurveGeometry`, `getLinearGeometry`).
- [GML 3.2.1 `geometryPrimitives.xsd`][gmlxsd] (`Circle`, `CircleByCenterPoint`).
- PostGIS [`ST_CurveToLine`] and [`ST_LineToCurve`].
- [Hegel], the property-based testing library.

[#1671]: https://github.com/georust/geo/issues/1671
[Hegel]: https://hegel.dev
[libgeos/geos]: https://github.com/libgeos/geos
[postgis/postgis]: https://github.com/postgis/postgis
[rfc49]: https://gdal.org/en/stable/development/rfc/rfc49_curve_geometries.html
[geos313]: https://libgeos.org/posts/2024-09-06-geos-3-13-released/
[geosnews]: https://github.com/libgeos/geos/blob/main/NEWS.md
[gmlxsd]: https://schemas.opengis.net/gml/3.2.1/geometryPrimitives.xsd
[`ST_CurveToLine`]: https://postgis.net/docs/ST_CurveToLine.html
[`ST_LineToCurve`]: https://postgis.net/docs/ST_LineToCurve.html
