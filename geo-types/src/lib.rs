#![cfg_attr(not(feature = "std"), no_std)]
#![warn(missing_debug_implementations)]
#![doc(html_logo_url = "https://raw.githubusercontent.com/georust/meta/master/logo/logo.png")]
//! The `geo-types` library defines geometric types for the [GeoRust] ecosystem.
//!
//! In most cases, you will only need to use this crate if you’re a crate author and want
//! compatibility with other GeoRust crates. Otherwise, the [`geo`](https://crates.io/crates/geo)
//! crate re-exports these types and additionally provides geospatial algorithms.
//!
//! ## Geometries
//!
//! - **[`Point`]**: A single point represented by one [`Coord`]
//! - **[`MultiPoint`]**: A collection of [`Point`]s
//! - **[`Line`]**: A line segment represented by two [`Coord`]s
//! - **[`LineString`]**: A series of contiguous line segments represented by two or more
//!   [`Coord`]s
//! - **[`MultiLineString`]**: A collection of [`LineString`]s
//! - **[`Polygon`]**: A bounded area represented by one [`LineString`] exterior ring, and zero or
//!   more [`LineString`] interior rings
//! - **[`MultiPolygon`]**: A collection of [`Polygon`]s
//! - **[`Rect`]**: An axis-aligned bounded rectangle represented by minimum and maximum
//!   [`Coord`]s
//! - **[`Triangle`]**: A bounded area represented by three [`Coord`] vertices
//! - **[`GeometryCollection`]**: A collection of [`Geometry`]s
//! - **[`Geometry`]**: An enumeration of all geometry types, excluding [`Coord`]
//!
//! ## Coordinates and Numeric Types
//!
//! - **[`Coord`]**: A two-dimensional coordinate. All geometry types are composed of [`Coord`]s, though [`Coord`] itself is not a [`Geometry`] type. See [`Point`] for a single coordinate geometry.
//!
//! By default, coordinates are 64-bit floating point numbers, but this is generic, and you may specify any numeric type that implements [`CoordNum`] or [`CoordFloat`]. As well as [`f64`], this includes common numeric types like [`f32`], [`i32`], [`i64`], etc.
//!
//! ```rust
//! use geo_types::Point;
//!
//! // Geometries are f64 by default
//! let point: Point = Point::new(1.0, 2.0);
//! assert_eq!(std::mem::size_of::<Point>(), 64 * 2 / 8);
//!
//! // You can be explicit about the numeric type.
//! let f64_point: Point<f64> = Point::new(1.0, 2.0);
//! assert_eq!(std::mem::size_of::<Point<f64>>(), 64 * 2 / 8);
//!
//! // Or specify some non-default numeric type
//! let f32_point: Point<f32> = Point::new(1.0, 2.0);
//! assert_eq!(std::mem::size_of::<Point<f32>>(), 32 * 2 / 8);
//!
//! // Integer geometries are supported too, though not all
//! // algorithms will be implemented for all numeric types.
//! let i32_point: Point<i32> = Point::new(1, 2);
//! assert_eq!(std::mem::size_of::<Point<i32>>(), 32 * 2 / 8);
//! ```
//!
//! # Semantics
//!
//! The geospatial types provided here aim to adhere to the [OpenGIS Simple feature access][OGC-SFA]
//! standards. Thus, the types here are inter-operable with other implementations of the standards:
//! [JTS], [GEOS], etc.
//!
//! # Features
//!
//! The following optional [Cargo features] are available:
//!
//! - `std`: Enables use of the full `std` library. Enabled by default.
//! - `multithreading`: Enables multi-threaded iteration over `Multi*` geometries. **Disabled**
//!   by default but **enabled** by `geo`'s default features.
//! - `approx`: Allows geometry types to be checked for approximate equality with [approx]
//! - `arbitrary`: Allows geometry types to be created from unstructured input with [arbitrary]
//! - `serde`: Allows geometry types to be serialized and deserialized with [Serde]
//! - `use-rstar_0_8`: Allows geometry types to be inserted into [rstar] R*-trees (`rstar v0.8`)
//! - `use-rstar_0_9`: Allows geometry types to be inserted into [rstar] R*-trees (`rstar v0.9`)
//! - `use-rstar_0_10`: Allows geometry types to be inserted into [rstar] R*-trees (`rstar v0.10`)
//! - `use-rstar_0_11`: Allows geometry types to be inserted into [rstar] R*-trees (`rstar v0.11`)
//! - `use-rstar_0_12`: Allows geometry types to be inserted into [rstar] R*-trees (`rstar v0.12`)
//! - `rstar_0_13`: Allows geometry types to be inserted into [rstar] R*-trees (`rstar v0.13`)
//! - `rstar_0_14`: Allows geometry types to be inserted into [rstar] R*-trees (`rstar v0.14`)
//!
//! This library can be used in `#![no_std]` environments if the default `std` feature is disabled. At
//! the moment, the `arbitrary` and `use-rstar_0_8` features require `std`. This may change in a
//! future release.
//!
//! [approx]: https://github.com/brendanzab/approx
//! [arbitrary]: https://github.com/rust-fuzz/arbitrary
//! [Cargo features]: https://doc.rust-lang.org/cargo/reference/features.html
//! [GeoRust]: https://georust.org
//! [GEOS]: https://trac.osgeo.org/geos
//! [JTS]: https://github.com/locationtech/jts
//! [OGC-SFA]: https://www.ogc.org/standards/sfa
//! [rstar]: https://github.com/Stoeoef/rstar
//! [Serde]: https://serde.rs/
extern crate alloc;

use core::fmt::Debug;
use num_traits::{Float, Num, NumCast};

#[cfg(feature = "serde")]
#[macro_use]
extern crate serde;

#[cfg(test)]
#[macro_use]
extern crate approx;

#[deprecated(since = "0.7.0", note = "use `CoordFloat` or `CoordNum` instead")]
pub trait CoordinateType: Num + Copy + NumCast + PartialOrd + Debug {}
#[allow(deprecated)]
impl<T: Num + Copy + NumCast + PartialOrd + Debug> CoordinateType for T {}

/// For algorithms which can use both integer **and** floating point `Point`s/`Coord`s
///
/// Floats (`f32` and `f64`) and Integers (`u8`, `i32` etc.) implement this.
///
/// For algorithms which only make sense for floating point, like area or length calculations,
/// see [CoordFloat](trait.CoordFloat.html).
#[allow(deprecated)]
pub trait CoordNum: CoordinateType + Debug {}
#[allow(deprecated)]
impl<T: CoordinateType + Debug> CoordNum for T {}

/// For algorithms which can only use floating point `Point`s/`Coord`s, like area or length calculations
pub trait CoordFloat: CoordNum + Float {}
impl<T: CoordNum + Float> CoordFloat for T {}

pub mod geometry;
pub use geometry::*;

pub use geometry::line_string::PointsIter;

#[allow(deprecated)]
pub use geometry::rect::InvalidRectCoordinatesError;

mod error;
pub use error::Error;

#[macro_use]
mod macros;

#[macro_use]
mod wkt_macro;

#[cfg(feature = "arbitrary")]
mod arbitrary;

#[cfg(any(
    feature = "rstar_0_8",
    feature = "rstar_0_9",
    feature = "rstar_0_10",
    feature = "rstar_0_11",
    feature = "rstar_0_12",
    feature = "rstar_0_13",
    feature = "rstar_0_14"
))]
#[doc(hidden)]
pub mod private_utils;

mod debug;

#[doc(hidden)]
pub mod _alloc {
    //! Needed to access these types from `alloc` in macros when the std feature is
    //! disabled and the calling context is missing `extern crate alloc`. These are
    //! _not_ meant for public use.
    pub use ::alloc::vec;
}

// Some gymnastics to help migrate people off our old feature flag naming conventions
#[allow(unused, non_camel_case_types, missing_debug_implementations)]
mod deprecated_feature_flags {
    #[cfg_attr(
        not(feature = "__allow_deprecated_features"),
        deprecated(
            since = "0.7.18",
            note = "The `use-rstar` feature has been renamed to simply `rstar`. Use the `rstar` feature instead."
        )
    )]
    pub struct UseRstar;

    #[cfg_attr(
        not(feature = "__allow_deprecated_features"),
        deprecated(
            since = "0.7.18",
            note = "The `use-rstar_0_8` feature has been renamed to simply `rstar_0_8`. Use the `rstar_0_8` feature instead."
        )
    )]
    pub struct UseRstar_0_8;

    #[cfg_attr(
        not(feature = "__allow_deprecated_features"),
        deprecated(
            since = "0.7.18",
            note = "The `use-rstar_0_9` feature has been renamed to simply `rstar_0_9`. Use the `rstar_0_9` feature instead."
        )
    )]
    pub struct UseRstar_0_9;

    #[cfg_attr(
        not(feature = "__allow_deprecated_features"),
        deprecated(
            since = "0.7.18",
            note = "The `use-rstar_0_10` feature has been renamed to simply `rstar_0_10`. Use the `rstar_0_10` feature instead."
        )
    )]
    pub struct UseRstar_0_10;

    #[cfg_attr(
        not(feature = "__allow_deprecated_features"),
        deprecated(
            since = "0.7.18",
            note = "The `use-rstar_0_11` feature has been renamed to simply `rstar_0_11`. Use the `rstar_0_11` feature instead."
        )
    )]
    pub struct UseRstar_0_11;

    #[cfg_attr(
        not(feature = "__allow_deprecated_features"),
        deprecated(
            since = "0.7.18",
            note = "The `use-rstar_0_12` feature has been renamed to simply `rstar_0_12`. Use the `rstar_0_12` feature instead."
        )
    )]
    pub struct UseRstar_0_12;
}

#[cfg(feature = "use-rstar")]
pub use deprecated_feature_flags::UseRstar;

#[cfg(feature = "use-rstar_0_8")]
pub use deprecated_feature_flags::UseRstar_0_8;

#[cfg(feature = "use-rstar_0_9")]
pub use deprecated_feature_flags::UseRstar_0_9;

#[cfg(feature = "use-rstar_0_10")]
pub use deprecated_feature_flags::UseRstar_0_10;

#[cfg(feature = "use-rstar_0_11")]
pub use deprecated_feature_flags::UseRstar_0_11;

#[cfg(feature = "use-rstar_0_12")]
pub use deprecated_feature_flags::UseRstar_0_12;

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use core::convert::TryFrom;

    #[test]
    fn type_test() {
        let c = coord! {
            x: 40.02f64,
            y: 116.34,
        };

        let p = Point::from(c);

        let Point(c2) = p;
        assert_eq!(c, c2);
        assert_relative_eq!(c.x, c2.x);
        assert_relative_eq!(c.y, c2.y);

        let p: Point<f32> = (0f32, 1f32).into();
        assert_relative_eq!(p.x(), 0.);
        assert_relative_eq!(p.y(), 1.);
    }

    #[test]
    fn convert_types() {
        let p: Point<f32> = Point::new(0., 0.);
        let p1 = p;
        let g: Geometry<f32> = p.into();
        let p2 = Point::try_from(g).unwrap();
        assert_eq!(p1, p2);
    }

    #[test]
    fn polygon_new_test() {
        let exterior = LineString::new(vec![
            coord! { x: 0., y: 0. },
            coord! { x: 1., y: 1. },
            coord! { x: 1., y: 0. },
            coord! { x: 0., y: 0. },
        ]);
        let interiors = vec![LineString::new(vec![
            coord! { x: 0.1, y: 0.1 },
            coord! { x: 0.9, y: 0.9 },
            coord! { x: 0.9, y: 0.1 },
            coord! { x: 0.1, y: 0.1 },
        ])];
        let p = Polygon::new(exterior.clone(), interiors.clone());

        assert_eq!(p.exterior(), &exterior);
        assert_eq!(p.interiors(), &interiors[..]);
    }

    #[test]
    fn iters() {
        let _: MultiPoint<_> = vec![(0., 0.), (1., 2.)].into();
        let _: MultiPoint<_> = vec![(0., 0.), (1., 2.)].into_iter().collect();

        let mut l1: LineString<_> = vec![(0., 0.), (1., 2.)].into();
        assert_eq!(l1[1], coord! { x: 1., y: 2. }); // index into linestring
        let _: LineString<_> = vec![(0., 0.), (1., 2.)].into_iter().collect();

        // index mutably into a linestring
        l1[0] = coord! { x: 1., y: 1. };
        assert_eq!(l1, vec![(1., 1.), (1., 2.)].into());
    }

    #[test]
    fn test_coordinate_types() {
        let p: Point<u8> = Point::new(0, 0);
        assert_eq!(p.x(), 0u8);

        let p: Point<i64> = Point::new(1_000_000, 0);
        assert_eq!(p.x(), 1_000_000i64);
    }

    #[cfg(feature = "rstar_0_8")]
    #[test]
    /// ensure Line's SpatialObject impl is correct
    fn line_test() {
        use rstar_0_8::primitives::Line as RStarLine;
        use rstar_0_8::{PointDistance, RTreeObject};

        let rl = RStarLine::new(Point::new(0.0, 0.0), Point::new(5.0, 5.0));
        let l = Line::new(coord! { x: 0.0, y: 0.0 }, coord! { x: 5., y: 5. });
        assert_eq!(rl.envelope(), l.envelope());
        // difference in 15th decimal place
        assert_relative_eq!(26.0, rl.distance_2(&Point::new(4.0, 10.0)));
        assert_relative_eq!(25.999999999999996, l.distance_2(&Point::new(4.0, 10.0)));
    }

    #[cfg(feature = "rstar_0_9")]
    #[test]
    /// ensure Line's SpatialObject impl is correct
    fn line_test_0_9() {
        use rstar_0_9::primitives::Line as RStarLine;
        use rstar_0_9::{PointDistance, RTreeObject};

        let rl = RStarLine::new(Point::new(0.0, 0.0), Point::new(5.0, 5.0));
        let l = Line::new(coord! { x: 0.0, y: 0.0 }, coord! { x: 5., y: 5. });
        assert_eq!(rl.envelope(), l.envelope());
        // difference in 15th decimal place
        assert_relative_eq!(26.0, rl.distance_2(&Point::new(4.0, 10.0)));
        assert_relative_eq!(25.999999999999996, l.distance_2(&Point::new(4.0, 10.0)));
    }

    #[cfg(feature = "rstar_0_10")]
    #[test]
    /// ensure Line's SpatialObject impl is correct
    fn line_test_0_10() {
        use rstar_0_10::primitives::Line as RStarLine;
        use rstar_0_10::{PointDistance, RTreeObject};

        let rl = RStarLine::new(Point::new(0.0, 0.0), Point::new(5.0, 5.0));
        let l = Line::new(coord! { x: 0.0, y: 0.0 }, coord! { x: 5., y: 5. });
        assert_eq!(rl.envelope(), l.envelope());
        // difference in 15th decimal place
        assert_relative_eq!(26.0, rl.distance_2(&Point::new(4.0, 10.0)));
        assert_relative_eq!(25.999999999999996, l.distance_2(&Point::new(4.0, 10.0)));
    }

    #[cfg(feature = "rstar_0_11")]
    #[test]
    /// ensure Line's SpatialObject impl is correct
    fn line_test_0_11() {
        use rstar_0_11::primitives::Line as RStarLine;
        use rstar_0_11::{PointDistance, RTreeObject};

        let rl = RStarLine::new(Point::new(0.0, 0.0), Point::new(5.0, 5.0));
        let l = Line::new(coord! { x: 0.0, y: 0.0 }, coord! { x: 5., y: 5. });
        assert_eq!(rl.envelope(), l.envelope());
        // difference in 15th decimal place
        assert_relative_eq!(26.0, rl.distance_2(&Point::new(4.0, 10.0)));
        assert_relative_eq!(25.999999999999996, l.distance_2(&Point::new(4.0, 10.0)));
    }

    #[cfg(feature = "rstar_0_12")]
    #[test]
    /// ensure Line's SpatialObject impl is correct
    fn line_test_0_12() {
        use rstar_0_12::primitives::Line as RStarLine;
        use rstar_0_12::{PointDistance, RTreeObject};

        let rl = RStarLine::new(Point::new(0.0, 0.0), Point::new(5.0, 5.0));
        let l = Line::new(coord! { x: 0.0, y: 0.0 }, coord! { x: 5., y: 5. });
        assert_eq!(rl.envelope(), l.envelope());
        // difference in 15th decimal place
        assert_relative_eq!(26.0, rl.distance_2(&Point::new(4.0, 10.0)));
        assert_relative_eq!(25.999999999999996, l.distance_2(&Point::new(4.0, 10.0)));
    }

    #[cfg(feature = "rstar_0_13")]
    #[test]
    /// ensure Line's SpatialObject impl is correct
    fn line_test_0_13() {
        use rstar_0_13::primitives::Line as RStarLine;
        use rstar_0_13::{PointDistance, RTreeObject};

        let rl = RStarLine::new(Point::new(0.0, 0.0), Point::new(5.0, 5.0));
        let l = Line::new(coord! { x: 0.0, y: 0.0 }, coord! { x: 5., y: 5. });
        assert_eq!(rl.envelope(), l.envelope());
        // difference in 15th decimal place
        assert_relative_eq!(26.0, rl.distance_2(&Point::new(4.0, 10.0)));
        assert_relative_eq!(25.999999999999996, l.distance_2(&Point::new(4.0, 10.0)));
    }

    #[cfg(feature = "rstar_0_14")]
    #[test]
    /// ensure Line's SpatialObject impl is correct
    fn line_test_0_14() {
        use rstar_0_14::primitives::Line as RStarLine;
        use rstar_0_14::{PointDistance, RTreeObject};

        let rl = RStarLine::new(Point::new(0.0, 0.0), Point::new(5.0, 5.0));
        let l = Line::new(coord! { x: 0.0, y: 0.0 }, coord! { x: 5., y: 5. });
        assert_eq!(rl.envelope(), l.envelope());
        // difference in 15th decimal place
        assert_relative_eq!(26.0, rl.distance_2(&Point::new(4.0, 10.0)));
        assert_relative_eq!(25.999999999999996, l.distance_2(&Point::new(4.0, 10.0)));
    }

    #[cfg(any(
        feature = "rstar_0_9",
        feature = "rstar_0_10",
        feature = "rstar_0_11",
        feature = "rstar_0_12",
        feature = "rstar_0_13",
        feature = "rstar_0_14"
    ))]
    macro_rules! test_rstar_distance_2_bound {
        ($name:ident, $rstar:ident) => {
            #[test]
            fn $name() {
                use $rstar::{Envelope, PointDistance, RTreeObject};

                let origin = wkt!(POINT(0. 0.));

                // The square of the rounded distance is 5.000000000000001.
                let vertex_nearest = wkt!(LINE(1. 2.,1. 4.));
                assert_eq!(vertex_nearest.distance_2(&origin), 5.);
                assert_eq!(LineString::from(vertex_nearest).distance_2(&origin), 5.);

                // The nearest point is inside the segment, so a special case for the endpoints does
                // not apply. Computing cross²/length² instead also rounds above the bound.
                let interior_nearest = wkt!(LINE(4.2 4.25,5.6025 2.864));
                for line in [vertex_nearest, interior_nearest] {
                    let bound = line.envelope().min_max_dist_2(&origin);
                    assert!(line.distance_2(&origin) <= bound);
                    assert!(LineString::from(line).distance_2(&origin) <= bound);
                }

                let one_coord = wkt!(LINESTRING(1. 2.));
                assert_eq!(one_coord.distance_2(&origin), 5.);

                let empty: LineString = wkt!(LINESTRING EMPTY);
                assert_eq!(empty.distance_2(&origin), f64::INFINITY);
                assert!(!empty.contains_point(&origin));

                let on_line = wkt!(POINT(1. 3.));
                assert!(vertex_nearest.contains_point(&on_line));
                assert!(LineString::from(vertex_nearest).contains_point(&on_line));
            }
        };
    }

    #[cfg(feature = "rstar_0_9")]
    test_rstar_distance_2_bound!(rstar_distance_2_bound_0_9, rstar_0_9);
    #[cfg(feature = "rstar_0_10")]
    test_rstar_distance_2_bound!(rstar_distance_2_bound_0_10, rstar_0_10);
    #[cfg(feature = "rstar_0_11")]
    test_rstar_distance_2_bound!(rstar_distance_2_bound_0_11, rstar_0_11);
    #[cfg(feature = "rstar_0_12")]
    test_rstar_distance_2_bound!(rstar_distance_2_bound_0_12, rstar_0_12);
    #[cfg(feature = "rstar_0_13")]
    test_rstar_distance_2_bound!(rstar_distance_2_bound_0_13, rstar_0_13);
    #[cfg(feature = "rstar_0_14")]
    test_rstar_distance_2_bound!(rstar_distance_2_bound_0_14, rstar_0_14);

    #[cfg(feature = "rstar_0_14")]
    #[test]
    fn rstar_nearest_neighbor_where_a_vertex_is_nearest() {
        use rstar_0_14::{RStarInsertionStrategy, RTree, RTreeParams};

        // Small nodes give the three levels that the wrong result needs.
        struct SmallNodes;
        impl RTreeParams for SmallNodes {
            const MIN_SIZE: usize = 2;
            const MAX_SIZE: usize = 4;
            const REINSERTION_COUNT: usize = 1;
            type DefaultInsertionStrategy = RStarInsertionStrategy;
        }

        let line_strings = wkt!(MULTILINESTRING(
            (-3. 6.,1. 4.),(-5. -2.,-4. -6.),(6. -1.,4. 1.),(4. -5.,-3. 0.),(0. -2.,1. -1.),
            (-4. -6.,2. -3.),(0. 4.,3. 4.),(6. -4.,1. 3.),(-1. -4.,-6. -5.),(-2. 2.,-5. 2.),
            (-5. 0.,-3. 0.),(5. 3.,2. 5.),(-2. 6.,5. -5.),(4. 5.,5. -5.),(-1. 4.,3. 6.),
            (-5. -1.,-3. 1.),(0. 4.,-4. -3.),(3. 4.,-6. 1.),(-1. -2.,-2. -1.),(-4. -4.,-6. -4.)
        ));
        let origin = wkt!(POINT(0. 0.));

        let lines = line_strings.iter().flat_map(LineString::lines).collect();
        let tree = RTree::<Line, SmallNodes>::bulk_load_with_params(lines);
        assert_eq!(
            tree.nearest_neighbor(origin),
            Some(&wkt! { LINE(0. -2.,1. -1.) })
        );

        let tree = RTree::<LineString, SmallNodes>::bulk_load_with_params(line_strings.0);
        assert_eq!(
            tree.nearest_neighbor(origin),
            Some(&wkt! { LINESTRING(0. -2.,1. -1.) })
        );
    }

    #[cfg(feature = "rstar_0_14")]
    #[test]
    fn rstar_nearest_neighbor_iter_with_an_empty_line_string() {
        use rstar_0_14::RTree;

        let empty = wkt!(LINESTRING EMPTY);
        let line_string = wkt!(LINESTRING(1. 2.,1. 4.));
        let tree = RTree::bulk_load(vec![empty.clone(), line_string.clone()]);
        let neighbors: Vec<_> = tree.nearest_neighbor_iter(wkt!(POINT(0. 0.))).collect();
        assert_eq!(neighbors, [&line_string, &empty]);
    }

    #[cfg(any(
        feature = "rstar_0_8",
        feature = "rstar_0_9",
        feature = "rstar_0_10",
        feature = "rstar_0_11",
        feature = "rstar_0_12",
        feature = "rstar_0_13",
        feature = "rstar_0_14"
    ))]
    macro_rules! test_rstar_polygon_distance {
        ($name:ident, $rstar:ident) => {
            #[test]
            fn $name() {
                use $rstar::PointDistance;

                let square = wkt!(POLYGON(
                    (0. 0.,10. 0.,10. 10.,0. 10.,0. 0.),
                    (2. 2.,2. 8.,8. 8.,8. 2.,2. 2.)
                ));
                let triangle = wkt!(POLYGON((20. 0.,24. 0.,20. 4.,20. 0.)));
                let empty: Polygon = wkt!(POLYGON EMPTY);
                let both = MultiPolygon::new(vec![square.clone(), triangle.clone()]);

                for (point, to_square, to_triangle) in [
                    // Interior
                    (wkt!(POINT(1. 5.)), 0., 362.),
                    // Exterior ring
                    (wkt!(POINT(10. 5.)), 0., 101.),
                    // Interior ring
                    (wkt!(POINT(2. 5.)), 0., 325.),
                    // Hole
                    (wkt!(POINT(5. 4.)), 4., 225.),
                    // Outside: a segment is nearest to the square, a vertex to the triangle
                    (wkt!(POINT(13. 5.)), 9., 50.),
                ] {
                    assert_relative_eq!(square.distance_2(&point), to_square);
                    assert_relative_eq!(triangle.distance_2(&point), to_triangle);
                    assert_relative_eq!(both.distance_2(&point), to_square);
                    assert_eq!(square.contains_point(&point), to_square == 0.);
                    assert_eq!(both.contains_point(&point), to_square == 0.);

                    assert_eq!(empty.distance_2(&point), f64::INFINITY);
                    assert!(!empty.contains_point(&point));
                }
                // The square of the rounded distance is 5.000000000000001.
                let vertex_nearest = wkt!(POLYGON((1. 2.,3. 4.,1. 4.,1. 2.)));
                assert_eq!(vertex_nearest.distance_2(&wkt!(POINT(0. 0.))), 5.);

                let no_members = MultiPolygon::<f64>::new(vec![]);
                assert_eq!(no_members.distance_2(&wkt!(POINT(0. 0.))), f64::INFINITY);
            }
        };
    }

    #[cfg(feature = "rstar_0_8")]
    test_rstar_polygon_distance!(rstar_polygon_distance_0_8, rstar_0_8);
    #[cfg(feature = "rstar_0_9")]
    test_rstar_polygon_distance!(rstar_polygon_distance_0_9, rstar_0_9);
    #[cfg(feature = "rstar_0_10")]
    test_rstar_polygon_distance!(rstar_polygon_distance_0_10, rstar_0_10);
    #[cfg(feature = "rstar_0_11")]
    test_rstar_polygon_distance!(rstar_polygon_distance_0_11, rstar_0_11);
    #[cfg(feature = "rstar_0_12")]
    test_rstar_polygon_distance!(rstar_polygon_distance_0_12, rstar_0_12);
    #[cfg(feature = "rstar_0_13")]
    test_rstar_polygon_distance!(rstar_polygon_distance_0_13, rstar_0_13);
    #[cfg(feature = "rstar_0_14")]
    test_rstar_polygon_distance!(rstar_polygon_distance_0_14, rstar_0_14);

    #[cfg(feature = "rstar_0_14")]
    #[test]
    fn rstar_polygon_queries() {
        use rstar_0_14::RTree;

        let with_hole = wkt!(POLYGON(
            (0. 0.,10. 0.,10. 10.,0. 10.,0. 0.),
            (2. 2.,2. 8.,8. 8.,8. 2.,2. 2.)
        ));
        let triangle = wkt!(POLYGON((20. 0.,24. 0.,20. 4.,20. 0.)));
        let empty = wkt!(POLYGON EMPTY);
        let tree = RTree::bulk_load(vec![empty.clone(), triangle.clone(), with_hole.clone()]);

        let in_hole = wkt!(POINT(5. 4.));
        assert_eq!(tree.locate_at_point(wkt!(POINT(1. 5.))), Some(&with_hole));
        assert_eq!(tree.locate_at_point(in_hole), None);
        assert_eq!(
            tree.nearest_neighbor_iter(in_hole).collect::<Vec<_>>(),
            [&with_hole, &triangle, &empty]
        );
        assert_eq!(
            tree.locate_within_distance(in_hole, 4.).collect::<Vec<_>>(),
            [&with_hole]
        );
    }

    #[cfg(any(
        feature = "rstar_0_8",
        feature = "rstar_0_9",
        feature = "rstar_0_10",
        feature = "rstar_0_11",
        feature = "rstar_0_12",
        feature = "rstar_0_13",
        feature = "rstar_0_14"
    ))]
    macro_rules! test_rstar_triangle_distance {
        ($name:ident, $rstar:ident) => {
            #[test]
            fn $name() {
                use $rstar::PointDistance;

                let ccw = wkt!(TRIANGLE(0. 0.,8. 0.,0. 6.));
                // `wkt!` normalises the winding.
                let [v1, v2, v3] = ccw.to_array();
                let cw = Triangle::unchecked_winding(v3, v2, v1);
                for (point, expected) in [
                    // Interior
                    (wkt!(POINT(1. 1.)), 0.),
                    // Edge
                    (wkt!(POINT(4. 3.)), 0.),
                    // Vertex
                    (wkt!(POINT(8. 0.)), 0.),
                    // Outside: an edge is nearest
                    (wkt!(POINT(7. 7.)), 25.),
                    // Outside: a vertex is nearest
                    (wkt!(POINT(-1. -2.)), 5.),
                ] {
                    for triangle in [ccw, cw] {
                        assert_relative_eq!(triangle.distance_2(&point), expected);
                        assert_eq!(triangle.contains_point(&point), expected == 0.);
                    }
                }

                // The square of the rounded distance is 5.000000000000001.
                let vertex_nearest = wkt!(TRIANGLE(1. 2.,3. 4.,1. 4.));
                assert_eq!(vertex_nearest.distance_2(&wkt!(POINT(0. 0.))), 5.);

                let collinear = wkt!(TRIANGLE(0. 0.,2. 0.,4. 0.));
                assert!(collinear.contains_point(&wkt!(POINT(3. 0.))));
                assert_eq!(collinear.distance_2(&wkt!(POINT(6. 0.))), 4.);
            }
        };
    }

    #[cfg(feature = "rstar_0_8")]
    test_rstar_triangle_distance!(rstar_triangle_distance_0_8, rstar_0_8);
    #[cfg(feature = "rstar_0_9")]
    test_rstar_triangle_distance!(rstar_triangle_distance_0_9, rstar_0_9);
    #[cfg(feature = "rstar_0_10")]
    test_rstar_triangle_distance!(rstar_triangle_distance_0_10, rstar_0_10);
    #[cfg(feature = "rstar_0_11")]
    test_rstar_triangle_distance!(rstar_triangle_distance_0_11, rstar_0_11);
    #[cfg(feature = "rstar_0_12")]
    test_rstar_triangle_distance!(rstar_triangle_distance_0_12, rstar_0_12);
    #[cfg(feature = "rstar_0_13")]
    test_rstar_triangle_distance!(rstar_triangle_distance_0_13, rstar_0_13);
    #[cfg(feature = "rstar_0_14")]
    test_rstar_triangle_distance!(rstar_triangle_distance_0_14, rstar_0_14);

    #[test]
    fn test_rects() {
        let r = Rect::new(coord! { x: -1., y: -1. }, coord! { x: 1., y: 1. });
        let p: Polygon<_> = r.into();
        assert_eq!(
            p,
            Polygon::new(
                vec![(-1., -1.), (1., -1.), (1., 1.), (-1., 1.), (-1., -1.)].into(),
                vec![]
            )
        );
    }
}
