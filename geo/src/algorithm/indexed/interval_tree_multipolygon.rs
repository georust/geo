use std::{cmp::Ordering, ops::ControlFlow};

use geo_types::{Coord, Line, LineString, MultiPolygon};
use sif_itree::ITree;

use crate::algorithm::kernels::Kernel;
use crate::coordinate_position::CoordPos;
use crate::intersects::value_in_between;
use crate::winding_order::{Winding, WindingOrder};
use crate::{GeoNum, LinesIter, Orientation};

/// A Y-coordinate wrapper that implements `Ord` for use in the interval tree.
/// Unlike a full point comparison, this only compares Y values, avoiding
/// unnecessary X comparisons since we know X is always zero in our usage.
#[derive(PartialEq, Clone, Copy)]
struct YValue<T: GeoNum>(T);

impl<T: GeoNum> std::fmt::Debug for YValue<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Y").field(&self.0).finish()
    }
}

impl<T: GeoNum> PartialOrd for YValue<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Direct Y-value comparison, no X coordinate overhead
impl<T: GeoNum> Ord for YValue<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl<T: GeoNum> Eq for YValue<T> {}

impl<T: GeoNum> From<T> for YValue<T> {
    fn from(y: T) -> Self {
        YValue(y)
    }
}

struct YIntervalSegment<T: GeoNum> {
    segment: (Coord<T>, Coord<T>),
    /// Pre-computed maximum x-coordinate of the segment endpoints.
    /// Used for early rejection of segments that don't extend far enough right.
    /// This avoids computing max(seg.0.x, seg.1.x) for every point query.
    x_max: T,
}

/// A [`MultiPolygon`] backed by an [interval tree] for fast point-in-polygon containment queries.
///
/// Use this when you need to test many points against the same fixed (Multi)Polygon — for example,
/// classifying a large point cloud against administrative boundaries, or repeatedly probing a
/// single complex polygon. The index is built once from a [`MultiPolygon`] and amortises its
/// construction cost across subsequent queries; for one-off checks, the plain
/// [`Contains`](crate::Contains) implementation on `MultiPolygon` is preferable.
///
/// Internally, every line segment from each ring (exterior and interior) is stored in an interval
/// tree keyed by its y-extent, together with its precomputed maximum x. A point query then visits
/// only those segments whose y-interval covers the query point's y, applies an x-based early
/// rejection, and runs a robust winding-number test on the survivors. This avoids the linear scan
/// over every segment that a naive ray cast would perform.
///
/// Queries are exposed via the [`Contains`](crate::Contains) and
/// [`Intersects`](crate::Intersects) traits for both [`Coord`] and [`Point`](crate::Point), and
/// follow the same semantics as their `MultiPolygon` counterparts: `contains` is true only for
/// points strictly in the interior, whereas `intersects` is also true for points on the boundary.
///
/// # Example
///
/// ```
/// use geo::indexed::IntervalTreeMultiPolygon;
/// use geo::{Contains, Intersects, MultiPolygon, Point, wkt};
///
/// // A square with a square hole.
/// let mp: MultiPolygon = wkt!(
///     MULTIPOLYGON(((0.0 0.0, 4.0 0.0, 4.0 4.0, 0.0 4.0, 0.0 0.0),
///                   (1.0 1.0, 1.0 3.0, 3.0 3.0, 3.0 1.0, 1.0 1.0)))
/// );
///
/// // Build the index once, then reuse it across many queries.
/// let indexed = IntervalTreeMultiPolygon::new(&mp);
///
/// assert!(indexed.contains(&Point::new(0.5, 0.5))); // inside the shell
/// assert!(!indexed.contains(&Point::new(2.0, 2.0))); // inside the hole
/// assert!(!indexed.contains(&Point::new(5.0, 5.0))); // outside
///
/// // Unlike `contains`, `intersects` includes the boundary.
/// assert!(indexed.intersects(&Point::new(0.0, 2.0))); // on the shell
/// assert!(indexed.intersects(&Point::new(1.0, 2.0))); // on the hole's edge
/// assert!(!indexed.contains(&Point::new(0.0, 2.0)));
/// ```
///
/// [interval tree]: https://en.wikipedia.org/wiki/Interval_tree
pub struct IntervalTreeMultiPolygon<T: GeoNum> {
    y_interval_tree: ITree<YValue<T>, YIntervalSegment<T>>,
}

impl<T: GeoNum> IntervalTreeMultiPolygon<T> {
    pub fn new(mp: &MultiPolygon<T>) -> Self {
        // `containment` sums the winding of all rings, so a hole must be wound opposite to its shell
        let segments =
            mp.0.iter()
                .flat_map(|polygon| {
                    Self::wound_lines(polygon.exterior(), WindingOrder::CounterClockwise).chain(
                        polygon.interiors().iter().flat_map(|interior| {
                            Self::wound_lines(interior, WindingOrder::Clockwise)
                        }),
                    )
                })
                .map(|line| Self::create_segment(line));

        Self {
            y_interval_tree: ITree::new(segments),
        }
    }

    /// The segments of `ring`, reversed if it isn't already wound in `winding_order`.
    fn wound_lines(
        ring: &LineString<T>,
        winding_order: WindingOrder,
    ) -> impl Iterator<Item = Line<T>> + '_ {
        let reverse = ring
            .winding_order()
            .is_some_and(|current| current != winding_order);
        ring.lines_iter().map(move |line| {
            if reverse {
                Line::new(line.end, line.start)
            } else {
                line
            }
        })
    }

    fn create_segment(line: Line<T>) -> sif_itree::Item<YValue<T>, YIntervalSegment<T>> {
        let p1 = line.start;
        let p2 = line.end;

        let (y_min_val, y_max_val) = if p1.y.total_cmp(&p2.y).is_le() {
            (p1.y, p2.y)
        } else {
            (p2.y, p1.y)
        };
        let y_min = YValue::from(y_min_val);
        let y_max = YValue::from(y_max_val);

        // Pre-compute maximum x for early rejection during queries
        let x_max = if p1.x.total_cmp(&p2.x).is_ge() {
            p1.x
        } else {
            p2.x
        };

        (
            y_min..y_max,
            YIntervalSegment {
                segment: (p1, p2),
                x_max,
            },
        )
    }

    pub(crate) fn containment(&self, coord: Coord<T>) -> CoordPos {
        // Use winding number algorithm with robust predicates
        // Based on coord_pos_relative_to_ring in coordinate_position.rs
        let mut winding_number = 0;

        // Query for segments whose Y-interval contains point.y
        let point_y = YValue::from(coord.y);

        let result = self
            .y_interval_tree
            .query(point_y..=point_y, |(_, segment)| {
                // Early rejection: segment must extend to the right of point
                if segment.x_max < coord.x {
                    return ControlFlow::Continue(());
                }

                let seg = segment.segment;

                // Apply winding number algorithm using robust predicates
                let mut contribution = 0;
                if seg.0.y <= coord.y {
                    if seg.1.y >= coord.y {
                        let o = <T>::Ker::orient2d(seg.0, seg.1, coord);
                        if o == Orientation::CounterClockwise && seg.1.y != coord.y {
                            contribution = 1;
                        } else if o == Orientation::Collinear
                            && value_in_between(coord.x, seg.0.x, seg.1.x)
                        {
                            // Point on boundary!
                            return ControlFlow::Break(CoordPos::OnBoundary);
                        }
                    }
                } else {
                    let o = <T>::Ker::orient2d(seg.0, seg.1, coord);
                    if o == Orientation::Clockwise {
                        contribution = -1;
                    } else if o == Orientation::Collinear
                        && value_in_between(coord.x, seg.0.x, seg.1.x)
                    {
                        // Point on boundary!
                        return ControlFlow::Break(CoordPos::OnBoundary);
                    }
                }

                // Add the contribution directly: the winding order determines the sign
                winding_number += contribution;
                ControlFlow::Continue(())
            });

        match result {
            ControlFlow::Break(pos) => pos,
            ControlFlow::Continue(()) => {
                if winding_number != 0 {
                    CoordPos::Inside
                } else {
                    CoordPos::Outside
                }
            }
        }
    }
}
