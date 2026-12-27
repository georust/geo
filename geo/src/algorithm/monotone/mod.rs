//! Subdivides polygons into x-monotone pieces for fast point queries.
//!
//! A polygon is *x-monotone* if every vertical line intersects it in a single
//! point, a single line segment, or the empty set. For example, a vertical line
//! through the two arms of a C-shaped polygon crosses two separate intervals,
//! so the polygon needs to be split into x-monotone pieces.
//!
//! [`monotone_subdivision`] sweeps a vertical line from left to right. At each
//! vertex, it extends the upper and lower boundary chains of the pieces under
//! construction. Where an interval splits or merges, the sweep adds diagonals
//! so that each piece stays x-monotone. The resulting [`MonoPoly`] pieces cover
//! the original polygon and have disjoint interiors, though they may share edges.
//!
//! See [David Mount's lecture notes] for the sweep algorithm. For point queries
//! across all the pieces, use [`MonotonicPolygons`].
//!
//! [David Mount's lecture notes]: https://www.cs.umd.edu/class/spring2020/cmsc754/Lects/lect05-triangulate.pdf

mod mono_poly;
use crate::{Coord, GeoNum, Intersects, MultiPolygon, Polygon};
pub use mono_poly::MonoPoly;

mod segment;
use segment::RcSegment;
pub(crate) use segment::Segment;

mod sweep;
pub(crate) use sweep::SimpleSweep;

mod builder;
pub use builder::monotone_subdivision;

/// A collection of x-monotone pieces produced by [`monotone_subdivision`].
///
/// A point query on one [`MonoPoly`] takes `O(log n)` time for `n` vertices.
/// The collection checks pieces sequentially and stops at the first match.
/// Each piece first rejects a point by its bounding box
/// (`MonoPoly::coordinate_position` checks `self.bounds` before the binary
/// search), so a point outside the collection usually costs one box check per
/// piece. Use this type for many point queries against the same polygon, where
/// the one-off subdivision cost is amortised.
///
/// # Example
///
/// Use [`MonotonicPolygons::from`] with a [`Polygon`] or [`MultiPolygon`], then
/// query the collection with [`Intersects::intersects`].
///
/// ```rust
/// use geo::prelude::*;
/// use geo::{polygon, coord};
///
/// let polygon = polygon![
///     (x: -2., y: 1.),
///     (x: 1., y: 3.),
///     (x: 4., y: 1.),
///     (x: 1., y: -1.),
///     (x: -2., y: 1.),
/// ];
/// let mp = MonotonicPolygons::from(polygon);
/// assert!(mp.intersects(&coord!(x: -2., y: 1.)));
/// ```
#[derive(Clone, Debug)]
pub struct MonotonicPolygons<T: GeoNum>(Vec<MonoPoly<T>>);

impl<T: GeoNum> MonotonicPolygons<T> {
    /// Get a reference to the monotone polygons.
    pub fn subdivisions(&self) -> &Vec<MonoPoly<T>> {
        &self.0
    }

    /// Reduce to inner `Vec` of monotone polygons.
    pub fn into_subdivisions(self) -> Vec<MonoPoly<T>> {
        self.0
    }
}
impl<T: GeoNum> From<Polygon<T>> for MonotonicPolygons<T> {
    fn from(poly: Polygon<T>) -> Self {
        Self(monotone_subdivision([poly]))
    }
}

impl<T: GeoNum> From<MultiPolygon<T>> for MonotonicPolygons<T> {
    fn from(mp: MultiPolygon<T>) -> Self {
        Self(monotone_subdivision(mp.0))
    }
}

impl<T: GeoNum> Intersects<Coord<T>> for MonotonicPolygons<T> {
    fn intersects(&self, other: &Coord<T>) -> bool {
        self.0.iter().any(|mp| mp.intersects(other))
    }
}

#[cfg(test)]
mod tests;
