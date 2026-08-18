//! The edge phase of a relate evaluation: finds intersections between the
//! segments of the input geometries and feeds them to the
//! [`TopologyComputer`].
//!
//! Port of JTS `EdgeSegmentIntersector`, plus the candidate-pair sweeps
//! that replace JTS `MCIndexSegmentSetMutualIntersector` (the mutual,
//! base-indexed case) and `EdgeSetIntersector` (the self-noding union
//! case). Where JTS indexes monotone chains in an HPRtree, this port
//! indexes individual segments in an [`rstar::RTree`] – the established
//! pattern of the geomgraph edge-set intersector. A chain-level index is a
//! possible follow-up if benchmarks justify it.

use rstar::{AABB, RTree};

use crate::line_intersection::{LineIntersection, line_intersection};
use crate::relate::geomgraph::index::Segment;
use crate::{Coord, GeoFloat, Intersects, Line, Rect};

use super::relate_segment_string::RelateSegmentString;
use super::topology_computer::TopologyComputer;

/// Tests segments of [`RelateSegmentString`]s and adds any intersections
/// to the [`TopologyComputer`].
pub(crate) struct EdgeSegmentIntersector<'c, 'r, 'a, 'b, F: GeoFloat> {
    topo_computer: &'c mut TopologyComputer<'r, 'a, 'b, F>,
}

impl<'c, 'r, 'a, 'b, F: GeoFloat> EdgeSegmentIntersector<'c, 'r, 'a, 'b, F> {
    pub fn new(topo_computer: &'c mut TopologyComputer<'r, 'a, 'b, F>) -> Self {
        Self { topo_computer }
    }

    /// Whether the sweep can stop because the predicate value is known.
    pub fn is_done(&self) -> bool {
        self.topo_computer.is_result_known()
    }

    /// Processes one candidate segment pair. The caller must not pass a
    /// segment paired with itself.
    pub fn process_intersections(
        &mut self,
        ss0: &RelateSegmentString<F>,
        seg_index0: usize,
        ss1: &RelateSegmentString<F>,
        seg_index1: usize,
    ) {
        // Order the arguments so an A-input string comes first.
        if ss0.is_a() {
            self.add_intersections(ss0, seg_index0, ss1, seg_index1);
        } else {
            self.add_intersections(ss1, seg_index1, ss0, seg_index0);
        }
    }

    fn add_intersections(
        &mut self,
        ss_a: &RelateSegmentString<F>,
        seg_index_a: usize,
        ss_b: &RelateSegmentString<F>,
        seg_index_b: usize,
    ) {
        let a0 = ss_a.coord(seg_index_a);
        let a1 = ss_a.coord(seg_index_a + 1);
        let b0 = ss_b.coord(seg_index_b);
        let b1 = ss_b.coord(seg_index_b + 1);

        let (line_a, line_b) = (Line::new(a0, a1), Line::new(b0, b1));
        match line_intersection(line_a, line_b) {
            None => {}
            Some(LineIntersection::SinglePoint {
                intersection,
                is_proper,
            }) => {
                let is_exact = !is_proper
                    || (line_a.intersects(&intersection) && line_b.intersects(&intersection));
                if !is_exact && ss_a.is_a() != ss_b.is_a() {
                    // No vertex is at the exact point, so a node is not necessary.
                    let edge_a = ss_a.create_edge_section(seg_index_a);
                    let edge_b = ss_b.create_edge_section(seg_index_b);
                    if self
                        .topo_computer
                        .add_crossing(&edge_a, &edge_b, intersection)
                    {
                        return;
                    }
                }
                self.add_intersection_point(
                    ss_a,
                    seg_index_a,
                    ss_b,
                    seg_index_b,
                    IntersectionPoint {
                        coord: intersection,
                        is_proper,
                        is_exact,
                    },
                );
            }
            Some(LineIntersection::Collinear { intersection }) => {
                self.topo_computer.add_collinear_edges(
                    ss_a.create_edge_section(seg_index_a),
                    ss_b.create_edge_section(seg_index_b),
                );
                // A collinear overlap contributes both overlap endpoints,
                // neither of which is proper.
                for int_pt in [intersection.start, intersection.end] {
                    self.add_intersection_point(
                        ss_a,
                        seg_index_a,
                        ss_b,
                        seg_index_b,
                        IntersectionPoint {
                            coord: int_pt,
                            is_proper: false,
                            is_exact: true,
                        },
                    );
                }
            }
        }
    }

    fn add_intersection_point(
        &mut self,
        ss_a: &RelateSegmentString<F>,
        seg_index_a: usize,
        ss_b: &RelateSegmentString<F>,
        seg_index_b: usize,
        point: IntersectionPoint<F>,
    ) {
        let IntersectionPoint {
            coord: int_pt,
            is_proper,
            is_exact,
        } = point;
        // Ensure endpoint intersections are added once only, for their
        // canonical segments. Proper intersections lie on a unique segment
        // so do not need the check – and must not use it, since roundoff
        // in the computed intersection point makes it unreliable there.
        if is_proper
            || (ss_a.is_containing_segment(seg_index_a, int_pt)
                && ss_b.is_containing_segment(seg_index_b, int_pt))
        {
            let nsa = ss_a.create_node_section(seg_index_a, int_pt);
            let nsb = ss_b.create_node_section(seg_index_b, int_pt);
            self.topo_computer.add_intersection(nsa, nsb, is_exact);
        }
    }
}

struct IntersectionPoint<F: GeoFloat> {
    coord: Coord<F>,
    /// Whether the point is in the interior of both segments.
    is_proper: bool,
    /// Whether the point is exactly on both segments. A computed point is rounded.
    is_exact: bool,
}

/// Finds intersections between a base set of segment strings (indexed
/// once, reusable across queries) and a query set. Fills the role of JTS
/// `MCIndexSegmentSetMutualIntersector`.
pub(crate) struct MutualSegmentSetIntersector<F: GeoFloat> {
    base: Vec<RelateSegmentString<F>>,
    /// Segments are keyed by their string index in `base`.
    tree: RTree<Segment<F>>,
}

impl<F: GeoFloat> MutualSegmentSetIntersector<F> {
    /// Builds the index over the base segments, keeping only segments
    /// intersecting the envelope (if given).
    pub fn new(base: Vec<RelateSegmentString<F>>, env: Option<&Rect<F>>) -> Self {
        let segments = index_segments(&base, env);
        Self {
            base,
            tree: RTree::bulk_load(segments),
        }
    }

    /// Processes each query segment against the indexed base segments,
    /// stopping early once the predicate value is known.
    pub fn process(
        &self,
        query: &[RelateSegmentString<F>],
        intersector: &mut EdgeSegmentIntersector<'_, '_, '_, '_, F>,
    ) {
        for query_string in query {
            for (query_seg, p0, p1) in query_string.segments() {
                let env = AABB::from_corners(p0, p1);
                for candidate in self.tree.locate_in_envelope_intersecting(env) {
                    intersector.process_intersections(
                        &self.base[candidate.edge_idx],
                        candidate.segment_idx,
                        query_string,
                        query_seg,
                    );
                    if intersector.is_done() {
                        return;
                    }
                }
            }
        }
    }
}

/// Finds all intersections within the union of two segment-string sets,
/// including self-intersections. Fills the role of JTS
/// `EdgeSetIntersector`, used when self-noding is required.
pub(crate) fn intersect_all<F: GeoFloat>(
    edges: &[RelateSegmentString<F>],
    env: Option<&Rect<F>>,
    intersector: &mut EdgeSegmentIntersector<'_, '_, '_, '_, F>,
) {
    let tree = RTree::bulk_load(index_segments(edges, env));

    for query in tree.iter() {
        for candidate in tree.locate_in_envelope_intersecting(query.envelope) {
            // Compare each pair once, and never a segment with itself.
            if (candidate.edge_idx, candidate.segment_idx) <= (query.edge_idx, query.segment_idx) {
                continue;
            }
            intersector.process_intersections(
                &edges[query.edge_idx],
                query.segment_idx,
                &edges[candidate.edge_idx],
                candidate.segment_idx,
            );
            if intersector.is_done() {
                return;
            }
        }
    }
}

/// The index entries for the segments of the given strings, filtered to
/// the envelope, if any.
fn index_segments<F: GeoFloat>(
    strings: &[RelateSegmentString<F>],
    env: Option<&Rect<F>>,
) -> Vec<Segment<F>> {
    let mut segments = Vec::new();
    for (string_index, ss) in strings.iter().enumerate() {
        for (seg_index, p0, p1) in ss.segments() {
            if env.is_none_or(|env| env.intersects(&Rect::new(p0, p1))) {
                segments.push(Segment::new(string_index, seg_index, p0, p1));
            }
        }
    }
    segments
}

#[cfg(test)]
mod tests {
    // Not from JTS: a plumbing test for the edge phase ahead of the
    // driver. Two crossing lines must produce a 0-dimensional
    // interior/interior intersection via node evaluation.
    use super::super::im_predicate::RelateMatrixPredicate;
    use super::super::relate_geometry::RelateGeometry;
    use super::super::relate_point_locator::Mode;
    use super::super::topology_computer::TopologyComputer;
    use super::super::topology_predicate::InputIndex;
    use super::*;
    use crate::coordinate_position::CoordPos;
    use crate::dimensions::Dimensions;
    use crate::geometry_cow::GeometryCow;
    use crate::wkt;

    #[test]
    fn crossing_lines_interiors_intersect_zero_dimensional() {
        let a = wkt!(LINESTRING (0. 0., 2. 2.));
        let b = wkt!(LINESTRING (0. 2., 2. 0.));
        let cow_a = GeometryCow::from(&a);
        let cow_b = GeometryCow::from(&b);
        let geom_a = RelateGeometry::new(&cow_a, Mode::Simple);
        let geom_b = RelateGeometry::new(&cow_b, Mode::Simple);

        let mut predicate = RelateMatrixPredicate::new();
        {
            let mut computer = TopologyComputer::new(&mut predicate, &geom_a, &geom_b);
            let edges_a = geom_a.extract_segment_strings(InputIndex::A, None);
            let edges_b = geom_b.extract_segment_strings(InputIndex::B, None);

            let mutual = MutualSegmentSetIntersector::new(edges_a, None);
            let mut intersector = EdgeSegmentIntersector::new(&mut computer);
            mutual.process(&edges_b, &mut intersector);

            computer.evaluate_nodes();
            computer.finish();
        }
        let im = predicate.into_im();
        assert_eq!(
            im.get(CoordPos::Inside, CoordPos::Inside),
            Dimensions::ZeroDimensional
        );
    }

    /// The hole touches the edge of the shell that the line is on.
    #[test]
    fn mutual_sweep_adds_the_touched_edge_to_the_node() {
        let a = wkt!(POLYGON((0. 0.,8. 0.,8. 8.,0. 8.,0. 0.),(8. 4.,6. 3.,6. 5.,8. 4.)));
        let b = wkt!(LINESTRING(8. 0.,8. 8.));
        let cow_a = GeometryCow::from(&a);
        let cow_b = GeometryCow::from(&b);
        let geom_a = RelateGeometry::new(&cow_a, Mode::Simple);
        let geom_b = RelateGeometry::new(&cow_b, Mode::Simple);

        let mut predicate = RelateMatrixPredicate::new();
        let mut computer = TopologyComputer::new(&mut predicate, &geom_a, &geom_b);
        let edges_a = geom_a.extract_segment_strings(InputIndex::A, None);
        let edges_b = geom_b.extract_segment_strings(InputIndex::B, None);
        let mutual = MutualSegmentSetIntersector::new(edges_a, None);
        mutual.process(&edges_b, &mut EdgeSegmentIntersector::new(&mut computer));
        computer.evaluate_nodes();
        computer.finish();

        let im = predicate.into_im();
        assert_eq!(
            im.get(CoordPos::OnBoundary, CoordPos::Inside),
            Dimensions::OneDimensional
        );
        assert_eq!(
            im.get(CoordPos::Inside, CoordPos::Inside),
            Dimensions::Empty
        );
    }

    #[test]
    fn self_noding_sweep_finds_the_same_crossing() {
        let a = wkt!(LINESTRING (0. 0., 2. 2.));
        let b = wkt!(LINESTRING (0. 2., 2. 0.));
        let cow_a = GeometryCow::from(&a);
        let cow_b = GeometryCow::from(&b);
        let geom_a = RelateGeometry::new(&cow_a, Mode::Simple);
        let geom_b = RelateGeometry::new(&cow_b, Mode::Simple);

        let mut predicate = RelateMatrixPredicate::new();
        {
            let mut computer = TopologyComputer::new(&mut predicate, &geom_a, &geom_b);
            let mut edges = geom_a.extract_segment_strings(InputIndex::A, None);
            edges.extend(geom_b.extract_segment_strings(InputIndex::B, None));

            let mut intersector = EdgeSegmentIntersector::new(&mut computer);
            intersect_all(&edges, None, &mut intersector);

            computer.evaluate_nodes();
            computer.finish();
        }
        let im = predicate.into_im();
        assert_eq!(
            im.get(CoordPos::Inside, CoordPos::Inside),
            Dimensions::ZeroDimensional
        );
    }
}
