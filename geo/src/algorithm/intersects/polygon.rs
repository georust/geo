use super::segments::any_segments_intersect;
use super::{Intersects, any_pair_intersects, has_disjoint_bboxes, is_disjoint};
use crate::coordinate_position::CoordPos;
use crate::indexed::IntervalTreeMultiPolygon;
use crate::{BoundingRect, CoordinatePosition};
use crate::{
    Coord, CoordNum, GeoNum, Line, LineString, MultiLineString, MultiPoint, MultiPolygon, Point,
    Polygon, Rect, Triangle,
};
use std::iter::once;
use std::slice::from_ref;

impl<T> Intersects<Coord<T>> for Polygon<T>
where
    T: GeoNum,
{
    fn intersects(&self, p: &Coord<T>) -> bool {
        self.coordinate_position(p) != CoordPos::Outside
    }
}

symmetric_intersects_impl!(Polygon<T>, LineString<T>);
symmetric_intersects_impl!(Polygon<T>, MultiLineString<T>);

impl<T> Intersects<Line<T>> for Polygon<T>
where
    T: GeoNum,
{
    fn intersects(&self, line: &Line<T>) -> bool {
        self.exterior().intersects(line)
            || self.interiors().iter().any(|inner| inner.intersects(line))
            || self.intersects(&line.start)
            || self.intersects(&line.end)
    }
}

symmetric_intersects_impl!(Polygon<T>, Point<T>);
symmetric_intersects_impl!(Polygon<T>, MultiPoint<T>);

impl<T: GeoNum> Intersects<Coord<T>> for IntervalTreeMultiPolygon<T> {
    fn intersects(&self, rhs: &Coord<T>) -> bool {
        self.containment(*rhs) != CoordPos::Outside
    }
}

impl<T: GeoNum> Intersects<Point<T>> for IntervalTreeMultiPolygon<T> {
    fn intersects(&self, rhs: &Point<T>) -> bool {
        self.containment(rhs.0) != CoordPos::Outside
    }
}

impl<T> Intersects<Polygon<T>> for Polygon<T>
where
    T: GeoNum,
{
    fn intersects(&self, polygon: &Polygon<T>) -> bool {
        let (rect, polygon_rect) = (self.bounding_rect(), polygon.bounding_rect());
        !is_disjoint(rect, polygon_rect)
            && polygon_intersects_polygon(self, rect, polygon, polygon_rect)
    }

    fn any_member_intersects(lhs: &[Self], rhs: &[Polygon<T>]) -> Option<bool> {
        // `rhs` first: for a MultiPolygon with one Polygon, `rhs` is the single member
        Some(any_pair_intersects(rhs, lhs, |b, b_rect, a, a_rect| {
            polygon_intersects_polygon(a, a_rect, b, b_rect)
        }))
    }
}

/// `a_rect` and `b_rect` are the bounding boxes of the exteriors, and are not disjoint.
#[inline]
fn polygon_intersects_polygon<T: GeoNum>(
    a: &Polygon<T>,
    a_rect: Option<Rect<T>>,
    b: &Polygon<T>,
    b_rect: Option<Rect<T>>,
) -> bool {
    // if there are no line intersections among exteriors and interiors,
    // then either one fully contains the other
    // or they are disjoint

    // check 1 point of each polygon being within the other
    first_coord_intersects(a.exterior(), b, b_rect)
        || first_coord_intersects(b.exterior(), a, a_rect)
        // exterior exterior
        || b_rect.is_some_and(|b_rect| {
            any_segments_intersect(once(a.exterior()), once(b.exterior()), b_rect)
        })
        // exterior interior
        || interiors_intersect_ring(a.interiors(), b.exterior(), b_rect)
        || interiors_intersect_ring(b.interiors(), a.exterior(), a_rect)

    // interior interior (not needed)
    /*
       suppose interior-interior is a required check
       this requires that there are no ext-ext intersections
       and that there are no ext-int intersections
       and that self-ext[0] not intersects other
       and other-ext[0] not intersects self
       and there is some intersection between self and other

       if ext-ext disjoint, then one ext ring must be within the other ext ring

       suppose self-ext is within other-ext and self-ext[0] is not intersects other
       then self-ext[0] must be within an interior hole of other-ext
       if self-ext does not intersect the interior ring which contains self-ext[0],
       then self is contained within other interior hole
       and hence self and other cannot intersect
       therefore for self to intersect other, some part of the self-ext must intersect the other-int ring
       However, this is a contradiction because one of the premises for requiring this check is that self-ext ring does not intersect any other-int ring

       By symmetry, the mirror case of other-ext ring within self-ext ring is also true

       therefore, if there cannot exist and int-int intersection when all the prior checks are false
       and so we can skip the interior-interior check
    */
}

/// Whether the first coordinate of `line_string` intersects `polygon`, whose bounding box is
/// `polygon_rect`.
#[inline]
pub(super) fn first_coord_intersects<T: GeoNum>(
    line_string: &LineString<T>,
    polygon: &Polygon<T>,
    polygon_rect: Option<Rect<T>>,
) -> bool {
    line_string
        .0
        .first()
        .zip(polygon_rect)
        .is_some_and(|(coord, rect)| rect.intersects(coord) && polygon.intersects(coord))
}

/// Whether one of `interiors` intersects `ring`, whose bounding box is `ring_rect`.
fn interiors_intersect_ring<T: GeoNum>(
    interiors: &[LineString<T>],
    ring: &LineString<T>,
    ring_rect: Option<Rect<T>>,
) -> bool {
    if interiors.is_empty() {
        return false;
    }
    let Some(ring_rect) = ring_rect else {
        return false;
    };
    // a ring of one coordinate has no segments, but is a point to `LineString`
    if ring.0.len() == 1 {
        return interiors.iter().any(|interior| interior.intersects(ring));
    }
    interiors
        .iter()
        .any(|interior| interior.0.len() == 1 && interior.intersects(ring))
        || any_segments_intersect(interiors.iter(), once(ring), ring_rect)
}

symmetric_intersects_impl!(Polygon<T>, MultiPolygon<T>);

symmetric_intersects_impl!(Polygon<T>, Rect<T>);

symmetric_intersects_impl!(Polygon<T>, Triangle<T>);

// Blanket implementation for MultiPolygon
impl<G, T> Intersects<G> for MultiPolygon<T>
where
    T: GeoNum,
    Polygon<T>: Intersects<G>,
    G: BoundingRect<T>,
{
    fn intersects(&self, rhs: &G) -> bool {
        if let Some(intersects) = Polygon::any_member_intersects(&self.0, from_ref(rhs)) {
            return intersects;
        }
        if has_disjoint_bboxes(self, rhs) {
            return false;
        }
        self.iter().any(|p| p.intersects(rhs))
    }

    fn any_member_intersects(lhs: &[Self], rhs: &[G]) -> Option<bool> {
        for multi_polygon in lhs {
            if Polygon::any_member_intersects(&multi_polygon.0, rhs)? {
                return Some(true);
            }
        }
        Some(false)
    }
}

#[cfg(test)]
mod tests {
    use crate::*;
    #[test]
    fn geom_intersects_geom() {
        let a = Geometry::<f64>::from(polygon![]);
        let b = Geometry::from(polygon![]);
        assert!(!a.intersects(&b));
    }

    /// Assert that each pairing of the polygonal and linear parts of `a` and `b`, in each member
    /// layout, agrees with `Relate`.
    fn assert_agrees_with_relate(a: &MultiPolygon, b: &MultiPolygon, message: &str) -> bool {
        let lines = |multi_polygon: &MultiPolygon| {
            MultiLineString(
                multi_polygon
                    .iter()
                    .flat_map(|polygon| polygon.rings().cloned())
                    .collect(),
            )
        };
        let (a_lines, b_lines) = (lines(a), lines(b));

        let expected = a.relate(b).is_intersects();
        assert_eq!(a.intersects(b), expected, "{message}");
        assert_eq!(b.intersects(a), expected, "{message}");
        let geometries = [a, b].map(|geometry| Geometry::from(geometry.clone()));
        assert_eq!(
            geometries[0].intersects(&geometries[1]),
            expected,
            "{message}"
        );
        assert_eq!(a.intersects(&geometries[1]), expected, "{message}");
        assert_eq!(
            a.iter().any(|polygon| polygon.intersects(b)),
            expected,
            "{message}"
        );

        let expected_lines = a_lines.relate(b).is_intersects();
        assert_eq!(a_lines.intersects(b), expected_lines, "{message}");
        assert_eq!(b.intersects(&a_lines), expected_lines, "{message}");
        assert_eq!(
            a_lines.iter().any(|line| line.intersects(b)),
            expected_lines,
            "{message}"
        );

        let expected_boundaries = a_lines.relate(&b_lines).is_intersects();
        assert_eq!(
            a_lines.intersects(&b_lines),
            expected_boundaries,
            "{message}"
        );
        assert_eq!(
            a_lines.iter().any(|line| line.intersects(&b_lines)),
            expected_boundaries,
            "{message}"
        );
        expected
    }

    #[test]
    fn multi_polygons_with_interiors_agree_with_relate() {
        let a = wkt!(MULTIPOLYGON(
            ((0. 0.,16. 0.,16. 16.,0. 16.,0. 0.),(2. 2.,2. 14.,14. 14.,14. 2.,2. 2.)),
            ((20. 0.,24. 0.,24. 4.,20. 4.,20. 0.))
        ));
        // small enough for the interior of `a`
        let b = wkt!(MULTIPOLYGON(
            ((4. 4.,8. 4.,8. 8.,4. 8.,4. 4.),(5. 5.,5. 7.,7. 7.,7. 5.,5. 5.)),
            ((9. 9.,11. 9.,10. 11.,9. 9.))
        ));
        // more members than the stack buffer holds
        let many = MultiPolygon::new(
            (0..12)
                .rev()
                .map(|i| b.0[i % 2].translate(f64::from(i as u32 / 2) * 9., 0.))
                .collect(),
        );
        let dense = |multi_polygon: &MultiPolygon| Euclidean.densify(multi_polygon, 0.5);
        let pairs = [
            (a.clone(), b.clone()),
            (dense(&a), dense(&b)),
            (dense(&a), b.clone()),
            (a.clone(), many.clone()),
            (many, MultiPolygon::new(vec![a.0[1].clone()])),
        ];
        for (i, (a, b)) in pairs.iter().enumerate() {
            let mut counts = [0; 2];
            for dx in (-13..=23).step_by(4) {
                for dy in (-10..=14).step_by(4) {
                    let b = b.translate(f64::from(dx), f64::from(dy));
                    let message = format!("pair {i}, offset ({dx}, {dy})");
                    counts[usize::from(assert_agrees_with_relate(a, &b, &message))] += 1;
                }
            }
            assert!(
                counts.iter().all(|count| *count > 0),
                "pair {i}: {counts:?}"
            );
        }
    }

    #[test]
    fn polygon_inside_an_interior_does_not_intersect() {
        let ring = wkt!(POLYGON((0. 0.,9. 0.,9. 9.,0. 9.,0. 0.),(1. 1.,1. 8.,8. 8.,8. 1.,1. 1.)));
        let inside = wkt!(POLYGON((2. 2.,7. 2.,7. 7.,2. 7.,2. 2.)));
        let touching = wkt!(POLYGON((2. 2.,8. 5.,2. 7.,2. 2.)));
        for (ring, inside, touching) in [
            (ring.clone(), inside.clone(), touching.clone()),
            (
                Euclidean.densify(&ring, 0.05),
                Euclidean.densify(&inside, 0.05),
                Euclidean.densify(&touching, 0.05),
            ),
        ] {
            assert!(!ring.intersects(&inside));
            assert!(!inside.intersects(&ring));
            assert!(ring.intersects(&touching));
            assert!(touching.intersects(&ring));
        }
    }

    // The interior-interior comparison is not made, also where the input is invalid.
    #[test]
    fn invalid_interiors() {
        // the boxes of the exteriors overlap, the exteriors do not intersect
        let a = wkt!(POLYGON((0. 0.,10. 0.,0. 10.,0. 0.),(20. 0.,30. 0.,30. 9.,20. 0.)));
        let b = wkt!(POLYGON((9. 9.,9. 4.,28. 4.,28. 9.,9. 9.)));
        let c = wkt!(POLYGON((9. 9.,9. 4.,15. 4.,15. 9.,9. 9.),(20. 1.,30. 1.,30. 8.,20. 1.)));
        // interior of `a`, outside its exterior, with the exterior of `b`
        assert!(a.intersects(&b));
        assert!(b.intersects(&a));
        // the same interior, with a segment outside the box of the exterior
        let line = wkt!(LINESTRING(9. 9.,15. 9.,19. 1.,29. 1.));
        assert!(a.intersects(&line));
        assert!(line.intersects(&a));
        // only the interiors intersect
        assert!(!a.intersects(&c));
        assert!(!c.intersects(&a));

        // a one-coordinate interior on the exterior of the other polygon
        let a = wkt!(POLYGON((0. 0.,10. 0.,0. 10.,0. 0.),(9. 5.)));
        assert!(a.intersects(&b));
        assert!(b.intersects(&a));
    }

    #[test]
    fn invalid_exteriors() {
        // an exterior of one coordinate, on an interior outside the other exterior
        let point = wkt!(POLYGON((25. 0.)));
        let a = wkt!(POLYGON((0. 0.,30. 40.,0. 40.,0. 0.),(20. 0.,30. 0.,30. 9.,20. 0.)));
        assert!(point.intersects(&a));
        assert!(a.intersects(&point));

        // an interior without an exterior has no bounding box
        let interior = wkt!(LINESTRING(5. 5.,15. 5.,15. 6.,5. 5.));
        let no_exterior = Polygon::new(LineString::empty(), vec![interior]);
        let square = wkt!(POLYGON((0. 0.,10. 0.,10. 10.,0. 10.,0. 0.)));
        assert!(no_exterior.intersects(&square));
        assert!(square.intersects(&no_exterior));
        let [no_exterior, square] = [no_exterior, square].map(|p| MultiPolygon::new(vec![p]));
        assert!(no_exterior.intersects(&square));
        assert!(square.intersects(&no_exterior));
    }

    #[test]
    fn degenerate_members() {
        let square = wkt!(MULTIPOLYGON(((0. 0.,4. 0.,4. 4.,0. 4.,0. 0.))));
        let with_empty = MultiPolygon::new(vec![Polygon::empty(), square.0[0].clone()]);
        assert!(with_empty.intersects(&square));
        assert!(square.intersects(&with_empty));
        assert!(!MultiPolygon::<f64>::empty().intersects(&square));
        assert!(!square.intersects(&MultiPolygon::<f64>::empty()));
        assert!(!square.intersects(&LineString::<f64>::empty()));

        let points = [
            (wkt!(LINESTRING(4. 2.)), true),
            (wkt!(LINESTRING(5. 2.)), false),
            (wkt!(LINESTRING(4. 2.,4. 2.)), true),
            (wkt!(LINESTRING(5. 2.,5. 2.)), false),
        ];
        for (point, expected) in &points {
            assert_eq!(square.intersects(point), *expected);
            assert_eq!(point.intersects(&square), *expected);
            assert_eq!(point.intersects(square.0[0].exterior()), *expected);
            assert_eq!(square.0[0].exterior().intersects(point), *expected);
        }
    }

    #[test]
    fn integer_multi_polygons() {
        let a = wkt!(MULTIPOLYGON(
            ((0 0,8 0,8 8,0 8,0 0),(1 1,1 7,7 7,7 1,1 1)),
            ((20 0,24 0,24 4,20 4,20 0))
        ));
        let inside = wkt!(MULTIPOLYGON(((2 2,6 2,6 6,2 6,2 2)),((10 0,12 0,12 2,10 0))));
        let touching = wkt!(MULTIPOLYGON(((2 2,7 2,6 6,2 6,2 2)),((10 0,12 0,12 2,10 0))));
        assert!(!a.intersects(&inside));
        assert!(a.intersects(&touching));
    }

    // A type outside geo can use the blanket implementation.
    #[test]
    fn blanket_implementation_accepts_other_types() {
        struct Marker(Point);
        impl BoundingRect<f64> for Marker {
            type Output = Rect;
            fn bounding_rect(&self) -> Rect {
                self.0.bounding_rect()
            }
        }
        impl Intersects<Marker> for Polygon {
            fn intersects(&self, marker: &Marker) -> bool {
                self.intersects(&marker.0)
            }
        }
        let polygons = wkt!(MULTIPOLYGON(((0. 0.,1. 0.,1. 1.,0. 0.)),((5. 0.,9. 0.,9. 4.,5. 0.))));
        assert!(polygons.intersects(&Marker(wkt!(POINT(8. 1.)))));
        assert!(!polygons.intersects(&Marker(wkt!(POINT(3. 0.5)))));
    }

    mod interval_tree_multipolygon {
        use crate::indexed::IntervalTreeMultiPolygon;
        use crate::*;

        /// Assert that the indexed `Intersects`/`Contains` impls agree with the unindexed
        /// `MultiPolygon` impls and with `Relate`, and that they match the expectation.
        fn assert_agrees(mp: &MultiPolygon, coord: Coord, intersects: bool, contains: bool) {
            let indexed = IntervalTreeMultiPolygon::new(mp);
            let point = Point::from(coord);

            assert_eq!(
                indexed.intersects(&coord),
                intersects,
                "indexed.intersects(coord) at {coord:?}"
            );
            assert_eq!(
                indexed.intersects(&point),
                intersects,
                "indexed.intersects(point) at {coord:?}"
            );
            assert_eq!(
                indexed.contains(&coord),
                contains,
                "indexed.contains(coord) at {coord:?}"
            );
            assert_eq!(
                indexed.contains(&point),
                contains,
                "indexed.contains(point) at {coord:?}"
            );

            // Sanity check against the unindexed implementations...
            assert_eq!(
                mp.intersects(&coord),
                intersects,
                "MultiPolygon::intersects at {coord:?}"
            );
            assert_eq!(
                mp.contains(&coord),
                contains,
                "MultiPolygon::contains at {coord:?}"
            );

            // ...and against Relate, which is the reference implementation.
            let im = mp.relate(&point);
            assert_eq!(
                im.is_intersects(),
                intersects,
                "Relate intersects {coord:?}"
            );
            assert_eq!(im.is_contains(), contains, "Relate contains {coord:?}");
        }

        #[test]
        fn interior_point_both_intersects_and_contains() {
            let mp = wkt!(MULTIPOLYGON(((0. 0.,4. 0.,4. 4.,0. 4.,0. 0.))));
            assert_agrees(&mp, coord! { x: 2., y: 2. }, true, true);
        }

        #[test]
        fn point_on_edge_intersects_but_is_not_contained() {
            let mp = wkt!(MULTIPOLYGON(((0. 0.,4. 0.,4. 4.,0. 4.,0. 0.))));

            // Midpoint of each of the four edges
            assert_agrees(&mp, coord! { x: 2., y: 0. }, true, false);
            assert_agrees(&mp, coord! { x: 4., y: 2. }, true, false);
            assert_agrees(&mp, coord! { x: 2., y: 4. }, true, false);
            assert_agrees(&mp, coord! { x: 0., y: 2. }, true, false);
        }

        #[test]
        fn point_on_vertex_intersects_but_is_not_contained() {
            let mp = wkt!(MULTIPOLYGON(((0. 0.,4. 0.,4. 4.,0. 4.,0. 0.))));

            for vertex in [
                coord! { x: 0., y: 0. },
                coord! { x: 4., y: 0. },
                coord! { x: 4., y: 4. },
                coord! { x: 0., y: 4. },
            ] {
                assert_agrees(&mp, vertex, true, false);
            }
        }

        #[test]
        fn exterior_point_neither() {
            let mp = wkt!(MULTIPOLYGON(((0. 0.,4. 0.,4. 4.,0. 4.,0. 0.))));

            assert_agrees(&mp, coord! { x: 5., y: 2. }, false, false);
            // Outside, but sharing a y-value with the shell — exercises the interval tree's
            // x-based early rejection in both directions.
            assert_agrees(&mp, coord! { x: -1., y: 2. }, false, false);
            assert_agrees(&mp, coord! { x: 2., y: -1. }, false, false);
        }

        #[test]
        fn hole_interior_is_outside_but_hole_boundary_intersects() {
            // A 4x4 square with a 2x2 hole in the middle.
            let mp = wkt!(MULTIPOLYGON(
                ((0. 0.,4. 0.,4. 4.,0. 4.,0. 0.),(1. 1.,1. 3.,3. 3.,3. 1.,1. 1.))
            ));

            // Strictly inside the hole: not part of the polygon at all.
            assert_agrees(&mp, coord! { x: 2., y: 2. }, false, false);

            // On the hole's boundary: part of the polygon's boundary, so it intersects
            // but is not contained.
            assert_agrees(&mp, coord! { x: 1., y: 2. }, true, false);
            assert_agrees(&mp, coord! { x: 2., y: 1. }, true, false);
            assert_agrees(&mp, coord! { x: 1., y: 1. }, true, false);

            // In the solid ring between shell and hole.
            assert_agrees(&mp, coord! { x: 0.5, y: 2. }, true, true);
        }

        #[test]
        fn multiple_polygons() {
            let mp = wkt!(MULTIPOLYGON(
                ((0. 0.,2. 0.,2. 2.,0. 2.,0. 0.)),
                ((5. 0.,7. 0.,7. 2.,5. 2.,5. 0.))
            ));

            // Interior of each component
            assert_agrees(&mp, coord! { x: 1., y: 1. }, true, true);
            assert_agrees(&mp, coord! { x: 6., y: 1. }, true, true);

            // Boundary of each component
            assert_agrees(&mp, coord! { x: 2., y: 1. }, true, false);
            assert_agrees(&mp, coord! { x: 5., y: 1. }, true, false);

            // The gap between them
            assert_agrees(&mp, coord! { x: 3.5, y: 1. }, false, false);
        }

        #[test]
        fn agrees_with_relate_over_a_grid() {
            // A concave "C" shape, so the sample grid hits interiors, boundaries,
            // vertices, and the concave notch.
            let mp = wkt!(MULTIPOLYGON(
                ((0. 0.,3. 0.,3. 1.,1. 1.,1. 2.,3. 2.,3. 3.,0. 3.,0. 0.))
            ));
            let indexed = IntervalTreeMultiPolygon::new(&mp);

            // Half-steps land on edges and vertices; quarter-steps land off them.
            for i in -2..=14 {
                for j in -2..=14 {
                    let coord = coord! { x: f64::from(i) / 4., y: f64::from(j) / 4. };
                    let im = mp.relate(&Point::from(coord));

                    assert_eq!(
                        indexed.intersects(&coord),
                        im.is_intersects(),
                        "intersects disagrees with Relate at {coord:?}"
                    );
                    assert_eq!(
                        indexed.contains(&coord),
                        im.is_contains(),
                        "contains disagrees with Relate at {coord:?}"
                    );
                }
            }
        }
    }
}
