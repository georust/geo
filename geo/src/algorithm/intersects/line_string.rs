use super::polygon::first_coord_intersects;
use super::segments::any_segments_intersect;
use super::{Intersects, any_pair_intersects, has_disjoint_bboxes, is_disjoint, total_rect};
use crate::BoundingRect;
use crate::*;
use std::iter::once;
use std::slice::from_ref;

// Blanket implementation using self.lines().any().
macro_rules! intersects_line_string_impl {
    ($t:ty) => {
        impl<T> $crate::Intersects<$t> for LineString<T>
        where
            T: GeoNum,
        {
            fn intersects(&self, rhs: &$t) -> bool {
                if has_disjoint_bboxes(self, rhs) {
                    return false;
                }
                // degenerate linestring treated as point
                if self.0.len() == 1 {
                    return self.0[0].intersects(rhs);
                }

                self.lines().any(|l| l.intersects(rhs))
            }
        }
    };
    (area: $t:ty) => {
        impl<T> $crate::Intersects<$t> for LineString<T>
        where
            T: GeoNum,
        {
            fn intersects(&self, rhs: &$t) -> bool {
                if has_disjoint_bboxes(self, rhs) {
                    return false;
                }

                // if no lines intersections, then linestring is either disjoint or within the polygon
                // therefore sufficient to check any one point
                let Some(coord) = self.0.first() else {
                    return false;
                };
                coord.intersects(rhs)
                    || self
                        .lines()
                        .any(|l| rhs.lines_iter().any(|other| l.intersects(&other)))
            }
        }
    };
}

intersects_line_string_impl!(Coord<T>);
intersects_line_string_impl!(Point<T>);
intersects_line_string_impl!(MultiPoint<T>);

intersects_line_string_impl!(Line<T>);

impl<T> Intersects<LineString<T>> for LineString<T>
where
    T: GeoNum,
{
    fn intersects(&self, rhs: &LineString<T>) -> bool {
        // an empty line string intersects nothing
        match (self.bounding_rect(), rhs.bounding_rect()) {
            (Some(rect), Some(rhs_rect)) if rect.intersects(&rhs_rect) => {
                line_string_intersects_line_string(self, rhs, rhs_rect)
            }
            _ => false,
        }
    }

    fn any_member_intersects(lhs: &[Self], rhs: &[LineString<T>]) -> Option<bool> {
        Some(any_pair_intersects(lhs, rhs, |a, _, b, b_rect| {
            b_rect.is_some_and(|b_rect| line_string_intersects_line_string(a, b, b_rect))
        }))
    }
}

/// `b_rect` is the bounding box of `b`.
#[inline]
fn line_string_intersects_line_string<T: GeoNum>(
    a: &LineString<T>,
    b: &LineString<T>,
    b_rect: Rect<T>,
) -> bool {
    // a line string of one coordinate is a point
    if let [coord] = a.0[..] {
        return b.intersects(&coord);
    }
    if let [coord] = b.0[..] {
        return a.intersects(&coord);
    }
    any_segments_intersect(once(a), once(b), b_rect)
}

symmetric_intersects_impl!(LineString<T>, MultiLineString<T>);

impl<T> Intersects<Polygon<T>> for LineString<T>
where
    T: GeoNum,
{
    fn intersects(&self, rhs: &Polygon<T>) -> bool {
        let (rect, rhs_rect) = (self.bounding_rect(), rhs.bounding_rect());
        !is_disjoint(rect, rhs_rect) && line_string_intersects_polygon(self, rhs, rhs_rect)
    }

    fn any_member_intersects(lhs: &[Self], rhs: &[Polygon<T>]) -> Option<bool> {
        Some(line_strings_intersect_polygons(lhs, rhs))
    }
}

impl<T> Intersects<MultiPolygon<T>> for LineString<T>
where
    T: GeoNum,
{
    fn intersects(&self, rhs: &MultiPolygon<T>) -> bool {
        line_strings_intersect_polygons(from_ref(self), &rhs.0)
    }

    fn any_member_intersects(lhs: &[Self], rhs: &[MultiPolygon<T>]) -> Option<bool> {
        Some(
            rhs.iter()
                .any(|multi_polygon| line_strings_intersect_polygons(lhs, &multi_polygon.0)),
        )
    }
}

fn line_strings_intersect_polygons<T: GeoNum>(
    line_strings: &[LineString<T>],
    polygons: &[Polygon<T>],
) -> bool {
    any_pair_intersects(
        line_strings,
        polygons,
        |line_string, _, polygon, polygon_rect| {
            line_string_intersects_polygon(line_string, polygon, polygon_rect)
        },
    )
}

/// `polygon_rect` is the bounding box of the exterior.
#[inline]
fn line_string_intersects_polygon<T: GeoNum>(
    line_string: &LineString<T>,
    polygon: &Polygon<T>,
    polygon_rect: Option<Rect<T>>,
) -> bool {
    // if no lines intersections, then linestring is either disjoint or within the polygon
    // therefore sufficient to check any one point
    if first_coord_intersects(line_string, polygon, polygon_rect) {
        return true;
    }
    // the interiors of an invalid polygon can be outside its exterior
    let interior_rects = polygon
        .interiors()
        .iter()
        .filter_map(LineString::bounding_rect);
    let rings_rect = total_rect(interior_rects.chain(polygon_rect));
    rings_rect.is_some_and(|rect| {
        let rings = once(polygon.exterior()).chain(polygon.interiors());
        any_segments_intersect(once(line_string), rings, rect)
    })
}

impl<T> Intersects<Rect<T>> for LineString<T>
where
    T: GeoNum,
{
    fn intersects(&self, rhs: &Rect<T>) -> bool {
        if has_disjoint_bboxes(self, rhs) {
            return false;
        }
        // splitting into `Line` intersects `Rect`
        self.lines_iter().any(|ln| ln.intersects(rhs))
    }
}

intersects_line_string_impl!(area: Triangle<T>);

// Blanket implementation from LineString<T>
impl<T, G> Intersects<G> for MultiLineString<T>
where
    T: CoordNum,
    LineString<T>: Intersects<G>,
    G: BoundingRect<T>,
{
    fn intersects(&self, rhs: &G) -> bool {
        if let Some(intersects) = LineString::any_member_intersects(&self.0, from_ref(rhs)) {
            return intersects;
        }
        if has_disjoint_bboxes(self, rhs) {
            return false;
        }
        self.iter().any(|p| p.intersects(rhs))
    }

    fn any_member_intersects(lhs: &[Self], rhs: &[G]) -> Option<bool> {
        for multi_line_string in lhs {
            if LineString::any_member_intersects(&multi_line_string.0, rhs)? {
                return Some(true);
            }
        }
        Some(false)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::wkt;

    #[test]
    fn test_degenerate_linestring() {
        let pt: Point<f64> = wkt! {POINT(1 1)}.convert();
        let poly: Polygon<f64> = wkt! {RECT(0 0, 1 1)}.to_polygon().convert();
        let ls1: LineString<f64> = wkt! {LINESTRING(1 1)}.convert();
        let ls2: LineString<f64> = wkt! {LINESTRING(1 1, 1 1)}.convert();

        assert_eq!(ls1.intersects(&pt), ls1.relate(&pt).is_intersects());
        assert_eq!(ls2.intersects(&pt), ls2.relate(&pt).is_intersects());
        assert!(ls1.intersects(&poly));
        assert_eq!(ls1.intersects(&poly), ls1.relate(&poly).is_intersects());
        assert_eq!(ls2.intersects(&poly), ls2.relate(&poly).is_intersects());
    }

    #[test]
    fn test_linestring_inside_polygon() {
        let ls: LineString<f64> = wkt! {LINESTRING(1 1, 2 2)}.convert();
        let poly: Polygon<f64> = Rect::new((0, 0), (10, 10)).to_polygon().convert();
        assert!(ls.intersects(&poly));
    }

    #[test]
    fn test_linestring_partial_polygon() {
        let ls: LineString<f64> = wkt! {LINESTRING(-1 -1, 2 2)}.convert();
        let poly: Polygon<f64> = Rect::new((0, 0), (10, 10)).to_polygon().convert();
        assert!(ls.intersects(&poly));
    }
    #[test]
    fn test_linestring_disjoint_polygon() {
        let ls: LineString<f64> = wkt! {LINESTRING(-1 -1, -2 -2)}.convert();
        let poly: Polygon<f64> = Rect::new((0, 0), (10, 10)).to_polygon().convert();
        assert!(!ls.intersects(&poly));
    }
    #[test]
    fn test_linestring_in_polygon_hole() {
        let ls: LineString<f64> = wkt! {LINESTRING(4 4, 6 6)}.convert();
        let bound = Rect::new((0, 0), (10, 10)).convert();
        let hole = Rect::new((1, 1), (9, 9)).convert();
        let poly = Polygon::new(
            bound.exterior_coords_iter().collect(),
            vec![hole.exterior_coords_iter().collect()],
        );

        assert!(!ls.intersects(&poly));
    }

    // ls_rect
    #[test]
    fn test_linestring_inside_rect() {
        let ls: LineString<f64> = wkt! {LINESTRING(1 1, 2 2)}.convert();
        let poly: Rect<f64> = Rect::new((0, 0), (10, 10)).convert();
        assert!(ls.intersects(&poly));
    }
    #[test]
    fn test_linestring_partial_rect() {
        let ls: LineString<f64> = wkt! {LINESTRING(-1 -1, 2 2)}.convert();
        let poly: Rect<f64> = Rect::new((0, 0), (10, 10)).convert();
        assert!(ls.intersects(&poly));
    }
    #[test]
    fn test_linestring_disjoint_rect() {
        let ls: LineString<f64> = wkt! {LINESTRING(-1 -1, -2 -2)}.convert();
        let poly: Rect<f64> = Rect::new((0, 0), (10, 10)).convert();
        assert!(!ls.intersects(&poly));
    }

    // ls_triangle
    #[test]
    fn test_linestring_inside_triangle() {
        let ls: LineString<f64> = wkt! {LINESTRING(5 5, 5 4)}.convert();
        let poly: Triangle<f64> = wkt! {TRIANGLE(0 0, 10 0, 5 10)}.convert();
        assert!(ls.intersects(&poly));
    }
    #[test]
    fn test_linestring_partial_triangle() {
        let ls: LineString<f64> = wkt! {LINESTRING(5 5, 5 -4)}.convert();
        let poly: Triangle<f64> = wkt! {TRIANGLE(0 0, 10 0, 5 10)}.convert();
        assert!(ls.intersects(&poly));
    }
    #[test]
    fn test_linestring_disjoint_triangle() {
        let ls: LineString<f64> = wkt! {LINESTRING(5 -5, 5 -4)}.convert();
        let poly: Triangle<f64> = wkt! {TRIANGLE(0 0, 10 0, 5 10)}.convert();
        assert!(!ls.intersects(&poly));
    }
}
