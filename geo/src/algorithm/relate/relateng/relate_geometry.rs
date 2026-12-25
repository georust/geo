//! One input geometry of a relate evaluation, with cached metadata and the
//! machinery to locate points on it and extract its edges.
//!
//! Port of JTS `RelateGeometry`.
//!
//! Dimension semantics follow JTS: `dimension()` includes the type dimension
//! of empty geometries (an empty polygon has dimension 2, and empty elements
//! of a collection count); `dimension_real()` is the dimension of the
//! non-empty content. Unlike in JTS, a zero-length line is a point in both. A
//! `Rect` of zero width is a line in both.
//!
//! Polygonal elements are identified by their index in
//! [`super::relate_point_locator::GeometryElements`], so node sections and
//! the point locator agree on which element a node belongs to.

use std::cell::OnceCell;
use std::ops::ControlFlow;

use crate::bounding_rect::BoundingRect;
use crate::coordinate_position::CoordPos;
use crate::dimensions::{Dimensions, HasDimensions};
use crate::geometry_cow::GeometryCow;
use crate::relate::geomgraph::node_map::NodeKey;
use crate::winding_order::{Winding, WindingOrder};
use crate::{Coord, GeoFloat, Intersects, Line, LineString, Polygon, Rect};

use super::dimension_location::DimensionLocation;
use super::edge_crossing::{AlongEdge, EdgeCrossing};
use super::node_section::NodeSection;
use super::relate_point_locator::{Element, Mode, RelatePointLocator, visit_elements};
use super::relate_segment_string::RelateSegmentString;
use super::topology_predicate::InputIndex;

/// The metadata of a relate input that costs a walk of its coordinates:
/// the envelope and the dimension analysis. A prepared geometry computes
/// it once and reuses it across evaluations.
#[derive(Clone, Copy)]
pub(crate) struct GeometryMeta<F: GeoFloat> {
    env: Option<Rect<F>>,
    geom_dim: Dimensions,
    has_points: bool,
    has_lines: bool,
    has_areas: bool,
    has_multiple_polygonals: bool,
}

impl<F: GeoFloat> GeometryMeta<F> {
    pub fn of(geom: &GeometryCow<'_, F>) -> Self {
        let analysis = DimensionAnalysis::of(geom);
        Self {
            env: geom.bounding_rect(),
            geom_dim: type_dimension(geom),
            has_points: analysis.has_points,
            has_lines: analysis.has_lines,
            has_areas: analysis.polygonal_count > 0,
            has_multiple_polygonals: analysis.polygonal_count > 1,
        }
    }

    /// The geometry envelope; `None` for an empty geometry.
    pub fn envelope(&self) -> Option<Rect<F>> {
        self.env
    }
}

pub(crate) struct RelateGeometry<'a, F: GeoFloat> {
    geom: &'a GeometryCow<'a, F>,
    mode: Mode<'a, F>,
    meta: GeometryMeta<F>,
    locator: OnceCell<RelatePointLocator<'a, F>>,
}

impl<'a, F: GeoFloat> RelateGeometry<'a, F> {
    pub fn new(geom: &'a GeometryCow<'a, F>, mode: Mode<'a, F>) -> Self {
        Self::with_meta(geom, mode, GeometryMeta::of(geom))
    }

    /// An instance over metadata computed earlier for the same geometry.
    pub fn with_meta(
        geom: &'a GeometryCow<'a, F>,
        mode: Mode<'a, F>,
        meta: GeometryMeta<F>,
    ) -> Self {
        Self {
            geom,
            mode,
            meta,
            locator: OnceCell::new(),
        }
    }

    /// The geometry envelope; `None` for an empty geometry (the JTS null
    /// envelope).
    pub fn envelope(&self) -> Option<Rect<F>> {
        self.meta.env
    }

    /// The dimension of the geometry, including its empty elements.
    pub fn dimension(&self) -> Dimensions {
        self.meta.geom_dim
    }

    pub fn has_dimension(&self, dim: Dimensions) -> bool {
        match dim {
            Dimensions::ZeroDimensional => self.meta.has_points,
            Dimensions::OneDimensional => self.meta.has_lines,
            Dimensions::TwoDimensional => self.meta.has_areas,
            Dimensions::Empty => false,
        }
    }

    pub fn has_area_and_line(&self) -> bool {
        self.meta.has_areas && self.meta.has_lines
    }

    /// Whether the geometry is a collection of polygonal elements that can
    /// overlap or be adjacent. Part of a ring can then be in the interior of
    /// the geometry.
    pub fn has_multiple_polygonals(&self) -> bool {
        self.meta.has_multiple_polygonals
    }

    /// The dimension of the non-empty elements; an empty geometry has
    /// dimension `Empty`.
    pub fn dimension_real(&self) -> Dimensions {
        if self.is_empty() {
            return Dimensions::Empty;
        }
        if self.meta.has_areas {
            return Dimensions::TwoDimensional;
        }
        if self.meta.has_lines {
            return Dimensions::OneDimensional;
        }
        Dimensions::ZeroDimensional
    }

    pub fn has_edges(&self) -> bool {
        self.meta.has_lines || self.meta.has_areas
    }

    fn locator(&self) -> &RelatePointLocator<'a, F> {
        self.locator
            .get_or_init(|| RelatePointLocator::new(self.geom, self.mode))
    }

    /// The non-empty linear elements with their envelopes, in document
    /// order.
    pub fn lines(&self) -> impl Iterator<Item = (&LineString<F>, Rect<F>)> {
        self.locator().lines()
    }

    /// The non-empty member polygons in document order, each with the id
    /// of its parent polygonal element and a function that gives its
    /// envelope.
    pub fn polygon_members(
        &self,
    ) -> impl Iterator<Item = (usize, &Polygon<F>, impl Fn() -> Rect<F>)> {
        self.locator().polygon_members()
    }

    /// Whether a node point lies in the interior of the geometry's area,
    /// excluding the polygonal element the node belongs to. This occurs
    /// for nodes of a geometry inside an overlapping polygon of a
    /// GeometryCollection.
    pub fn is_node_in_area(&self, node_pt: Coord<F>, parent_polygonal_id: Option<usize>) -> bool {
        self.meta.has_areas
            && self.locate_node_with_dim(node_pt, parent_polygonal_id)
                == DimensionLocation::AreaInterior
    }

    /// Whether a point lies in the interior of a polygonal element that is not
    /// in `polygonal_ids`.
    pub fn is_in_other_polygonal(&self, pt: Coord<F>, polygonal_ids: &[usize]) -> bool {
        self.locator().is_in_other_polygonal(pt, polygonal_ids)
    }

    /// Whether an edge of a polygonal element that is not in `polygonal_ids`
    /// intersects a rectangle.
    pub fn is_on_other_polygonal_edge(&self, rect: Rect<F>, polygonal_ids: &[usize]) -> bool {
        self.locator()
            .is_on_other_polygonal_edge(rect, polygonal_ids)
    }

    /// Whether an edge of the geometry intersects a rectangle.
    pub fn is_on_edge(&self, rect: Rect<F>) -> bool {
        self.meta.env.is_some_and(|env| env.intersects(&rect))
            && (self.is_on_other_polygonal_edge(rect, &[]) || self.locator().is_on_line_edge(rect))
    }

    /// Locates a node point. A node of a purely polygonal geometry is
    /// always on its boundary, which needs no locator. This is not the case
    /// for a mixed collection, where the node may be in the interior of a
    /// polygon.
    fn locate_node_with_dim(
        &self,
        pt: Coord<F>,
        parent_polygonal_id: Option<usize>,
    ) -> DimensionLocation {
        if self.is_polygonal() {
            return DimensionLocation::AreaBoundary;
        }
        self.locator().locate_node_with_dim(pt, parent_polygonal_id)
    }

    pub fn locate_line_end_with_dim(&self, p: Coord<F>) -> DimensionLocation {
        self.locator().locate_line_end_with_dim(p)
    }

    /// Locates a vertex of a polygon. A vertex of a Polygon or
    /// MultiPolygon is on the boundary, but a vertex of an overlapped
    /// polygon in a GeometryCollection may be in the interior.
    pub fn locate_area_vertex(&self, pt: Coord<F>) -> CoordPos {
        // No parent element needs to be passed, because the point is an
        // exact vertex, which is detected as being on the boundary of its
        // own polygon.
        self.locate_node(pt, None)
    }

    pub fn locate_node(&self, pt: Coord<F>, parent_polygonal_id: Option<usize>) -> CoordPos {
        self.locate_node_with_dim(pt, parent_polygonal_id)
            .location()
    }

    pub fn locate_with_dim(&self, pt: Coord<F>) -> DimensionLocation {
        // Envelope fast rejection: a point outside the (cached) envelope is
        // exterior without a locator walk. This restores the performance of
        // full-matrix evaluation on envelope-disjoint inputs, where every
        // point-phase locate lands here.
        match self.meta.env {
            Some(env) if env.intersects(&pt) => self.locator().locate_with_dim(pt),
            _ => DimensionLocation::Exterior,
        }
    }

    /// Whether the geometry requires self-noding for correct evaluation of
    /// specific spatial predicates. Self-noding is required for geometries
    /// which may self-cross: lines, and overlapping elements in
    /// GeometryCollections. Polygonal geometries do not require it, since
    /// their rings do not cross. Where a ring touches the interior of an edge
    /// of another ring, node evaluation adds the edge.
    pub fn is_self_noding_required(&self) -> bool {
        self.meta.has_lines || self.meta.has_multiple_polygonals
    }

    /// Whether all nodes of the geometry are nodes of one polygonal element,
    /// and are thus on its boundary. The points of a mixed collection are not
    /// nodes.
    fn is_polygonal(&self) -> bool {
        self.meta.has_areas && !self.meta.has_lines && !self.meta.has_multiple_polygonals
    }

    /// The topology of this geometry where the interiors of an edge of A and an
    /// edge of B cross. `edge` is the edge of this geometry (`input`), `p` is the
    /// rounded point, and no vertex is at the exact point. The result is `None` if
    /// an edge of another polygon is too near to be sure.
    ///
    /// If this geometry has lines only, `is_overlap_known` is whether to find out
    /// if a line is on `crossing_edge`.
    pub fn locate_crossing(
        &self,
        input: InputIndex,
        edge: &NodeSection<F>,
        crossing_edge: Line<F>,
        p: Coord<F>,
        is_overlap_known: bool,
    ) -> Option<EdgeCrossing> {
        let (own, crossing) = if self.is_polygonal() {
            // No other edge of the polygon is at the point.
            (AlongEdge::RING, AlongEdge::line(Some(false)))
        } else if !self.meta.has_areas && !is_overlap_known {
            (AlongEdge::line(Some(true)), AlongEdge::line(None))
        } else {
            let id = edge.polygonal_id();
            let locator = self.locator();
            locator.locate_crossing(edge.edge()?, id, crossing_edge, p)?
        };
        Some(match input {
            InputIndex::A => EdgeCrossing::new(own, crossing),
            InputIndex::B => EdgeCrossing::new(crossing, own),
        })
    }

    /// Whether the interior of the geometry can contain a part of a polygon
    /// ring.
    pub fn has_covered_rings(&self) -> bool {
        self.meta.has_areas && !self.is_polygonal()
    }

    pub fn is_empty(&self) -> bool {
        self.meta.env.is_none()
    }

    pub fn has_boundary(&self) -> bool {
        self.locator().has_boundary()
    }

    /// The sorted, distinct coordinates of the point elements. Only used for
    /// geometries with real dimension 0.
    pub fn unique_points(&self) -> Vec<NodeKey<F>> {
        let mut points = Vec::new();
        visit_point_coords(self.geom, |c| {
            points.push(NodeKey(c));
            ControlFlow::Continue(())
        });
        points.sort();
        points.dedup();
        points
    }

    /// Applies `f` in document order to the point-element coordinates that
    /// are not covered by a higher-dimension element of the geometry,
    /// stopping when `f` breaks.
    pub fn for_each_effective_point(&self, mut f: impl FnMut(Coord<F>) -> ControlFlow<()>) {
        let has_higher_elements = self.dimension_real() > Dimensions::ZeroDimensional;
        visit_point_coords(self.geom, |p| {
            if has_higher_elements
                && self.locate_with_dim(p).dimension() != Dimensions::ZeroDimensional
            {
                ControlFlow::Continue(())
            } else {
                f(p)
            }
        });
    }

    /// Extracts the segment strings of the geometry which intersect a given
    /// envelope. If the envelope is `None`, all edges are extracted.
    ///
    /// Polygonal element ids are those of the point locator, independent of
    /// the envelope filter, so they are stable across extractions.
    pub fn extract_segment_strings(
        &self,
        input: InputIndex,
        env: Option<&Rect<F>>,
    ) -> Vec<RelateSegmentString<F>> {
        let passes = |elem_env: Rect<F>| env.is_none_or(|env| env.intersects(&elem_env));
        let mut seg_strings = Vec::new();
        let mut element_id = 0;
        for (line, _) in self.lines().filter(|&(_, line_env)| passes(line_env)) {
            element_id += 1;
            seg_strings.push(RelateSegmentString::create_line(
                line.0.clone(),
                input,
                element_id,
            ));
        }
        for (polygonal_id, polygon, polygon_env) in self.polygon_members() {
            // The shell envelope contains the whole polygon.
            if env.is_some() && !passes(polygon_env()) {
                continue;
            }
            element_id += 1;
            // Orient the rings: shells CW, holes CCW.
            let shell = polygon.exterior();
            seg_strings.push(RelateSegmentString::create_ring(
                shell.clone_to_winding_order(WindingOrder::Clockwise).0,
                input,
                element_id,
                0,
                polygonal_id,
            ));
            for (i, hole) in polygon.interiors().iter().enumerate() {
                if hole.bounding_rect().is_some_and(passes) {
                    seg_strings.push(RelateSegmentString::create_ring(
                        hole.clone_to_winding_order(WindingOrder::CounterClockwise)
                            .0,
                        input,
                        element_id,
                        (i + 1) as i32,
                        polygonal_id,
                    ));
                }
            }
        }
        seg_strings
    }
}

/// The dimension of the geometry. An empty geometry or collection member has the
/// dimension of its type (JTS `Geometry.getDimension`).
fn type_dimension<F: GeoFloat>(geom: &GeometryCow<'_, F>) -> Dimensions {
    match geom {
        GeometryCow::Point(_) | GeometryCow::MultiPoint(_) => Dimensions::ZeroDimensional,
        GeometryCow::Polygon(_) | GeometryCow::MultiPolygon(_) => Dimensions::TwoDimensional,
        GeometryCow::LineString(_) | GeometryCow::MultiLineString(_) if geom.is_empty() => {
            Dimensions::OneDimensional
        }
        GeometryCow::Line(_)
        | GeometryCow::LineString(_)
        | GeometryCow::MultiLineString(_)
        | GeometryCow::Rect(_)
        | GeometryCow::Triangle(_) => geom.dimensions(),
        GeometryCow::GeometryCollection(gc) => {
            gc.0.iter()
                .map(|g| type_dimension(&GeometryCow::from(g)))
                .max()
                .unwrap_or(Dimensions::Empty)
        }
    }
}

/// Which dimensions have non-empty elements (JTS
/// `RelateGeometry.analyzeDimensions`).
#[derive(Default)]
struct DimensionAnalysis {
    has_points: bool,
    has_lines: bool,
    polygonal_count: usize,
}

impl DimensionAnalysis {
    fn of<F: GeoFloat>(geom: &GeometryCow<'_, F>) -> Self {
        let mut analysis = Self::default();
        let _ = visit_elements(geom, &mut |element| {
            match element {
                Element::Point(_) => analysis.has_points = true,
                Element::Line(_) | Element::LineString(_) => analysis.has_lines = true,
                Element::Polygon(_)
                | Element::MultiPolygon(_)
                | Element::Rect(_)
                | Element::Triangle(_) => analysis.polygonal_count += 1,
            }
            ControlFlow::Continue(())
        });
        analysis
    }
}

/// Applies `f` to the coordinate of every point element of the geometry,
/// in document order, stopping when `f` breaks.
fn visit_point_coords<F: GeoFloat>(
    geom: &GeometryCow<'_, F>,
    mut f: impl FnMut(Coord<F>) -> ControlFlow<()>,
) {
    let _ = visit_elements(geom, &mut |element| match element {
        Element::Point(p) => f(p),
        _ => ControlFlow::Continue(()),
    });
}

#[cfg(test)]
mod tests {
    // Tests ported from JTS RelateGeometryTest.java (master, ab57bff).
    use super::*;
    use crate::wkt;

    fn relate_geom_dims(geom: &GeometryCow<'_, f64>) -> (Dimensions, Dimensions) {
        let rgeom = RelateGeometry::new(geom, Mode::Simple);
        (rgeom.dimension(), rgeom.dimension_real())
    }

    #[test]
    fn test_unique_points() {
        let geom = wkt!(MULTIPOINT(0. 0., 5. 5., 5. 0., 0. 0.));
        let cow = GeometryCow::from(&geom);
        let rgeom = RelateGeometry::new(&cow, Mode::Simple);
        assert_eq!(rgeom.unique_points().len(), 3, "Unique pts size");
    }

    #[test]
    fn test_boundary() {
        let geom = wkt!(MULTILINESTRING ((0. 0., 9. 9.), (9. 9., 5. 1.)));
        let cow = GeometryCow::from(&geom);
        let rgeom = RelateGeometry::new(&cow, Mode::Simple);
        assert!(rgeom.has_boundary(), "hasBoundary");
    }

    #[test]
    fn test_has_dimension() {
        let geom = wkt!(GEOMETRYCOLLECTION (
            POLYGON ((1. 9., 5. 9., 5. 5., 1. 5., 1. 9.)),
            LINESTRING (1. 1., 5. 4.),
            POINT (6. 5.)
        ));
        let cow = GeometryCow::from(&geom);
        let rgeom = RelateGeometry::new(&cow, Mode::Simple);
        assert!(rgeom.has_dimension(Dimensions::ZeroDimensional), "dim 0");
        assert!(rgeom.has_dimension(Dimensions::OneDimensional), "dim 1");
        assert!(rgeom.has_dimension(Dimensions::TwoDimensional), "dim 2");
    }

    #[test]
    fn test_dimension() {
        use Dimensions::{OneDimensional, TwoDimensional, ZeroDimensional};

        let point = wkt!(POINT (0. 0.));
        let cow = GeometryCow::from(&point);
        assert_eq!(relate_geom_dims(&cow), (ZeroDimensional, ZeroDimensional));

        let zero_len_line = wkt!(LINESTRING (0. 0., 0. 0.));
        let cow = GeometryCow::from(&zero_len_line);
        // JTS expects 1 for the first dimension.
        assert_eq!(relate_geom_dims(&cow), (ZeroDimensional, ZeroDimensional));

        let line = wkt!(LINESTRING (0. 0., 9. 9.));
        let cow = GeometryCow::from(&line);
        assert_eq!(relate_geom_dims(&cow), (OneDimensional, OneDimensional));

        let line_repeated = wkt!(LINESTRING (0. 0., 0. 0., 9. 9.));
        let cow = GeometryCow::from(&line_repeated);
        assert_eq!(relate_geom_dims(&cow), (OneDimensional, OneDimensional));

        let polygon = wkt!(POLYGON ((1. 9., 5. 9., 5. 5., 1. 5., 1. 9.)));
        let cow = GeometryCow::from(&polygon);
        assert_eq!(relate_geom_dims(&cow), (TwoDimensional, TwoDimensional));

        let gc = wkt!(GEOMETRYCOLLECTION (
            POLYGON ((1. 9., 5. 9., 5. 5., 1. 5., 1. 9.)),
            LINESTRING (1. 1., 5. 4.),
            POINT (6. 5.)
        ));
        let cow = GeometryCow::from(&gc);
        assert_eq!(relate_geom_dims(&cow), (TwoDimensional, TwoDimensional));

        // An empty polygon still contributes its type dimension to
        // dimension(), but not to dimension_real().
        let gc_empty_poly = wkt!(GEOMETRYCOLLECTION (
            POLYGON EMPTY,
            LINESTRING (1. 1., 5. 4.),
            POINT (6. 5.)
        ));
        let cow = GeometryCow::from(&gc_empty_poly);
        assert_eq!(relate_geom_dims(&cow), (TwoDimensional, OneDimensional));
    }

    // Not in JTS: the polygonal element ids assigned by segment-string
    // extraction must match the document-order ids used by the point
    // locator.
    #[test]
    fn test_polygonal_ids_are_stable_under_env_filter() {
        let gc = wkt!(GEOMETRYCOLLECTION (
            POLYGON ((0. 0., 2. 0., 2. 2., 0. 2., 0. 0.)),
            POLYGON ((10. 10., 12. 10., 12. 12., 10. 12., 10. 10.)),
            POLYGON ((20. 20., 22. 20., 22. 22., 20. 22., 20. 20.))
        ));
        let cow = GeometryCow::from(&gc);
        let rgeom = RelateGeometry::new(&cow, Mode::Simple);

        // Filter to the last polygon only: its section id must still be 2.
        let env = Rect::new(Coord { x: 19., y: 19. }, Coord { x: 23., y: 23. });
        let filtered = rgeom
            .extract_segment_strings(super::super::topology_predicate::InputIndex::A, Some(&env));
        assert_eq!(filtered.len(), 1);
        let section = filtered[0].create_node_section(0, Coord { x: 21., y: 20. });
        assert_eq!(section.polygonal_id(), Some(2));
    }
}
