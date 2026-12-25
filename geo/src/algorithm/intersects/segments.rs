//! Search for a pair of intersecting segments between two sets of line strings.
//!
//! A direct scan compares segments pairwise, up to a limit that is linear in the number of
//! segments. Small inputs, and inputs that intersect early in the scan, finish there without an
//! allocation or a sort.
//!
//! The segments that remain are grouped into runs of consecutive segments. Consecutive segments
//! are close to each other, so the bounding box of a run is small. The runs that touch the
//! bounding box of the other input are sorted by smallest x, and a forward scan finds the pairs
//! of runs whose boxes touch. Only the segments of those pairs are compared.

use super::{Intersects, total_rect};
use crate::utils::{partial_max, partial_min};
use crate::{Coord, CoordNum, GeoNum, Line, LineString, Rect};

/// The number of segments in a run.
const RUN_LEN: usize = 16;

/// The limit of the direct scan, in addition to one comparison for each input segment.
const MIN_SCAN: usize = 256;

/// The direct scan tests the bounding boxes of segments only after this number of comparisons,
/// because segments that intersect at once do not repay the test.
const PLAIN_SCAN: usize = 32;

/// Whether a segment of `a` intersects a segment of `b`.
///
/// `b_rect` must cover `b`. A line string of fewer than two coordinates has no segments.
// Inlined, this makes the early exits of the callers slower.
#[inline(never)]
pub(super) fn any_segments_intersect<'a, T, A, B>(a: A, b: B, b_rect: Rect<T>) -> bool
where
    T: GeoNum + 'a,
    A: Iterator<Item = &'a LineString<T>> + Clone,
    B: Iterator<Item = &'a LineString<T>> + Clone,
{
    let b_len = segment_count(b.clone());
    let scan_limit = MIN_SCAN + segment_count(a.clone()) + b_len;
    let mut scanned = 0;

    let mut a_rings = a.clone();
    while let Some(ring) = a_rings.next() {
        for (i, segment) in ring.lines().enumerate() {
            if is_separated(&segment, &b_rect) {
                continue;
            }
            scanned += b_len;
            if scanned > scan_limit {
                let rest = std::iter::once(&ring.0[i..]).chain(a_rings.map(|ring| &ring.0[..]));
                return any_runs_intersect(rest, b.map(|ring| &ring.0[..]), b_rect);
            }
            let is_hit = if scanned > PLAIN_SCAN {
                b.clone().any(|other| intersects_any(&segment, &other.0))
            } else {
                b.clone()
                    .any(|other| other.lines().any(|other| segment.intersects(&other)))
            };
            if is_hit {
                return true;
            }
        }
    }
    false
}

fn segment_count<'a, T: CoordNum + 'a>(rings: impl Iterator<Item = &'a LineString<T>>) -> usize {
    rings.map(|ring| ring.0.len().saturating_sub(1)).sum()
}

#[inline]
fn intersects_any<T: GeoNum>(segment: &Line<T>, coords: &[Coord<T>]) -> bool {
    let rect = Rect::new(segment.start, segment.end);
    coords.windows(2).any(|pair| {
        let other = Line::new(pair[0], pair[1]);
        !is_separated(&other, &rect) && segment.intersects(&other)
    })
}

/// Whether both ends of `segment` are on the outer side of one edge of `rect`.
#[inline]
fn is_separated<T: CoordNum>(segment: &Line<T>, rect: &Rect<T>) -> bool {
    let (start, end) = (segment.start, segment.end);
    let (min, max) = (rect.min(), rect.max());
    (start.x < min.x && end.x < min.x)
        || (start.x > max.x && end.x > max.x)
        || (start.y < min.y && end.y < min.y)
        || (start.y > max.y && end.y > max.y)
}

/// Consecutive segments and their bounding box.
struct Run<'a, T: CoordNum> {
    rect: Rect<T>,
    coords: &'a [Coord<T>],
}

impl<'a, T: GeoNum> Run<'a, T> {
    /// Returns `None` if each coordinate has a NaN component. Such a run intersects nothing.
    fn new(coords: &'a [Coord<T>]) -> Option<Self> {
        let first = coords
            .iter()
            .find(|c| c.x.partial_cmp(&c.x).is_some() && c.y.partial_cmp(&c.y).is_some())?;
        let (mut min, mut max) = (*first, *first);
        for c in coords {
            // in this argument order, a NaN keeps the current bound
            min.x = partial_min(c.x, min.x);
            min.y = partial_min(c.y, min.y);
            max.x = partial_max(c.x, max.x);
            max.y = partial_max(c.y, max.y);
        }
        Some(Self {
            rect: Rect::new(min, max),
            coords,
        })
    }

    fn intersects(&self, other: &Self) -> bool {
        self.rect.intersects(&other.rect)
            && self.coords.windows(2).any(|pair| {
                let segment = Line::new(pair[0], pair[1]);
                !is_separated(&segment, &other.rect) && intersects_any(&segment, other.coords)
            })
    }
}

fn any_runs_intersect<'a, T: GeoNum + 'a>(
    a: impl Iterator<Item = &'a [Coord<T>]>,
    b: impl Iterator<Item = &'a [Coord<T>]>,
    b_rect: Rect<T>,
) -> bool {
    let a = sorted_runs(a, &b_rect);
    let Some(a_rect) = total_rect(a.iter().map(|run| run.rect)) else {
        return false;
    };
    let b = sorted_runs(b, &a_rect);
    let (mut a, mut b) = (&a[..], &b[..]);
    while let ([a_first, a_rest @ ..], [b_first, b_rest @ ..]) = (a, b) {
        if a_first.rect.min().x <= b_first.rect.min().x {
            if intersects_leading(a_first, b) {
                return true;
            }
            a = a_rest;
        } else {
            if intersects_leading(b_first, a) {
                return true;
            }
            b = b_rest;
        }
    }
    false
}

/// Whether `run` intersects one of `others`, which are sorted by smallest x and do not start
/// before `run`.
fn intersects_leading<T: GeoNum>(run: &Run<T>, others: &[Run<T>]) -> bool {
    others
        .iter()
        .take_while(|other| other.rect.min().x <= run.rect.max().x)
        .any(|other| run.intersects(other))
}

fn sorted_runs<'a, T: GeoNum>(
    rings: impl Iterator<Item = &'a [Coord<T>]>,
    clip: &Rect<T>,
) -> Vec<Run<'a, T>> {
    let mut runs: Vec<_> = rings
        .flat_map(|coords| {
            (0..coords.len().saturating_sub(1))
                .step_by(RUN_LEN)
                .map(|start| &coords[start..coords.len().min(start + RUN_LEN + 1)])
        })
        .filter_map(Run::new)
        .filter(|run| run.rect.intersects(clip))
        .collect();
    runs.sort_unstable_by(|a, b| a.rect.min().x.total_cmp(&b.rect.min().x));
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoundingRect, Densify, Euclidean, MapCoords, Translate, wkt};
    use std::iter::once;

    fn intersects_pairwise<T: GeoNum>(a: &LineString<T>, b: &LineString<T>) -> bool {
        a.lines()
            .any(|segment| b.lines().any(|other| segment.intersects(&other)))
    }

    /// Two combs whose teeth interlock without a contact at offset (0, 0). There are enough
    /// segments to pass the limit of the direct scan.
    fn combs() -> [LineString<f64>; 2] {
        let a = wkt!(LINESTRING(0. 0.,48. 0.,48. 32.,40. 32.,40. 8.,24. 8.,24. 32.,16. 32.,16. 8.,8. 8.,8. 32.,0. 32.,0. 0.));
        let b = wkt!(LINESTRING(10. 48.,10. 12.,14. 12.,14. 40.,28. 40.,28. 12.,36. 12.,36. 40.,52. 40.,52. 48.,10. 48.));
        let combs = [a, b].map(|comb| Euclidean.densify(&comb, 0.5));
        assert!(segment_count(combs.iter()) > MIN_SCAN);
        combs
    }

    fn assert_agrees_with_pairwise_comparison<T: GeoNum>(convert: impl Fn(f64) -> T) {
        let convert = |coord: Coord<f64>| Coord {
            x: convert(coord.x * 2.),
            y: convert(coord.y * 2.),
        };
        let [a, b] = combs();
        let mut counts = [0; 2];
        for dx in -4..=4 {
            for dy in -4..=4 {
                let a = a.map_coords(convert);
                let b = b
                    .translate(f64::from(dx) / 2., f64::from(dy) / 2.)
                    .map_coords(convert);
                let expected = intersects_pairwise(&a, &b);
                for (a, b) in [(&a, &b), (&b, &a)] {
                    let b_rect = b.bounding_rect().unwrap();
                    let runs = |line_string| once(line_string).map(|ls: &LineString<T>| &ls.0[..]);
                    assert_eq!(
                        any_segments_intersect(once(a), once(b), b_rect),
                        expected,
                        "offset ({dx}, {dy})"
                    );
                    assert_eq!(
                        any_runs_intersect(runs(a), runs(b), b_rect),
                        expected,
                        "runs at offset ({dx}, {dy})"
                    );
                }
                counts[usize::from(expected)] += 1;
            }
        }
        assert!(counts.iter().all(|count| *count > 10), "{counts:?}");
    }

    #[test]
    fn agrees_with_pairwise_comparison_f64() {
        assert_agrees_with_pairwise_comparison(|value| value);
    }

    #[test]
    fn agrees_with_pairwise_comparison_f32() {
        assert_agrees_with_pairwise_comparison(|value| value as f32);
    }

    #[test]
    fn agrees_with_pairwise_comparison_i32() {
        assert_agrees_with_pairwise_comparison(|value| value as i32);
    }

    // Exactly one segment of `a` crosses `b`, and each segment takes a turn: the last segment of a
    // run, and the segment at which the direct scan stops, are among them.
    #[test]
    fn finds_a_crossing_of_any_one_segment() {
        let a = Euclidean.densify(&wkt!(LINESTRING(0. 0.,64. 0.)), 1.);
        let clear = Euclidean.densify(&wkt!(LINESTRING(0. 1.,64. 1.)), 0.2);
        assert!(!any_segments_intersect(
            once(&a),
            once(&clear),
            wkt!(RECT(0. -1.,64. 1.))
        ));
        for i in 0..clear.0.len() {
            let mut b = clear.clone();
            b.0[i].y = -1.;
            let b_rect = b.bounding_rect().unwrap();
            assert!(any_segments_intersect(once(&a), once(&b), b_rect), "{i}");
            let a_rect = a.bounding_rect().unwrap();
            assert!(any_segments_intersect(once(&b), once(&a), a_rect), "{i}");
        }
    }

    // Both line strings have two runs. Only the first run of `a` and the second of `b` intersect,
    // and the first run of `b` is inside the x range of the second.
    #[test]
    fn a_long_run_that_starts_before_a_short_one() {
        let a = wkt!(LINESTRING(
            5. 1.,5. -1.,5. 1.,5. -1.,5. 1.,5. -1.,5. 1.,5. -1.,5. 1.,
            5. -1.,5. 1.,5. -1.,5. 1.,5. -1.,5. 1.,5. -1.,5. 1.,
            5. 8.,12. 8.
        ));
        let b = wkt!(LINESTRING(
            10. 5.,11. 5.,10. 5.,11. 5.,10. 5.,11. 5.,10. 5.,11. 5.,10. 5.,
            11. 5.,10. 5.,11. 5.,10. 5.,11. 5.,10. 5.,11. 5.,10. 5.,
            10. 0.,0. 0.,100. 0.
        ));
        for (a, b) in [(&a, &b), (&b, &a)] {
            let b_rect = b.bounding_rect().unwrap();
            assert!(any_runs_intersect(once(&a.0[..]), once(&b.0[..]), b_rect));
        }
    }

    // `total_cmp` sorts -0.0 before 0.0
    #[test]
    fn signed_zeros_are_equal() {
        let a = wkt!(LINESTRING(0.0 0.,0.0 4.));
        let b = wkt!(LINESTRING(-0.0 4.,-0.0 8.));
        let rect = |line_string: &LineString<f64>| line_string.bounding_rect().unwrap();
        for (a, b) in [(&a, &b), (&b, &a)] {
            assert!(any_runs_intersect(once(&a.0[..]), once(&b.0[..]), rect(b)));
        }
    }

    #[test]
    fn a_nan_does_not_hide_the_other_segments_of_its_run() {
        let line_string = wkt!(LINESTRING(0. 0.,1. 0.,2. 0.,3. 0.));
        for nan in [f64::NAN, -f64::NAN] {
            for (i, expected) in [
                (0, wkt!(RECT(1. 0.,3. 0.))),
                (1, wkt!(RECT(0. 0.,3. 0.))),
                (3, wkt!(RECT(0. 0.,2. 0.))),
            ] {
                let mut line_string = line_string.clone();
                line_string.0[i] = Coord { x: nan, y: nan };
                assert_eq!(Run::new(&line_string.0).unwrap().rect, expected);
            }
        }
        let all_nan = line_string.map_coords(|coord| Coord {
            x: coord.x,
            y: f64::NAN,
        });
        assert!(Run::new(&all_nan.0).is_none());
    }
}
