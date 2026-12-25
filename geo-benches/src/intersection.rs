use criterion::{Criterion, criterion_group, criterion_main};
use geo::intersects::Intersects;
use geo::{
    LineString, MonotoneChainPolygon, MultiPolygon, Polygon, Rect, Translate, Triangle, wkt,
};

fn line_rect_intersection(c: &mut Criterion) {
    use geo::{Line, Rect, coord};

    c.bench_function("Line intersects Rect (end intersect)", |bencher| {
        let line = Line::new(coord! {x:0., y:0.}, coord! {x:10., y:10.});
        let rect = Rect::new(coord! {x:0., y:0.}, coord! {x:10., y:10.});

        bencher.iter(|| {
            assert!(criterion::black_box(&line).intersects(criterion::black_box(&rect)));
        });
    });

    c.bench_function("Line intersects Rect cross", |bencher| {
        let line = Line::new(coord! {x:-1., y:5.}, coord! {x:11., y:16.});
        let rect = Rect::new(coord! {x:0., y:0.}, coord! {x:10., y:10.});

        bencher.iter(|| {
            assert!(criterion::black_box(&line).intersects(criterion::black_box(&rect)));
        });
    });

    c.bench_function("Line disjoint Rect bbox disjoint", |bencher| {
        let line = Line::new(coord! {x:0., y:0.}, coord! {x:10., y:10.});
        let rect = Rect::new(coord! {x:11., y:11.}, coord! {x:12., y:12.});

        bencher.iter(|| {
            assert!(!criterion::black_box(&line).intersects(criterion::black_box(&rect)));
        });
    });

    c.bench_function("Line disjoint Rect bbox overlap", |bencher| {
        let line = Line::new(coord! {x:0., y:0.}, coord! {x:10., y:10.});
        let rect = Rect::new(coord! {x:6., y:4.}, coord! {x:10., y:0.});

        bencher.iter(|| {
            assert!(!criterion::black_box(&line).intersects(criterion::black_box(&rect)));
        });
    });
}

fn multi_polygon_intersection(c: &mut Criterion) {
    let plot_polygons: MultiPolygon = geo_test_fixtures::nl_plots_wgs84();
    let zone_polygons: MultiPolygon = geo_test_fixtures::nl_zones();

    let mut group = c.benchmark_group("Intersects MultiPolygon");

    group.bench_function("MultiPolygon intersects (Trait)", |bencher| {
        bencher.iter(|| {
            let mut intersects = 0;
            let mut non_intersects = 0;

            for a in &plot_polygons {
                for b in &zone_polygons {
                    if criterion::black_box(a.intersects(b)) {
                        intersects += 1;
                    } else {
                        non_intersects += 1;
                    }
                }
            }

            assert_eq!(intersects, 974);
            assert_eq!(non_intersects, 27782);
        });
    });

    group.bench_function("MultiPolygon intersects (Monotone prebuilt)", |bencher| {
        bencher.iter(|| {
            let mut intersects = 0;
            let mut non_intersects = 0;

            let a_line: Vec<MonotoneChainPolygon<'_, f64>> =
                plot_polygons.iter().map(|x| x.into()).collect();
            let b_line: Vec<MonotoneChainPolygon<'_, f64>> =
                zone_polygons.iter().map(|x| x.into()).collect();

            for a in &a_line {
                for b in &b_line {
                    if criterion::black_box(a.intersects(b)) {
                        intersects += 1;
                    } else {
                        non_intersects += 1;
                    }
                }
            }

            assert_eq!(intersects, 974);
            assert_eq!(non_intersects, 27782);
        });
    });

    group.bench_function("MultiPolygon intersects (Monotone jit)", |bencher| {
        bencher.iter(|| {
            let mut intersects = 0;
            let mut non_intersects = 0;

            for a in &plot_polygons {
                for b in &zone_polygons {
                    let a: MonotoneChainPolygon<'_, f64> = criterion::black_box(a.into());
                    let b: MonotoneChainPolygon<'_, f64> = criterion::black_box(b.into());

                    if criterion::black_box(a.intersects(&b)) {
                        intersects += 1;
                    } else {
                        non_intersects += 1;
                    }
                }
            }

            assert_eq!(intersects, 974);
            assert_eq!(non_intersects, 27782);
        });
    });
    group.finish();
}

fn rect_intersection(c: &mut Criterion) {
    use geo::algorithm::BoundingRect;
    use geo::geometry::Rect;
    let plot_bbox: Vec<Rect> = geo_test_fixtures::nl_plots_wgs84()
        .iter()
        .map(|plot| plot.bounding_rect().unwrap())
        .collect();
    let zone_bbox: Vec<Rect> = geo_test_fixtures::nl_zones()
        .iter()
        .map(|plot| plot.bounding_rect().unwrap())
        .collect();

    c.bench_function("Rect intersects", |bencher| {
        bencher.iter(|| {
            let mut intersects = 0;
            let mut non_intersects = 0;

            for a in &plot_bbox {
                for b in &zone_bbox {
                    if criterion::black_box(a.intersects(b)) {
                        intersects += 1;
                    } else {
                        non_intersects += 1;
                    }
                }
            }

            assert_eq!(intersects, 3054);
            assert_eq!(non_intersects, 25702);
        });
    });
}

fn point_rect_intersection(c: &mut Criterion) {
    use geo::algorithm::{BoundingRect, Centroid};
    use geo::geometry::{Point, Rect};
    let plot_centroids: Vec<Point> = geo_test_fixtures::nl_plots_wgs84()
        .iter()
        .map(|plot| plot.centroid().unwrap())
        .collect();
    let zone_bbox: Vec<Rect> = geo_test_fixtures::nl_zones()
        .iter()
        .map(|plot| plot.bounding_rect().unwrap())
        .collect();

    c.bench_function("Point intersects rect", |bencher| {
        bencher.iter(|| {
            let mut intersects = 0;
            let mut non_intersects = 0;

            for a in &plot_centroids {
                for b in &zone_bbox {
                    if criterion::black_box(a.intersects(b)) {
                        intersects += 1;
                    } else {
                        non_intersects += 1;
                    }
                }
            }

            assert_eq!(intersects, 2246);
            assert_eq!(non_intersects, 26510);
        });
    });
}

fn point_triangle_intersection(c: &mut Criterion) {
    use geo::{Centroid, TriangulateEarcut};
    use geo_types::{Point, Triangle};
    let plot_centroids: Vec<Point> = geo_test_fixtures::nl_plots_wgs84()
        .iter()
        .map(|plot| plot.centroid().unwrap())
        .collect();
    let zone_triangles: Vec<Triangle> = geo_test_fixtures::nl_zones()
        .iter()
        .flat_map(|plot| plot.earcut_triangles_iter())
        .collect();

    c.bench_function("Point intersects triangle", |bencher| {
        bencher.iter(|| {
            let mut intersects = 0;
            let mut non_intersects = 0;

            for a in &plot_centroids {
                for b in &zone_triangles {
                    if criterion::black_box(a.intersects(b)) {
                        intersects += 1;
                    } else {
                        non_intersects += 1;
                    }
                }
            }

            assert_eq!(intersects, 533);
            assert_eq!(non_intersects, 5450151);
        });
    });

    c.bench_function("Triangle intersects point", |bencher| {
        let triangle = Triangle::from([(0., 0.), (10., 0.), (5., 10.)]);
        let point = Point::new(5., 5.);

        bencher.iter(|| {
            assert!(criterion::black_box(&triangle).intersects(criterion::black_box(&point)));
        });
    });

    c.bench_function("Triangle intersects point on edge", |bencher| {
        let triangle = Triangle::from([(0., 0.), (10., 0.), (6., 10.)]);
        let point = Point::new(3., 5.);

        bencher.iter(|| {
            assert!(criterion::black_box(&triangle).intersects(criterion::black_box(&point)));
        });
    });
}

fn linestring_polygon_intersection(c: &mut Criterion) {
    use geo::{LineString, Polygon, Rect, coord, line_string};
    c.bench_function("LineString above Polygon", |bencher| {
        let ls = line_string![
            coord! {x:0., y:1.},
            coord! {x:5., y:6.},
            coord! {x:10., y:1.}
        ];
        let poly = Polygon::new(
            line_string![
                coord! {x:0., y:0.},
                coord! {x:5., y:4.},
                coord! {x:10., y:0.}
            ],
            vec![],
        );

        bencher.iter(|| {
            assert!(!criterion::black_box(&ls).intersects(criterion::black_box(&poly)));
        });
    });
    c.bench_function("LineString above Triangle", |bencher| {
        let ls = line_string![
            coord! {x:0., y:1.},
            coord! {x:5., y:6.},
            coord! {x:10., y:1.}
        ];
        let poly = Triangle::new(
            coord! {x:0., y:0.},
            coord! {x:5., y:4.},
            coord! {x:10., y:0.},
        );

        bencher.iter(|| {
            assert!(!criterion::black_box(&ls).intersects(criterion::black_box(&poly)));
        });
    });
    c.bench_function("LineString around Rectangle", |bencher| {
        let ls = line_string![
            coord! {x:-1., y:-1.},
            coord! {x:-1., y:11.},
            coord! {x:11., y:11.}
        ];
        let poly = Rect::new(coord! {x:0., y:0.}, coord! {x:10., y:10.});

        bencher.iter(|| {
            assert!(!criterion::black_box(&ls).intersects(criterion::black_box(&poly)));
        });
    });

    c.bench_function("long disjoint ", |bencher| {
        let ls = LineString::from_iter((0..1000).map(|x| coord! {x:x as f64, y:x as f64}));
        let ln = (0..1000).map(|x| coord! {x:x as f64, y:(x-1) as f64});
        let k = vec![coord! {x:-5. ,y:-5. }].into_iter();
        let ext = ln.chain(k);

        let poly = Polygon::new(LineString::from_iter(ext), vec![]);

        bencher.iter(|| {
            assert!(!criterion::black_box(&ls).intersects(criterion::black_box(&poly)));
        });
    });

    c.bench_function("ls within poly ", |bencher| {
        let ls = line_string![
            coord! {x:1., y:1.},
            coord! {x:5., y:6.},
            coord! {x:9., y:1.}
        ];

        let poly: Polygon = Rect::new(coord! {x:0., y:0.}, coord! {x:10., y:10.}).into();

        bencher.iter(|| {
            assert!(criterion::black_box(&ls).intersects(criterion::black_box(&poly)));
        });
    });
    c.bench_function("ls within rect ", |bencher| {
        let ls = line_string![
            coord! {x:1., y:1.},
            coord! {x:5., y:6.},
            coord! {x:9., y:1.}
        ];

        let poly = Rect::new(coord! {x:0., y:0.}, coord! {x:10., y:10.});

        bencher.iter(|| {
            assert!(criterion::black_box(&ls).intersects(criterion::black_box(&poly)));
        });
    });
}

fn boundary_intersection(c: &mut Criterion) {
    use criterion::black_box;

    /// Benchmark each pairing of the polygons `a` and `b` and of their exteriors.
    fn bench(c: &mut Criterion, name: &str, a: &Polygon, b: &Polygon, expected: bool) {
        let mut group = c.benchmark_group(format!("Intersects {name}"));
        let (a_line, b_line): (&LineString, &LineString) = (a.exterior(), b.exterior());
        let a_multi = MultiPolygon::new(vec![a.clone()]);
        let b_multi = MultiPolygon::new(vec![b.clone()]);
        group.bench_function("Polygon, Polygon", |bencher| {
            bencher.iter(|| assert_eq!(black_box(a).intersects(black_box(b)), expected));
        });
        group.bench_function("MultiPolygon, MultiPolygon", |bencher| {
            bencher.iter(|| {
                assert_eq!(
                    black_box(&a_multi).intersects(black_box(&b_multi)),
                    expected
                )
            });
        });
        group.bench_function("LineString, MultiPolygon", |bencher| {
            bencher
                .iter(|| assert_eq!(black_box(a_line).intersects(black_box(&b_multi)), expected));
        });
        group.bench_function("LineString, LineString", |bencher| {
            bencher.iter(|| assert_eq!(black_box(a_line).intersects(black_box(b_line)), expected));
        });
        group.finish();
    }

    let norway = Polygon::new(geo_test_fixtures::norway_main::<f64>(), vec![]);
    // the bounding boxes overlap
    let disjoint = norway.translate(5., -4.);
    bench(c, "large, disjoint", &norway, &disjoint, false);
    let shifted = norway.translate(0.1, 0.05);
    bench(c, "large, crossing", &norway, &shifted, true);

    let ten_sides =
        wkt!(POLYGON((3. 0.,7. 0.,9. 2.,10. 5.,9. 8.,7. 10.,3. 10.,1. 8.,0. 5.,1. 2.,3. 0.)));
    let square = Rect::new((0., 0.), (10., 10.)).to_polygon();
    bench(
        c,
        "squares, crossing",
        &square,
        &square.translate(5., 5.),
        true,
    );
    bench(
        c,
        "10 sides, crossing",
        &ten_sides,
        &ten_sides.translate(5., 5.),
        true,
    );
    bench(
        c,
        "10 sides, disjoint",
        &ten_sides,
        &ten_sides.translate(8.5, 8.5),
        false,
    );
}

criterion_group! {
    name = bench_boundaries;
    config = Criterion::default().sample_size(30);
    targets = boundary_intersection
}
criterion_group! {
    name = bench_multi_polygons;
    config = Criterion::default().sample_size(10);
    targets = multi_polygon_intersection
}
criterion_group!(bench_rects, rect_intersection);
criterion_group! {
    name = bench_point_rect;
    config = Criterion::default().sample_size(50);
    targets = point_rect_intersection
}
criterion_group! {
    name = bench_point_triangle;
    config = Criterion::default().sample_size(50);
    targets = point_triangle_intersection
}

criterion_group! { bench_linestring_poly,linestring_polygon_intersection}
criterion_group! { bench_line_rect_intersection,line_rect_intersection}

criterion_main!(
    bench_boundaries,
    bench_line_rect_intersection,
    bench_linestring_poly,
    bench_multi_polygons,
    bench_point_rect,
    bench_point_triangle,
    bench_rects,
);
