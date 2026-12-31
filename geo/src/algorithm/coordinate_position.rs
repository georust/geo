use std::cmp::Ordering;

use crate::geometry::*;
use crate::intersects::{point_in_rect, value_in_between};
use crate::kernels::*;
use crate::{BoundingRect, HasDimensions, Intersects};
use crate::{GeoNum, GeometryCow};

/// The position of a `Coord` relative to a `Geometry`
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum CoordPos {
    OnBoundary,
    Inside,
    Outside,
}

/// Determine whether a `Coord` lies inside, outside, or on the boundary of a geometry.
///
/// # Examples
///
/// ```rust
/// use geo::{polygon, coord};
/// use geo::coordinate_position::{CoordinatePosition, CoordPos};
///
/// let square_poly = polygon![(x: 0.0, y: 0.0), (x: 2.0, y: 0.0), (x: 2.0, y: 2.0), (x: 0.0, y: 2.0), (x: 0.0, y: 0.0)];
///
/// let inside_coord = coord! { x: 1.0, y: 1.0 };
/// assert_eq!(square_poly.coordinate_position(&inside_coord), CoordPos::Inside);
///
/// let boundary_coord = coord! { x: 0.0, y: 1.0 };
/// assert_eq!(square_poly.coordinate_position(&boundary_coord), CoordPos::OnBoundary);
///
/// let outside_coord = coord! { x: 5.0, y: 5.0 };
/// assert_eq!(square_poly.coordinate_position(&outside_coord), CoordPos::Outside);
/// ```
pub trait CoordinatePosition {
    type Scalar: GeoNum;
    fn coordinate_position(&self, coord: &Coord<Self::Scalar>) -> CoordPos {
        let mut is_inside = false;
        let mut boundary_count = 0;

        self.calculate_coordinate_position(coord, &mut is_inside, &mut boundary_count);

        // “The boundary of an arbitrary collection of geometries whose interiors are disjoint
        // consists of geometries drawn from the boundaries of the element geometries by
        // application of the ‘mod 2’ union rule”
        //
        // ― OpenGIS Simple Feature Access § 6.1.15.1
        if boundary_count % 2 == 1 {
            CoordPos::OnBoundary
        } else if is_inside || boundary_count > 0 {
            // Boundaries that cancel leave the coord in the interior.
            CoordPos::Inside
        } else {
            CoordPos::Outside
        }
    }

    // impls of this trait must:
    //  1. set `is_inside = true` if `coord` is contained within the Interior of any component.
    //  2. increment `boundary_count` for each component whose Boundary contains `coord`.
    //     Areal components count once between them, because the ‘mod 2’ rule applies to line ends.
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<Self::Scalar>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    );
}

impl<T> CoordinatePosition for Coord<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        _boundary_count: &mut usize,
    ) {
        if self == coord {
            *is_inside = true;
        }
    }
}

impl<T> CoordinatePosition for Point<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        _boundary_count: &mut usize,
    ) {
        if &self.0 == coord {
            *is_inside = true;
        }
    }
}

impl<T> CoordinatePosition for Line<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        // degenerate line is a point
        if self.start == self.end {
            self.start
                .calculate_coordinate_position(coord, is_inside, boundary_count);
            return;
        }

        if coord == &self.start || coord == &self.end {
            *boundary_count += 1;
        } else if self.intersects(coord) {
            *is_inside = true;
        }
    }
}

impl<T> CoordinatePosition for LineString<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        match self.0.len() {
            0 => {
                warn!("invalid line string with 0 coords");
                return;
            }
            1 => {
                warn!("invalid line string with only 1 coord");
                // degenerate LineString handled like a Point
                return self[0].calculate_coordinate_position(coord, is_inside, boundary_count);
            }
            2 => {
                // LineString with two coords is just a Line
                return Line::new(self.0[0], self.0[1]).calculate_coordinate_position(
                    coord,
                    is_inside,
                    boundary_count,
                );
            }
            _ => {}
        }

        // optimization: return early if there's no chance of an intersection
        // since self.0 is non-empty, safe to `unwrap`
        if !self.bounding_rect().unwrap().intersects(coord) {
            return;
        }

        // A closed linestring has no boundary, per SFS
        if !self.is_closed() {
            // since self.0 is non-empty, safe to `unwrap`
            if coord == self.0.first().unwrap() || coord == self.0.last().unwrap() {
                *boundary_count += 1;
                return;
            }
        }

        if self.intersects(coord) {
            // We've already checked for "Boundary" condition, so if there's an intersection at
            // this point, coord must be on the interior
            *is_inside = true
        }
    }
}

impl<T> CoordinatePosition for Triangle<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        let lines = self.to_lines();
        let orientations = lines.map(|line| T::Ker::orient2d(line.start, line.end, *coord));
        let on_boundary = lines.iter().zip(orientations).any(|(line, orientation)| {
            orientation == Orientation::Collinear && point_in_rect(*coord, line.start, line.end)
        });

        // A coord on a vertex, or on a collinear triangle, is on more than one line
        // but on only one boundary.
        if on_boundary {
            *boundary_count += 1;
        } else if orientations[0] != Orientation::Collinear
            && orientations.windows(2).all(|win| win[0] == win[1])
        {
            *is_inside = true;
        }
    }
}

impl<T> CoordinatePosition for Rect<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        let mut boundary = false;

        let min = self.min();

        match coord.x.partial_cmp(&min.x).unwrap() {
            Ordering::Less => return,
            Ordering::Equal => boundary = true,
            Ordering::Greater => {}
        }
        match coord.y.partial_cmp(&min.y).unwrap() {
            Ordering::Less => return,
            Ordering::Equal => boundary = true,
            Ordering::Greater => {}
        }

        let max = self.max();

        match max.x.partial_cmp(&coord.x).unwrap() {
            Ordering::Less => return,
            Ordering::Equal => boundary = true,
            Ordering::Greater => {}
        }
        match max.y.partial_cmp(&coord.y).unwrap() {
            Ordering::Less => return,
            Ordering::Equal => boundary = true,
            Ordering::Greater => {}
        }

        if boundary {
            *boundary_count += 1;
        } else {
            *is_inside = true;
        }
    }
}

impl<T> CoordinatePosition for MultiPoint<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        _boundary_count: &mut usize,
    ) {
        if self.0.iter().any(|p| &p.0 == coord) {
            *is_inside = true;
        }
    }
}

impl<T> CoordinatePosition for Polygon<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        if self.is_empty() {
            return;
        }

        match coord_pos_relative_to_ring(*coord, self.exterior()) {
            CoordPos::Outside => {}
            CoordPos::OnBoundary => {
                *boundary_count += 1;
            }
            CoordPos::Inside => {
                for hole in self.interiors() {
                    match coord_pos_relative_to_ring(*coord, hole) {
                        CoordPos::Outside => {}
                        CoordPos::OnBoundary => {
                            *boundary_count += 1;
                            return;
                        }
                        CoordPos::Inside => {
                            return;
                        }
                    }
                }
                // the coord is *outside* the interior holes, so it's *inside* the polygon
                *is_inside = true;
            }
        }
    }
}

impl<T> CoordinatePosition for MultiLineString<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        for line_string in &self.0 {
            line_string.calculate_coordinate_position(coord, is_inside, boundary_count);
        }
    }
}

impl<T> CoordinatePosition for MultiPolygon<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        let mut polygon_count = 0;
        for polygon in &self.0 {
            polygon.calculate_coordinate_position(coord, is_inside, &mut polygon_count);
        }
        if polygon_count > 0 {
            *boundary_count += 1;
        }
    }
}

impl<T> CoordinatePosition for GeometryCollection<T>
where
    T: GeoNum,
{
    type Scalar = T;
    fn calculate_coordinate_position(
        &self,
        coord: &Coord<T>,
        is_inside: &mut bool,
        boundary_count: &mut usize,
    ) {
        let mut areal_count = 0;
        let mut line_end_count = 0;
        count_collection_boundaries(
            self,
            coord,
            is_inside,
            &mut areal_count,
            &mut line_end_count,
        );
        *boundary_count += if areal_count > 0 { 1 } else { line_end_count };
    }
}

/// Counts areal boundaries and line ends separately, across nested collections.
fn count_collection_boundaries<T: GeoNum>(
    collection: &GeometryCollection<T>,
    coord: &Coord<T>,
    is_inside: &mut bool,
    areal_count: &mut usize,
    line_end_count: &mut usize,
) {
    for geometry in collection {
        match geometry {
            Geometry::GeometryCollection(nested) => {
                count_collection_boundaries(nested, coord, is_inside, areal_count, line_end_count);
            }
            Geometry::Polygon(_)
            | Geometry::MultiPolygon(_)
            | Geometry::Rect(_)
            | Geometry::Triangle(_) => {
                geometry.calculate_coordinate_position(coord, is_inside, areal_count);
            }
            Geometry::Point(_)
            | Geometry::MultiPoint(_)
            | Geometry::Line(_)
            | Geometry::LineString(_)
            | Geometry::MultiLineString(_) => {
                geometry.calculate_coordinate_position(coord, is_inside, line_end_count);
            }
        }
    }
}

impl<T> CoordinatePosition for Geometry<T>
where
    T: GeoNum,
{
    type Scalar = T;
    crate::geometry_delegate_impl! {
        fn calculate_coordinate_position(
            &self,
            coord: &Coord<T>,
            is_inside: &mut bool,
            boundary_count: &mut usize) -> ();
    }
}

impl<T: GeoNum> CoordinatePosition for GeometryCow<'_, T> {
    type Scalar = T;
    crate::geometry_cow_delegate_impl! {
        fn calculate_coordinate_position(
            &self,
            coord: &Coord<T>,
            is_inside: &mut bool,
            boundary_count: &mut usize) -> ();
    }
}

/// Calculate the position of a `Coord` relative to a
/// closed `LineString`.
pub fn coord_pos_relative_to_ring<T>(coord: Coord<T>, linestring: &LineString<T>) -> CoordPos
where
    T: GeoNum,
{
    debug_assert!(linestring.is_closed());

    // LineString without points
    if linestring.0.is_empty() {
        return CoordPos::Outside;
    }
    if linestring.0.len() == 1 {
        // If LineString has one point, it will not generate
        // any lines.  So, we handle this edge case separately.
        return if coord == linestring.0[0] {
            CoordPos::OnBoundary
        } else {
            CoordPos::Outside
        };
    }

    // Use winding number algorithm with on boundary short-cicuit
    // See: https://en.wikipedia.org/wiki/Point_in_polygon#Winding_number_algorithm
    let mut winding_number = 0;
    for line in linestring.lines() {
        // Edge Crossing Rules:
        //   1. an upward edge includes its starting endpoint, and excludes its final endpoint;
        //   2. a downward edge excludes its starting endpoint, and includes its final endpoint;
        //   3. horizontal edges are excluded
        //   4. the edge-ray intersection point must be strictly right of the coord.
        if line.start.y <= coord.y {
            if line.end.y >= coord.y {
                let o = T::Ker::orient2d(line.start, line.end, coord);
                if o == Orientation::CounterClockwise && line.end.y != coord.y {
                    winding_number += 1
                } else if o == Orientation::Collinear
                    && value_in_between(coord.x, line.start.x, line.end.x)
                {
                    return CoordPos::OnBoundary;
                }
            };
        } else if line.end.y <= coord.y {
            let o = T::Ker::orient2d(line.start, line.end, coord);
            if o == Orientation::Clockwise {
                winding_number -= 1
            } else if o == Orientation::Collinear
                && value_in_between(coord.x, line.start.x, line.end.x)
            {
                return CoordPos::OnBoundary;
            }
        }
    }
    if winding_number == 0 {
        CoordPos::Outside
    } else {
        CoordPos::Inside
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::algorithm::Convert;
    use crate::{Relate, Validation, coord, line_string, point, polygon, wkt};

    #[test]
    fn test_empty_poly() {
        let square_poly: Polygon<f64> = Polygon::empty();
        assert_eq!(
            square_poly.coordinate_position(&Coord::zero()),
            CoordPos::Outside
        );
    }

    #[test]
    fn test_simple_poly() {
        let square_poly = polygon![(x: 0.0, y: 0.0), (x: 2.0, y: 0.0), (x: 2.0, y: 2.0), (x: 0.0, y: 2.0), (x: 0.0, y: 0.0)];

        let inside_coord = coord! { x: 1.0, y: 1.0 };
        assert_eq!(
            square_poly.coordinate_position(&inside_coord),
            CoordPos::Inside
        );

        let vertex_coord = coord! { x: 0.0, y: 0.0 };
        assert_eq!(
            square_poly.coordinate_position(&vertex_coord),
            CoordPos::OnBoundary
        );

        let boundary_coord = coord! { x: 0.0, y: 1.0 };
        assert_eq!(
            square_poly.coordinate_position(&boundary_coord),
            CoordPos::OnBoundary
        );

        let outside_coord = coord! { x: 5.0, y: 5.0 };
        assert_eq!(
            square_poly.coordinate_position(&outside_coord),
            CoordPos::Outside
        );
    }

    #[test]
    fn test_poly_interior() {
        let poly = polygon![
            exterior: [
                (x: 11., y: 11.),
                (x: 20., y: 11.),
                (x: 20., y: 20.),
                (x: 11., y: 20.),
                (x: 11., y: 11.),
            ],
            interiors: [
                [
                    (x: 13., y: 13.),
                    (x: 13., y: 17.),
                    (x: 17., y: 17.),
                    (x: 17., y: 13.),
                    (x: 13., y: 13.),
                ]
            ],
        ];

        let inside_hole = coord! { x: 14.0, y: 14.0 };
        assert_eq!(poly.coordinate_position(&inside_hole), CoordPos::Outside);

        let outside_poly = coord! { x: 30.0, y: 30.0 };
        assert_eq!(poly.coordinate_position(&outside_poly), CoordPos::Outside);

        let on_outside_border = coord! { x: 20.0, y: 15.0 };
        assert_eq!(
            poly.coordinate_position(&on_outside_border),
            CoordPos::OnBoundary
        );

        let on_inside_border = coord! { x: 13.0, y: 15.0 };
        assert_eq!(
            poly.coordinate_position(&on_inside_border),
            CoordPos::OnBoundary
        );

        let inside_coord = coord! { x: 12.0, y: 12.0 };
        assert_eq!(poly.coordinate_position(&inside_coord), CoordPos::Inside);
    }

    #[test]
    fn test_simple_line() {
        use crate::point;
        let line = Line::new(point![x: 0.0, y: 0.0], point![x: 10.0, y: 10.0]);

        let start = coord! { x: 0.0, y: 0.0 };
        assert_eq!(line.coordinate_position(&start), CoordPos::OnBoundary);

        let end = coord! { x: 10.0, y: 10.0 };
        assert_eq!(line.coordinate_position(&end), CoordPos::OnBoundary);

        let interior = coord! { x: 5.0, y: 5.0 };
        assert_eq!(line.coordinate_position(&interior), CoordPos::Inside);

        let outside = coord! { x: 6.0, y: 5.0 };
        assert_eq!(line.coordinate_position(&outside), CoordPos::Outside);
    }

    #[test]
    fn test_degenerate_line() {
        let line = Line::new(point![x: 0.0, y: 0.0], point![x: 0.0, y: 0.0]);

        let start = coord! { x: 0.0, y: 0.0 };
        assert_eq!(line.coordinate_position(&start), CoordPos::Inside);

        let outside = coord! { x: 10.0, y: 10.0 };
        assert_eq!(line.coordinate_position(&outside), CoordPos::Outside);
    }

    #[test]
    fn test_point() {
        let p1 = point![x: 2.0, y: 0.0];

        let c1 = coord! { x: 2.0, y: 0.0 };
        let c2 = coord! { x: 3.0, y: 3.0 };

        assert_eq!(p1.coordinate_position(&c1), CoordPos::Inside);
        assert_eq!(p1.coordinate_position(&c2), CoordPos::Outside);

        assert_eq!(c1.coordinate_position(&c1), CoordPos::Inside);
        assert_eq!(c1.coordinate_position(&c2), CoordPos::Outside);
    }

    mod line_string {
        use super::*;
        #[test]
        fn test_simple_line_string() {
            let line_string: LineString = wkt!(LINESTRING(0 0,1 1,2 0,3 0)).convert();

            let start = Coord::zero();
            assert_eq!(
                line_string.coordinate_position(&start),
                CoordPos::OnBoundary
            );

            let midpoint = coord! { x: 0.5, y: 0.5 };
            assert_eq!(line_string.coordinate_position(&midpoint), CoordPos::Inside);

            let vertex = coord! { x: 2.0, y: 0.0 };
            assert_eq!(line_string.coordinate_position(&vertex), CoordPos::Inside);

            let end = coord! { x: 3.0, y: 0.0 };
            assert_eq!(line_string.coordinate_position(&end), CoordPos::OnBoundary);

            let outside = coord! { x: 3.0, y: 1.0 };
            assert_eq!(line_string.coordinate_position(&outside), CoordPos::Outside);
        }

        #[test]
        fn test_degenerate_line_strings() {
            let origin = Coord::zero();

            assert_eq!(
                wkt!(LINESTRING EMPTY).coordinate_position(&origin),
                CoordPos::Outside
            );

            // Handled as a Point
            assert_eq!(
                wkt!(LINESTRING(0. 0.)).coordinate_position(&origin),
                CoordPos::Inside
            );

            // Handled as a Point
            assert_eq!(
                wkt!(LINESTRING(0. 0.,0. 0.)).coordinate_position(&origin),
                CoordPos::Inside
            );

            // Not actually degenerate, but handled specially as a LINE
            assert_eq!(
                wkt!(LINESTRING(0. 0.,2. 0.)).coordinate_position(&origin),
                CoordPos::OnBoundary
            );
        }

        #[test]
        fn test_closed_line_string() {
            let line_string: LineString = wkt!(LINESTRING(0 0,1 1,2 0,3 2,0 2,0 0)).convert();

            // sanity check
            assert!(line_string.is_closed());

            // closed line strings have no boundary
            let start = Coord::zero();
            assert_eq!(line_string.coordinate_position(&start), CoordPos::Inside);

            let midpoint = coord! { x: 0.5, y: 0.5 };
            assert_eq!(line_string.coordinate_position(&midpoint), CoordPos::Inside);

            let outside = coord! { x: 3.0, y: 1.0 };
            assert_eq!(line_string.coordinate_position(&outside), CoordPos::Outside);
        }
    }

    #[test]
    fn test_boundary_rule() {
        let multi_line_string = MultiLineString::new(vec![
            // first two lines have same start point but different end point
            line_string![(x: 0.0, y: 0.0), (x: 1.0, y: 1.0)],
            line_string![(x: 0.0, y: 0.0), (x: -1.0, y: -1.0)],
            // third line has its own start point, but it's end touches the middle of first line
            line_string![(x: 0.0, y: 1.0), (x: 0.5, y: 0.5)],
            // fourth and fifth have independent start points, but both end at the middle of the
            // second line
            line_string![(x: 0.0, y: -1.0), (x: -0.5, y: -0.5)],
            line_string![(x: 0.0, y: -2.0), (x: -0.5, y: -0.5)],
        ]);

        let outside_of_all = coord! { x: 123.0, y: 123.0 };
        assert_eq!(
            multi_line_string.coordinate_position(&outside_of_all),
            CoordPos::Outside
        );

        let end_of_one_line = coord! { x: -1.0, y: -1.0 };
        assert_eq!(
            multi_line_string.coordinate_position(&end_of_one_line),
            CoordPos::OnBoundary
        );

        // in boundary of first and second, so considered *not* in the boundary by mod 2 rule,
        // and so in the interior
        let shared_start = Coord::zero();
        assert_eq!(
            multi_line_string.coordinate_position(&shared_start),
            CoordPos::Inside
        );

        // *in* the first line, on the boundary of the third line
        let one_end_plus_midpoint = coord! { x: 0.5, y: 0.5 };
        assert_eq!(
            multi_line_string.coordinate_position(&one_end_plus_midpoint),
            CoordPos::OnBoundary
        );

        // *in* the first line, on the *boundary* of the fourth and fifth line
        let two_ends_plus_midpoint = coord! { x: -0.5, y: -0.5 };
        assert_eq!(
            multi_line_string.coordinate_position(&two_ends_plus_midpoint),
            CoordPos::Inside
        );
    }

    #[test]
    fn test_rect() {
        let rect = Rect::new((0.0, 0.0), (10.0, 10.0));
        assert_eq!(
            rect.coordinate_position(&coord! { x: 5.0, y: 5.0 }),
            CoordPos::Inside
        );
        assert_eq!(
            rect.coordinate_position(&coord! { x: 0.0, y: 5.0 }),
            CoordPos::OnBoundary
        );
        assert_eq!(
            rect.coordinate_position(&coord! { x: 15.0, y: 15.0 }),
            CoordPos::Outside
        );
    }

    #[test]
    fn test_triangle() {
        let triangle = Triangle::new((0.0, 0.0).into(), (5.0, 10.0).into(), (10.0, 0.0).into());
        assert_eq!(
            triangle.coordinate_position(&coord! { x: 5.0, y: 5.0 }),
            CoordPos::Inside
        );
        assert_eq!(
            triangle.coordinate_position(&coord! { x: 2.5, y: 5.0 }),
            CoordPos::OnBoundary
        );
        assert_eq!(
            triangle.coordinate_position(&coord! { x: 5.0, y: 10.0 }),
            CoordPos::OnBoundary
        );
        assert_eq!(
            triangle.coordinate_position(&coord! { x: 2.49, y: 5.0 }),
            CoordPos::Outside
        );
    }

    #[test]
    fn test_right_triangle() {
        let triangle: Triangle = wkt!(TRIANGLE(0. 0.,10. 0.,10. 10.));
        assert_eq!(
            triangle.coordinate_position(&coord!(x: 0., y: 0.)),
            CoordPos::OnBoundary
        );
        assert_eq!(
            triangle.coordinate_position(&coord!(x: 10., y: 5.)),
            CoordPos::OnBoundary
        );
    }

    #[test]
    fn degenerate_triangle_is_its_own_boundary() {
        let on_two_lines = wkt!(POINT(1. 0.)).0;
        let collinear = wkt!(TRIANGLE(0. 0.,4. 0.,2. 0.));
        assert_eq!(
            collinear.coordinate_position(&on_two_lines),
            CoordPos::OnBoundary
        );

        let single_point = wkt!(TRIANGLE(1. 0.,1. 0.,1. 0.));
        assert_eq!(
            single_point.coordinate_position(&on_two_lines),
            CoordPos::OnBoundary
        );
    }

    #[test]
    fn test_collection() {
        let triangle = Triangle::new((0.0, 0.0).into(), (5.0, 10.0).into(), (10.0, 0.0).into());
        let rect = Rect::new((0.0, 0.0), (10.0, 10.0));
        let collection = GeometryCollection::new_from(vec![triangle.into(), rect.into()]);

        //  outside of both
        assert_eq!(
            collection.coordinate_position(&coord! { x: 15.0, y: 15.0 }),
            CoordPos::Outside
        );

        // inside both
        assert_eq!(
            collection.coordinate_position(&coord! { x: 5.0, y: 5.0 }),
            CoordPos::Inside
        );

        // inside one, boundary of other
        assert_eq!(
            collection.coordinate_position(&coord! { x: 2.5, y: 5.0 }),
            CoordPos::OnBoundary
        );

        //  boundary of both
        assert_eq!(
            collection.coordinate_position(&coord! { x: 5.0, y: 10.0 }),
            CoordPos::OnBoundary
        );
    }

    #[test]
    fn polygons_that_touch_are_on_the_boundary() {
        let shared = wkt!(POINT(2. 2.)).0;

        let two = wkt!(MULTIPOLYGON(
            ((0. 0.,2. 0.,2. 2.,0. 2.,0. 0.)),
            ((2. 2.,4. 2.,4. 4.,2. 4.,2. 2.))
        ));
        assert!(two.is_valid());
        assert_eq!(two.coordinate_position(&shared), CoordPos::OnBoundary);

        let collection = GeometryCollection::from(two.0);
        assert_eq!(
            collection.coordinate_position(&shared),
            CoordPos::OnBoundary
        );
    }

    #[test]
    fn collection_line_ends() {
        let shared = wkt!(POINT(2. 2.)).0;

        let two_ends = wkt!(GEOMETRYCOLLECTION(
            LINESTRING(0. 0.,2. 2.),
            LINESTRING(2. 2.,4. 0.)
        ));
        assert_eq!(two_ends.coordinate_position(&shared), CoordPos::Inside);

        let polygon_and_line = wkt!(GEOMETRYCOLLECTION(
            POLYGON((8. 8.,9. 8.,9. 9.,8. 8.)),
            LINESTRING(0. 0.,2. 2.)
        ));
        let nested = GeometryCollection::from(vec![
            Geometry::GeometryCollection(polygon_and_line),
            wkt!(LINESTRING(2. 2.,4. 0.)).into(),
        ]);
        assert_eq!(nested.coordinate_position(&shared), CoordPos::Inside);

        // The line end does not cancel the boundary of the polygon.
        let polygon_and_end = wkt!(GEOMETRYCOLLECTION(
            POLYGON((0. 0.,2. 0.,2. 2.,0. 2.,0. 0.)),
            LINESTRING(2. 2.,4. 4.)
        ));
        assert_eq!(
            polygon_and_end.coordinate_position(&shared),
            CoordPos::OnBoundary
        );

        let nested_polygon = GeometryCollection::from(vec![
            Geometry::GeometryCollection(wkt!(GEOMETRYCOLLECTION(
                POLYGON((0. 0.,2. 0.,2. 2.,0. 2.,0. 0.))
            ))),
            wkt!(LINESTRING(2. 2.,4. 4.)).into(),
        ]);
        assert_eq!(
            nested_polygon.coordinate_position(&shared),
            CoordPos::OnBoundary
        );
    }

    #[test]
    fn triangle_does_not_reset_the_position_in_a_collection() {
        let collection = wkt!(GEOMETRYCOLLECTION(
            POLYGON((0. 0.,4. 0.,4. 4.,0. 4.,0. 0.)),
            TRIANGLE(10. 10.,12. 10.,10. 12.)
        ));
        let inside_polygon = wkt!(POINT(2. 2.));
        assert_eq!(
            collection.coordinate_position(&inside_polygon.0),
            CoordPos::Inside
        );
        assert!(collection.relate(&inside_polygon).is_contains());
    }
}
