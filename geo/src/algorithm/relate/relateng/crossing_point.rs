//! The exact point where the interiors of two edges cross.
//!
//! The coordinates of a crossing point are in general not representable. Its
//! position relative to a line is the sign of a polynomial in the input
//! coordinates. This module calculates that polynomial with double-double
//! arithmetic and an error bound. A sign that is not certain is `None`.

use std::cmp::Ordering;

use num_traits::NumCast;

use super::node_sections::error_bounds;
use crate::kernels::{Kernel, Orientation};
use crate::line_intersection::double_double::DD;
use crate::{Coord, GeoFloat, Intersects, Line, LinesIter, Polygon, Rect};

/// A bound on the relative error of a few double-double operations. The error of
/// one operation is less than 2^-102.
const RELATIVE_ERROR: f64 = 1.0 / (1u128 << 98) as f64;

/// A value with a bound on its absolute error.
#[derive(Clone, Copy)]
struct Bounded {
    value: DD,
    error: f64,
}

impl Bounded {
    fn difference(p: f64, q: f64) -> Self {
        // The difference of two numbers is exact in this arithmetic.
        Self {
            value: DD::new(p) - DD::new(q),
            error: 0.0,
        }
    }

    /// `a * b - c * d`
    fn determinant(a: Self, b: Self, c: Self, d: Self) -> Self {
        let error = |p: Self, q: Self| {
            let (abs_p, abs_q) = (p.value.value().abs(), q.value.value().abs());
            abs_p * abs_q * RELATIVE_ERROR + abs_p * q.error + abs_q * p.error + p.error * q.error
        };
        Self {
            value: a.value * b.value - c.value * d.value,
            error: 2.0 * (error(a, b) + error(c, d)),
        }
    }

    fn sign(self) -> Option<Ordering> {
        let value = self.value.value();
        if value > self.error {
            Some(Ordering::Greater)
        } else if value < -self.error {
            Some(Ordering::Less)
        } else {
            None
        }
    }
}

/// The point where the interiors of two edges cross.
pub(crate) struct CrossingPoint<F: GeoFloat> {
    edge: Line<F>,
    crossing_edge: Line<F>,
    /// The sides of `crossing_edge` that the ends of `edge` are on.
    sides: [Bounded; 2],
    bounds: Rect<F>,
}

impl<F: GeoFloat> CrossingPoint<F> {
    /// `rounded` is the calculated point.
    pub fn new(edge: Line<F>, crossing_edge: Line<F>, rounded: Coord<F>) -> Self {
        Self {
            edge,
            crossing_edge,
            sides: [edge.start, edge.end].map(|p| side(crossing_edge, p)),
            bounds: error_bounds(rounded),
        }
    }

    /// A rectangle around the point. See [`error_bounds`].
    pub fn bounds(&self) -> Rect<F> {
        self.bounds
    }

    /// Whether the point is in the interior of a polygon. The result is `None` if
    /// the point is on an edge, or if this is not certain.
    pub fn is_in_polygon(&self, polygon: &Polygon<F>) -> Option<bool> {
        let mut is_inside = false;
        for edge in polygon.lines_iter() {
            let is_above = self.is_above(edge.start.y)?;
            let is_crossed = is_above != self.is_above(edge.end.y)?;
            if is_crossed || edge.intersects(&self.bounds) {
                let is_left = self.side_of(edge)? == Orientation::CounterClockwise;
                // An upward edge is to the right of a point on its left.
                is_inside ^= is_crossed && is_left == is_above;
            }
        }
        Some(is_inside)
    }

    /// Whether the point is above or on the horizontal line at `y`.
    fn is_above(&self, y: F) -> Option<bool> {
        if y < self.bounds.min().y || y > self.bounds.max().y {
            return Some(y < self.bounds.min().y);
        }
        for line in [self.edge, self.crossing_edge] {
            if line.start.y >= y && line.end.y >= y {
                return Some(true);
            }
            if line.start.y <= y && line.end.y <= y {
                return Some(false);
            }
        }
        let [start, end] =
            [self.edge.start, self.edge.end].map(|p| Bounded::difference(f64(p.y), f64(y)));
        Some(self.interpolate(start, end)? == Ordering::Greater)
    }

    /// The side of a line that the point is on.
    fn side_of(&self, line: Line<F>) -> Option<Orientation> {
        for edge in [self.edge, self.crossing_edge] {
            let start = F::Ker::orient2d(line.start, line.end, edge.start);
            let end = F::Ker::orient2d(line.start, line.end, edge.end);
            match (start, end) {
                (Orientation::Collinear, Orientation::Collinear) => return None,
                (Orientation::Collinear, side) | (side, Orientation::Collinear) => {
                    return Some(side);
                }
                (start, end) if start == end => return Some(start),
                _ => {}
            }
        }
        let [start, end] = [self.edge.start, self.edge.end].map(|p| side(line, p));
        Some(match self.interpolate(start, end)? {
            Ordering::Greater => Orientation::CounterClockwise,
            _ => Orientation::Clockwise,
        })
    }

    /// The sign at the point of a linear function with the given values at the
    /// ends of `edge`.
    fn interpolate(&self, start: Bounded, end: Bounded) -> Option<Ordering> {
        let [side_start, side_end] = self.sides;
        let sign = Bounded::determinant(start, side_end, end, side_start).sign()?;
        // The weights `side_end` and `-side_start` have the same sign.
        match side_end.sign()? {
            Ordering::Less => Some(sign.reverse()),
            _ => Some(sign),
        }
    }
}

/// Positive if `p` is on the left of the line.
fn side<F: GeoFloat>(line: Line<F>, p: Coord<F>) -> Bounded {
    let difference = |p: F, q: F| Bounded::difference(f64(p), f64(q));
    Bounded::determinant(
        difference(line.start.x, p.x),
        difference(line.end.y, p.y),
        difference(line.start.y, p.y),
        difference(line.end.x, p.x),
    )
}

fn f64<F: GeoFloat>(value: F) -> f64 {
    <f64 as NumCast>::from(value).unwrap_or(f64::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wkt;

    #[test]
    fn position_relative_to_a_near_edge() {
        // The edges cross at (1/3 1/3).
        let edge = wkt!(LINE (0. 0., 1. 1.));
        let crossing_edge = wkt!(LINE (0. 1., 0.5 0.));
        let third = 1. / 3.;
        let point = CrossingPoint::new(edge, crossing_edge, Coord { x: third, y: third });

        let polygon = wkt!(POLYGON ((0. 0., 1. 0., 0. 0.5000000000000001, 0. 0.)));
        assert_eq!(point.is_in_polygon(&polygon), Some(true));
        let polygon = wkt!(POLYGON ((0. 0., 1. 0., 0. 0.49999999999999994, 0. 0.)));
        assert_eq!(point.is_in_polygon(&polygon), Some(false));
        // The point is on the edge.
        let polygon = wkt!(POLYGON ((0. 0., 1. 0., 0. 0.5, 0. 0.)));
        assert_eq!(point.is_in_polygon(&polygon), None);
    }
}
