use crate::GeoFloat;
use crate::algorithm::{CoordsIter, Distance, Euclidean};
use crate::geometry::{Coord, Line, LineString, MultiLineString, MultiPolygon, Polygon};

const LINE_STRING_INITIAL_MIN: usize = 2;
const POLYGON_INITIAL_MIN: usize = 4;

// Wrapper for the RDP algorithm, returning simplified points
fn rdp<T, I: Iterator<Item = Coord<T>>, const INITIAL_MIN: usize>(
    coords: I,
    epsilon: T,
) -> Vec<Coord<T>>
where
    T: GeoFloat,
{
    let coords: Vec<_> = coords.collect();
    if epsilon <= T::zero() {
        return coords;
    }
    calculate_rdp_indices::<T, INITIAL_MIN>(&coords, epsilon)
        .into_iter()
        .map(|i| coords[i])
        .collect()
}

// Ramer–Douglas–Peucker line simplification, returning the indices of the retained points.
//
// Segments are processed depth-first, left before right, using an explicit stack. Order matters:
// once culling a segment would leave fewer than `INITIAL_MIN` points, that segment is kept whole,
// so which segments get culled depends on the order they are visited in.
fn calculate_rdp_indices<T, const INITIAL_MIN: usize>(coords: &[Coord<T>], epsilon: T) -> Vec<usize>
where
    T: GeoFloat,
{
    let n = coords.len();
    if n < 3 || epsilon <= T::zero() {
        return (0..n).collect();
    }

    let mut out = Vec::new();
    let mut remaining = n;
    // Inclusive segments `first..=last`. Each emits every retained index except `last`,
    // which belongs to the next segment (or is pushed after the loop).
    let mut stack = vec![(0, n - 1)];
    while let Some((first, last)) = stack.pop() {
        if last - first < 2 {
            out.push(first);
            continue;
        }
        let line = Line::new(coords[first], coords[last]);
        let (farthest, distance) = (first + 1..last)
            .map(|i| (i, Euclidean.distance(coords[i], &line)))
            .fold(
                (first, T::zero()),
                |best, cur| if cur.1 >= best.1 { cur } else { best },
            );

        let interior = last - first - 1;
        if distance > epsilon {
            stack.push((farthest, last));
            stack.push((first, farthest));
        } else if remaining - interior < INITIAL_MIN {
            out.extend(first..last);
        } else {
            remaining -= interior;
            out.push(first);
        }
    }
    out.push(n - 1);
    out
}

/// Per-ring retained-index output for the index-returning simplification
/// methods (`simplify_idx`, `simplify_vw_idx`, `simplify_vw_preserve_idx`) when
/// applied to a `Polygon`. The exterior and interior ring indices are kept
/// distinct rather than flattened into a single `Vec<usize>`; each index is
/// relative to its own ring's coordinate sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolygonIndices {
    exterior: Vec<usize>,
    interiors: Vec<Vec<usize>>,
}

impl PolygonIndices {
    pub(crate) fn new(exterior: Vec<usize>, interiors: Vec<Vec<usize>>) -> Self {
        Self {
            exterior,
            interiors,
        }
    }

    /// The retained indices of the polygon's exterior ring, relative to the
    /// exterior ring's own coordinate sequence.
    pub fn exterior(&self) -> &[usize] {
        &self.exterior
    }

    /// The retained indices of the polygon's interior rings, one `Vec` per
    /// interior ring, each relative to its own ring's coordinate sequence.
    pub fn interiors(&self) -> &[Vec<usize>] {
        &self.interiors
    }
}

// Indices are relative to this ring's own coord sequence, not polygon-global.
fn rdp_indices<T, const INITIAL_MIN: usize>(ring: &LineString<T>, epsilon: T) -> Vec<usize>
where
    T: GeoFloat,
{
    calculate_rdp_indices::<_, INITIAL_MIN>(&ring.0, epsilon)
}

/// Simplifies a geometry.
///
/// The [Ramer–Douglas–Peucker
/// algorithm](https://en.wikipedia.org/wiki/Ramer–Douglas–Peucker_algorithm) simplifies a
/// linestring. Polygons are simplified by running the RDP algorithm on all their constituent
/// rings. This may result in invalid Polygons, and has no guarantee of preserving topology.
///
/// Multi* objects are simplified by simplifying all their constituent geometries individually.
///
/// A larger `epsilon` means being more aggressive about removing points with less concern for
/// maintaining the existing shape.
///
/// Specifically, points closer than `epsilon` distance from the simplified output may be
/// discarded.
///
/// An `epsilon` less than or equal to zero will return an unaltered version of the geometry.
pub trait Simplify<T, Epsilon = T> {
    /// The index-output type of [`Simplify::simplify_idx`], which varies by geometry.
    type IndexOutput;

    /// Returns the simplified representation of a geometry, using the [Ramer–Douglas–Peucker](https://en.wikipedia.org/wiki/Ramer–Douglas–Peucker_algorithm) algorithm
    ///
    /// # Examples
    ///
    /// ```
    /// use geo::Simplify;
    /// use geo::line_string;
    ///
    /// let line_string = line_string![
    ///     (x: 0.0, y: 0.0),
    ///     (x: 5.0, y: 4.0),
    ///     (x: 11.0, y: 5.5),
    ///     (x: 17.3, y: 3.2),
    ///     (x: 27.8, y: 0.1),
    /// ];
    ///
    /// let simplified = line_string.simplify(1.0);
    ///
    /// let expected = line_string![
    ///     (x: 0.0, y: 0.0),
    ///     (x: 5.0, y: 4.0),
    ///     (x: 11.0, y: 5.5),
    ///     (x: 27.8, y: 0.1),
    /// ];
    ///
    /// assert_eq!(expected, simplified)
    /// ```
    fn simplify(&self, epsilon: T) -> Self
    where
        T: GeoFloat;

    /// Returns the indices of the points retained by [`Simplify::simplify`],
    /// relative to the input geometry. [`Self::IndexOutput`] is `Vec<usize>` for
    /// `LineString`, `Vec<Vec<usize>>` for `MultiLineString`, [`PolygonIndices`]
    /// for `Polygon`, and `Vec<PolygonIndices>` for `MultiPolygon`.
    ///
    /// # Examples
    ///
    /// ```
    /// use geo::Simplify;
    /// use geo::line_string;
    ///
    /// let line_string = line_string![
    ///     (x: 0.0, y: 0.0),
    ///     (x: 5.0, y: 4.0),
    ///     (x: 11.0, y: 5.5),
    ///     (x: 17.3, y: 3.2),
    ///     (x: 27.8, y: 0.1),
    /// ];
    ///
    /// let indices = line_string.simplify_idx(1.0);
    ///
    /// assert_eq!(indices, vec![0_usize, 1, 2, 4]);
    /// ```
    fn simplify_idx(&self, epsilon: T) -> Self::IndexOutput
    where
        T: GeoFloat;
}

/// Simplifies a geometry, returning the retained _indices_ of the input.
///
/// This operation uses the [Ramer–Douglas–Peucker algorithm](https://en.wikipedia.org/wiki/Ramer–Douglas–Peucker_algorithm)
/// and does not guarantee that the returned geometry is valid.
///
/// A larger `epsilon` means being more aggressive about removing points with less concern for
/// maintaining the existing shape.
///
/// Specifically, points closer than `epsilon` distance from the simplified output may be
/// discarded.
///
/// An `epsilon` less than or equal to zero will return an unaltered version of the geometry.
#[deprecated(
    since = "0.34.0",
    note = "Please use the `simplify_idx` method from the `Simplify` trait instead"
)]
pub trait SimplifyIdx<T, Epsilon = T> {
    /// Returns the simplified indices of a geometry, using the [Ramer–Douglas–Peucker](https://en.wikipedia.org/wiki/Ramer–Douglas–Peucker_algorithm) algorithm
    ///
    /// # Examples
    ///
    /// ```
    /// #![allow(deprecated)]
    /// use geo::SimplifyIdx;
    /// use geo::line_string;
    ///
    /// let line_string = line_string![
    ///     (x: 0.0, y: 0.0),
    ///     (x: 5.0, y: 4.0),
    ///     (x: 11.0, y: 5.5),
    ///     (x: 17.3, y: 3.2),
    ///     (x: 27.8, y: 0.1),
    /// ];
    ///
    /// let simplified = line_string.simplify_idx(1.0);
    ///
    /// let expected = vec![
    ///     0_usize,
    ///     1_usize,
    ///     2_usize,
    ///     4_usize,
    /// ];
    ///
    /// assert_eq!(expected, simplified);
    /// ```
    fn simplify_idx(&self, epsilon: T) -> Vec<usize>
    where
        T: GeoFloat;
}

impl<T> Simplify<T> for LineString<T>
where
    T: GeoFloat,
{
    type IndexOutput = Vec<usize>;

    fn simplify(&self, epsilon: T) -> Self {
        LineString::from(rdp::<_, _, LINE_STRING_INITIAL_MIN>(
            self.coords_iter(),
            epsilon,
        ))
    }

    fn simplify_idx(&self, epsilon: T) -> Vec<usize> {
        rdp_indices::<_, LINE_STRING_INITIAL_MIN>(self, epsilon)
    }
}

#[allow(deprecated)]
impl<T> SimplifyIdx<T> for LineString<T>
where
    T: GeoFloat,
{
    fn simplify_idx(&self, epsilon: T) -> Vec<usize> {
        Simplify::simplify_idx(self, epsilon)
    }
}

impl<T> Simplify<T> for MultiLineString<T>
where
    T: GeoFloat,
{
    type IndexOutput = Vec<Vec<usize>>;

    fn simplify(&self, epsilon: T) -> Self {
        MultiLineString::new(self.iter().map(|l| l.simplify(epsilon)).collect())
    }

    fn simplify_idx(&self, epsilon: T) -> Vec<Vec<usize>> {
        self.iter()
            .map(|l| Simplify::simplify_idx(l, epsilon))
            .collect()
    }
}

impl<T> Simplify<T> for Polygon<T>
where
    T: GeoFloat,
{
    type IndexOutput = PolygonIndices;

    fn simplify(&self, epsilon: T) -> Self {
        Polygon::new(
            LineString::from(rdp::<_, _, POLYGON_INITIAL_MIN>(
                self.exterior().coords_iter(),
                epsilon,
            )),
            self.interiors()
                .iter()
                .map(|l| {
                    LineString::from(rdp::<_, _, POLYGON_INITIAL_MIN>(l.coords_iter(), epsilon))
                })
                .collect(),
        )
    }

    fn simplify_idx(&self, epsilon: T) -> PolygonIndices {
        PolygonIndices::new(
            rdp_indices::<_, POLYGON_INITIAL_MIN>(self.exterior(), epsilon),
            self.interiors()
                .iter()
                .map(|l| rdp_indices::<_, POLYGON_INITIAL_MIN>(l, epsilon))
                .collect(),
        )
    }
}

impl<T> Simplify<T> for MultiPolygon<T>
where
    T: GeoFloat,
{
    type IndexOutput = Vec<PolygonIndices>;

    fn simplify(&self, epsilon: T) -> Self {
        MultiPolygon::new(self.iter().map(|p| p.simplify(epsilon)).collect())
    }

    fn simplify_idx(&self, epsilon: T) -> Vec<PolygonIndices> {
        self.iter()
            .map(|p| Simplify::simplify_idx(p, epsilon))
            .collect()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{coord, line_string, polygon, wkt};

    // https://github.com/georust/geo/issues/1606
    #[test]
    fn simplify_keeps_a_far_vertex_at_large_coordinates() {
        for line_string in [
            wkt!(LINESTRING(0.0 -1e100, 0.0 0.0, 3.0 -0.0)),
            wkt!(LINESTRING(0.0 -1e200, 0.0 0.0, 3.0 -0.0)),
            wkt!(LINESTRING(0.0 -8.988465674311469e307, 0.0 0.0, 3.0 -0.0)),
        ] {
            // The middle vertex is 3.0 from the line between the other two.
            assert_eq!(line_string.simplify(2.0), line_string);
        }
    }

    #[test]
    fn recursion_test() {
        let input = [
            coord! { x: 8.0, y: 100.0 },
            coord! { x: 9.0, y: 100.0 },
            coord! { x: 12.0, y: 100.0 },
        ];
        let actual = rdp::<_, _, 2>(input.into_iter(), 1.0);
        let expected = [coord! { x: 8.0, y: 100.0 }, coord! { x: 12.0, y: 100.0 }];
        assert_eq!(actual, expected);
    }

    #[test]
    fn rdp_test() {
        let vec = vec![
            coord! { x: 0.0, y: 0.0 },
            coord! { x: 5.0, y: 4.0 },
            coord! { x: 11.0, y: 5.5 },
            coord! { x: 17.3, y: 3.2 },
            coord! { x: 27.8, y: 0.1 },
        ];
        let compare = vec![
            coord! { x: 0.0, y: 0.0 },
            coord! { x: 5.0, y: 4.0 },
            coord! { x: 11.0, y: 5.5 },
            coord! { x: 27.8, y: 0.1 },
        ];
        let simplified = rdp::<_, _, 2>(vec.into_iter(), 1.0);
        assert_eq!(simplified, compare);
    }
    #[test]
    fn rdp_test_empty_linestring() {
        let vec = Vec::new();
        let compare = Vec::new();
        let simplified = rdp::<_, _, 2>(vec.into_iter(), 1.0);
        assert_eq!(simplified, compare);
    }

    #[test]
    fn rdp_test_one_point_linestring() {
        let vec = vec![coord! { x: 27.8, y: 0.1 }];
        let compare = vec![coord! { x: 27.8, y: 0.1 }];
        let simplified = rdp::<_, _, 2>(vec.into_iter(), 1.0);
        assert_eq!(simplified, compare);
    }

    #[test]
    fn rdp_test_two_point_linestring() {
        let vec = vec![coord! { x: 0.0, y: 0.0 }, coord! { x: 27.8, y: 0.1 }];
        let compare = vec![coord! { x: 0.0, y: 0.0 }, coord! { x: 27.8, y: 0.1 }];
        let simplified = rdp::<_, _, 2>(vec.into_iter(), 1.0);
        assert_eq!(simplified, compare);
    }

    #[test]
    fn multilinestring() {
        let mline = MultiLineString::new(vec![LineString::from(vec![
            (0.0, 0.0),
            (5.0, 4.0),
            (11.0, 5.5),
            (17.3, 3.2),
            (27.8, 0.1),
        ])]);

        let mline2 = mline.simplify(1.0);

        assert_eq!(
            mline2,
            MultiLineString::new(vec![LineString::from(vec![
                (0.0, 0.0),
                (5.0, 4.0),
                (11.0, 5.5),
                (27.8, 0.1),
            ])])
        );
    }

    #[test]
    fn polygon() {
        let poly = polygon![
            (x: 0., y: 0.),
            (x: 0., y: 10.),
            (x: 5., y: 11.),
            (x: 10., y: 10.),
            (x: 10., y: 0.),
            (x: 0., y: 0.),
        ];

        let poly2 = poly.simplify(2.);

        assert_eq!(
            poly2,
            polygon![
                (x: 0., y: 0.),
                (x: 0., y: 10.),
                (x: 10., y: 10.),
                (x: 10., y: 0.),
                (x: 0., y: 0.),
            ],
        );
    }

    #[test]
    fn multipolygon() {
        let mpoly = MultiPolygon::new(vec![polygon![
            (x: 0., y: 0.),
            (x: 0., y: 10.),
            (x: 5., y: 11.),
            (x: 10., y: 10.),
            (x: 10., y: 0.),
            (x: 0., y: 0.),
        ]]);

        let mpoly2 = mpoly.simplify(2.);

        assert_eq!(
            mpoly2,
            MultiPolygon::new(vec![polygon![
                (x: 0., y: 0.),
                (x: 0., y: 10.),
                (x: 10., y: 10.),
                (x: 10., y: 0.),
                (x: 0., y: 0.)
            ]]),
        );
    }

    #[test]
    fn simplify_negative_epsilon() {
        let ls = line_string![
            (x: 0., y: 0.),
            (x: 0., y: 10.),
            (x: 5., y: 11.),
            (x: 10., y: 10.),
            (x: 10., y: 0.),
        ];
        let simplified = ls.simplify(-1.0);
        assert_eq!(ls, simplified);
    }

    #[test]
    fn simplify_idx_negative_epsilon() {
        let ls = line_string![
            (x: 0., y: 0.),
            (x: 0., y: 10.),
            (x: 5., y: 11.),
            (x: 10., y: 10.),
            (x: 10., y: 0.),
        ];
        let indices = Simplify::simplify_idx(&ls, -1.0);
        assert_eq!(vec![0usize, 1, 2, 3, 4], indices);
    }

    // https://github.com/georust/geo/issues/142
    #[test]
    fn simplify_line_string_polygon_initial_min() {
        let ls = line_string![
            ( x: 1.4324054e-16, y: 1.4324054e-16 ),
            ( x: 1.4324054e-16, y: 1.4324054e-16 ),
            ( x: -5.9730447e26, y: 1.5590374e-27 ),
            ( x: 1.4324054e-16, y: 1.4324054e-16 ),
        ];
        let epsilon: f64 = 3.46e-43;

        // LineString result should be three coordinates
        let result = ls.simplify(epsilon);
        assert_eq!(
            line_string![
                ( x: 1.4324054e-16, y: 1.4324054e-16 ),
                ( x: -5.9730447e26, y: 1.5590374e-27 ),
                ( x: 1.4324054e-16, y: 1.4324054e-16 ),
            ],
            result
        );

        // Polygon result should be five coordinates
        let result = Polygon::new(ls, vec![]).simplify(epsilon);
        assert_eq!(
            polygon![
                ( x: 1.4324054e-16, y: 1.4324054e-16 ),
                ( x: 1.4324054e-16, y: 1.4324054e-16 ),
                ( x: -5.9730447e26, y: 1.5590374e-27 ),
                ( x: 1.4324054e-16, y: 1.4324054e-16 ),
            ],
            result,
        );
    }

    // https://github.com/georust/geo/issues/995
    #[test]
    fn dont_oversimplify() {
        let unsimplified = line_string![
            (x: 0.0, y: 0.0),
            (x: 5.0, y: 4.0),
            (x: 11.0, y: 5.5),
            (x: 17.3, y: 3.2),
            (x: 27.8, y: 0.1)
        ];
        let actual = unsimplified.simplify(30.0);
        let expected = line_string![
            (x: 0.0, y: 0.0),
            (x: 27.8, y: 0.1)
        ];
        assert_eq!(actual, expected);
    }
}
