//! The topology of one geometry around a point where an edge of A crosses an
//! edge of B, and where no vertex is.
//!
//! JTS adds a node at each crossing. The node point is rounded, and can be equal
//! to a vertex that is not at the crossing. The matrix is then wrong. A crossing
//! without a vertex does not need a node: robust orientation tests of the input
//! edges give its topology.

use crate::GeoFloat;
use crate::coordinate_position::CoordPos;
use crate::kernels::{Kernel, Orientation};
use crate::relate::geomgraph::node_map::NodeKey;
use crate::{Coord, Line};

/// The part of a geometry along one of the two edges that cross.
#[derive(Clone, Copy, Default)]
pub(crate) struct AlongEdge {
    /// Whether an area is on the right and on the left of the edge.
    pub areas: [bool; 2],
    /// Whether a line is on the edge, or `None` if this is not known.
    pub is_line: Option<bool>,
}

impl AlongEdge {
    /// A polygon ring with the area on its right.
    pub const RING: Self = Self {
        areas: [true, false],
        is_line: Some(false),
    };

    pub fn line(is_line: Option<bool>) -> Self {
        Self {
            areas: [false; 2],
            is_line,
        }
    }
}

/// The topology of a geometry around a crossing. A side of an edge is `0` for
/// right and `1` for left.
#[derive(Clone, Copy)]
pub(crate) struct EdgeCrossing {
    /// Whether the geometry has an area in the sector on a side of the edge of A
    /// and a side of the edge of B.
    sectors: [[bool; 2]; 2],
    is_line_a: Option<bool>,
    is_line_b: Option<bool>,
}

impl EdgeCrossing {
    pub fn new(a: AlongEdge, b: AlongEdge) -> Self {
        Self {
            sectors: a.areas.map(|area_a| b.areas.map(|area_b| area_a || area_b)),
            is_line_a: a.is_line,
            is_line_b: b.is_line,
        }
    }

    /// The location of the crossing.
    pub fn point(&self) -> CoordPos {
        // At least one edge of the geometry is at the crossing.
        locate(self.sectors.as_flattened(), Some(true)).unwrap_or(CoordPos::Inside)
    }

    /// The location of the sector on the given sides of the two edges.
    pub fn sector(&self, side_a: usize, side_b: usize) -> CoordPos {
        if self.sectors[side_a][side_b] {
            CoordPos::Inside
        } else {
            CoordPos::Outside
        }
    }

    /// The location of the part of the edge of A on a side of the edge of B.
    pub fn along_a(&self, side_b: usize) -> Option<CoordPos> {
        let [right, left] = self.sectors;
        locate(&[right[side_b], left[side_b]], self.is_line_a)
    }

    /// The location of the part of the edge of B on a side of the edge of A.
    pub fn along_b(&self, side_a: usize) -> Option<CoordPos> {
        locate(&self.sectors[side_a], self.is_line_b)
    }
}

/// Locates a part of a crossing from the sectors that touch it.
fn locate(sectors: &[bool], is_line: Option<bool>) -> Option<CoordPos> {
    if sectors.iter().all(|&is_area| is_area) {
        Some(CoordPos::Inside)
    } else if sectors.contains(&true) {
        Some(CoordPos::OnBoundary)
    } else if is_line? {
        Some(CoordPos::Inside)
    } else {
        Some(CoordPos::Outside)
    }
}

/// Whether `other` is collinear with `edge` and contains the point where
/// `crossing_edge` crosses `edge`. No vertex is at that point.
pub(crate) fn is_coincident<F: GeoFloat>(
    other: Line<F>,
    edge: Line<F>,
    crossing_edge: Line<F>,
) -> bool {
    let side = |line: Line<F>, p: Coord<F>| F::Ker::orient2d(line.start, line.end, p);
    if side(edge, other.start) != Orientation::Collinear
        || side(edge, other.end) != Orientation::Collinear
    {
        return false;
    }
    let start = side(crossing_edge, other.start);
    let end = side(crossing_edge, other.end);
    start != Orientation::Collinear && end != Orientation::Collinear && start != end
}

/// Whether two collinear lines have the same direction.
pub(crate) fn is_same_direction<F: GeoFloat>(a: Line<F>, b: Line<F>) -> bool {
    let is_forward = |line: Line<F>| NodeKey(line.start) < NodeKey(line.end);
    is_forward(a) == is_forward(b)
}
