//! Determines the location of a point which is known to lie on at least
//! one edge of a set of polygons.
//!
//! Port of JTS `AdjacentEdgeLocator`.
//!
//! This provides the union semantics for determining point location in a
//! GeometryCollection, which may have polygons with adjacent edges which
//! are effectively in the interior of the geometry. It is also possible to
//! have adjacent edges which lie on the boundary of the geometry (for
//! example a polygon contained within another polygon, with adjacent
//! edges).

use std::iter;

use crate::coordinate_position::CoordPos;
use crate::dimensions::{Dimensions, HasDimensions};
use crate::winding_order::{Winding, WindingOrder};
use crate::{Coord, GeoFloat, Intersects, Line};

use super::node_section::NodeSection;
use super::node_sections::NodeSections;
use super::relate_point_locator::Polygonal;
use super::topology_predicate::InputIndex;

pub(crate) struct AdjacentEdgeLocator<F: GeoFloat> {
    /// All non-empty polygon rings.
    rings: Vec<Ring<F>>,
}

/// An oriented copy of a polygon ring: a shell is CW, a hole is CCW.
struct Ring<F: GeoFloat> {
    coords: Vec<Coord<F>>,
    /// The index of the polygon in all polygons.
    polygon_id: i32,
    /// 0 for a shell.
    ring_id: i32,
    polygonal_id: usize,
}

impl<F: GeoFloat> AdjacentEdgeLocator<F> {
    pub fn new(polygonals: &[Polygonal<'_, F>]) -> Self {
        let mut rings = Vec::new();
        let mut polygon_id = 0;
        for (polygonal_id, polygonal) in polygonals.iter().enumerate() {
            for polygon in polygonal.polygons() {
                if polygon.is_empty() {
                    continue;
                }
                polygon_id += 1;
                let shell = polygon.exterior();
                let shell = shell.clone_to_winding_order(WindingOrder::Clockwise);
                let holes = polygon
                    .interiors()
                    .iter()
                    .map(|hole| hole.clone_to_winding_order(WindingOrder::CounterClockwise));
                for (ring_id, ring) in (0..).zip(iter::once(shell).chain(holes)) {
                    let mut coords = ring.0;
                    coords.dedup();
                    if coords.is_empty() {
                        continue;
                    }
                    rings.push(Ring {
                        coords,
                        polygon_id,
                        ring_id,
                        polygonal_id,
                    });
                }
            }
        }
        Self { rings }
    }

    /// Locates a point known to lie on more than one polygon boundary:
    /// the incident ring edges are assembled into a node, and the point is
    /// interior unless some edge still has the exterior on a side.
    pub fn locate(&self, p: Coord<F>) -> CoordPos {
        let mut sections = NodeSections::new(p, true);
        for ring in &self.rings {
            add_sections(p, ring, &mut sections);
        }
        let node = sections.create_node();
        if node.has_exterior_edge(InputIndex::A) {
            CoordPos::OnBoundary
        } else {
            CoordPos::Inside
        }
    }
}

fn add_sections<F: GeoFloat>(p: Coord<F>, ring: &Ring<F>, sections: &mut NodeSections<F>) {
    let coords = &ring.coords;
    for i in 0..coords.len() - 1 {
        let p0 = coords[i];
        let p_next = coords[i + 1];

        if p == p_next {
            // The final point of a segment is assigned to the next
            // segment.
            continue;
        } else if p == p0 {
            let i_prev = if i > 0 { i - 1 } else { coords.len() - 2 };
            sections.add_node_section(create_section(p, ring, coords[i_prev], p_next));
        } else if Line::new(p0, p_next).intersects(&p) {
            sections.add_node_section(create_section(p, ring, p0, p_next));
        }
    }
}

fn create_section<F: GeoFloat>(
    p: Coord<F>,
    ring: &Ring<F>,
    prev: Coord<F>,
    next: Coord<F>,
) -> NodeSection<F> {
    // The JTS leftover debug print for zero-length section segments is not
    // ported.
    NodeSection::new(
        InputIndex::A,
        Dimensions::TwoDimensional,
        ring.polygon_id,
        ring.ring_id,
        Some(ring.polygonal_id),
        false,
        Some(prev),
        p,
        Some(next),
    )
}

#[cfg(test)]
mod tests {
    // Tests ported from JTS AdjacentEdgeLocatorTest.java (master, ab57bff).
    use super::super::relate_point_locator::GeometryElements;
    use super::*;
    use crate::geometry_cow::GeometryCow;
    use crate::{GeometryCollection, LineString, Polygon, wkt};

    fn check_location(geom: crate::GeometryCollection<f64>, x: f64, y: f64, expected: CoordPos) {
        let cow = GeometryCow::from(&geom);
        let elements = GeometryElements::extract(&cow);
        let locator = AdjacentEdgeLocator::new(&elements.polygonals);
        assert_eq!(locator.locate(Coord { x, y }), expected);
    }

    #[test]
    fn test_adjacent_2() {
        check_location(
            wkt!(GEOMETRYCOLLECTION (
                POLYGON ((1. 9., 5. 9., 5. 1., 1. 1., 1. 9.)),
                POLYGON ((9. 9., 9. 1., 5. 1., 5. 9., 9. 9.))
            )),
            5.,
            5.,
            CoordPos::Inside,
        );
    }

    #[test]
    fn empty_interior() {
        let polygon = Polygon::new(
            wkt!(LINESTRING (1. 9., 5. 9., 5. 1., 1. 1., 1. 9.)),
            vec![LineString::empty()],
        );
        let adjacent = wkt!(POLYGON ((9. 9., 9. 1., 5. 1., 5. 9., 9. 9.)));
        let collection = GeometryCollection::from(vec![polygon, adjacent]);
        check_location(collection.clone(), 5., 5., CoordPos::Inside);
        check_location(collection, 5., 9., CoordPos::OnBoundary);
    }

    #[test]
    fn test_non_adjacent() {
        check_location(
            wkt!(GEOMETRYCOLLECTION (
                POLYGON ((1. 9., 4. 9., 5. 1., 1. 1., 1. 9.)),
                POLYGON ((9. 9., 9. 1., 5. 1., 5. 9., 9. 9.))
            )),
            5.,
            5.,
            CoordPos::OnBoundary,
        );
    }

    #[test]
    fn test_adjacent_6_with_filled_holes() {
        check_location(
            wkt!(GEOMETRYCOLLECTION (
                POLYGON ((1. 9., 5. 9., 6. 6., 1. 5., 1. 9.), (2. 6., 4. 8., 6. 6., 2. 6.)),
                POLYGON ((2. 6., 4. 8., 6. 6., 2. 6.)),
                POLYGON ((9. 9., 9. 5., 6. 6., 5. 9., 9. 9.)),
                POLYGON ((9. 1., 5. 1., 6. 6., 9. 5., 9. 1.), (7. 2., 6. 6., 8. 3., 7. 2.)),
                POLYGON ((7. 2., 6. 6., 8. 3., 7. 2.)),
                POLYGON ((1. 1., 1. 5., 6. 6., 5. 1., 1. 1.))
            )),
            6.,
            6.,
            CoordPos::Inside,
        );
    }

    #[test]
    fn test_adjacent_5_with_empty_hole() {
        check_location(
            wkt!(GEOMETRYCOLLECTION (
                POLYGON ((1. 9., 5. 9., 6. 6., 1. 5., 1. 9.), (2. 6., 4. 8., 6. 6., 2. 6.)),
                POLYGON ((2. 6., 4. 8., 6. 6., 2. 6.)),
                POLYGON ((9. 9., 9. 5., 6. 6., 5. 9., 9. 9.)),
                POLYGON ((9. 1., 5. 1., 6. 6., 9. 5., 9. 1.), (7. 2., 6. 6., 8. 3., 7. 2.)),
                POLYGON ((1. 1., 1. 5., 6. 6., 5. 1., 1. 1.))
            )),
            6.,
            6.,
            CoordPos::OnBoundary,
        );
    }

    #[test]
    fn corner_in_an_overlapping_polygon() {
        let edge = wkt!(POLYGON ((3. 5., 1. 5., 6. 0., 4. 5., 3. 5.)));
        let corner = wkt!(POLYGON ((1. 0., 0. 5., 1. 6., 2. 4., 5. 3., 1. 0.)));
        for polygons in [[edge.clone(), corner.clone()], [corner, edge]] {
            let collection = GeometryCollection::from(polygons.to_vec());
            check_location(collection, 2., 4., CoordPos::Inside);
        }
    }

    #[test]
    fn repeated_vertex() {
        check_location(
            wkt!(GEOMETRYCOLLECTION (
                POLYGON ((1. 4., 2. 2., 4. 1., 4. 1., 1. 4.)),
                POLYGON ((0. 3., 0. 3., 4. 1., 3. 1., 2. 1., 0. 3.))
            )),
            4.,
            1.,
            CoordPos::OnBoundary,
        );
    }

    #[test]
    fn test_contained_and_adjacent() {
        let wkt = wkt!(GEOMETRYCOLLECTION (
            POLYGON ((1. 9., 9. 9., 9. 1., 1. 1., 1. 9.)),
            POLYGON ((9. 2., 2. 2., 2. 8., 9. 8., 9. 2.))
        ));
        check_location(wkt.clone(), 9., 5., CoordPos::OnBoundary);
        check_location(wkt, 9., 8., CoordPos::OnBoundary);
    }

    /// Tests a bug caused by incorrect point-on-segment logic.
    #[test]
    fn test_disjoint_collinear() {
        check_location(
            wkt!(GEOMETRYCOLLECTION (
                MULTIPOLYGON (((1. 4., 4. 4., 4. 1., 1. 1., 1. 4.)), ((5. 4., 8. 4., 8. 1., 5. 1., 5. 4.)))
            )),
            2.,
            4.,
            CoordPos::OnBoundary,
        );
    }
}
