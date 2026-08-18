//! The pairs of collinear edges found between the two inputs.
//!
//! Not in JTS. The overlap of two collinear edges makes a node only at each
//! end of the overlap. Another ring or line of an input can touch one of the
//! edges between those ends:
//!
//! ```text
//!   A1 ━━━━━━┳━━━━━━   A1 and B1 are collinear.
//!   B1 ━━━━━━┻━━━━━━
//!           ╱ ╲        A vertex of A2 touches both.
//!         A2   A2
//! ```
//!
//! The intersection of A2 and B1 makes a node there, but without self-noding
//! nothing compares A1 with A2. If the node does not have the edges of A1,
//! B1 seems to be in the exterior of A1. JTS self-nodes such inputs (see
//! libgeos/geos#1558). That is slower, and it cannot use the edge index of a
//! prepared geometry, so this port adds the missing edge to the node.
//!
//! A node in the interior of the overlap always has a section of one edge of
//! the pair, because the element that made the node also intersects the edge
//! of the other input. That section is the key to find the second edge.

use std::cmp::Ordering;

use crate::GeoFloat;

use super::node_section::NodeSection;

/// An index of collinear edge pairs by either edge.
pub(crate) struct CollinearEdges<'e, F: GeoFloat> {
    /// Each pair in both orders, sorted by the first edge.
    pairs: Vec<[&'e NodeSection<F>; 2]>,
}

impl<'e, F: GeoFloat> CollinearEdges<'e, F> {
    pub fn new(edges: &'e [[NodeSection<F>; 2]]) -> Self {
        let mut pairs: Vec<_> = edges.iter().flat_map(|[a, b]| [[a, b], [b, a]]).collect();
        pairs.sort_unstable_by(|[a, _], [b, _]| a.compare(b));
        Self { pairs }
    }

    /// The edges that are collinear with the edge of `section`, whose node
    /// must be in the interior of that edge.
    pub fn collinear_with(
        &self,
        section: &NodeSection<F>,
    ) -> impl Iterator<Item = &NodeSection<F>> {
        let start = self
            .pairs
            .partition_point(|[edge, _]| edge.compare(section) == Ordering::Less);
        self.pairs[start..]
            .iter()
            .take_while(move |[edge, _]| *edge == section)
            .map(|[_, collinear]| *collinear)
    }
}

#[cfg(test)]
mod tests {
    use super::super::topology_predicate::InputIndex;
    use super::*;
    use crate::dimensions::Dimensions;
    use crate::{Coord, Line, wkt};

    fn section(input: InputIndex, edge: Line<f64>, node_pt: Coord<f64>) -> NodeSection<f64> {
        let dim = Dimensions::OneDimensional;
        let (v0, v1) = (Some(edge.start), Some(edge.end));
        NodeSection::new(input, dim, 1, -1, None, false, v0, node_pt, v1)
    }

    #[test]
    fn finds_the_other_edge_of_each_pair() {
        let a = wkt!(LINE(0. 0.,8. 0.));
        let b1 = wkt!(LINE(2. 0.,6. 0.));
        let b2 = wkt!(LINE(6. 0.,10. 0.));
        let edge = |input, line: Line<f64>| section(input, line, line.start);
        let edges = [
            [edge(InputIndex::A, a), edge(InputIndex::B, b2)],
            [edge(InputIndex::A, a), edge(InputIndex::B, b1)],
        ];
        let collinear_edges = CollinearEdges::new(&edges);

        let node_pt = wkt!(POINT(4. 0.)).0;
        let sections_at = |input, line| -> Vec<_> {
            collinear_edges
                .collinear_with(&section(input, line, node_pt))
                .filter_map(|edge| edge.at_interior_point(node_pt))
                .collect()
        };
        // The node is not on b2.
        let expected = section(InputIndex::B, b1, node_pt);
        assert_eq!(sections_at(InputIndex::A, a), [expected]);
        let expected = section(InputIndex::A, a, node_pt);
        assert_eq!(sections_at(InputIndex::B, b1), [expected]);
        assert_eq!(sections_at(InputIndex::B, a), []);
    }

    #[test]
    fn overlap_ends_are_not_interior_points() {
        let edge = wkt!(LINE(0. 0.,8. 0.));
        let section = section(InputIndex::A, edge, edge.start);
        assert_eq!(section.at_interior_point(edge.start), None);
        assert_eq!(section.at_interior_point(edge.end), None);
    }
}
