use crate::GeoFloat;
use crate::geometry::{Coord, LineString, MultiLineString, MultiPolygon, Polygon};
use i_overlay::i_float::float::compatible::FloatPointCompatible;
use i_overlay::i_float::float::number::FloatNumber;
use i_overlay::i_shape::source::float::resource::ShapeResource;
use num_traits::FromPrimitive;
use std::slice;

/// A geometry coordinate scalar suitable for performing geometric boolean operations.
pub trait BoolOpsNum: GeoFloat + FloatNumber + FromPrimitive {}
impl<T: GeoFloat + FloatNumber + FromPrimitive> BoolOpsNum for T {}

/// New type for `Coord` that implements `FloatPointCompatible` for `BoolOpsNum` to
/// circumvent orphan rule, since Coord is defined in geo_types.
#[derive(Copy, Clone, Debug)]
#[repr(transparent)]
pub struct BoolOpsCoord<T: BoolOpsNum>(pub Coord<T>);

impl<T: BoolOpsNum> BoolOpsCoord<T> {
    pub fn cast(coords: &[Coord<T>]) -> &[Self] {
        // SAFETY: TODO
        unsafe { &*(coords as *const [Coord<T>] as *const [Self]) }
    }
}

impl<T: BoolOpsNum> From<Coord<T>> for BoolOpsCoord<T> {
    fn from(value: Coord<T>) -> Self {
        Self(value)
    }
}

impl<T: BoolOpsNum> From<BoolOpsCoord<T>> for Coord<T> {
    fn from(value: BoolOpsCoord<T>) -> Self {
        value.0
    }
}

impl<T: BoolOpsNum> FloatPointCompatible for BoolOpsCoord<T> {
    type Scalar = T;

    fn from_xy(x: T, y: T) -> Self {
        Self(Coord { x, y })
    }

    fn x(&self) -> T {
        self.0.x
    }

    fn y(&self) -> T {
        self.0.y
    }
}

#[derive(Debug)]
pub struct BoolOpsPolygon<'a, T: BoolOpsNum>(pub &'a Polygon<T>);

impl<'a, T: BoolOpsNum> From<&'a Polygon<T>> for BoolOpsPolygon<'a, T> {
    fn from(polygon: &'a Polygon<T>) -> Self {
        Self(polygon)
    }
}

impl<'a, T: BoolOpsNum> ShapeResource<BoolOpsCoord<T>> for BoolOpsPolygon<'a, T> {
    type ResourceIter<'b>
        = BoolOpsPolygonIter<'b, T>
    where
        Self: 'b;

    fn iter_paths(&self) -> Self::ResourceIter<'_> {
        BoolOpsPolygonIter::new(self.0)
    }
}

#[derive(Debug)]
pub struct BoolOpsMultiPolygon<'a, T: BoolOpsNum>(pub &'a MultiPolygon<T>);

impl<'a, T: BoolOpsNum> From<&'a MultiPolygon<T>> for BoolOpsMultiPolygon<'a, T> {
    fn from(multi_polygon: &'a MultiPolygon<T>) -> Self {
        Self(multi_polygon)
    }
}

impl<'a, T: BoolOpsNum> ShapeResource<BoolOpsCoord<T>> for BoolOpsMultiPolygon<'a, T> {
    type ResourceIter<'b>
        = BoolOpsMultiPolygonIter<'b, T>
    where
        Self: 'b;

    fn iter_paths(&self) -> Self::ResourceIter<'_> {
        BoolOpsMultiPolygonIter::new(self.0)
    }
}

#[derive(Debug)]
pub struct BoolOpsMultiLineString<'a, T: BoolOpsNum>(pub &'a MultiLineString<T>);

impl<'a, T: BoolOpsNum> ShapeResource<BoolOpsCoord<T>> for BoolOpsMultiLineString<'a, T> {
    type ResourceIter<'b>
        = BoolOpsMultiLineStringIter<'b, T>
    where
        Self: 'b;

    fn iter_paths(&self) -> Self::ResourceIter<'_> {
        BoolOpsMultiLineStringIter::new(self.0)
    }
}

#[derive(Debug)]
pub struct BoolOpsFlatten<'a, R>(pub &'a [R]);

impl<'a, T: BoolOpsNum, R: ShapeResource<BoolOpsCoord<T>>> ShapeResource<BoolOpsCoord<T>>
    for BoolOpsFlatten<'a, R>
{
    type ResourceIter<'b>
        = BoolOpsFlattenIter<'b, T, R>
    where
        T: 'b,
        Self: 'b;

    fn iter_paths(&self) -> Self::ResourceIter<'_> {
        BoolOpsFlattenIter::new(self.0)
    }
}

#[derive(Debug)]
pub enum BoolOpsPolygonIter<'a, T: BoolOpsNum> {
    Exterior {
        polygon: &'a Polygon<T>,
    },
    Interiors {
        iter: slice::Iter<'a, LineString<T>>,
    },
}

impl<'a, T: BoolOpsNum> BoolOpsPolygonIter<'a, T> {
    fn new(polygon: &'a Polygon<T>) -> Self {
        Self::Exterior { polygon }
    }
}

impl<'a, T: BoolOpsNum> Default for BoolOpsPolygonIter<'a, T> {
    fn default() -> Self {
        Self::Interiors {
            iter: Default::default(),
        }
    }
}

impl<'a, T: BoolOpsNum + 'a> Iterator for BoolOpsPolygonIter<'a, T> {
    type Item = &'a [BoolOpsCoord<T>];

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Exterior { polygon } => {
                let path = ring_as_path(polygon.exterior());

                *self = Self::Interiors {
                    iter: polygon.interiors().iter(),
                };

                Some(path)
            }
            Self::Interiors { iter } => {
                let interior = iter.next()?;

                Some(ring_as_path(interior))
            }
        }
    }
}

#[derive(Debug)]
pub struct BoolOpsMultiPolygonIter<'a, T: BoolOpsNum> {
    current: BoolOpsPolygonIter<'a, T>,
    rest: slice::Iter<'a, Polygon<T>>,
}

impl<'a, T: BoolOpsNum> BoolOpsMultiPolygonIter<'a, T> {
    fn new(multi_polygon: &'a MultiPolygon<T>) -> Self {
        Self {
            current: Default::default(),
            rest: multi_polygon.0.iter(),
        }
    }
}

impl<'a, T: BoolOpsNum> Iterator for BoolOpsMultiPolygonIter<'a, T> {
    type Item = &'a [BoolOpsCoord<T>];

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.current.next() {
                Some(path) => return Some(path),
                None => {
                    let next = self.rest.next()?;

                    self.current = BoolOpsPolygonIter::new(next);
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct BoolOpsMultiLineStringIter<'a, T: BoolOpsNum> {
    iter: slice::Iter<'a, LineString<T>>,
}

impl<'a, T: BoolOpsNum> BoolOpsMultiLineStringIter<'a, T> {
    fn new(multi_line_string: &'a MultiLineString<T>) -> Self {
        Self {
            iter: multi_line_string.0.iter(),
        }
    }
}

impl<'a, T: BoolOpsNum> Iterator for BoolOpsMultiLineStringIter<'a, T> {
    type Item = &'a [BoolOpsCoord<T>];

    fn next(&mut self) -> Option<Self::Item> {
        let next = self.iter.next()?;

        Some(BoolOpsCoord::cast(&next.0))
    }
}

#[derive(Debug)]
pub struct BoolOpsFlattenIter<'a, T: BoolOpsNum + 'a, R: ShapeResource<BoolOpsCoord<T>>> {
    current: Option<R::ResourceIter<'a>>,
    rest: slice::Iter<'a, R>,
}

impl<'a, T: BoolOpsNum, R: ShapeResource<BoolOpsCoord<T>>> BoolOpsFlattenIter<'a, T, R> {
    fn new(shapes: &'a [R]) -> Self {
        Self {
            current: None,
            rest: shapes.iter(),
        }
    }
}

impl<'a, T: BoolOpsNum, R: ShapeResource<BoolOpsCoord<T>>> Iterator
    for BoolOpsFlattenIter<'a, T, R>
{
    type Item = &'a [BoolOpsCoord<T>];

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(current) = &mut self.current
                && let Some(path) = current.next()
            {
                return Some(path);
            }

            let next = self.rest.next()?;

            self.current = Some(next.iter_paths());
        }
    }
}

fn ring_as_path<T: BoolOpsNum>(line_string: &LineString<T>) -> &[BoolOpsCoord<T>] {
    let coords = &line_string.0;

    if coords.is_empty() {
        return &[];
    }

    // In `geo`, polygon rings are explicitly closed line strings — their last coordinate is the same as their first coordinate.
    // However in `i_overlay`, shape paths are implicitly closed, so we skip the last coordinate.
    let coords = &coords[..coords.len() - 1];

    BoolOpsCoord::cast(coords)
}

pub fn multi_polygon_from_shapes<T: BoolOpsNum>(
    shapes: Vec<Vec<Vec<BoolOpsCoord<T>>>>,
) -> MultiPolygon<T> {
    MultiPolygon(shapes.into_iter().map(polygon_from_shape).collect())
}

pub fn polygon_from_shape<T: BoolOpsNum>(shape: Vec<Vec<BoolOpsCoord<T>>>) -> Polygon<T> {
    let mut rings = shape.into_iter().map(|path| {
        let mut line_string = line_string_from_path(path);
        line_string.close();
        line_string
    });

    let exterior = rings.next().unwrap_or_else(LineString::empty);
    let interiors = rings.collect();

    Polygon::new(exterior, interiors)
}

pub fn multi_line_string_from_paths<T: BoolOpsNum>(
    paths: Vec<Vec<BoolOpsCoord<T>>>,
) -> MultiLineString<T> {
    MultiLineString(paths.into_iter().map(line_string_from_path).collect())
}

pub fn line_string_from_path<T: BoolOpsNum>(path: Vec<BoolOpsCoord<T>>) -> LineString<T> {
    LineString(path.into_iter().map(Into::into).collect())
}

#[cfg(test)]
mod tests {
    use geo_types::polygon;

    use crate::algorithm::{BooleanOps, Relate, Winding};
    use crate::geometry::{MultiPolygon, Polygon};
    use crate::winding_order::WindingOrder;
    use crate::wkt;

    #[test]
    // see https://github.com/georust/geo/issues/1309
    fn test_winding_order() {
        let poly1 = polygon!((x: 0.0, y: 0.0), (x: 1.0, y: 0.0), (x: 1.0, y: 1.0));
        assert!(matches!(
            poly1.exterior().winding_order(),
            Some(WindingOrder::CounterClockwise)
        ));

        {
            let union = poly1.union(&polygon!());
            assert_eq!(union.0.len(), 1);

            let union = &union[0];
            assert!(matches!(
                union.exterior().winding_order(),
                Some(WindingOrder::CounterClockwise)
            ));
        }
        {
            let intersection = poly1.intersection(&poly1);
            assert_eq!(intersection.0.len(), 1);

            let intersection = &intersection[0];
            assert!(matches!(
                intersection.exterior().winding_order(),
                Some(WindingOrder::CounterClockwise)
            ));
        }

        let poly2 = polygon!((x: 0.0, y: 0.0), (x: 1.0, y: 1.0), (x: 0.0, y: 1.0));
        assert!(matches!(
            poly2.exterior().winding_order(),
            Some(WindingOrder::CounterClockwise)
        ));

        {
            let union = poly1.union(&poly2);
            assert_eq!(union.0.len(), 1);

            let union = &union[0];
            assert!(union.interiors().is_empty());
            assert!(matches!(
                union.exterior().winding_order(),
                Some(WindingOrder::CounterClockwise)
            ));
        }
    }

    #[test]
    fn two_empty_polygons() {
        let p1: Polygon = wkt!(POLYGON EMPTY);
        let p2: Polygon = wkt!(POLYGON EMPTY);
        assert_eq!(&p1.union(&p2), &wkt!(MULTIPOLYGON EMPTY));
        assert_eq!(&p1.intersection(&p2), &wkt!(MULTIPOLYGON EMPTY));
    }

    #[test]
    fn one_empty_polygon() {
        let p1: Polygon = wkt!(POLYGON((0.0 0.0,1.0 0.0,1.0 1.0,0.0 1.0,0.0 0.0)));
        let p2: Polygon = wkt!(POLYGON EMPTY);
        {
            let unioned = p1.union(&p2);
            let expected = MultiPolygon(vec![p1.clone()]);
            let im = unioned.relate(&expected);
            assert!(im.is_equal_topo());
        }
        assert_eq!(&p1.intersection(&p2), &wkt!(MULTIPOLYGON EMPTY));
    }
}
