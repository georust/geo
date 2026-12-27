use super::kernels::{Kernel, Orientation};
use crate::{Coord, GeoFloat, Polygon, TriangulateEarcut};
use std::collections::HashMap;

/// Decompose a polygon into convex pieces using the Hertel-Mehlhorn algorithm.
///
/// Requires the `earcut` feature, which is enabled by default.
pub trait ConvexDecomposition<T: GeoFloat> {
    /// Returns convex, hole-free polygons with disjoint interiors covering the input.
    /// The input must be a valid polygon. An empty polygon yields no pieces.
    ///
    /// Starting from an Earcut triangulation, the algorithm greedily removes
    /// diagonals that preserve convexity. It may produce more than the minimum
    /// number of pieces. For *n* triangles, scanning boundaries and updating
    /// triangle ownership takes O(n²) time in the worst case and O(n) space.
    ///
    /// # Examples
    ///
    /// ```
    /// use geo::{ConvexDecomposition, wkt};
    ///
    /// let polygon = wkt!(POLYGON((0. 0., 3. 0., 3. 1., 1. 1., 1. 3., 0. 3., 0. 0.)));
    /// assert_eq!(polygon.convex_decomposition().len(), 2);
    /// ```
    fn convex_decomposition(&self) -> Vec<Polygon<T>>;
}

impl<T: GeoFloat> ConvexDecomposition<T> for Polygon<T> {
    fn convex_decomposition(&self) -> Vec<Polygon<T>> {
        if self.exterior().0.is_empty() {
            return vec![];
        }

        let mesh = self.earcut_triangulation();
        let coord = |i: usize| Coord::from(mesh.vertices[i]);
        let turn = |a, b, c| T::Ker::orient2d(coord(a), coord(b), coord(c));
        let mut pieces = Vec::new();
        let mut edges = HashMap::new();
        let mut diagonals = Vec::new();

        for &[a, b, c] in mesh.triangle_indices.as_chunks::<3>().0 {
            // Earcut emits CCW triangles. Flipping a sliver that robustly
            // tests clockwise would make it overlap its neighbors.
            if turn(a, b, c) != Orientation::CounterClockwise {
                continue;
            }
            let id = pieces.len();
            pieces.push(vec![a, b, c]);
            // Record diagonals as we encounter their second triangle so that
            // the merge order is independent of the hash table's iteration order.
            for (u, v) in [(a, b), (b, c), (c, a)] {
                if let Some(other) = edges.remove(&(v, u)) {
                    diagonals.push((id, other, u, v));
                } else {
                    edges.insert((u, v), id);
                }
            }
        }

        let mut owner: Vec<_> = (0..pieces.len()).collect();
        for (a, b, u, v) in diagonals {
            let (left, right) = (owner[a], owner[b]);
            if left == right {
                continue;
            }

            // Put the shared edge across the wrap of each CCW boundary.
            // The remaining paths run v ... u and u ... v respectively.
            let [p, q] = pieces.get_disjoint_mut([left, right]).unwrap();
            let Some(start_p) = p.iter().position(|&i| i == v) else {
                continue;
            };
            let Some(start_q) = q.iter().position(|&i| i == u) else {
                continue;
            };
            p.rotate_left(start_p);
            q.rotate_left(start_q);
            if p.last() != Some(&u) || q.last() != Some(&v) {
                continue;
            }

            // Only the turns at u and v change when the paths are joined.
            if turn(p[p.len() - 2], u, q[1]) == Orientation::Clockwise
                || turn(q[q.len() - 2], v, p[1]) == Orientation::Clockwise
            {
                continue;
            }

            p.pop();
            q.pop();
            p.extend(std::mem::take(q));
            for id in &mut owner {
                if *id == right {
                    *id = left;
                }
            }
        }

        pieces
            .into_iter()
            .filter(|ring| !ring.is_empty())
            .map(|ring| Polygon::new(ring.into_iter().map(coord).collect(), vec![]))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Area, BooleanOps, IsConvex, Validation, unary_union, wkt};

    fn check(polygon: Polygon<f64>) -> usize {
        check_with_xor_tolerance(polygon, 1e-9)
    }

    fn check_with_xor_tolerance(polygon: Polygon<f64>, tolerance: f64) -> usize {
        let pieces = polygon.convex_decomposition();
        assert!(!pieces.is_empty());
        for piece in &pieces {
            assert!(piece.is_valid());
            assert!(piece.interiors().is_empty());
            assert!(piece.exterior().is_convex());
        }
        let area: f64 = pieces.iter().map(Area::unsigned_area).sum();
        assert!((area - polygon.unsigned_area()).abs() < 1e-9);
        assert!(unary_union(&pieces).xor(&polygon).unsigned_area() < tolerance);
        pieces.len()
    }

    #[test]
    fn empty() {
        assert!(Polygon::<f64>::empty().convex_decomposition().is_empty());
    }

    #[test]
    fn convex_inputs() {
        assert_eq!(check(wkt!(POLYGON((0. 0., 2. 0., 0. 2., 0. 0.)))), 1);
        assert_eq!(check(wkt!(POLYGON((0. 0., 3. 0., 3. 2., 0. 2., 0. 0.)))), 1);
    }

    #[test]
    fn l_shape() {
        let polygon = wkt!(POLYGON((0. 0., 3. 0., 3. 1., 1. 1., 1. 3., 0. 3., 0. 0.)));
        assert_eq!(check(polygon), 2);
    }

    #[test]
    fn inverted_earcut_sliver() {
        let polygon = wkt!(POLYGON((
            -30. 50., 0. 0., 20. 10., 31.84 38.56, 60. 50., 73.232 88.688, 10. 110., -30. 50.
        )));
        // Boolean overlay rounds the nearly collinear decimal coordinates.
        check_with_xor_tolerance(polygon, 1e-6);
    }

    #[test]
    fn multiple_reflex_vertices() {
        let polygon =
            wkt!(POLYGON((0. 0., 5. 0., 5. 4., 4. 4., 4. 1., 1. 1., 1. 4., 0. 4., 0. 0.)));
        assert_eq!(check(polygon), 3);
    }

    #[test]
    fn rectangular_hole() {
        check(wkt!(POLYGON(
            (0. 0., 6. 0., 6. 6., 0. 6., 0. 0.),
            (2. 2., 2. 4., 4. 4., 4. 2., 2. 2.)
        )));
    }

    #[test]
    fn clockwise_with_collinear_vertices() {
        let polygon = wkt!(POLYGON((0. 0., 0. 2., 1. 2., 3. 2., 3. 0., 0. 0.)));
        assert_eq!(check(polygon), 1);
    }
}
