use super::*;
use crate::geometry::*;
use crate::{coord, line_string, polygon};

#[test]
fn test_zero_points() {
    let mut v: Vec<Coord<i64>> = vec![];
    let correct = vec![];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_zero_points_include_on_hull() {
    let mut v: Vec<Coord<i64>> = vec![];
    let correct = vec![];
    let res = trivial_hull(&mut v, true);
    assert_eq!(res.0, correct);
}

#[test]
fn test_one_point() {
    let mut v = vec![coord! { x: 0, y: 0 }];
    let correct = vec![coord! { x: 0, y: 0 }, coord! { x: 0, y: 0 }];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_one_point_include_on_hull() {
    let mut v = vec![coord! { x: 0, y: 0 }];
    let correct = vec![coord! { x: 0, y: 0 }, coord! { x: 0, y: 0 }];
    let res = trivial_hull(&mut v, true);
    assert_eq!(res.0, correct);
}

#[test]
fn test_two_points() {
    let mut v = vec![coord! { x: 0, y: 0 }, coord! { x: 1, y: 1 }];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_two_points_include_on_hull() {
    let mut v = vec![coord! { x: 0, y: 0 }, coord! { x: 1, y: 1 }];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, true);
    assert_eq!(res.0, correct);
}

#[test]
fn test_two_points_duplicated() {
    let mut v = vec![coord! { x: 0, y: 0 }, coord! { x: 0, y: 0 }];
    let correct = vec![coord! { x: 0, y: 0 }, coord! { x: 0, y: 0 }];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_two_points_duplicated_include_on_hull() {
    let mut v = vec![coord! { x: 0, y: 0 }, coord! { x: 0, y: 0 }];
    let correct = vec![coord! { x: 0, y: 0 }, coord! { x: 0, y: 0 }];
    let res = trivial_hull(&mut v, true);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_points_ccw() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 0 },
        coord! { x: 1, y: 1 },
    ];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_points_cw() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 1, y: 0 },
    ];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_points_two_duplicated() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_points_two_duplicated_include_on_hull() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, true);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_points_duplicated() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 0, y: 0 },
        coord! { x: 0, y: 0 },
    ];
    let correct = vec![coord! { x: 0, y: 0 }, coord! { x: 0, y: 0 }];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_points_duplicated_include_on_hull() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 0, y: 0 },
        coord! { x: 0, y: 0 },
    ];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 0, y: 0 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, true);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_collinear_points() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 2, y: 2 },
    ];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 2, y: 2 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, false);
    assert_eq!(res.0, correct);
}

#[test]
fn test_three_collinear_points_include_on_hull() {
    let mut v = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 2, y: 2 },
    ];
    let correct = vec![
        coord! { x: 0, y: 0 },
        coord! { x: 1, y: 1 },
        coord! { x: 2, y: 2 },
        coord! { x: 0, y: 0 },
    ];
    let res = trivial_hull(&mut v, true);
    assert_eq!(res.0, correct);
}

#[test]
fn convex_hull_multipoint_test() {
    let v = vec![
        Point::new(0, 10),
        Point::new(1, 1),
        Point::new(10, 0),
        Point::new(1, -1),
        Point::new(0, -10),
        Point::new(-1, -1),
        Point::new(-10, 0),
        Point::new(-1, 1),
        Point::new(0, 10),
    ];
    let mp = MultiPoint::new(v);
    let correct = vec![
        Coord::from((0, -10)),
        Coord::from((10, 0)),
        Coord::from((0, 10)),
        Coord::from((-10, 0)),
        Coord::from((0, -10)),
    ];
    let res = mp.convex_hull();
    assert_eq!(res.exterior().0, correct);
}
#[test]
fn convex_hull_linestring_test() {
    let mp = line_string![
        (x: 0.0, y: 10.0),
        (x: 1.0, y: 1.0),
        (x: 10.0, y: 0.0),
        (x: 1.0, y: -1.0),
        (x: 0.0, y: -10.0),
        (x: -1.0, y: -1.0),
        (x: -10.0, y: 0.0),
        (x: -1.0, y: 1.0),
        (x: 0.0, y: 10.0),
    ];
    let correct = vec![
        Coord::from((0.0, -10.0)),
        Coord::from((10.0, 0.0)),
        Coord::from((0.0, 10.0)),
        Coord::from((-10.0, 0.0)),
        Coord::from((0.0, -10.0)),
    ];
    let res = mp.convex_hull();
    assert_eq!(res.exterior().0, correct);
}
#[test]
fn convex_hull_multilinestring_test() {
    let v1 = line_string![(x: 0.0, y: 0.0), (x: 1.0, y: 10.0)];
    let v2 = line_string![(x: 1.0, y: 10.0), (x: 2.0, y: 0.0), (x: 3.0, y: 1.0)];
    let mls = MultiLineString::new(vec![v1, v2]);
    let correct = vec![
        Coord::from((2.0, 0.0)),
        Coord::from((3.0, 1.0)),
        Coord::from((1.0, 10.0)),
        Coord::from((0.0, 0.0)),
        Coord::from((2.0, 0.0)),
    ];
    let res = mls.convex_hull();
    assert_eq!(res.exterior().0, correct);
}
#[test]
fn convex_hull_multipolygon_test() {
    let p1 = polygon![(x: 0.0, y: 0.0), (x: 1.0, y: 10.0), (x: 2.0, y: 0.0), (x: 0.0, y: 0.0)];
    let p2 = polygon![(x: 3.0, y: 0.0), (x: 4.0, y: 10.0), (x: 5.0, y: 0.0), (x: 3.0, y: 0.0)];
    let mp = MultiPolygon::new(vec![p1, p2]);
    let correct = vec![
        Coord::from((5.0, 0.0)),
        Coord::from((4.0, 10.0)),
        Coord::from((1.0, 10.0)),
        Coord::from((0.0, 0.0)),
        Coord::from((5.0, 0.0)),
    ];
    let res = mp.convex_hull();
    assert_eq!(res.exterior().0, correct);
}

#[test]
fn collection() {
    let collection = GeometryCollection(vec![
        Point::new(0.0, 0.0).into(),
        Triangle::new(
            coord! { x: 1.0, y: 0.0},
            coord! { x: 4.0, y: 0.0},
            coord! { x: 4.0, y: 4.0 },
        )
        .into(),
    ]);

    let convex_hull = collection.convex_hull();
    assert_eq!(
        convex_hull,
        polygon![
            coord! { x: 4.0, y: 0.0 },
            coord! { x: 4.0, y: 4.0 },
            coord! { x: 0.0, y: 0.0 }
        ]
    );
}

#[test]
fn convex_hull_with_nan_does_not_panic() {
    let pts = MultiPoint::new(vec![
        Point::new(0.0, 0.0),
        Point::new(f64::NAN, 1.0),
        Point::new(1.0, 1.0),
    ]);
    let _ = pts.convex_hull();
}

#[test]
fn convex_hull_of_polygon_slice() {
    let polygon1 = polygon![
        coord! { x: 0.0, y: 0.0 },
        coord! { x: 1.0, y: 0.0 },
        coord! { x: 0.0, y: 1.0 },
    ];
    let polygon2 = polygon![
        coord! { x: 3.0, y: 3.0 },
        coord! { x: 4.0, y: 3.0 },
        coord! { x: 4.0, y: 4.0 },
    ];
    let expected = MultiPolygon::new(vec![polygon1.clone(), polygon2.clone()]).convex_hull();

    let polygons = [polygon1, polygon2];
    assert_eq!(polygons.as_slice().convex_hull(), expected);

    // A slice of references works too, through the `CoordsIter` impl for `&G`.
    let refs = [&polygons[0], &polygons[1]];
    assert_eq!(refs.as_slice().convex_hull(), expected);
}

/// Regression tests for large-magnitude coordinates, where naive
/// floating-point arithmetic inside QuickHull picks a wrong "farthest"
/// point and the two recursive partitions overlap, producing rings that
/// are not convex or that visit a coord twice (issue #1566).
mod hegel_props {
    use super::*;
    use crate::GeoNum;
    use crate::algorithm::kernels::{Kernel, Orientation};

    /// The hull must be a closed, counter-clockwise ring without repeated
    /// vertices that keeps every input point on or to the left of every
    /// edge, checked with the exact orientation kernel.
    fn assert_valid_ccw_hull<T: GeoNum>(points: &[Coord<T>], hull: &LineString<T>) {
        let ring = &hull.0;
        assert!(ring.len() >= 3, "hull ring too short: {:?}", ring);
        assert_eq!(ring[0], ring[ring.len() - 1], "hull ring must be closed");
        let open = &ring[0..ring.len() - 1];
        for (i, c) in open.iter().enumerate() {
            assert!(
                open[i + 1..].iter().all(|other| other != c),
                "hull visits {:?} more than once",
                c
            );
        }
        for edge in ring.windows(2) {
            for p in points {
                assert_ne!(
                    T::Ker::orient2d(edge[0], edge[1], *p),
                    Orientation::Clockwise,
                    "input point {:?} lies strictly right of hull edge {:?} -> {:?}",
                    p,
                    edge[0],
                    edge[1]
                );
            }
        }
        let n = open.len();
        for i in 0..n {
            let (a, b, c) = (open[i], open[(i + 1) % n], open[(i + 2) % n]);
            assert_ne!(
                T::Ker::orient2d(a, b, c),
                Orientation::Clockwise,
                "hull turns clockwise at {:?} (between {:?} and {:?})",
                b,
                a,
                c
            );
        }
    }

    #[test]
    fn pin_convex_hull_large_magnitude_coords() {
        // Reduced from issue #1566. The point (0,1) lies strictly inside
        // the triangle spanned by the other three points (exact orient2d
        // from (0,1): -1 and -63), so the hull is that triangle.
        let h = 9_150_170_671_525_436.0_f64;
        let mp = MultiPoint::new(vec![
            Point::new(0.0, 0.0),
            Point::new(-1.0, h),
            Point::new(63.0, 0.0),
            Point::new(0.0, 1.0),
        ]);
        let hull = mp.convex_hull();
        let expected = line_string![
            (x: 0.0, y: 0.0),
            (x: 63.0, y: 0.0),
            (x: -1.0, y: h),
            (x: 0.0, y: 0.0),
        ];
        assert_eq!(hull.exterior(), &expected);
    }

    #[test]
    fn pbt_convex_hull_contains_all_input_points() {
        // Deterministic pseudo-random sweep across coordinate magnitudes
        // (uses the crate's existing rand/rand_pcg dependencies).
        use rand::RngExt;
        use rand::SeedableRng;
        let mut rng = rand_pcg::Pcg32::seed_from_u64(0x6865_6765_6C);
        for scale in [1.0e0, 1.0e3, 1.0e6, 1.0e9, 1.0e12, 1.0e15, 1.0e16] {
            for _case in 0..100 {
                let n = 4 + rng.random_range(0..30);
                let points: Vec<Coord<f64>> = (0..n)
                    .map(|_| {
                        coord! {
                            x: rng.random_range(-scale..scale),
                            y: rng.random_range(-scale..scale),
                        }
                    })
                    .collect();
                let mp = MultiPoint::new(points.iter().map(|c| Point::from(*c)).collect());
                let hull = mp.convex_hull();
                assert_valid_ccw_hull(&points, hull.exterior());
            }
        }
    }
}
