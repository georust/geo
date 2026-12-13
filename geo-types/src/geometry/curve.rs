//! Curved geometry types (**experimental**).
//!
//! These types follow the curve subset of SQL/MM Part 3 (ISO/IEC 13249-3), as used by
//! PostGIS, GDAL/OGR and GEOS ≥ 3.13, and by curved WKB and WKT:
//!
//! | Type                | Contents                                                          |
//! |---------------------|-------------------------------------------------------------------|
//! | [`CircularArc`]     | one arc through three control points (cf. [`Line`](crate::Line)) |
//! | [`CircularString`]  | a chain of arcs sharing end points (cf. [`LineString`])           |
//! | [`CompoundCurve`]   | contiguous [`LineString`] and [`CircularString`] segments         |
//! | [`Curve`]           | any one of the three curve kinds above                            |
//! | [`CurvePolygon`]    | a polygon whose rings are [`Curve`]s                              |
//! | [`Surface`]         | a [`Polygon`] or a [`CurvePolygon`]                               |
//! | [`MultiCurve`]      | a collection of [`Curve`]s                                        |
//! | [`MultiSurface`]    | a collection of [`Surface`]s                                      |
//!
//! They are storage types only. They are not variants of [`Geometry`](crate::Geometry), and
//! no `geo` algorithm accepts them. To use an algorithm, linearise the curve first (not
//! provided here).
//!
//! Where SQL/MM leaves a choice open, these types follow GEOS: structure is validated in the
//! constructors, and an algorithm that does not support curves rejects them instead of
//! linearising them.
//!
//! # Control points are not vertices
//!
//! A [`CircularString`] stores *control points*: every second point is an intermediate point
//! that only fixes the side and size of the arc's bulge. The curve generally passes outside
//! the polygon, the bounding box and the convex hull of its control points. For this reason
//! these types expose `control_points()` and not `coords()`, and do not convert to
//! [`LineString`].
//!
//! # Structural invariants
//!
//! Fields are private and the constructors are fallible. Every value of these types satisfies
//! these rules:
//!
//! - every coordinate is finite. [`Curve`] and [`Surface`] hold a [`LineString`] or a
//!   [`Polygon`] as [`Finite`];
//! - a [`CircularString`] has zero, or an odd number ≥ 3, of control points;
//! - a [`CompoundCurve`] segment is non-empty, a `LineString` segment has at least 2 points,
//!   and each segment starts *exactly* (`==`) where the previous one ends;
//! - a [`CurvePolygon`] ring is closed (`==`) and non-empty, and is not a `LineString` with
//!   one point, except that the whole polygon may be empty. Unlike [`Polygon::new`], rings
//!   are not closed for you: a [`CircularString`] cannot be closed by appending one point.
//!
//! As in GEOS, an empty curve is **not** closed. This differs from
//! [`LineString::is_closed`], which returns `true` for an empty `LineString`.
//!
//! Geometric validity (non-collinear arc control points, no self-intersection, ring
//! orientation) is not checked.
use alloc::vec::Vec;
use core::convert::TryFrom;
use core::fmt::{Debug, Formatter};
use core::ops::Deref;

use crate::{Coord, CoordNum, Error, LineString, MultiLineString, MultiPolygon, Polygon};

/// A structural error when building a curved geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CurveError {
    /// A coordinate is NaN or infinite.
    #[error("a coordinate is not finite")]
    NonFiniteCoordinate,
    /// A `CircularString` must have zero, or an odd number ≥ 3, of control points.
    #[error("a CircularString needs 0 or an odd number >= 3 of control points, found {0}")]
    InvalidControlPointCount(usize),
    /// A `CompoundCurve` segment is empty, or is a `LineString` with one point.
    #[error("CompoundCurve segment {0} has too few points")]
    DegenerateSegment(usize),
    /// A `CompoundCurve` segment does not start exactly where the previous one ends.
    #[error("CompoundCurve segment {0} does not start where the previous segment ends")]
    Discontinuous(usize),
    /// A `CurvePolygon` ring is a `LineString` with one point. Index 0 is the exterior, `i + 1`
    /// is interior `i`.
    #[error("CurvePolygon ring {0} is a LineString with one point")]
    DegenerateRing(usize),
    /// A `CurvePolygon` ring is not closed. Index 0 is the exterior, `i + 1` is interior `i`.
    #[error("CurvePolygon ring {0} is not closed")]
    UnclosedRing(usize),
    /// A `CurvePolygon` has an empty exterior and a non-empty interior.
    #[error("CurvePolygon exterior is empty but an interior is not")]
    EmptyExteriorWithInteriors,
}

/// `true` if both ordinates convert to finite `f64` values. Integer coordinates pass.
fn is_finite<T: CoordNum>(c: &Coord<T>) -> bool {
    let finite = |v: T| v.to_f64().is_some_and(f64::is_finite);
    finite(c.x) && finite(c.y)
}

fn all_finite<'a, T: CoordNum + 'a>(coords: impl IntoIterator<Item = &'a Coord<T>>) -> bool {
    coords.into_iter().all(is_finite)
}

fn check_finite<X>(x: X, finite: bool) -> Result<X, CurveError> {
    if finite {
        Ok(x)
    } else {
        Err(CurveError::NonFiniteCoordinate)
    }
}

/// A [`LineString`] or [`Polygon`] whose coordinates are all finite.
///
/// [`Curve`], [`CompoundCurveSegment`] and [`Surface`] hold linear geometries in this form,
/// so that no curved geometry can contain a NaN or infinite coordinate. Read the geometry
/// through `Deref`.
#[derive(Eq, PartialEq, Clone, Hash)]
pub struct Finite<G> {
    inner: G,
}

impl<G> Finite<G> {
    pub fn into_inner(self) -> G {
        self.inner
    }
}

impl<G> Deref for Finite<G> {
    type Target = G;
    fn deref(&self) -> &G {
        &self.inner
    }
}

impl<G> AsRef<G> for Finite<G> {
    fn as_ref(&self) -> &G {
        &self.inner
    }
}

impl<G: FiniteGeometry> Finite<G> {
    /// Fails with [`CurveError::NonFiniteCoordinate`] if a coordinate is NaN or infinite.
    pub fn try_new(geometry: G) -> Result<Self, CurveError> {
        let finite = geometry.all_finite();
        check_finite(Self { inner: geometry }, finite)
    }
}

mod sealed {
    pub trait Sealed {}
}

/// The geometries that [`Finite`] can hold: [`LineString`] and [`Polygon`].
pub trait FiniteGeometry: sealed::Sealed {
    #[doc(hidden)]
    fn all_finite(&self) -> bool;
}

impl<T: CoordNum> sealed::Sealed for LineString<T> {}

impl<T: CoordNum> FiniteGeometry for LineString<T> {
    fn all_finite(&self) -> bool {
        all_finite(&self.0)
    }
}

impl<T: CoordNum> sealed::Sealed for Polygon<T> {}

impl<T: CoordNum> FiniteGeometry for Polygon<T> {
    fn all_finite(&self) -> bool {
        core::iter::once(self.exterior())
            .chain(self.interiors())
            .all(|r| all_finite(&r.0))
    }
}

impl<T: CoordNum> TryFrom<LineString<T>> for Finite<LineString<T>> {
    type Error = CurveError;
    fn try_from(x: LineString<T>) -> Result<Self, CurveError> {
        Self::try_new(x)
    }
}

impl<T: CoordNum> TryFrom<Polygon<T>> for Finite<Polygon<T>> {
    type Error = CurveError;
    fn try_from(x: Polygon<T>) -> Result<Self, CurveError> {
        Self::try_new(x)
    }
}

impl<G: Debug> Debug for Finite<G> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        self.inner.fmt(f)
    }
}

#[cfg(feature = "serde")]
impl<G: serde::Serialize> serde::Serialize for Finite<G> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.inner.serialize(s)
    }
}

#[cfg(feature = "serde")]
impl<'de, T: CoordNum + serde::Deserialize<'de>> serde::Deserialize<'de> for Finite<LineString<T>> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::try_new(LineString::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "serde")]
impl<'de, T: CoordNum + serde::Deserialize<'de>> serde::Deserialize<'de> for Finite<Polygon<T>> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::try_new(Polygon::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

/// A single circular arc from `start` through `mid` to `end`.
///
/// `mid` is *any* point on the arc strictly between `start` and `end`, not necessarily the
/// midpoint. Together with the other two points it sets the circle and the arc's direction.
///
/// Degenerate cases, none of which is rejected here:
///
/// - **Full circle**: `start == end`. The circle is the one with diameter `start`–`mid`.
///   Three points cannot show whether it runs clockwise or counter-clockwise. Convention
///   (GEOS): its orientation is collinear, and code that needs a direction (signed area,
///   linearisation) treats it as clockwise. PostGIS treats it as counter-clockwise.
/// - **Collinear** control points: as in GEOS, the arc is straight when its computed radius
///   is not finite. There is no tolerance. The arc then runs `start`–`mid`–`end`.
/// - **Coincident** `start == mid` or `mid == end`: no unique circle; invalid.
#[derive(Eq, PartialEq, Clone, Copy, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct CircularArc<T: CoordNum = f64> {
    pub start: Coord<T>,
    pub mid: Coord<T>,
    pub end: Coord<T>,
}

impl<T: CoordNum> CircularArc<T> {
    pub fn new(start: Coord<T>, mid: Coord<T>, end: Coord<T>) -> Self {
        Self { start, mid, end }
    }

    /// `true` if `start == end` (exact comparison).
    ///
    /// The centre is then the midpoint of `start` and `mid`; the three-point circumcentre
    /// formula divides by zero.
    pub fn is_full_circle(&self) -> bool {
        self.start == self.end
    }

    /// The three control points in order.
    pub fn control_points(&self) -> [Coord<T>; 3] {
        [self.start, self.mid, self.end]
    }
}

/// A sequence of [`CircularArc`]s in which each arc starts where the previous one ends.
///
/// The control points are `p0, p1, p2, p3, p4, …`; arc `i` runs through
/// `p[2i], p[2i + 1], p[2i + 2]`. Hence the count is 0 (empty) or odd and ≥ 3.
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(Serialize, Deserialize),
    // A derived `Deserialize` would bypass `try_new`.
    serde(
        try_from = "Vec<Coord<T>>",
        into = "Vec<Coord<T>>",
        bound(
            serialize = "T: serde::Serialize",
            deserialize = "T: serde::Deserialize<'de>"
        )
    )
)]
pub struct CircularString<T: CoordNum = f64>(Vec<Coord<T>>);

impl<T: CoordNum> CircularString<T> {
    /// Build a `CircularString` from its control points.
    ///
    /// Fails unless the count is 0 or an odd number ≥ 3, and every coordinate is finite.
    pub fn try_new(control_points: Vec<Coord<T>>) -> Result<Self, CurveError> {
        let n = control_points.len();
        if n != 0 && (n < 3 || n % 2 == 0) {
            return Err(CurveError::InvalidControlPointCount(n));
        }
        let finite = all_finite(&control_points);
        check_finite(Self(control_points), finite)
    }

    pub fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The control points. Every odd-indexed point is an intermediate arc point, not a vertex.
    pub fn control_points(&self) -> &[Coord<T>] {
        &self.0
    }

    pub fn into_inner(self) -> Vec<Coord<T>> {
        self.0
    }

    /// The number of arcs: `(n - 1) / 2` for `n` control points.
    pub fn num_arcs(&self) -> usize {
        self.0.len().saturating_sub(1) / 2
    }

    /// The arcs, in order.
    pub fn arcs(&self) -> impl ExactSizeIterator<Item = CircularArc<T>> + '_ {
        (0..self.num_arcs())
            .map(move |i| CircularArc::new(self.0[2 * i], self.0[2 * i + 1], self.0[2 * i + 2]))
    }

    pub fn start(&self) -> Option<Coord<T>> {
        self.0.first().copied()
    }

    pub fn end(&self) -> Option<Coord<T>> {
        self.0.last().copied()
    }

    /// `true` if non-empty and the first and last control points are equal (exactly).
    pub fn is_closed(&self) -> bool {
        !self.0.is_empty() && self.0.first() == self.0.last()
    }

    /// Apply `f` to every control point.
    ///
    /// **The result is correct only for similarity transforms** (translation, rotation,
    /// reflection, uniform scaling). Under any other map – non-uniform scaling, shear, or a
    /// map projection or CRS transform – the image of a circular arc is not a circular arc,
    /// and the arc through the mapped control points is a different curve. For those,
    /// linearise first and map the result. A reflection keeps the point set of a full circle
    /// but not its direction: a full circle is always treated as clockwise.
    ///
    /// Fails with [`CurveError::NonFiniteCoordinate`] if `f` returns a NaN or infinite
    /// coordinate. A similarity can do this for finite input, by overflow.
    pub fn map_control_points<NT: CoordNum>(
        &self,
        f: impl Fn(Coord<T>) -> Coord<NT>,
    ) -> Result<CircularString<NT>, CurveError> {
        let mapped = self.map_unchecked(f);
        let finite = mapped.all_finite();
        check_finite(mapped, finite)
    }

    fn map_unchecked<NT: CoordNum>(&self, f: impl Fn(Coord<T>) -> Coord<NT>) -> CircularString<NT> {
        CircularString(self.0.iter().map(|c| f(*c)).collect())
    }

    fn all_finite(&self) -> bool {
        all_finite(&self.0)
    }
}

impl<T: CoordNum> TryFrom<Vec<Coord<T>>> for CircularString<T> {
    type Error = CurveError;
    fn try_from(v: Vec<Coord<T>>) -> Result<Self, CurveError> {
        Self::try_new(v)
    }
}

impl<T: CoordNum> From<CircularString<T>> for Vec<Coord<T>> {
    fn from(c: CircularString<T>) -> Self {
        c.0
    }
}

/// Fails if a control point is not finite.
impl<T: CoordNum> TryFrom<CircularArc<T>> for CircularString<T> {
    type Error = CurveError;
    fn try_from(a: CircularArc<T>) -> Result<Self, CurveError> {
        Self::try_new(alloc::vec![a.start, a.mid, a.end])
    }
}

/// One segment of a [`CompoundCurve`].
///
/// SQL/MM allows only these two. PostGIS also allows NURBS curves here, and ISO 19107 defines
/// further segment kinds.
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub enum CompoundCurveSegment<T: CoordNum = f64> {
    LineString(Finite<LineString<T>>),
    CircularString(CircularString<T>),
}

impl<T: CoordNum> CompoundCurveSegment<T> {
    pub fn start(&self) -> Option<Coord<T>> {
        self.control_points().first().copied()
    }

    pub fn end(&self) -> Option<Coord<T>> {
        self.control_points().last().copied()
    }

    pub fn control_points(&self) -> &[Coord<T>] {
        match self {
            Self::LineString(ls) => &ls.0,
            Self::CircularString(cs) => cs.control_points(),
        }
    }

    fn control_points_mut(&mut self) -> &mut [Coord<T>] {
        match self {
            Self::LineString(ls) => &mut ls.inner.0,
            Self::CircularString(cs) => &mut cs.0,
        }
    }

    fn map_unchecked<NT: CoordNum>(
        &self,
        f: impl Fn(Coord<T>) -> Coord<NT>,
    ) -> CompoundCurveSegment<NT> {
        match self {
            Self::LineString(ls) => CompoundCurveSegment::LineString(Finite {
                inner: ls.0.iter().map(|c| f(*c)).collect(),
            }),
            Self::CircularString(cs) => CompoundCurveSegment::CircularString(cs.map_unchecked(f)),
        }
    }

    fn is_degenerate(&self) -> bool {
        match self {
            Self::LineString(ls) => ls.0.len() < 2,
            Self::CircularString(cs) => cs.is_empty(),
        }
    }
}

impl<T: CoordNum> From<Finite<LineString<T>>> for CompoundCurveSegment<T> {
    fn from(x: Finite<LineString<T>>) -> Self {
        Self::LineString(x)
    }
}

/// Fails if a coordinate is not finite.
impl<T: CoordNum> TryFrom<LineString<T>> for CompoundCurveSegment<T> {
    type Error = CurveError;
    fn try_from(x: LineString<T>) -> Result<Self, CurveError> {
        Finite::try_new(x).map(Self::LineString)
    }
}

impl<T: CoordNum> From<CircularString<T>> for CompoundCurveSegment<T> {
    fn from(x: CircularString<T>) -> Self {
        Self::CircularString(x)
    }
}

/// A contiguous sequence of [`LineString`] and [`CircularString`] segments.
///
/// As in WKB, each junction point is stored twice: as the end of one segment and the start of
/// the next. [`CompoundCurve::try_new`] requires the two to be *exactly* equal, as in GEOS.
/// Snapping gaps in input data is the caller's responsibility.
///
/// Consecutive segments of the same kind are not merged, so the segmentation read from a
/// file round-trips.
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(Serialize, Deserialize),
    serde(
        try_from = "Vec<CompoundCurveSegment<T>>",
        into = "Vec<CompoundCurveSegment<T>>",
        bound(
            serialize = "T: serde::Serialize",
            deserialize = "T: serde::Deserialize<'de>"
        )
    )
)]
pub struct CompoundCurve<T: CoordNum = f64>(Vec<CompoundCurveSegment<T>>);

impl<T: CoordNum> CompoundCurve<T> {
    /// Build a `CompoundCurve`. Fails if a segment is degenerate, or does not start exactly
    /// where the previous one ends. As in GEOS, every segment is checked for degeneracy
    /// before any junction is checked.
    pub fn try_new(segments: Vec<CompoundCurveSegment<T>>) -> Result<Self, CurveError> {
        if let Some(i) = segments
            .iter()
            .position(CompoundCurveSegment::is_degenerate)
        {
            return Err(CurveError::DegenerateSegment(i));
        }
        // 0.0 and -0.0 are equal.
        if let Some(i) = segments.windows(2).position(|w| w[0].end() != w[1].start()) {
            return Err(CurveError::Discontinuous(i + 1));
        }
        Ok(Self(segments))
    }

    pub fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The segments. There is no `segments_mut`: a change to a segment could break
    /// contiguity.
    pub fn segments(&self) -> &[CompoundCurveSegment<T>] {
        &self.0
    }

    pub fn into_inner(self) -> Vec<CompoundCurveSegment<T>> {
        self.0
    }

    pub fn start(&self) -> Option<Coord<T>> {
        self.0.first().and_then(|s| s.start())
    }

    pub fn end(&self) -> Option<Coord<T>> {
        self.0.last().and_then(|s| s.end())
    }

    /// `true` if non-empty and its start equals its end (exactly).
    pub fn is_closed(&self) -> bool {
        !self.is_empty() && self.start() == self.end()
    }

    /// `true` if any segment is a [`CircularString`] (GEOS: `hasCurvedComponents`).
    pub fn has_curved_components(&self) -> bool {
        self.0
            .iter()
            .any(|s| matches!(s, CompoundCurveSegment::CircularString(_)))
    }

    /// Apply `f` to every control point. See [`CircularString::map_control_points`] for the
    /// transforms that give a correct result, and for the error.
    ///
    /// `f` is applied to both stored copies of each junction. `f` can map two equal copies,
    /// such as `0.0` and `-0.0`, to unequal values; the start of the later segment is then
    /// set to the end of the earlier one, so contiguity is kept.
    pub fn map_control_points<NT: CoordNum>(
        &self,
        f: impl Fn(Coord<T>) -> Coord<NT>,
    ) -> Result<CompoundCurve<NT>, CurveError> {
        let mapped = self.map_unchecked(f);
        let finite = mapped.all_finite();
        check_finite(mapped, finite)
    }

    fn map_unchecked<NT: CoordNum>(&self, f: impl Fn(Coord<T>) -> Coord<NT>) -> CompoundCurve<NT> {
        let mut out: Vec<CompoundCurveSegment<NT>> = Vec::with_capacity(self.0.len());
        for seg in &self.0 {
            let mut mapped = seg.map_unchecked(&f);
            if let Some(prev_end) = out.last().and_then(CompoundCurveSegment::end) {
                let start = &mut mapped.control_points_mut()[0];
                if *start != prev_end {
                    *start = prev_end;
                }
            }
            out.push(mapped);
        }
        CompoundCurve(out)
    }

    fn all_finite(&self) -> bool {
        self.0.iter().all(|s| all_finite(s.control_points()))
    }
}

impl<T: CoordNum> TryFrom<Vec<CompoundCurveSegment<T>>> for CompoundCurve<T> {
    type Error = CurveError;
    fn try_from(v: Vec<CompoundCurveSegment<T>>) -> Result<Self, CurveError> {
        Self::try_new(v)
    }
}

impl<T: CoordNum> From<CompoundCurve<T>> for Vec<CompoundCurveSegment<T>> {
    fn from(c: CompoundCurve<T>) -> Self {
        c.0
    }
}

/// Any one-dimensional curve: the element type of [`MultiCurve`] and of [`CurvePolygon`]
/// rings.
///
/// A curve made only of straight segments can be `Curve::LineString` or a [`CompoundCurve`]
/// of `LineString` segments. These compare unequal.
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub enum Curve<T: CoordNum = f64> {
    LineString(Finite<LineString<T>>),
    CircularString(CircularString<T>),
    CompoundCurve(CompoundCurve<T>),
}

impl<T: CoordNum> Curve<T> {
    pub fn start(&self) -> Option<Coord<T>> {
        match self {
            Self::LineString(x) => x.0.first().copied(),
            Self::CircularString(x) => x.start(),
            Self::CompoundCurve(x) => x.start(),
        }
    }

    pub fn end(&self) -> Option<Coord<T>> {
        match self {
            Self::LineString(x) => x.0.last().copied(),
            Self::CircularString(x) => x.end(),
            Self::CompoundCurve(x) => x.end(),
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::LineString(x) => x.0.is_empty(),
            Self::CircularString(x) => x.is_empty(),
            Self::CompoundCurve(x) => x.is_empty(),
        }
    }

    /// `true` if non-empty and its start equals its end (exactly). Unlike
    /// [`LineString::is_closed`], an empty `Curve::LineString` is not closed.
    pub fn is_closed(&self) -> bool {
        !self.is_empty() && self.start() == self.end()
    }

    /// `true` if this curve contains a circular arc (GEOS: `hasCurvedComponents`). As in
    /// GEOS, a `CircularString` counts even when empty.
    pub fn has_curved_components(&self) -> bool {
        match self {
            Self::LineString(_) => false,
            Self::CircularString(_) => true,
            Self::CompoundCurve(x) => x.has_curved_components(),
        }
    }

    /// See [`CircularString::map_control_points`] and [`CompoundCurve::map_control_points`].
    pub fn map_control_points<NT: CoordNum>(
        &self,
        f: impl Fn(Coord<T>) -> Coord<NT>,
    ) -> Result<Curve<NT>, CurveError> {
        let mapped = self.map_unchecked(f);
        let finite = mapped.all_finite();
        check_finite(mapped, finite)
    }

    fn map_unchecked<NT: CoordNum>(&self, f: impl Fn(Coord<T>) -> Coord<NT>) -> Curve<NT> {
        match self {
            Self::LineString(x) => Curve::LineString(Finite {
                inner: x.0.iter().map(|c| f(*c)).collect(),
            }),
            Self::CircularString(x) => Curve::CircularString(x.map_unchecked(f)),
            Self::CompoundCurve(x) => Curve::CompoundCurve(x.map_unchecked(f)),
        }
    }

    fn all_finite(&self) -> bool {
        match self {
            Self::LineString(x) => all_finite(&x.0),
            Self::CircularString(x) => x.all_finite(),
            Self::CompoundCurve(x) => x.all_finite(),
        }
    }

    /// Set the last control point to the first if the two are not equal.
    fn close_unchecked(&mut self) {
        let Some(start) = self.start() else {
            return;
        };
        let last = match self {
            Self::LineString(x) => x.inner.0.last_mut(),
            Self::CircularString(x) => x.0.last_mut(),
            Self::CompoundCurve(x) => {
                x.0.last_mut()
                    .and_then(|s| s.control_points_mut().last_mut())
            }
        };
        if let Some(last) = last.filter(|last| **last != start) {
            *last = start;
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Self::LineString(_) => core::any::type_name::<Finite<LineString<T>>>(),
            Self::CircularString(_) => core::any::type_name::<CircularString<T>>(),
            Self::CompoundCurve(_) => core::any::type_name::<CompoundCurve<T>>(),
        }
    }
}

macro_rules! curve_variant {
    ($enum:ident, $variant:ident, $ty:ty) => {
        impl<T: CoordNum> From<$ty> for $enum<T> {
            fn from(x: $ty) -> Self {
                Self::$variant(x)
            }
        }

        /// Unwraps the variant. Does not linearise.
        impl<T: CoordNum> TryFrom<$enum<T>> for $ty {
            type Error = Error;
            fn try_from(x: $enum<T>) -> Result<Self, Error> {
                match x {
                    $enum::$variant(inner) => Ok(inner),
                    other => Err(Error::MismatchedGeometry {
                        expected: core::any::type_name::<$ty>(),
                        found: other.type_name(),
                    }),
                }
            }
        }
    };
}

curve_variant!(Curve, LineString, Finite<LineString<T>>);
curve_variant!(Curve, CircularString, CircularString<T>);
curve_variant!(Curve, CompoundCurve, CompoundCurve<T>);

/// Fails if a coordinate is not finite.
impl<T: CoordNum> TryFrom<LineString<T>> for Curve<T> {
    type Error = CurveError;
    fn try_from(x: LineString<T>) -> Result<Self, CurveError> {
        Finite::try_new(x).map(Self::LineString)
    }
}

/// A polygon whose rings are [`Curve`]s.
///
/// The rules follow GEOS (`Surface::validateConstruction`, and `LineString` construction for
/// one-point rings):
///
/// - a ring is not a `LineString` with one point;
/// - an empty exterior is allowed only with no non-empty interiors (the empty polygon);
/// - otherwise every ring must be closed, so an empty interior ring is rejected.
///
/// Unlike [`Polygon::new`], [`CurvePolygon::try_new`] does not close rings: closing a
/// `CircularString` needs an invented intermediate point, and closing a `CompoundCurve` adds
/// a segment that the data does not contain.
///
/// Ring orientation is not normalised, and cannot be found from the control points alone: a
/// full-circle ring has zero control-polygon area (see [`CircularArc`] for the full-circle
/// convention).
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize))]
pub struct CurvePolygon<T: CoordNum = f64> {
    exterior: Curve<T>,
    interiors: Vec<Curve<T>>,
}

#[cfg(feature = "serde")]
impl<'de, T: CoordNum + serde::Deserialize<'de>> serde::Deserialize<'de> for CurvePolygon<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(bound(deserialize = "T: serde::Deserialize<'de>"))]
        struct Raw<T: CoordNum> {
            exterior: Curve<T>,
            interiors: Vec<Curve<T>>,
        }
        let raw = Raw::deserialize(d)?;
        CurvePolygon::try_new(raw.exterior, raw.interiors).map_err(serde::de::Error::custom)
    }
}

impl<T: CoordNum> CurvePolygon<T> {
    /// Build a `CurvePolygon`, checking the ring rules above (exact comparison), in the
    /// order that GEOS checks them.
    pub fn try_new(exterior: Curve<T>, interiors: Vec<Curve<T>>) -> Result<Self, CurveError> {
        let one_point = |r: &Curve<T>| matches!(r, Curve::LineString(ls) if ls.0.len() == 1);
        if let Some(i) = core::iter::once(&exterior)
            .chain(&interiors)
            .position(one_point)
        {
            return Err(CurveError::DegenerateRing(i));
        }
        let shell_empty = exterior.is_empty();
        if !shell_empty && !exterior.is_closed() {
            return Err(CurveError::UnclosedRing(0));
        }
        for (i, hole) in interiors.iter().enumerate() {
            if shell_empty && !hole.is_empty() {
                return Err(CurveError::EmptyExteriorWithInteriors);
            }
            if !hole.is_closed() {
                return Err(CurveError::UnclosedRing(i + 1));
            }
        }
        Ok(Self {
            exterior,
            interiors,
        })
    }

    pub fn empty() -> Self {
        Self {
            exterior: Curve::LineString(Finite {
                inner: LineString::empty(),
            }),
            interiors: Vec::new(),
        }
    }

    /// `true` if the exterior is empty, which implies that there are no interiors.
    pub fn is_empty(&self) -> bool {
        self.exterior.is_empty()
    }

    /// `true` if a ring is a `CircularString`, or a `CompoundCurve` with a `CircularString`
    /// segment (GEOS: `hasCurvedComponents`). An empty `CircularString` counts.
    pub fn has_curved_components(&self) -> bool {
        core::iter::once(&self.exterior)
            .chain(&self.interiors)
            .any(Curve::has_curved_components)
    }

    pub fn exterior(&self) -> &Curve<T> {
        &self.exterior
    }

    pub fn interiors(&self) -> &[Curve<T>] {
        &self.interiors
    }

    pub fn into_inner(self) -> (Curve<T>, Vec<Curve<T>>) {
        (self.exterior, self.interiors)
    }

    /// See [`CircularString::map_control_points`] and [`CompoundCurve::map_control_points`].
    ///
    /// `f` is applied to both stored copies of each ring's start. If it maps them to unequal
    /// values, the end of the ring is set to its start, so rings stay closed.
    pub fn map_control_points<NT: CoordNum>(
        &self,
        f: impl Fn(Coord<T>) -> Coord<NT>,
    ) -> Result<CurvePolygon<NT>, CurveError> {
        let ring = |r: &Curve<T>| {
            let mut mapped = r.map_unchecked(&f);
            mapped.close_unchecked();
            mapped
        };
        let mapped = CurvePolygon {
            exterior: ring(&self.exterior),
            interiors: self.interiors.iter().map(ring).collect(),
        };
        let finite = core::iter::once(&mapped.exterior)
            .chain(&mapped.interiors)
            .all(Curve::all_finite);
        check_finite(mapped, finite)
    }
}

/// Fails if a coordinate is not finite, or for the `Polygon`s that `CurvePolygon` rejects: one
/// with a one-point ring, one with an empty interior ring, and one with an empty exterior and
/// a non-empty interior. A `Polygon` built with [`Polygon::new`] has closed rings; a
/// deserialised `Polygon` need not, and then fails.
impl<T: CoordNum> TryFrom<Polygon<T>> for CurvePolygon<T> {
    type Error = CurveError;
    fn try_from(p: Polygon<T>) -> Result<Self, CurveError> {
        let (exterior, interiors) = p.into_inner();
        Self::try_new(
            Curve::try_from(exterior)?,
            interiors
                .into_iter()
                .map(Curve::try_from)
                .collect::<Result<_, _>>()?,
        )
    }
}

/// A [`Polygon`] or a [`CurvePolygon`]: the element type of [`MultiSurface`].
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub enum Surface<T: CoordNum = f64> {
    Polygon(Finite<Polygon<T>>),
    CurvePolygon(CurvePolygon<T>),
}

impl<T: CoordNum> Surface<T> {
    /// `true` if this is a `CurvePolygon` with curved components (GEOS:
    /// `hasCurvedComponents`). An empty `CircularString` ring counts.
    pub fn has_curved_components(&self) -> bool {
        match self {
            Self::Polygon(_) => false,
            Self::CurvePolygon(x) => x.has_curved_components(),
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Self::Polygon(_) => core::any::type_name::<Finite<Polygon<T>>>(),
            Self::CurvePolygon(_) => core::any::type_name::<CurvePolygon<T>>(),
        }
    }
}

curve_variant!(Surface, Polygon, Finite<Polygon<T>>);
curve_variant!(Surface, CurvePolygon, CurvePolygon<T>);

/// Fails if a coordinate is not finite.
impl<T: CoordNum> TryFrom<Polygon<T>> for Surface<T> {
    type Error = CurveError;
    fn try_from(x: Polygon<T>) -> Result<Self, CurveError> {
        Finite::try_new(x).map(Self::Polygon)
    }
}

/// A collection of [`Curve`]s.
///
/// A `MultiCurve` of `LineString`s has the same point set as a [`MultiLineString`], but is a
/// different WKB and WKT type.
///
/// It has no invariant of its own. The field is private so that one, or a cache, can be added
/// without a breaking change.
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct MultiCurve<T: CoordNum = f64>(Vec<Curve<T>>);

/// A collection of [`Surface`]s.
///
/// It has no invariant of its own. The field is private so that one, or a cache, can be added
/// without a breaking change.
#[derive(Eq, PartialEq, Clone, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct MultiSurface<T: CoordNum = f64>(Vec<Surface<T>>);

impl<T: CoordNum> MultiCurve<T> {
    pub fn new(curves: Vec<Curve<T>>) -> Self {
        Self(curves)
    }

    pub fn curves(&self) -> &[Curve<T>] {
        &self.0
    }

    pub fn push(&mut self, curve: Curve<T>) {
        self.0.push(curve);
    }

    pub fn into_inner(self) -> Vec<Curve<T>> {
        self.0
    }

    /// `true` if a member has curved components (GEOS: `hasCurvedComponents`). An empty
    /// `CircularString` counts.
    pub fn has_curved_components(&self) -> bool {
        self.0.iter().any(Curve::has_curved_components)
    }
}

impl<T: CoordNum> From<Vec<Curve<T>>> for MultiCurve<T> {
    fn from(curves: Vec<Curve<T>>) -> Self {
        Self(curves)
    }
}

impl<T: CoordNum> MultiSurface<T> {
    pub fn new(surfaces: Vec<Surface<T>>) -> Self {
        Self(surfaces)
    }

    pub fn surfaces(&self) -> &[Surface<T>] {
        &self.0
    }

    pub fn push(&mut self, surface: Surface<T>) {
        self.0.push(surface);
    }

    pub fn into_inner(self) -> Vec<Surface<T>> {
        self.0
    }

    /// `true` if a member has curved components (GEOS: `hasCurvedComponents`). An empty
    /// `CircularString` ring counts.
    pub fn has_curved_components(&self) -> bool {
        self.0.iter().any(Surface::has_curved_components)
    }
}

impl<T: CoordNum> From<Vec<Surface<T>>> for MultiSurface<T> {
    fn from(surfaces: Vec<Surface<T>>) -> Self {
        Self(surfaces)
    }
}

/// Fails if a coordinate is not finite.
impl<T: CoordNum> TryFrom<MultiLineString<T>> for MultiCurve<T> {
    type Error = CurveError;
    fn try_from(m: MultiLineString<T>) -> Result<Self, CurveError> {
        m.0.into_iter()
            .map(Curve::try_from)
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

/// Fails if a coordinate is not finite.
impl<T: CoordNum> TryFrom<MultiPolygon<T>> for MultiSurface<T> {
    type Error = CurveError;
    fn try_from(m: MultiPolygon<T>) -> Result<Self, CurveError> {
        m.0.into_iter()
            .map(Surface::try_from)
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

fn write_seq<T: CoordNum>(f: &mut Formatter<'_>, coords: &[Coord<T>]) -> core::fmt::Result {
    let Some((first, rest)) = coords.split_first() else {
        return write!(f, "EMPTY");
    };
    write!(f, "({:?} {:?}", first.x, first.y)?;
    for c in rest {
        write!(f, ",{:?} {:?}", c.x, c.y)?;
    }
    write!(f, ")")
}

fn write_list<I: IntoIterator>(
    f: &mut Formatter<'_>,
    items: I,
    mut each: impl FnMut(&mut Formatter<'_>, I::Item) -> core::fmt::Result,
) -> core::fmt::Result {
    let mut items = items.into_iter().peekable();
    if items.peek().is_none() {
        return write!(f, " EMPTY");
    }
    write!(f, "(")?;
    let mut first = true;
    for item in items {
        if !first {
            write!(f, ",")?;
        }
        first = false;
        each(f, item)?;
    }
    write!(f, ")")
}

/// WKT writes `LineString` members of a collection without a tag.
fn write_curve_member<T: CoordNum>(f: &mut Formatter<'_>, c: &Curve<T>) -> core::fmt::Result {
    match c {
        Curve::LineString(ls) => write_seq(f, &ls.0),
        other => write!(f, "{other:?}"),
    }
}

impl<T: CoordNum> Debug for CircularArc<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "ARC")?;
        write_seq(f, &self.control_points())
    }
}

impl<T: CoordNum> Debug for CircularString<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "CIRCULARSTRING")?;
        if self.is_empty() {
            write!(f, " ")?;
        }
        write_seq(f, &self.0)
    }
}

impl<T: CoordNum> Debug for CompoundCurveSegment<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::LineString(ls) => write_seq(f, &ls.0),
            Self::CircularString(cs) => write!(f, "{cs:?}"),
        }
    }
}

impl<T: CoordNum> Debug for CompoundCurve<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "COMPOUNDCURVE")?;
        write_list(f, &self.0, |f, s| write!(f, "{s:?}"))
    }
}

impl<T: CoordNum> Debug for Curve<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::LineString(x) => write!(f, "{x:?}"),
            Self::CircularString(x) => write!(f, "{x:?}"),
            Self::CompoundCurve(x) => write!(f, "{x:?}"),
        }
    }
}

impl<T: CoordNum> Debug for CurvePolygon<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "CURVEPOLYGON")?;
        if self.is_empty() {
            return write!(f, " EMPTY");
        }
        write_list(
            f,
            core::iter::once(&self.exterior).chain(&self.interiors),
            write_curve_member,
        )
    }
}

impl<T: CoordNum> Debug for Surface<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Polygon(x) => write!(f, "{x:?}"),
            Self::CurvePolygon(x) => write!(f, "{x:?}"),
        }
    }
}

impl<T: CoordNum> Debug for MultiCurve<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "MULTICURVE")?;
        write_list(f, &self.0, write_curve_member)
    }
}

impl<T: CoordNum> Debug for MultiSurface<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "MULTISURFACE")?;
        write_list(f, &self.0, |f, s| match s {
            // WKT writes `Polygon` members of a MULTISURFACE without a tag.
            Surface::Polygon(p) => {
                let s = alloc::format!("{p:?}");
                write!(f, "{}", s.trim_start_matches("POLYGON").trim_start())
            }
            other => write!(f, "{other:?}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{coord, wkt};
    use alloc::format;
    use alloc::vec;

    fn c(x: f64, y: f64) -> Coord {
        coord! { x: x, y: y }
    }

    fn seg(ls: LineString) -> CompoundCurveSegment {
        CompoundCurveSegment::try_from(ls).unwrap()
    }

    /// Upper unit semicircle from (1, 0) via (0.6, 0.8) to (-1, 0).
    fn semicircle() -> CircularString {
        CircularString::try_new(vec![c(1., 0.), c(0.6, 0.8), c(-1., 0.)]).unwrap()
    }

    fn unit_circle() -> Curve {
        CircularString::try_from(CircularArc::new(c(1., 0.), c(-1., 0.), c(1., 0.)))
            .unwrap()
            .into()
    }

    #[test]
    fn circular_string_count_invariant() {
        assert!(CircularString::<f64>::try_new(vec![]).is_ok());
        for n in [1, 2, 4, 6] {
            assert_eq!(
                CircularString::try_new(vec![c(0., 0.); n]),
                Err(CurveError::InvalidControlPointCount(n))
            );
        }
        let cs = CircularString::try_new(vec![c(0., 0.); 5]).unwrap();
        assert_eq!(cs.num_arcs(), 2);
        assert_eq!(cs.arcs().len(), 2);
    }

    #[test]
    fn non_finite_coordinates_are_rejected() {
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                CircularString::try_new(vec![c(0., 0.), c(1., v), c(2., 0.)]),
                Err(CurveError::NonFiniteCoordinate)
            );
            let ls: LineString = vec![c(0., 0.), c(v, 1.)].into();
            assert_eq!(
                Curve::try_from(ls.clone()),
                Err(CurveError::NonFiniteCoordinate)
            );
            assert_eq!(
                CompoundCurveSegment::try_from(ls.clone()),
                Err(CurveError::NonFiniteCoordinate)
            );
            assert_eq!(
                MultiCurve::try_from(MultiLineString(vec![ls.clone()])),
                Err(CurveError::NonFiniteCoordinate)
            );
            let p = Polygon::new(ls, vec![]);
            assert_eq!(
                Surface::try_from(p.clone()),
                Err(CurveError::NonFiniteCoordinate)
            );
            assert_eq!(
                CurvePolygon::try_from(p),
                Err(CurveError::NonFiniteCoordinate)
            );
        }
    }

    #[test]
    fn arcs_share_end_points() {
        let cs =
            CircularString::try_new(vec![c(0., 0.), c(1., 1.), c(2., 0.), c(3., -1.), c(4., 0.)])
                .unwrap();
        let arcs: Vec<_> = cs.arcs().collect();
        assert_eq!(
            arcs,
            vec![
                CircularArc::new(c(0., 0.), c(1., 1.), c(2., 0.)),
                CircularArc::new(c(2., 0.), c(3., -1.), c(4., 0.)),
            ]
        );
    }

    #[test]
    fn full_circle() {
        let a = CircularArc::new(c(1., 0.), c(-1., 0.), c(1., 0.));
        assert!(a.is_full_circle());
        assert!(CircularString::try_from(a).unwrap().is_closed());
    }

    #[test]
    fn control_points_understate_extent() {
        // The arc reaches y = 1 at (0, 1); no control point has y > 0.8.
        let max_y = semicircle()
            .control_points()
            .iter()
            .map(|c| c.y)
            .fold(f64::MIN, f64::max);
        assert_eq!(max_y, 0.8);
    }

    #[test]
    fn non_similarity_map_changes_the_curve() {
        // Stretch y by 2. The true image is half an ellipse with top (0, 2). The arc through
        // the mapped control points has centre (0, 0.6) and radius sqrt(1.36), so its top is
        // at y = 0.6 + sqrt(1.36).
        let stretched = semicircle()
            .map_control_points(|p| c(p.x, 2. * p.y))
            .unwrap();
        assert_eq!(
            stretched.control_points(),
            &[c(1., 0.), c(0.6, 1.6), c(-1., 0.)]
        );
        let centre = c(0., 0.6);
        for p in stretched.control_points() {
            let r2 = (p.x - centre.x).powi(2) + (p.y - centre.y).powi(2);
            assert_relative_eq!(r2, 1.36, epsilon = 1e-12);
        }
        assert_relative_eq!(0.6 + 1.36f64.sqrt(), 1.766_190_378_969_06, epsilon = 1e-12);
    }

    #[test]
    fn compound_curve_contiguity() {
        let ls: LineString = wkt!(LINESTRING(-1. 0.,-1. -1.));
        let ok = CompoundCurve::try_new(vec![semicircle().into(), seg(ls)]).unwrap();
        assert_eq!(ok.start(), Some(c(1., 0.)));
        assert_eq!(ok.end(), Some(c(-1., -1.)));

        let gap: LineString = wkt!(LINESTRING(-0.999999999999 0.,-1. -1.));
        assert_eq!(
            CompoundCurve::try_new(vec![semicircle().into(), seg(gap)]),
            Err(CurveError::Discontinuous(1))
        );

        let short: LineString = wkt!(LINESTRING(-1. 0.));
        assert_eq!(
            CompoundCurve::try_new(vec![semicircle().into(), seg(short)]),
            Err(CurveError::DegenerateSegment(1))
        );
    }

    #[test]
    fn compound_curve_errors_follow_geos_order() {
        // GEOS checks every segment for emptiness before it checks any junction.
        let a: LineString = wkt!(LINESTRING(0. 0.,0. 0.));
        let b: LineString = wkt!(LINESTRING(0. 1.,0. 0.));
        assert_eq!(
            CompoundCurve::try_new(vec![seg(a), seg(b), CircularString::empty().into()]),
            Err(CurveError::DegenerateSegment(2))
        );
    }

    #[test]
    fn compound_map_keeps_junctions_identical() {
        // The junction is +0.0 in one segment and -0.0 in the next. These compare equal, but
        // signum maps them to 1 and -1.
        let a = CircularString::try_new(vec![c(1., 1.), c(0.5, 2.), c(0., 1.)]).unwrap();
        let b: LineString = vec![c(-0., 1.), c(-1., 1.)].into();
        let cc = CompoundCurve::try_new(vec![a.into(), seg(b)]).unwrap();
        let mapped = cc.map_control_points(|p| c(p.x.signum(), p.y)).unwrap();
        assert_eq!(mapped.segments()[0].end(), Some(c(1., 1.)));
        assert_eq!(mapped.segments()[1].start(), Some(c(1., 1.)));
        assert!(CompoundCurve::try_new(mapped.into_inner()).is_ok());

        // Equal copies keep their own values.
        let same = cc.map_control_points(|p| p).unwrap();
        assert!(same.segments()[1].start().unwrap().x.is_sign_negative());
    }

    #[test]
    fn map_rejects_non_finite_results() {
        let ls: LineString = wkt!(LINESTRING(0. 0.,1. 1.));
        let arc = CircularString::try_new(vec![c(1., 1.), c(0., 0.), c(0., 0.)]).unwrap();
        let cc = CompoundCurve::try_new(vec![seg(ls), arc.into()]).unwrap();
        assert_eq!(
            cc.map_control_points(|p| c(f64::NAN, p.y)),
            Err(CurveError::NonFiniteCoordinate)
        );

        // A similarity of finite input: scale by 2 and rotate by 45 degrees overflows.
        let big =
            CircularString::try_new(vec![c(1e308, 1e308), c(-1e308, -1e308), c(1e308, 1e308)])
                .unwrap();
        let p = CurvePolygon::try_new(big.into(), vec![]).unwrap();
        let (s, k) = (core::f64::consts::FRAC_1_SQRT_2, 2.);
        assert_eq!(
            p.map_control_points(|q| c(k * s * (q.x - q.y), k * s * (q.x + q.y))),
            Err(CurveError::NonFiniteCoordinate)
        );
    }

    #[test]
    fn curve_polygon_map_keeps_rings_closed() {
        let ring: LineString = vec![c(0., 1.), c(1., 1.), c(1., 2.), c(-0., 1.)].into();
        let p = CurvePolygon::try_new(Curve::try_from(ring).unwrap(), vec![]).unwrap();
        let mapped = p.map_control_points(|q| c(q.x.signum(), q.y)).unwrap();
        assert!(mapped.exterior().is_closed());
        assert_eq!(mapped.exterior().end(), Some(c(1., 1.)));
    }

    #[test]
    fn curve_polygon_requires_closed_rings() {
        assert!(CurvePolygon::try_new(unit_circle(), vec![]).is_ok());
        let open: Curve = semicircle().into();
        assert_eq!(
            CurvePolygon::try_new(unit_circle(), vec![open]),
            Err(CurveError::UnclosedRing(1))
        );
    }

    #[test]
    fn one_point_rings_follow_geos() {
        let p: Polygon = wkt!(POLYGON((1. 1.)));
        assert_eq!(
            CurvePolygon::try_from(p),
            Err(CurveError::DegenerateRing(0))
        );
        // GEOS accepts closed LineString rings of two and three points in a CURVEPOLYGON.
        let two: LineString = wkt!(LINESTRING(1. 1.,1. 1.));
        assert!(CurvePolygon::try_new(Curve::try_from(two).unwrap(), vec![]).is_ok());
    }

    #[test]
    fn empty_rings_follow_geos() {
        let empty: Curve = CircularString::empty().into();
        let empty_line = Curve::try_from(LineString::<f64>::empty()).unwrap();
        assert!(!empty.is_closed());
        assert!(!empty_line.is_closed());
        assert!(!CompoundCurve::<f64>::empty().is_closed());

        assert!(CurvePolygon::try_new(empty.clone(), vec![])
            .unwrap()
            .is_empty());
        assert_eq!(
            CurvePolygon::try_new(empty.clone(), vec![unit_circle()]),
            Err(CurveError::EmptyExteriorWithInteriors)
        );
        // An empty hole is not closed, also when the exterior is empty.
        assert_eq!(
            CurvePolygon::try_new(empty_line, vec![empty.clone()]),
            Err(CurveError::UnclosedRing(1))
        );
        assert_eq!(
            CurvePolygon::try_new(unit_circle(), vec![empty]),
            Err(CurveError::UnclosedRing(1))
        );
    }

    #[test]
    fn polygon_conversion() {
        let p: Polygon = wkt!(POLYGON((0. 0.,1. 0.,0. 1.,0. 0.)));
        let cp = CurvePolygon::try_from(p.clone()).unwrap();
        assert!(!cp.has_curved_components());
        let (ext, interiors) = cp.into_inner();
        assert_eq!(
            Finite::<LineString>::try_from(ext).unwrap().into_inner(),
            p.exterior().clone()
        );
        assert!(interiors.is_empty());

        let with_empty_hole = Polygon::new(p.exterior().clone(), vec![LineString::empty()]);
        assert_eq!(
            CurvePolygon::try_from(with_empty_hole),
            Err(CurveError::UnclosedRing(1))
        );
    }

    #[test]
    fn curved_types_vs_curved_components() {
        let ls: LineString = wkt!(LINESTRING(0. 0.,1. 0.));
        let linear_compound = CompoundCurve::try_new(vec![seg(ls)]).unwrap();
        assert!(!linear_compound.has_curved_components());
        assert!(!MultiCurve::new(vec![linear_compound.into()]).has_curved_components());
        assert!(MultiCurve::new(vec![semicircle().into()]).has_curved_components());
        assert!(Curve::<f64>::CircularString(CircularString::empty()).has_curved_components());

        let p: Polygon = wkt!(POLYGON((0. 0.,1. 0.,0. 1.,0. 0.)));
        let cp = CurvePolygon::try_new(unit_circle(), vec![]).unwrap();
        assert!(!MultiSurface::new(vec![Surface::try_from(p).unwrap()]).has_curved_components());
        assert!(MultiSurface::new(vec![cp.into()]).has_curved_components());
    }

    #[test]
    fn multi_types_build_and_unwrap() {
        let curves: Vec<Curve> = vec![semicircle().into()];
        let mut mc = MultiCurve::from(curves.clone());
        assert_eq!(mc, MultiCurve::new(curves.clone()));
        assert_eq!(mc.curves(), curves.as_slice());
        mc.push(unit_circle());
        assert_eq!(mc.into_inner(), vec![curves[0].clone(), unit_circle()]);

        let cp: Surface = CurvePolygon::try_new(unit_circle(), vec![]).unwrap().into();
        let mut ms = MultiSurface::from(vec![cp.clone()]);
        assert_eq!(ms, MultiSurface::new(vec![cp.clone()]));
        assert_eq!(ms.surfaces(), core::slice::from_ref(&cp));
        ms.push(cp.clone());
        assert_eq!(ms.into_inner(), vec![cp.clone(), cp]);
    }

    #[test]
    fn try_from_does_not_linearise() {
        let curve: Curve = semicircle().into();
        assert!(Finite::<LineString>::try_from(curve).is_err());
    }

    #[test]
    fn debug_is_wkt_like() {
        let ls: LineString = wkt!(LINESTRING(-1. 0.,-1. -1.));
        let cc = CompoundCurve::try_new(vec![semicircle().into(), seg(ls)]).unwrap();
        assert_eq!(
            format!("{cc:?}"),
            "COMPOUNDCURVE(CIRCULARSTRING(1.0 0.0,0.6 0.8,-1.0 0.0),(-1.0 0.0,-1.0 -1.0))"
        );
        assert_eq!(
            format!("{:?}", CircularString::<f64>::empty()),
            "CIRCULARSTRING EMPTY"
        );
        assert_eq!(
            format!("{:?}", CurvePolygon::<f64>::empty()),
            "CURVEPOLYGON EMPTY"
        );
        assert_eq!(
            format!("{:?}", MultiCurve::<f64>::new(vec![])),
            "MULTICURVE EMPTY"
        );

        let p: Polygon = wkt!(POLYGON((0. 0.,1. 0.,0. 1.,0. 0.)));
        let ms = MultiSurface::new(vec![Surface::try_from(p).unwrap()]);
        assert_eq!(
            format!("{ms:?}"),
            "MULTISURFACE(((0.0 0.0,1.0 0.0,0.0 1.0,0.0 0.0)))"
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_enforces_invariants() {
        let cs = semicircle();
        let json = serde_json::to_string(&cs).unwrap();
        assert_eq!(serde_json::from_str::<CircularString>(&json).unwrap(), cs);
        let even = r#"[{"x":0.0,"y":0.0},{"x":1.0,"y":1.0}]"#;
        assert!(serde_json::from_str::<CircularString>(even).is_err());

        let open = CurvePolygon {
            exterior: semicircle().into(),
            interiors: vec![],
        };
        let json = serde_json::to_string(&open).unwrap();
        assert!(serde_json::from_str::<CurvePolygon>(&json).is_err());
    }
}
