use geo_types::{Coord, LineString};
use num_traits::Bounded;

use crate::{ConvexHull, CoordFloat, GeoFloat, GeoNum, IsConvex, Polygon, algorithm::CoordsIter};
/// Return the minimum bounding rectangle(MBR) of geometry
/// reference: <https://en.wikipedia.org/wiki/Minimum_bounding_box>
/// minimum rotated rect is the rectangle that can enclose all points given
/// and have smallest area of all enclosing rectangles
/// the rect can be any-oriented, not only axis-aligned.
///
/// # Examples
///
/// ```
/// use geo_types::{line_string, polygon, LineString, Polygon};
/// use geo::MinimumRotatedRect;
/// let poly: Polygon<f64> = polygon![(x: 3.3, y: 30.4), (x: 1.7, y: 24.6), (x: 13.4, y: 25.1), (x: 14.4, y: 31.0), (x:3.3, y:30.4)];
/// let mbr = MinimumRotatedRect::minimum_rotated_rect(&poly).unwrap();
/// assert_eq!(
///     mbr.exterior(),
///     &LineString::from(vec![
///         (1.6999999999999975, 24.6),
///         (1.450145836371588, 30.44658742890477),
///         (14.4, 31.0),
///         (14.64985416362841, 25.15341257109523),
///         (1.6999999999999975, 24.6),
///     ])
/// );
/// ```
pub trait MinimumRotatedRect<T> {
    type Scalar: GeoNum;
    fn minimum_rotated_rect(&self) -> Option<Polygon<Self::Scalar>>;
}

impl<T, G> MinimumRotatedRect<T> for G
where
    T: CoordFloat + GeoFloat + GeoNum,
    G: CoordsIter<Scalar = T>,
{
    type Scalar = T;

    fn minimum_rotated_rect(&self) -> Option<Polygon<Self::Scalar>> {
        let hull = ConvexHull::convex_hull(self);

        // We take unit vectors along and perpendicular to each edge, then use
        // them to build a rotation matrix and apply it to the convex hull,
        // keeping track of the best AABB found.
        //
        // See also the discussion at
        // https://gis.stackexchange.com/questions/22895/finding-minimum-area-rectangle-for-given-points/22934
        let mut min_area = <T as Bounded>::max_value();
        let mut best_edge = None;

        // Pick a hull vertex and translate it to the origin to improve precision
        let (_, vertices) = hull.exterior().0.split_last()?;
        let origin = *vertices.first()?;
        let (mut right, mut top, mut left) = (0, 0, 0);

        // Scanning is cheaper for small hulls. Nearly collinear inputs can
        // also produce a hull with backtracking edges that break the calipers.
        let use_calipers = vertices.len() > 16 && hull.exterior().is_strictly_ccw_convex();
        let scan_bounds = |ux: T, uy: T| {
            let (mut min_x, mut max_x) = (T::zero(), T::zero());
            let (mut min_y, mut max_y) = (T::zero(), T::zero());
            for &point in &vertices[1..] {
                let p = point - origin;
                let x = p.x * ux + p.y * uy;
                let y = -p.x * uy + p.y * ux;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            (min_x, max_x, min_y, max_y)
        };

        for (i, edge) in hull.exterior().lines().enumerate() {
            let (dx, dy) = edge.delta().x_y();
            let norm = dx.hypot(dy);
            if norm.is_zero() {
                continue;
            }
            let (ux, uy) = (dx / norm, dy / norm);

            let bounds = if use_calipers {
                let project_x = |p: Coord<T>| p.x * ux + p.y * uy;
                let project_y = |p: Coord<T>| -p.x * uy + p.y * ux;

                // Keep supports in CCW order even when rounding makes a nearly
                // collinear edge appear to project backwards.
                let end = i + vertices.len();
                right = right.max(i + 1);
                let max_x = project_x(support(vertices, &mut right, end, project_x) - origin);
                top = top.max(right);
                let max_y = project_y(support(vertices, &mut top, end, project_y) - origin);
                left = left.max(top);
                let left_point = support(vertices, &mut left, end, |d| -project_x(d));
                let min_x = project_x(left_point - origin);
                let min_y = project_y(edge.start - origin).min(project_y(edge.end - origin));
                (min_x, max_x, min_y, max_y)
            } else {
                scan_bounds(ux, uy)
            };

            let (min_x, max_x, min_y, max_y) = bounds;
            let area = (max_x - min_x) * (max_y - min_y);
            if area < min_area {
                min_area = area;
                best_edge = Some((ux, uy, bounds));
            }
        }

        let (dx, dy, bounds) = best_edge?;
        // Nearly tied support points can round differently when projected.
        // Recheck all vertices once for the winning orientation.
        let (min_x, max_x, min_y, max_y) = if use_calipers {
            scan_bounds(dx, dy)
        } else {
            bounds
        };
        let to_world = |x: T, y: T| Coord {
            x: x * dx + y * -dy + origin.x,
            y: x * dy + y * dx + origin.y,
        };

        let p1 = to_world(min_x, min_y);
        let p2 = to_world(min_x, max_y);
        let p3 = to_world(max_x, max_y);
        let p4 = to_world(max_x, min_y);
        Some(Polygon::new(
            LineString(vec![p1, p2, p3, p4, p1]),
            Vec::new(),
        ))
    }
}

// Compare adjacent displacements to avoid subtracting nearly equal projections.
fn support<T: CoordFloat>(
    vertices: &[Coord<T>],
    index: &mut usize,
    end: usize,
    project: impl Fn(Coord<T>) -> T,
) -> Coord<T> {
    // Indices span at most two laps. Wrap only for vertex lookups.
    let vertex = |i: usize| {
        vertices[if i < vertices.len() {
            i
        } else {
            i - vertices.len()
        }]
    };
    let mut current = vertex(*index);
    while *index < end {
        let next = vertex(*index + 1);
        if project(next - current) < T::zero() {
            break;
        }
        *index += 1;
        current = next;
    }
    current
}

#[cfg(test)]
mod test {
    use geo_types::{LineString, Polygon, line_string, polygon};

    use crate::{Area, BoundingRect, ConvexHull, MinimumRotatedRect, Point, Rotate};

    #[test]
    fn calipers_match_exhaustive_search() {
        for n in [17, 32, 127] {
            for scale in [1.0, 0.01] {
                let points: LineString<f64> = (0..n)
                    .map(|i| {
                        let angle = std::f64::consts::TAU * i as f64 / n as f64;
                        (angle.cos(), scale * angle.sin())
                    })
                    .collect();
                let hull = points
                    .convex_hull()
                    .rotate_around_point(37.0, Point::new(0., 0.));
                let rect = hull.minimum_rotated_rect().unwrap();

                // Align every edge with the x-axis and bound the entire hull.
                let expected = hull
                    .exterior()
                    .lines()
                    .map(|edge| {
                        let delta = edge.delta();
                        hull.rotate_around_point(
                            -delta.y.atan2(delta.x).to_degrees(),
                            edge.start.into(),
                        )
                        .bounding_rect()
                        .unwrap()
                        .unsigned_area()
                    })
                    .fold(f64::INFINITY, f64::min);
                assert_relative_eq!(rect.unsigned_area(), expected, epsilon = 1e-12);

                for edge in rect.exterior().lines() {
                    for point in hull.exterior().points() {
                        assert!(
                            Point::from(edge.start).cross_prod(edge.end.into(), point) <= 1e-12
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn subdividing_edges_preserves_minimum_area() {
        let polygon: Polygon<f64> = polygon![
            (x: 15.9, y: 19.7), (x: 7.7, y: 13.8), (x: 1.5, y: 5.8),
            (x: 0.7, y: 3.3), (x: 1.2, y: 1.1), (x: 9.6, y: 15.0),
        ];
        let ring = polygon
            .exterior()
            .lines()
            .flat_map(|edge| (0..20).map(move |i| edge.start + edge.delta() * (i as f64 / 20.0)))
            .collect();
        let subdivided = Polygon::new(ring, vec![]);
        let expected = polygon.minimum_rotated_rect().unwrap().unsigned_area();
        let actual = subdivided.minimum_rotated_rect().unwrap().unsigned_area();
        assert_relative_eq!(actual, expected, epsilon = 1e-12);
    }

    #[test]
    fn collinear_vertices_on_first_hull_edge() {
        // Rounding the translated circle to f32 leaves three collinear hull vertices.
        let circle: LineString<f32> = (0..55)
            .map(|i| {
                let angle = 0.9864936757853877 + std::f64::consts::TAU * i as f64 / 55.;
                ((1e6 + angle.cos()) as f32, (1e6 + angle.sin()) as f32)
            })
            .collect();
        let rect = circle.minimum_rotated_rect().unwrap();
        assert_eq!(rect.unsigned_area(), 4.);
    }

    #[test]
    fn degenerate_hulls() {
        assert!(
            LineString::<f64>::new(vec![])
                .minimum_rotated_rect()
                .is_none()
        );
        assert!(Point::new(1., 1.).minimum_rotated_rect().is_none());
        let line = LineString::from(vec![(1., 2.), (2., 4.), (3., 6.)]);
        assert_eq!(line.minimum_rotated_rect().unwrap().unsigned_area(), 0.);
    }

    #[test]
    fn returns_polygon_mbr() {
        let poly: Polygon<f64> = polygon![(x: 3.3, y: 30.4), (x: 1.7, y: 24.6), (x: 13.4, y: 25.1), (x: 14.4, y: 31.0),(x:3.3,y:30.4)];
        let mbr = MinimumRotatedRect::minimum_rotated_rect(&poly).unwrap();
        assert_eq!(
            mbr.exterior(),
            &LineString::from(vec![
                (1.6999999999999975, 24.6),
                (1.450145836371588, 30.44658742890477),
                (14.4, 31.0),
                (14.64985416362841, 25.15341257109523),
                (1.6999999999999975, 24.6),
            ])
        );
    }
    #[test]
    fn returns_linestring_mbr() {
        let poly: LineString<f64> = line_string![(x: 3.3, y: 30.4), (x: 1.7, y: 24.6), (x: 13.4, y: 25.1), (x: 14.4, y: 31.0)];
        let mbr = MinimumRotatedRect::minimum_rotated_rect(&poly).unwrap();
        assert_eq!(
            mbr.exterior(),
            &LineString::from(vec![
                (1.6999999999999975, 24.6),
                (1.450145836371588, 30.44658742890477),
                (14.4, 31.0),
                (14.64985416362841, 25.15341257109523),
                (1.6999999999999975, 24.6),
            ])
        );
    }
}
