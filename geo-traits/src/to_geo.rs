//! Convert structs that implement geo-traits to [geo-types] objects.
//!
//! Conversions are available both as extension traits (e.g. [`ToGeoGeometry`]) and as free
//! functions (e.g. [`try_to_geometry`]). The two are equivalent: each trait method forwards to
//! the free function of the same name.
//!
//! Prefer the free functions when converting from a type that is only known through generic
//! bounds, for example `<A as MyAccessor>::Item: GeometryTrait`. Resolving the recursive trait
//! impls for such projected types can overflow rustc's recursion limit (`E0275`), whereas the
//! free functions don't go through trait selection. See
//! <https://github.com/georust/geo/issues/1385>.

use geo_types::{
    Coord, CoordNum, Geometry, GeometryCollection, Line, LineString, MultiLineString, MultiPoint,
    MultiPolygon, Point, Polygon, Rect, Triangle,
};

use crate::{
    CoordTrait, GeometryCollectionTrait, GeometryTrait, GeometryType, LineStringTrait, LineTrait,
    MultiLineStringTrait, MultiPointTrait, MultiPolygonTrait, PointTrait, PolygonTrait, RectTrait,
    TriangleTrait,
};

/// Convert any coordinate to a [`Coord`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoCoord<T: CoordNum> {
    /// Convert to a geo_types [`Coord`].
    fn to_coord(&self) -> Coord<T>;
}

impl<T: CoordNum, G: CoordTrait<T = T>> ToGeoCoord<T> for G {
    fn to_coord(&self) -> Coord<T> {
        to_coord(self)
    }
}

/// Convert any coordinate to a [`Coord`].
///
/// Only the first two dimensions will be kept.
pub fn to_coord<T: CoordNum>(coord: &impl CoordTrait<T = T>) -> Coord<T> {
    Coord {
        x: coord.x(),
        y: coord.y(),
    }
}

/// Convert any Point to a [`Point`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoPoint<T: CoordNum> {
    /// Convert to a geo_types [`Point`].
    ///
    /// # Panics
    ///
    /// This will panic on an empty point.
    fn to_point(&self) -> Point<T> {
        self.try_to_point()
            .expect("geo-types does not support empty points.")
    }

    /// Convert to a geo_types [`Point`].
    ///
    /// Empty points will return `None`.
    fn try_to_point(&self) -> Option<Point<T>>;
}

impl<T: CoordNum, G: PointTrait<T = T>> ToGeoPoint<T> for G {
    fn try_to_point(&self) -> Option<Point<T>> {
        try_to_point(self)
    }
}

/// Convert any Point to a [`Point`].
///
/// Only the first two dimensions will be kept.
///
/// # Panics
///
/// This will panic on an empty point.
pub fn to_point<T: CoordNum>(point: &impl PointTrait<T = T>) -> Point<T> {
    try_to_point(point).expect("geo-types does not support empty points.")
}

/// Convert any Point to a [`Point`].
///
/// Only the first two dimensions will be kept. Empty points will return `None`.
pub fn try_to_point<T: CoordNum>(point: &impl PointTrait<T = T>) -> Option<Point<T>> {
    point.coord().map(|coord| Point(to_coord(&coord)))
}

/// Convert any LineString to a [`LineString`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoLineString<T: CoordNum> {
    /// Convert to a geo_types [`LineString`].
    fn to_line_string(&self) -> LineString<T>;
}

impl<T: CoordNum, G: LineStringTrait<T = T>> ToGeoLineString<T> for G {
    fn to_line_string(&self) -> LineString<T> {
        to_line_string(self)
    }
}

/// Convert any LineString to a [`LineString`].
///
/// Only the first two dimensions will be kept.
pub fn to_line_string<T: CoordNum>(line_string: &impl LineStringTrait<T = T>) -> LineString<T> {
    LineString::new(line_string.coords().map(|coord| to_coord(&coord)).collect())
}

/// Convert any Polygon to a [`Polygon`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoPolygon<T: CoordNum> {
    /// Convert to a geo_types [`Polygon`].
    fn to_polygon(&self) -> Polygon<T>;
}

impl<T: CoordNum, G: PolygonTrait<T = T>> ToGeoPolygon<T> for G {
    fn to_polygon(&self) -> Polygon<T> {
        to_polygon(self)
    }
}

/// Convert any Polygon to a [`Polygon`].
///
/// Only the first two dimensions will be kept.
pub fn to_polygon<T: CoordNum>(polygon: &impl PolygonTrait<T = T>) -> Polygon<T> {
    let exterior = if let Some(exterior) = polygon.exterior() {
        to_line_string(&exterior)
    } else {
        LineString::empty()
    };
    let interiors = polygon
        .interiors()
        .map(|interior| to_line_string(&interior))
        .collect();
    Polygon::new(exterior, interiors)
}

/// Convert any MultiPoint to a [`MultiPoint`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoMultiPoint<T: CoordNum> {
    /// Convert to a geo_types [`MultiPoint`].
    ///
    /// # Panics
    ///
    /// This will panic if any of the points contained in the MultiPoint are empty.
    fn to_multi_point(&self) -> MultiPoint<T> {
        self.try_to_multi_point()
            .expect("geo-types does not support MultiPoint containing empty points.")
    }

    /// Convert to a geo_types [`MultiPoint`].
    ///
    /// `None` will be returned if any of the points contained in the MultiPoint are empty.
    fn try_to_multi_point(&self) -> Option<MultiPoint<T>>;
}

impl<T: CoordNum, G: MultiPointTrait<T = T>> ToGeoMultiPoint<T> for G {
    fn try_to_multi_point(&self) -> Option<MultiPoint<T>> {
        try_to_multi_point(self)
    }
}

/// Convert any MultiPoint to a [`MultiPoint`].
///
/// Only the first two dimensions will be kept.
///
/// # Panics
///
/// This will panic if any of the points contained in the MultiPoint are empty.
pub fn to_multi_point<T: CoordNum>(multi_point: &impl MultiPointTrait<T = T>) -> MultiPoint<T> {
    try_to_multi_point(multi_point)
        .expect("geo-types does not support MultiPoint containing empty points.")
}

/// Convert any MultiPoint to a [`MultiPoint`].
///
/// Only the first two dimensions will be kept. `None` will be returned if any of the points
/// contained in the MultiPoint are empty.
pub fn try_to_multi_point<T: CoordNum>(
    multi_point: &impl MultiPointTrait<T = T>,
) -> Option<MultiPoint<T>> {
    let mut geo_points = Vec::with_capacity(multi_point.num_points());
    for point in multi_point.points() {
        // Return None if any points are empty
        geo_points.push(try_to_point(&point)?);
    }
    Some(MultiPoint::new(geo_points))
}

/// Convert any MultiLineString to a [`MultiLineString`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoMultiLineString<T: CoordNum> {
    /// Convert to a geo_types [`MultiLineString`].
    fn to_multi_line_string(&self) -> MultiLineString<T>;
}

impl<T: CoordNum, G: MultiLineStringTrait<T = T>> ToGeoMultiLineString<T> for G {
    fn to_multi_line_string(&self) -> MultiLineString<T> {
        to_multi_line_string(self)
    }
}

/// Convert any MultiLineString to a [`MultiLineString`].
///
/// Only the first two dimensions will be kept.
pub fn to_multi_line_string<T: CoordNum>(
    multi_line_string: &impl MultiLineStringTrait<T = T>,
) -> MultiLineString<T> {
    MultiLineString::new(
        multi_line_string
            .line_strings()
            .map(|line_string| to_line_string(&line_string))
            .collect(),
    )
}

/// Convert any MultiPolygon to a [`MultiPolygon`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoMultiPolygon<T: CoordNum> {
    /// Convert to a geo_types [`MultiPolygon`].
    fn to_multi_polygon(&self) -> MultiPolygon<T>;
}

impl<T: CoordNum, G: MultiPolygonTrait<T = T>> ToGeoMultiPolygon<T> for G {
    fn to_multi_polygon(&self) -> MultiPolygon<T> {
        to_multi_polygon(self)
    }
}

/// Convert any MultiPolygon to a [`MultiPolygon`].
///
/// Only the first two dimensions will be kept.
pub fn to_multi_polygon<T: CoordNum>(
    multi_polygon: &impl MultiPolygonTrait<T = T>,
) -> MultiPolygon<T> {
    MultiPolygon::new(
        multi_polygon
            .polygons()
            .map(|polygon| to_polygon(&polygon))
            .collect(),
    )
}

/// Convert any Rect to a [`Rect`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoRect<T: CoordNum> {
    /// Convert to a geo_types [`Rect`].
    fn to_rect(&self) -> Rect<T>;
}

impl<T: CoordNum, G: RectTrait<T = T>> ToGeoRect<T> for G {
    fn to_rect(&self) -> Rect<T> {
        to_rect(self)
    }
}

/// Convert any Rect to a [`Rect`].
///
/// Only the first two dimensions will be kept.
pub fn to_rect<T: CoordNum>(rect: &impl RectTrait<T = T>) -> Rect<T> {
    Rect::new(to_coord(&rect.min()), to_coord(&rect.max()))
}

/// Convert any Line to a [`Line`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoLine<T: CoordNum> {
    /// Convert to a geo_types [`Line`].
    fn to_line(&self) -> Line<T>;
}

impl<T: CoordNum, G: LineTrait<T = T>> ToGeoLine<T> for G {
    fn to_line(&self) -> Line<T> {
        to_line(self)
    }
}

/// Convert any Line to a [`Line`].
///
/// Only the first two dimensions will be kept.
pub fn to_line<T: CoordNum>(line: &impl LineTrait<T = T>) -> Line<T> {
    Line::new(to_coord(&line.start()), to_coord(&line.end()))
}

/// Convert any Triangle to a [`Triangle`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoTriangle<T: CoordNum> {
    /// Convert to a geo_types [`Triangle`].
    fn to_triangle(&self) -> Triangle<T>;
}

impl<T: CoordNum, G: TriangleTrait<T = T>> ToGeoTriangle<T> for G {
    fn to_triangle(&self) -> Triangle<T> {
        to_triangle(self)
    }
}

/// Convert any Triangle to a [`Triangle`].
///
/// Only the first two dimensions will be kept.
pub fn to_triangle<T: CoordNum>(triangle: &impl TriangleTrait<T = T>) -> Triangle<T> {
    Triangle::new(
        to_coord(&triangle.first()),
        to_coord(&triangle.second()),
        to_coord(&triangle.third()),
    )
}

/// Convert any Geometry to a [`Geometry`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoGeometry<T: CoordNum> {
    /// Convert to a geo_types [`Geometry`].
    ///
    /// # Panics
    ///
    /// This will panic on an empty point or a MultiPoint containing empty points.
    fn to_geometry(&self) -> Geometry<T> {
        self.try_to_geometry().expect(
            "geo-types does not support empty point or a MultiPoint containing empty points.",
        )
    }

    /// Convert to a geo_types [`Geometry`].
    ///
    /// Empty Geometrys will return `None`.
    fn try_to_geometry(&self) -> Option<Geometry<T>>;
}

impl<T: CoordNum, G: GeometryTrait<T = T>> ToGeoGeometry<T> for G {
    fn try_to_geometry(&self) -> Option<Geometry<T>> {
        try_to_geometry(self)
    }
}

/// Convert any Geometry to a [`Geometry`].
///
/// Only the first two dimensions will be kept.
///
/// # Panics
///
/// This will panic on an empty point or a MultiPoint containing empty points.
pub fn to_geometry<T: CoordNum>(geometry: &impl GeometryTrait<T = T>) -> Geometry<T> {
    try_to_geometry(geometry)
        .expect("geo-types does not support empty point or a MultiPoint containing empty points.")
}

/// Convert any Geometry to a [`Geometry`].
///
/// Only the first two dimensions will be kept. This will return `None` for an empty point or a
/// MultiPoint containing empty points.
pub fn try_to_geometry<T: CoordNum>(geometry: &impl GeometryTrait<T = T>) -> Option<Geometry<T>> {
    use GeometryType::*;

    match geometry.as_type() {
        Point(geom) => try_to_point(geom).map(Geometry::Point),
        LineString(geom) => Some(Geometry::LineString(to_line_string(geom))),
        Polygon(geom) => Some(Geometry::Polygon(to_polygon(geom))),
        MultiPoint(geom) => try_to_multi_point(geom).map(Geometry::MultiPoint),
        MultiLineString(geom) => Some(Geometry::MultiLineString(to_multi_line_string(geom))),
        MultiPolygon(geom) => Some(Geometry::MultiPolygon(to_multi_polygon(geom))),
        GeometryCollection(geom) => {
            try_to_geometry_collection(geom).map(Geometry::GeometryCollection)
        }
        Rect(geom) => Some(Geometry::Rect(to_rect(geom))),
        Line(geom) => Some(Geometry::Line(to_line(geom))),
        Triangle(geom) => Some(Geometry::Triangle(to_triangle(geom))),
    }
}

/// Convert any GeometryCollection to a [`GeometryCollection`].
///
/// Only the first two dimensions will be kept.
pub trait ToGeoGeometryCollection<T: CoordNum> {
    /// Convert to a geo_types [`GeometryCollection`].
    ///
    /// # Panics
    ///
    /// This will panic on an empty point or a MultiPoint containing empty points.
    fn to_geometry_collection(&self) -> GeometryCollection<T> {
        self.try_to_geometry_collection()
            .expect("geo-types does not support empty GeometryCollections.")
    }

    /// Convert to a geo_types [`GeometryCollection`].
    ///
    /// This will return `None` for an empty point or a MultiPoint containing empty points.
    fn try_to_geometry_collection(&self) -> Option<GeometryCollection<T>>;
}

impl<T: CoordNum, G: GeometryCollectionTrait<T = T>> ToGeoGeometryCollection<T> for G {
    fn try_to_geometry_collection(&self) -> Option<GeometryCollection<T>> {
        try_to_geometry_collection(self)
    }
}

/// Convert any GeometryCollection to a [`GeometryCollection`].
///
/// Only the first two dimensions will be kept.
///
/// # Panics
///
/// This will panic on an empty point or a MultiPoint containing empty points.
pub fn to_geometry_collection<T: CoordNum>(
    geometry_collection: &impl GeometryCollectionTrait<T = T>,
) -> GeometryCollection<T> {
    try_to_geometry_collection(geometry_collection)
        .expect("geo-types does not support empty GeometryCollections.")
}

/// Convert any GeometryCollection to a [`GeometryCollection`].
///
/// Only the first two dimensions will be kept. This will return `None` for an empty point or a
/// MultiPoint containing empty points.
pub fn try_to_geometry_collection<T: CoordNum>(
    geometry_collection: &impl GeometryCollectionTrait<T = T>,
) -> Option<GeometryCollection<T>> {
    let mut geo_geometries = Vec::with_capacity(geometry_collection.num_geometries());
    for geom in geometry_collection.geometries() {
        // Return None if any geometries are empty
        geo_geometries.push(try_to_geometry(&geom)?);
    }
    Some(GeometryCollection::new_from(geo_geometries))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dimensions;
    use geo_types::wkt;

    /// Asserts that the free function and the trait method agree, and round-trip the input.
    macro_rules! assert_round_trip {
        ($geom:expr, $free_fn:ident, $method:ident) => {{
            let geom = $geom;
            assert_eq!($free_fn(&geom), geom);
            assert_eq!(geom.$method(), geom);
        }};
    }

    #[test]
    fn round_trip_each_type() {
        assert_round_trip!(wkt!(POINT(1. 2.)), to_point, to_point);
        assert_round_trip!(
            wkt!(LINESTRING(0. 0.,1. 1.,2. 0.)),
            to_line_string,
            to_line_string
        );
        assert_round_trip!(
            wkt!(POLYGON((0. 0.,10. 0.,10. 10.,0. 0.),(1. 1.,2. 1.,2. 2.,1. 1.))),
            to_polygon,
            to_polygon
        );
        assert_round_trip!(
            wkt!(MULTIPOINT(0. 0.,1. 1.)),
            to_multi_point,
            to_multi_point
        );
        assert_round_trip!(
            wkt!(MULTILINESTRING((0. 0.,1. 1.),(2. 2.,3. 3.))),
            to_multi_line_string,
            to_multi_line_string
        );
        assert_round_trip!(
            wkt!(MULTIPOLYGON(((0. 0.,1. 0.,1. 1.,0. 0.)),((5. 5.,6. 5.,6. 6.,5. 5.)))),
            to_multi_polygon,
            to_multi_polygon
        );
        assert_round_trip!(
            Rect::new(Coord { x: 0., y: 1. }, Coord { x: 2., y: 3. }),
            to_rect,
            to_rect
        );
        assert_round_trip!(
            Line::new(Coord { x: 0., y: 1. }, Coord { x: 2., y: 3. }),
            to_line,
            to_line
        );
        assert_round_trip!(
            Triangle::new(
                Coord { x: 0., y: 0. },
                Coord { x: 1., y: 0. },
                Coord { x: 0., y: 1. }
            ),
            to_triangle,
            to_triangle
        );
    }

    #[test]
    fn round_trip_nested_geometry_collection() {
        let inner = wkt!(GEOMETRYCOLLECTION(POINT(1. 2.),LINESTRING(0. 0.,1. 1.)));
        let outer: GeometryCollection<f64> = GeometryCollection::new_from(vec![
            Geometry::GeometryCollection(inner),
            Geometry::Rect(Rect::new(Coord { x: 0., y: 0. }, Coord { x: 1., y: 1. })),
            Geometry::Triangle(Triangle::new(
                Coord { x: 0., y: 0. },
                Coord { x: 1., y: 0. },
                Coord { x: 0., y: 1. },
            )),
            Geometry::Line(Line::new(Coord { x: 0., y: 0. }, Coord { x: 1., y: 1. })),
        ]);
        assert_round_trip!(
            outer.clone(),
            to_geometry_collection,
            to_geometry_collection
        );

        let geometry = Geometry::GeometryCollection(outer);
        assert_eq!(try_to_geometry(&geometry), Some(geometry.clone()));
        assert_round_trip!(geometry, to_geometry, to_geometry);
    }

    struct Xyz(f64, f64, f64);

    impl CoordTrait for Xyz {
        type T = f64;
        fn dim(&self) -> Dimensions {
            Dimensions::Xyz
        }
        fn x(&self) -> f64 {
            self.0
        }
        fn y(&self) -> f64 {
            self.1
        }
        fn nth_or_panic(&self, n: usize) -> f64 {
            [self.0, self.1, self.2][n]
        }
    }

    #[test]
    fn coord_drops_extra_dimensions() {
        let xyz = Xyz(1., 2., 3.);
        assert_eq!(to_coord(&xyz), Coord { x: 1., y: 2. });
        assert_eq!(xyz.to_coord(), Coord { x: 1., y: 2. });
        assert_eq!(to_coord(&(4., 5.)), Coord { x: 4., y: 5. });
    }
}
