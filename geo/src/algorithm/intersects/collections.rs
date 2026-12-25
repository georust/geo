use super::{Intersects, has_disjoint_bboxes};
use crate::BoundingRect;
use crate::CoordNum;
use crate::geometry::*;
use crate::geometry_delegate_impl;
use std::slice::from_ref;

impl<T, G> Intersects<G> for Geometry<T>
where
    T: CoordNum,
    Point<T>: Intersects<G>,
    MultiPoint<T>: Intersects<G>,
    Line<T>: Intersects<G>,
    LineString<T>: Intersects<G>,
    MultiLineString<T>: Intersects<G>,
    Triangle<T>: Intersects<G>,
    Rect<T>: Intersects<G>,
    Polygon<T>: Intersects<G>,
    MultiPolygon<T>: Intersects<G>,
    G: BoundingRect<T>,
{
    geometry_delegate_impl! {
        fn intersects(&self, rhs: &G) -> bool;
    }

    fn any_member_intersects(lhs: &[Self], rhs: &[G]) -> Option<bool> {
        for geometry in lhs {
            let intersects = match geometry {
                Geometry::LineString(g) => LineString::any_member_intersects(from_ref(g), rhs),
                Geometry::MultiLineString(g) => {
                    MultiLineString::any_member_intersects(from_ref(g), rhs)
                }
                Geometry::Polygon(g) => Polygon::any_member_intersects(from_ref(g), rhs),
                Geometry::MultiPolygon(g) => MultiPolygon::any_member_intersects(from_ref(g), rhs),
                Geometry::Point(_)
                | Geometry::Line(_)
                | Geometry::MultiPoint(_)
                | Geometry::GeometryCollection(_)
                | Geometry::Rect(_)
                | Geometry::Triangle(_) => None,
            }?;
            if intersects {
                return Some(true);
            }
        }
        Some(false)
    }
}
symmetric_intersects_impl!(Coord<T>, Geometry<T>);
symmetric_intersects_impl!(Line<T>, Geometry<T>);
symmetric_intersects_impl!(LineString<T>, Geometry<T>);
symmetric_intersects_impl!(Rect<T>, Geometry<T>);
symmetric_intersects_impl!(Triangle<T>, Geometry<T>);
symmetric_intersects_impl!(Polygon<T>, Geometry<T>);

impl<T, G> Intersects<G> for GeometryCollection<T>
where
    T: CoordNum,
    Geometry<T>: Intersects<G>,
    G: BoundingRect<T>,
{
    fn intersects(&self, rhs: &G) -> bool {
        if has_disjoint_bboxes(self, rhs) {
            return false;
        }
        self.iter().any(|geom| geom.intersects(rhs))
    }
}
symmetric_intersects_impl!(Coord<T>, GeometryCollection<T>);
symmetric_intersects_impl!(Line<T>, GeometryCollection<T>);
symmetric_intersects_impl!(LineString<T>, GeometryCollection<T>);
symmetric_intersects_impl!(Rect<T>, GeometryCollection<T>);
symmetric_intersects_impl!(Triangle<T>, GeometryCollection<T>);
symmetric_intersects_impl!(Polygon<T>, GeometryCollection<T>);
