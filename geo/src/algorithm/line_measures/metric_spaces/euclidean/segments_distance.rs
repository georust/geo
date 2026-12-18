//! The distance from a point to the nearest segment of a sequence of coordinates.
//!
//! The kernel takes the minimum of the squared distances to the segments, and one square root at
//! the end. It uses the same terms as [`line_segment_distance`]: where the projection of the
//! point falls before the start or beyond the end of a segment, the squared distance to that
//! endpoint; otherwise the squared cross product divided by the squared segment length.
//!
//! A segment is out of range if its squared length or the squared cross product overflows or
//! underflows, or if the squared distance to it is not finite or is too small for an accurate
//! square root. For such a segment, the kernel uses [`line_segment_distance`], which scales the
//! vectors.

use crate::utils::sqrt_of_sum_of_squares_is_accurate;
use crate::{Coord, CoordFloat};
use geo_types::private_utils::line_segment_distance;

/// The distance from `point` to the nearest segment of `coords`. It is `T::max_value()` if
/// `coords` has fewer than two coordinates, or if every distance is NaN.
pub(crate) fn min_segment_distance<T: CoordFloat>(point: Coord<T>, coords: &[Coord<T>]) -> T {
    let mut nearest = Nearest::new();
    for segment in coords.windows(2) {
        nearest.add(point, segment[0], segment[1]);
    }
    nearest.distance()
}

/// The running minimum of [`min_segment_distance`]: the minimum squared distance to the segments
/// in range, and the minimum distance to the segments out of range.
#[derive(Clone, Copy)]
struct Nearest<T> {
    squared: T,
    fallback: T,
}

impl<T: CoordFloat> Nearest<T> {
    fn new() -> Self {
        Self {
            squared: T::infinity(),
            fallback: T::max_value(),
        }
    }

    #[inline(always)]
    fn add(&mut self, point: Coord<T>, start: Coord<T>, end: Coord<T>) {
        match segment_squared_distance(point, start, end) {
            Some(squared) => self.squared = self.squared.min(squared),
            None => self.add_out_of_range(point, start, end),
        }
    }

    fn add_out_of_range(&mut self, point: Coord<T>, start: Coord<T>, end: Coord<T>) {
        self.fallback = self.fallback.min(line_segment_distance(point, start, end));
    }

    fn distance(self) -> T {
        self.squared.sqrt().min(self.fallback)
    }
}

/// The squared distance from `point` to the segment from `start` to `end`, or `None` if the
/// segment is out of range.
#[inline(always)]
fn segment_squared_distance<T: CoordFloat>(
    point: Coord<T>,
    start: Coord<T>,
    end: Coord<T>,
) -> Option<T> {
    let (dx, dy) = (end.x - start.x, end.y - start.y);
    let (px, py) = (point.x - start.x, point.y - start.y);
    let d_squared = dx * dx + dy * dy;
    if !(d_squared.is_finite() && d_squared >= T::min_positive_value()) {
        return None;
    }
    let (qx, qy) = (point.x - end.x, point.y - end.y);
    let dot = px * dx + py * dy;
    let cross = py * dx - px * dy;
    let cross_squared = cross * cross;
    // All three terms are computed, so that the choice compiles to selects, not branches.
    let (before, beyond) = (dot <= T::zero(), dot >= d_squared);
    let start_squared = px * px + py * py;
    let end_squared = qx * qx + qy * qy;
    let foot_squared = cross_squared / d_squared;
    let squared = if before {
        start_squared
    } else if beyond {
        end_squared
    } else {
        foot_squared
    };
    let cross_in_range =
        before || beyond || (cross_squared.is_finite() && cross_squared >= T::min_positive_value());
    (cross_in_range && sqrt_of_sum_of_squares_is_accurate(squared)).then_some(squared)
}

#[cfg(test)]
mod tests {
    use super::min_segment_distance;
    use crate::{Coord, CoordFloat, Distance, Euclidean, GeoFloat, GeoNum, LineString, wkt};
    use geo_types::private_utils::line_segment_distance;
    use hegel::TestCase;
    use hegel::generators::{self as gs, Generator};

    trait Scalar: GeoFloat + gs::Float + 'static {}
    impl<T: GeoFloat + gs::Float + 'static> Scalar for T {}

    fn distance<T: CoordFloat>(point: Coord<T>, line_string: &LineString<T>) -> T {
        min_segment_distance(point, &line_string.0)
    }

    #[test]
    fn nearest_segment_interior() {
        let ls = wkt!(LINESTRING(0.0 0.0,10.0 0.0,10.0 10.0));
        assert_relative_eq!(distance(wkt!(POINT(5.0 3.0)).0, &ls), 3.0);
        assert_relative_eq!(distance(wkt!(POINT(13.0 6.0)).0, &ls), 3.0);
        let ls: LineString<f32> = wkt!(LINESTRING(0.0 0.0,10.0 0.0,10.0 10.0));
        assert_relative_eq!(distance(wkt!(POINT(5.0 3.0)).0, &ls), 3.0);
    }

    #[test]
    fn nearest_segment_endpoint() {
        let ls = wkt!(LINESTRING(0.0 0.0,10.0 0.0));
        assert_relative_eq!(distance(wkt!(POINT(-3.0 4.0)).0, &ls), 5.0);
        assert_relative_eq!(distance(wkt!(POINT(13.0 - 4.0)).0, &ls), 5.0);
    }

    // The segment from (1, 1) to (1, 1) has zero length.
    #[test]
    fn repeated_coordinate() {
        let ls = wkt!(LINESTRING(1.0 1.0,1.0 1.0));
        assert_relative_eq!(distance(wkt!(POINT(4.0 5.0)).0, &ls), 5.0);
    }

    #[test]
    fn fewer_than_two_coordinates() {
        let ls: LineString<f64> = wkt!(LINESTRING EMPTY);
        assert_eq!(distance(wkt!(POINT(0.0 0.0)).0, &ls), f64::MAX);
    }

    // The squared segment length overflows.
    #[test]
    fn segment_at_large_coordinates() {
        let ls = wkt!(LINESTRING(0.0 0.0,4e200 0.0));
        assert_relative_eq!(
            distance(wkt!(POINT(2e200 3e200)).0, &ls),
            3e200,
            epsilon = 0.0,
            max_relative = 1e-15
        );
        let ls: LineString<f32> = wkt!(LINESTRING(0.0 0.0,4e20 0.0));
        assert_relative_eq!(
            distance(wkt!(POINT(2e20 3e20)).0, &ls),
            3e20,
            epsilon = 0.0,
            max_relative = 1e-6
        );
    }

    // The squared segment length underflows.
    #[test]
    fn segment_at_small_coordinates() {
        let ls = wkt!(LINESTRING(0.0 0.0,4e-170 0.0));
        assert_relative_eq!(
            distance(wkt!(POINT(2e-170 3e-170)).0, &ls),
            3e-170,
            epsilon = 0.0,
            max_relative = 1e-15
        );
    }

    // The squared segment length is in range, and the squared distance overflows.
    #[test]
    fn distant_point() {
        let ls = wkt!(LINESTRING(0.0 0.0,1.0 0.0));
        assert_relative_eq!(
            distance(wkt!(POINT(0.5 3e200)).0, &ls),
            3e200,
            epsilon = 0.0,
            max_relative = 1e-15
        );
    }

    // The point is close to the interior of a long segment. Offsets along the segment would
    // lose the distance to rounding.
    #[test]
    fn close_to_a_long_segment() {
        let ls = wkt!(LINESTRING(0.0 0.0,10000000000.0 1.0));
        let point = wkt!(POINT(6074820037.701405 0.6074820023779173));
        assert_relative_eq!(
            Euclidean.distance(&point, &ls),
            1.3922231832e-9,
            epsilon = 0.0,
            max_relative = 1e-7
        );
    }

    // The point is beyond the end of a segment whose start is far from its end.
    #[test]
    fn beyond_the_end_of_a_long_segment() {
        let ls = wkt!(LINESTRING(1.0 0.0,10000000000000010.0 0.0));
        let point = wkt!(POINT(10000000000000012.0 0.0));
        assert_eq!(Euclidean.distance(&point, &ls), 2.0);
    }

    // The segment with a NaN coordinate has a NaN distance, which the minimum ignores.
    #[test]
    fn nan_coordinate() {
        let ls = wkt!(LINESTRING(0.0 0.0,10.0 0.0));
        let ls = LineString::from(vec![
            ls[0],
            ls[1],
            Coord {
                x: f64::NAN,
                y: 0.0,
            },
        ]);
        assert_relative_eq!(distance(wkt!(POINT(5.0 3.0)).0, &ls), 3.0);
    }

    fn coords<T: Scalar, G: Generator<T>>(coordinate: impl Fn() -> G) -> impl Generator<Coord<T>> {
        gs::tuples!(coordinate(), coordinate()).map(|(x, y)| Coord { x, y })
    }

    fn finite<T: Scalar>() -> gs::FloatGenerator<T> {
        gs::floats::<T>().allow_nan(false).allow_infinity(false)
    }

    fn draw<T, G>(tc: &TestCase, coordinate: impl Fn() -> G) -> (Coord<T>, Vec<Coord<T>>)
    where
        T: Scalar,
        G: Generator<T>,
    {
        let point = tc.draw(coords(&coordinate).print_as_debug());
        let line = tc.draw(gs::vecs(coords(&coordinate)).max_size(20).print_as_debug());
        (point, line)
    }

    fn assert_agrees_with_line_segment_distance<T>(tc: &TestCase)
    where
        T: Scalar,
    {
        let point = tc.draw(coords(finite::<T>).print_as_debug());
        let start = tc.draw(coords(finite::<T>).print_as_debug());
        let end = tc.draw(coords(finite::<T>).print_as_debug());
        let expected = line_segment_distance(point, start, end);
        let actual = min_segment_distance(point, &[start, end]);
        // Both compute the same cross product and endpoint differences, and differ by a few
        // roundings after them.
        let eight = T::from(8).unwrap();
        let mut tolerance = eight * T::epsilon() * expected;
        // line_segment_distance chooses an endpoint by the quotient of the dot product and the
        // squared length, and the kernel by the dot product. Where the quotient rounds to 0 or
        // 1, the two choose different terms, which differ by at most the distance along the
        // segment from the foot of the point to that endpoint. Where the squared length is out
        // of range, both use the scaled distance, and the quotient is meaningless.
        let (dx, dy) = (end.x - start.x, end.y - start.y);
        let (px, py) = (point.x - start.x, point.y - start.y);
        let (d_squared, dot) = (dx * dx + dy * dy, px * dx + py * dy);
        let r = dot / d_squared;
        let in_range = d_squared.is_finite() && d_squared >= T::min_positive_value();
        if in_range
            && ((r <= T::zero()) != (dot <= T::zero()) || (r >= T::one()) != (dot >= d_squared))
        {
            let along = dot.abs().min((d_squared - dot).abs()) / d_squared.sqrt();
            tolerance = tolerance + eight * T::epsilon() * along.max(T::min_positive_value());
            tolerance = tolerance + along + along;
        }
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual:?} differs from {expected:?} by more than {tolerance:?}"
        );
    }

    #[hegel::test(test_cases = 2000)]
    fn agrees_with_line_segment_distance_f64(tc: TestCase) {
        assert_agrees_with_line_segment_distance::<f64>(&tc);
    }

    #[hegel::test(test_cases = 2000)]
    fn agrees_with_line_segment_distance_f32(tc: TestCase) {
        assert_agrees_with_line_segment_distance::<f32>(&tc);
    }

    fn assert_between_zero_and_max<T>(tc: &TestCase)
    where
        T: Scalar,
    {
        let (point, line) = draw(tc, gs::floats::<T>);
        let distance = min_segment_distance(point, &line);
        assert!(
            distance >= T::zero() && distance <= num_traits::Float::max_value(),
            "{distance:?}"
        );
    }

    #[hegel::test(test_cases = 2000)]
    fn between_zero_and_max_f64(tc: TestCase) {
        assert_between_zero_and_max::<f64>(&tc);
    }

    #[hegel::test(test_cases = 2000)]
    fn between_zero_and_max_f32(tc: TestCase) {
        assert_between_zero_and_max::<f32>(&tc);
    }

    // The coordinates and the translation are integers of magnitude at most 2^22, so that their
    // sums and differences are exact in f32 and f64. The kernel uses only differences of
    // coordinates.
    fn assert_invariant_under_integer_translation<T>(tc: &TestCase)
    where
        T: Scalar,
    {
        let integer = || {
            gs::integers::<i32>()
                .min_value(-(1 << 22))
                .max_value(1 << 22)
        };
        let coordinate = || integer().map(|i| T::from(i).unwrap());
        let (point, line) = draw(tc, coordinate);
        let (tx, ty) = (tc.draw(coordinate()), tc.draw(coordinate()));
        let translate = |c: Coord<T>| Coord {
            x: c.x + tx,
            y: c.y + ty,
        };
        let line_image: Vec<_> = line.iter().copied().map(translate).collect();
        let image = min_segment_distance(translate(point), &line_image);
        let distance = min_segment_distance(point, &line);
        assert_eq!(
            GeoNum::total_cmp(&image, &distance),
            std::cmp::Ordering::Equal,
            "{image:?} differs from {distance:?}"
        );
    }

    #[hegel::test(test_cases = 2000)]
    fn invariant_under_integer_translation_f64(tc: TestCase) {
        assert_invariant_under_integer_translation::<f64>(&tc);
    }

    #[hegel::test(test_cases = 2000)]
    fn invariant_under_integer_translation_f32(tc: TestCase) {
        assert_invariant_under_integer_translation::<f32>(&tc);
    }

    fn assert_invariant_under_axis_symmetries<T>(tc: &TestCase)
    where
        T: Scalar,
    {
        let (point, line) = draw(tc, gs::floats::<T>);
        let distance = min_segment_distance(point, &line);
        let symmetries: [fn(Coord<T>) -> Coord<T>; 3] = [
            |c| Coord { x: c.y, y: c.x },
            |c| Coord { x: -c.x, y: c.y },
            |c| Coord { x: c.x, y: -c.y },
        ];
        for symmetry in symmetries {
            let line: Vec<_> = line.iter().copied().map(symmetry).collect();
            let image = min_segment_distance(symmetry(point), &line);
            assert_eq!(
                GeoNum::total_cmp(&image, &distance),
                std::cmp::Ordering::Equal,
                "{image:?} differs from {distance:?}"
            );
        }
    }

    #[hegel::test(test_cases = 2000)]
    fn invariant_under_axis_symmetries_f64(tc: TestCase) {
        assert_invariant_under_axis_symmetries::<f64>(&tc);
    }

    #[hegel::test(test_cases = 2000)]
    fn invariant_under_axis_symmetries_f32(tc: TestCase) {
        assert_invariant_under_axis_symmetries::<f32>(&tc);
    }

    fn assert_zero_at_a_vertex<T>(tc: &TestCase)
    where
        T: Scalar,
    {
        let line = tc.draw(
            gs::vecs(coords(finite::<T>))
                .min_size(2)
                .max_size(20)
                .print_as_debug(),
        );
        let vertex = tc.draw(gs::integers::<usize>().max_value(line.len() - 1));
        assert_eq!(min_segment_distance(line[vertex], &line), T::zero());
    }

    #[hegel::test(test_cases = 2000)]
    fn zero_at_a_vertex_f64(tc: TestCase) {
        assert_zero_at_a_vertex::<f64>(&tc);
    }

    #[hegel::test(test_cases = 2000)]
    fn zero_at_a_vertex_f32(tc: TestCase) {
        assert_zero_at_a_vertex::<f32>(&tc);
    }
}
