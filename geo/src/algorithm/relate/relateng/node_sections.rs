//! Accumulates all the node sections at one node point and builds the
//! corresponding [`RelateNode`].
//!
//! Port of JTS `NodeSections`.

use crate::{Coord, GeoFloat, Rect, coord};

use super::collinear_edges::CollinearEdges;
use super::node_section::NodeSection;
use super::polygon_node_converter;
use super::relate_node::RelateNode;
use super::topology_predicate::InputIndex;

pub(crate) struct NodeSections<F: GeoFloat> {
    node_pt: Coord<F>,
    is_exact: bool,
    sections: Vec<NodeSection<F>>,
}

impl<F: GeoFloat> NodeSections<F> {
    /// `is_exact` is whether the node is exactly on all its edges. A computed
    /// point can be off its edges by less than one ULP.
    pub fn new(node_pt: Coord<F>, is_exact: bool) -> Self {
        Self {
            node_pt,
            is_exact,
            sections: Vec::new(),
        }
    }

    pub fn coordinate(&self) -> Coord<F> {
        self.node_pt
    }

    pub fn add_node_section(&mut self, section: NodeSection<F>) {
        self.sections.push(section);
    }

    /// Whether this node is in the interior of an edge of either input.
    pub fn has_proper_section(&self) -> bool {
        self.sections.iter().any(|ns| ns.is_proper())
    }

    pub fn is_exact(&self) -> bool {
        self.is_exact
    }

    /// A rectangle around the exact node. See [`error_bounds`].
    pub fn error_bounds(&self) -> Rect<F> {
        if self.is_exact {
            Rect::new(self.node_pt, self.node_pt)
        } else {
            error_bounds(self.node_pt)
        }
    }

    /// Adds the sections of the collinear edges that contain this node in
    /// their interior.
    pub fn add_collinear_sections(&mut self, collinear_edges: &CollinearEdges<F>) {
        let collinear_sections: Vec<_> = self
            .sections
            .iter()
            .filter(|ns| ns.is_proper())
            .flat_map(|ns| collinear_edges.collinear_with(ns))
            .filter_map(|edge| edge.at_interior_point(self.node_pt))
            .collect();
        self.sections.extend(collinear_sections);
    }

    /// Adds the sections of another node at the same point.
    pub fn append(&mut self, mut other: Self) {
        self.sections.append(&mut other.sections);
    }

    /// The parent polygonal element id of the first section of the given
    /// input that lies on a polygon boundary, if any.
    pub fn polygonal_id(&self, input: InputIndex) -> Option<usize> {
        self.sections
            .iter()
            .filter(|ns| ns.input() == input)
            .find_map(|ns| ns.polygonal_id())
    }

    /// The ids of the polygonal elements of the given input that have a
    /// section at this node.
    pub fn polygonal_ids(&self, input: InputIndex) -> Vec<usize> {
        let sections = self.sections.iter().filter(|ns| ns.input() == input);
        let mut ids: Vec<_> = sections.filter_map(|ns| ns.polygonal_id()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Builds the node with its edges, converting runs of sections that
    /// belong to one polygon from the touching-rings model to the
    /// self-touch model first.
    pub fn create_node(&mut self) -> RelateNode<F> {
        // Sort the sections so that lines come before areas and sections
        // from the same polygon are contiguous.
        self.sections.sort_by(|a, b| a.compare(b));

        let mut node = RelateNode::new(self.node_pt);
        // The first section of the current input that has an area.
        let mut first_area = None;
        for run in self.sections.chunk_by(|a, b| a.is_same_polygon(b)) {
            let is_overlap = first_area.is_some_and(|first: &NodeSection<F>| {
                first.is_same_geometry(&run[0]) && first.polygonal_id() != run[0].polygonal_id()
            });
            if run[0].is_area() && first_area.is_none_or(|first| !first.is_same_geometry(&run[0])) {
                first_area = Some(&run[0]);
            }
            // Multiple polygon sections incident at the node are converted
            // to maximal-ring structure.
            if run.len() > 1 && run[0].is_area() {
                let sections = polygon_node_converter::convert(run.to_vec());
                node.add_edges_list(&sections, is_overlap);
            } else {
                node.add_edges_list(run, is_overlap);
            }
        }
        node
    }
}

/// A rectangle around the exact point that `p` is rounded from. It can miss that
/// point if a coordinate of `p` is much nearer to 0 than the ends of the edges.
pub(crate) fn error_bounds<F: GeoFloat>(p: Coord<F>) -> Rect<F> {
    let error = coord! { x: p.x.abs() * F::epsilon(), y: p.y.abs() * F::epsilon() };
    Rect::new(p - error, p + error)
}
