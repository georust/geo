//! Locates a point on a geometry, including mixed-type collections,
//! reporting the dimension of the containing element as well.
//!
//! Port of JTS `RelatePointLocator`.
//!
//! GeometryCollections are handled with union semantics: the location of a
//! point is the location of that point on the union of the elements of the
//! collection. For a mixed-dimension collection a point may lie on two
//! elements with different dimensions; the location on the
//! largest-dimension element is reported. For a collection with
//! overlapping or adjacent polygons, points on polygon element boundaries
//! may lie in the effective interior of the collection.
//!
//! Prepared mode uses a lazily built [`IntervalTreeMultiPolygon`] per
//! polygonal element (the JTS `IndexedPointInAreaLocator` role); simple
//! mode locates via the unindexed [`CoordinatePosition`] trait (the JTS
//! `SimplePointInAreaLocator` role). Where JTS identifies the parent
//! polygonal element of a node by reference, this port uses the element's
//! index in document order, which segment-string extraction reuses.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::iter;
use std::ops::ControlFlow;
use std::sync::Arc;

use crate::bounding_rect::BoundingRect;
use crate::coordinate_position::{CoordPos, CoordinatePosition};
use crate::dimensions::{Dimensions, HasDimensions};
use crate::geometry_cow::GeometryCow;
use crate::indexed::IntervalTreeMultiPolygon;
use crate::relate::geomgraph::node_map::NodeKey;
use crate::winding_order::{Winding, WindingOrder};
use crate::{
    Coord, GeoFloat, Geometry, Intersects, Line, LineString, LinesIter, MultiPolygon, Polygon,
    Rect, Triangle,
};

use super::adjacent_edge_locator::AdjacentEdgeLocator;
use super::crossing_point::CrossingPoint;
use super::dimension_location::DimensionLocation;
use super::edge_crossing::{AlongEdge, is_coincident, is_same_direction};
use super::linear_boundary::LinearBoundary;

/// A polygonal element of the input geometry: a Polygon or MultiPolygon.
/// Rect and Triangle inputs are converted to owned Polygons.
#[derive(Clone)]
pub(crate) enum Polygonal<'a, F: GeoFloat> {
    Polygon(Cow<'a, Polygon<F>>),
    MultiPolygon(&'a MultiPolygon<F>),
}

impl<'a, F: GeoFloat> Polygonal<'a, F> {
    pub fn polygons(&self) -> &[Polygon<F>] {
        match self {
            Polygonal::Polygon(p) => std::slice::from_ref(p.as_ref()),
            Polygonal::MultiPolygon(mp) => &mp.0,
        }
    }

    /// Simple-mode location, with JTS `SimplePointInAreaLocator` member
    /// semantics: the first non-exterior member location wins. The
    /// `CoordinatePosition` impl for `MultiPolygon` is deliberately not
    /// used: it applies the mod-2 rule across member boundaries, so a
    /// point where two members touch would be classified exterior instead
    /// of on the boundary. `envelopes` holds one entry per member.
    fn coordinate_position(&self, coord: Coord<F>, envelopes: &[Option<Rect<F>>]) -> CoordPos {
        self.polygons()
            .iter()
            .zip(envelopes)
            .filter(|(_, env)| env.is_some_and(|env| env.intersects(&coord)))
            .map(|(polygon, _)| polygon.coordinate_position(&coord))
            .find(|&loc| loc != CoordPos::Outside)
            .unwrap_or(CoordPos::Outside)
    }

    /// Prepared-mode index over the element's segments.
    fn build_index(&self) -> IntervalTreeMultiPolygon<F> {
        match self {
            Polygonal::Polygon(p) => IntervalTreeMultiPolygon::from_polygon(p),
            Polygonal::MultiPolygon(mp) => IntervalTreeMultiPolygon::new(mp),
        }
    }
}

/// The elements of an input geometry, decomposed for point location:
/// unique point coordinates, non-empty linear components (a Line is
/// promoted to a two-point LineString), and polygonal components, in
/// document order.
pub(crate) struct GeometryElements<'a, F: GeoFloat> {
    points: BTreeSet<NodeKey<F>>,
    lines: Vec<Cow<'a, LineString<F>>>,
    pub(super) polygonals: Vec<Polygonal<'a, F>>,
}

impl<'a, F: GeoFloat> GeometryElements<'a, F> {
    pub fn extract(geom: &'a GeometryCow<'_, F>) -> Self {
        let mut elements = Self {
            points: BTreeSet::new(),
            lines: Vec::new(),
            polygonals: Vec::new(),
        };
        let _ = visit_elements(geom, &mut |element| {
            elements.add(element);
            ControlFlow::Continue(())
        });
        elements
    }

    fn add(&mut self, element: Element<'a, F>) {
        match element {
            Element::Point(p) => {
                self.points.insert(NodeKey(p));
            }
            Element::Line(l) => self
                .lines
                .push(Cow::Owned(LineString::new(vec![l.start, l.end]))),
            Element::LineString(ls) => self.lines.push(Cow::Borrowed(ls)),
            Element::Polygon(p) => self.polygonals.push(Polygonal::Polygon(Cow::Borrowed(p))),
            Element::MultiPolygon(mp) => self.polygonals.push(Polygonal::MultiPolygon(mp)),
            Element::Rect(r) => self.add_owned_polygon(r.to_polygon()),
            Element::Triangle(t) => self.add_owned_polygon(t.to_polygon()),
        }
    }

    fn add_owned_polygon(&mut self, polygon: Polygon<F>) {
        self.polygonals
            .push(Polygonal::Polygon(Cow::Owned(polygon)));
    }
}

/// A non-empty element of a geometry. A degenerate `Line`, `LineString`, `Rect`
/// or `Triangle` is the point or line that [`HasDimensions`] defines. JTS keeps
/// the type of a degenerate line. A degenerate `Polygon` is invalid, and stays an
/// area as in JTS.
#[derive(Clone, Copy)]
pub(super) enum Element<'a, F: GeoFloat> {
    Point(Coord<F>),
    Line(Line<F>),
    LineString(&'a LineString<F>),
    Polygon(&'a Polygon<F>),
    MultiPolygon(&'a MultiPolygon<F>),
    Rect(Rect<F>),
    Triangle(Triangle<F>),
}

type Visitor<'v, 'a, F> = dyn FnMut(Element<'a, F>) -> ControlFlow<()> + 'v;

/// Applies `f` to the elements of the geometry in document order, and stops when
/// `f` breaks.
pub(super) fn visit_elements<'a, F: GeoFloat>(
    geom: &'a GeometryCow<'_, F>,
    f: &mut Visitor<'_, 'a, F>,
) -> ControlFlow<()> {
    match geom {
        GeometryCow::Point(p) => f(Element::Point(p.0)),
        GeometryCow::Line(l) => visit_line(**l, f),
        GeometryCow::LineString(ls) => visit_line_string(ls, f),
        GeometryCow::Polygon(p) if p.is_empty() => ControlFlow::Continue(()),
        GeometryCow::Polygon(p) => f(Element::Polygon(p)),
        GeometryCow::MultiPoint(mp) => mp.0.iter().try_for_each(|p| f(Element::Point(p.0))),
        GeometryCow::MultiLineString(mls) => {
            mls.0.iter().try_for_each(|ls| visit_line_string(ls, f))
        }
        GeometryCow::MultiPolygon(mp) => visit_multi_polygon(mp, f),
        GeometryCow::Rect(r) => visit_rect(**r, f),
        GeometryCow::Triangle(t) => visit_triangle(**t, f),
        GeometryCow::GeometryCollection(gc) => {
            gc.0.iter().try_for_each(|member| visit_member(member, f))
        }
    }
}

/// Collection members are walked over `Geometry`, because a `GeometryCow` made
/// from a member does not live as long as the member.
fn visit_member<'a, F: GeoFloat>(
    geom: &'a Geometry<F>,
    f: &mut Visitor<'_, 'a, F>,
) -> ControlFlow<()> {
    match geom {
        Geometry::Point(p) => f(Element::Point(p.0)),
        Geometry::Line(l) => visit_line(*l, f),
        Geometry::LineString(ls) => visit_line_string(ls, f),
        Geometry::Polygon(p) if p.is_empty() => ControlFlow::Continue(()),
        Geometry::Polygon(p) => f(Element::Polygon(p)),
        Geometry::MultiPoint(mp) => mp.0.iter().try_for_each(|p| f(Element::Point(p.0))),
        Geometry::MultiLineString(mls) => mls.0.iter().try_for_each(|ls| visit_line_string(ls, f)),
        Geometry::MultiPolygon(mp) => visit_multi_polygon(mp, f),
        Geometry::Rect(r) => visit_rect(*r, f),
        Geometry::Triangle(t) => visit_triangle(*t, f),
        Geometry::GeometryCollection(gc) => {
            gc.0.iter().try_for_each(|member| visit_member(member, f))
        }
    }
}

fn visit_line<'a, F: GeoFloat>(line: Line<F>, f: &mut Visitor<'_, 'a, F>) -> ControlFlow<()> {
    f(match line.dimensions() {
        Dimensions::ZeroDimensional => Element::Point(line.start),
        _ => Element::Line(line),
    })
}

fn visit_line_string<'a, F: GeoFloat>(
    line: &'a LineString<F>,
    f: &mut Visitor<'_, 'a, F>,
) -> ControlFlow<()> {
    match line.dimensions() {
        Dimensions::Empty => ControlFlow::Continue(()),
        Dimensions::ZeroDimensional => f(Element::Point(line.0[0])),
        _ => f(Element::LineString(line)),
    }
}

fn visit_multi_polygon<'a, F: GeoFloat>(
    multi_polygon: &'a MultiPolygon<F>,
    f: &mut Visitor<'_, 'a, F>,
) -> ControlFlow<()> {
    if multi_polygon.is_empty() {
        return ControlFlow::Continue(());
    }
    f(Element::MultiPolygon(multi_polygon))
}

fn visit_rect<'a, F: GeoFloat>(rect: Rect<F>, f: &mut Visitor<'_, 'a, F>) -> ControlFlow<()> {
    match rect.dimensions() {
        Dimensions::TwoDimensional => f(Element::Rect(rect)),
        _ => visit_line(Line::new(rect.min(), rect.max()), f),
    }
}

fn visit_triangle<'a, F: GeoFloat>(
    triangle: Triangle<F>,
    f: &mut Visitor<'_, 'a, F>,
) -> ControlFlow<()> {
    match triangle.dimensions() {
        Dimensions::TwoDimensional => f(Element::Triangle(triangle)),
        _ => {
            let mut vertices = triangle.to_array().map(NodeKey);
            vertices.sort_unstable();
            visit_line(Line::new(vertices[0].0, vertices[2].0), f)
        }
    }
}

/// The edges of a polygon, each with its ring.
fn ring_edges<F: GeoFloat>(
    polygon: &Polygon<F>,
) -> impl Iterator<Item = (&LineString<F>, Line<F>)> {
    let rings = iter::once(polygon.exterior()).chain(polygon.interiors());
    rings.flat_map(|ring| ring.lines().map(move |edge| (ring, edge)))
}

/// Whether the area of a polygon is on the right of one of its rings. The result
/// is `None` for a flat ring.
fn is_area_right<F: GeoFloat>(polygon: &Polygon<F>, ring: &LineString<F>) -> Option<bool> {
    let is_shell = std::ptr::eq(polygon.exterior(), ring);
    let is_clockwise = ring.winding_order()? == WindingOrder::Clockwise;
    Some(is_shell == is_clockwise)
}

type MemberEnvelopes<F> = Vec<Option<Rect<F>>>;

/// The parts of a point locator that cost a walk of the geometry's
/// coordinates. Each part is built on first use. Per-element entries are in
/// document order, so they line up with the elements a locator extracts
/// from the same geometry. A clone shares the parts that are already built.
///
/// A simple locator owns its cache. Prepared state owns a cache that every
/// locator constructed over the same geometry reuses: the locator itself
/// borrows the geometry and so cannot be stored next to it in a prepared
/// geometry, and with this cache a per-evaluation locator costs a walk of
/// the elements rather than of the coordinates.
#[derive(Clone)]
pub(crate) struct LocatorCache<F: GeoFloat> {
    /// The envelope of each linear element.
    line_envelopes: OnceCell<Arc<[Rect<F>]>>,
    /// The member envelopes of each polygonal element, in the order of
    /// [`Polygonal::polygons`]; `None` for an empty member.
    polygon_envelopes: OnceCell<Arc<[MemberEnvelopes<F>]>>,
    /// The boundary points of the linear elements.
    line_boundary: OnceCell<Arc<LinearBoundary<F>>>,
    /// One area index cell per polygonal element. Prepared mode only.
    area_locators: OnceCell<Vec<OnceCell<Arc<IntervalTreeMultiPolygon<F>>>>>,
    adj_edge_locator: OnceCell<Arc<AdjacentEdgeLocator<F>>>,
}

impl<F: GeoFloat> Default for LocatorCache<F> {
    fn default() -> Self {
        Self {
            line_envelopes: OnceCell::new(),
            polygon_envelopes: OnceCell::new(),
            line_boundary: OnceCell::new(),
            area_locators: OnceCell::new(),
            adj_edge_locator: OnceCell::new(),
        }
    }
}

/// How an input geometry is evaluated.
#[derive(Clone, Copy)]
pub(crate) enum Mode<'a, F: GeoFloat> {
    /// A single evaluation: point-in-area location scans the rings, and
    /// the edge index is filtered to the opposing envelope.
    Simple,
    /// Repeated evaluations against the same geometry: point-in-area
    /// location is indexed, and the locator state that costs a coordinate
    /// walk is taken from a cache that outlives the evaluation.
    Prepared(&'a LocatorCache<F>),
}

pub(crate) struct RelatePointLocator<'a, F: GeoFloat> {
    elements: GeometryElements<'a, F>,
    mode: Mode<'a, F>,
    /// The cache in simple mode.
    own_cache: LocatorCache<F>,
}

impl<'a, F: GeoFloat> RelatePointLocator<'a, F> {
    /// In prepared mode the cache must belong to the same geometry.
    pub fn new(geom: &'a GeometryCow<'a, F>, mode: Mode<'a, F>) -> Self {
        Self {
            elements: GeometryElements::extract(geom),
            mode,
            own_cache: LocatorCache::default(),
        }
    }

    fn cache(&self) -> &LocatorCache<F> {
        match self.mode {
            Mode::Simple => &self.own_cache,
            Mode::Prepared(cache) => cache,
        }
    }

    fn line_envelopes(&self) -> &[Rect<F>] {
        self.cache().line_envelopes.get_or_init(|| {
            self.elements
                .lines
                .iter()
                .map(|line| line.bounding_rect().expect("linear elements are not empty"))
                .collect()
        })
    }

    fn polygon_envelopes(&self) -> &[MemberEnvelopes<F>] {
        self.cache().polygon_envelopes.get_or_init(|| {
            self.elements
                .polygonals
                .iter()
                .map(|polygonal| {
                    let polygons = polygonal.polygons().iter();
                    polygons.map(|polygon| polygon.bounding_rect()).collect()
                })
                .collect()
        })
    }

    fn line_boundary(&self) -> &LinearBoundary<F> {
        self.cache().line_boundary.get_or_init(|| {
            let lines = self.elements.lines.iter().map(|l| l.as_ref());
            Arc::new(LinearBoundary::new(lines))
        })
    }

    /// The linear elements with their envelopes.
    pub fn lines(&self) -> impl Iterator<Item = (&LineString<F>, Rect<F>)> {
        let lines = self.elements.lines.iter().map(|line| line.as_ref());
        lines.zip(self.line_envelopes().iter().copied())
    }

    /// The non-empty member polygons of the polygonal elements, with the id
    /// of the parent element and a function that gives the member envelope.
    /// A caller that does not need the envelope does not pay for it.
    pub fn polygon_members(
        &self,
    ) -> impl Iterator<Item = (usize, &Polygon<F>, impl Fn() -> Rect<F>)> {
        let polygonals = self.elements.polygonals.iter().enumerate();
        polygonals.flat_map(move |(id, polygonal)| {
            let members = polygonal.polygons().iter().enumerate();
            members
                .filter(|(_, polygon)| !polygon.is_empty())
                .map(move |(member, polygon)| {
                    let envelope = move || {
                        self.polygon_envelopes()[id][member]
                            .expect("non-empty members have an envelope")
                    };
                    (id, polygon, envelope)
                })
        })
    }

    /// Whether the linear components have any boundary points.
    pub fn has_boundary(&self) -> bool {
        self.line_boundary().has_boundary()
    }

    pub fn locate(&self, p: Coord<F>) -> CoordPos {
        self.locate_with_dim(p).location()
    }

    /// Locates a line endpoint. In a mixed-dimension collection the line
    /// end point may also lie in an area; in that case the area location
    /// is reported. Otherwise the location is the line boundary or
    /// interior, depending on the endpoint valence.
    pub fn locate_line_end_with_dim(&self, p: Coord<F>) -> DimensionLocation {
        // If a collection with areas, check for the point on an area.
        if !self.elements.polygonals.is_empty() {
            let loc_poly = self.locate_on_polygons(p, None);
            if loc_poly != CoordPos::Outside {
                return DimensionLocation::from_location_area(loc_poly);
            }
        }
        // Not in an area, so return the line end location.
        if self.line_boundary().is_boundary(p) {
            DimensionLocation::LineBoundary
        } else {
            DimensionLocation::LineInterior
        }
    }

    /// Locates a point which is known to be a node of the geometry (a
    /// vertex or on an edge). `parent_polygonal_id` identifies the
    /// polygonal element the point is a node of, if any.
    pub fn locate_node_with_dim(
        &self,
        p: Coord<F>,
        parent_polygonal_id: Option<usize>,
    ) -> DimensionLocation {
        self.compute_dim_location(p, true, parent_polygonal_id)
    }

    pub fn locate_with_dim(&self, p: Coord<F>) -> DimensionLocation {
        self.compute_dim_location(p, false, None)
    }

    /// Checks the dimensions in order of precedence: area, line, point.
    fn compute_dim_location(
        &self,
        p: Coord<F>,
        is_node: bool,
        parent_polygonal_id: Option<usize>,
    ) -> DimensionLocation {
        if !self.elements.polygonals.is_empty() {
            let loc_poly = self.locate_on_polygons(p, parent_polygonal_id);
            if loc_poly != CoordPos::Outside {
                return DimensionLocation::from_location_area(loc_poly);
            }
        }
        if !self.elements.lines.is_empty() {
            let loc_line = self.locate_on_lines(p, is_node);
            if loc_line != CoordPos::Outside {
                return DimensionLocation::from_location_line(loc_line);
            }
        }
        if !self.elements.points.is_empty() {
            let loc_pt = self.locate_on_points(p);
            if loc_pt != CoordPos::Outside {
                return DimensionLocation::from_location_point(loc_pt);
            }
        }
        DimensionLocation::Exterior
    }

    fn locate_on_points(&self, p: Coord<F>) -> CoordPos {
        // `==` rejects a NaN, which is equal to itself as a key.
        let point = self.elements.points.get(&NodeKey(p));
        if point.is_some_and(|point| point.0 == p) {
            CoordPos::Inside
        } else {
            CoordPos::Outside
        }
    }

    fn locate_on_lines(&self, p: Coord<F>, is_node: bool) -> CoordPos {
        if self.line_boundary().is_boundary(p) {
            return CoordPos::OnBoundary;
        }
        // A node must be on a line, in the interior.
        if is_node {
            return CoordPos::Inside;
        }

        for (line, env) in self.lines() {
            // Every line has to be checked, since any or all may contain
            // the point.
            let loc = Self::locate_on_line(p, line, env);
            if loc != CoordPos::Outside {
                return loc;
            }
        }
        CoordPos::Outside
    }

    fn locate_on_line(p: Coord<F>, line: &LineString<F>, env: Rect<F>) -> CoordPos {
        // Bounding-box fast rejection.
        if env.intersects(&p) && line.lines_iter().any(|seg| seg.intersects(&p)) {
            CoordPos::Inside
        } else {
            CoordPos::Outside
        }
    }

    fn locate_on_polygons(&self, p: Coord<F>, parent_polygonal_id: Option<usize>) -> CoordPos {
        let mut num_boundaries = 0;
        for (index, polygonal) in self.elements.polygonals.iter().enumerate() {
            let loc = self.locate_on_polygonal(p, parent_polygonal_id, polygonal, index);
            match loc {
                CoordPos::Inside => return CoordPos::Inside,
                CoordPos::OnBoundary => num_boundaries += 1,
                CoordPos::Outside => {}
            }
        }
        if num_boundaries == 1 {
            CoordPos::OnBoundary
        } else if num_boundaries > 1 {
            // The point lies on more than one polygon boundary: determine
            // the effective location from the adjacent edges.
            let adj_locator = self
                .cache()
                .adj_edge_locator
                .get_or_init(|| Arc::new(AdjacentEdgeLocator::new(&self.elements.polygonals)));
            adj_locator.locate(p)
        } else {
            CoordPos::Outside
        }
    }

    /// Whether a point lies in the interior of a polygonal element that is not
    /// in `polygonal_ids`.
    pub fn is_in_other_polygonal(&self, p: Coord<F>, polygonal_ids: &[usize]) -> bool {
        let mut polygonals = self.elements.polygonals.iter().enumerate();
        polygonals.any(|(index, polygonal)| {
            !polygonal_ids.contains(&index)
                && self.locate_on_polygonal(p, None, polygonal, index) == CoordPos::Inside
        })
    }

    /// Whether an edge of a polygonal element that is not in `polygonal_ids`
    /// intersects a rectangle.
    pub fn is_on_other_polygonal_edge(&self, rect: Rect<F>, polygonal_ids: &[usize]) -> bool {
        self.polygon_members().any(|(id, polygon, env)| {
            !polygonal_ids.contains(&id)
                && env().intersects(&rect)
                && polygon.lines_iter().any(|edge| edge.intersects(&rect))
        })
    }

    /// The elements along `edge` and along `crossing_edge` at the point where their
    /// interiors cross, and where no vertex is. `edge` is an edge of the polygonal
    /// element `polygonal_id` with the area on its right, or of a line. `p` is the
    /// rounded point. The result is `None` if the position of the point relative
    /// to another polygon is not certain.
    pub fn locate_crossing(
        &self,
        edge: Line<F>,
        polygonal_id: Option<usize>,
        crossing_edge: Line<F>,
        p: Coord<F>,
    ) -> Option<(AlongEdge, AlongEdge)> {
        let point = CrossingPoint::new(edge, crossing_edge, p);
        let bounds = point.bounds();
        let mut own = match polygonal_id {
            Some(_) => AlongEdge::RING,
            None => AlongEdge::line(Some(true)),
        };
        let mut crossing = AlongEdge::line(Some(false));

        let mut ids: Vec<_> = polygonal_id.into_iter().collect();
        let mut near_ids = Vec::new();
        for (id, polygon, env) in self.polygon_members() {
            // A valid polygonal element has no other edge at the point.
            if ids.contains(&id) || !env().intersects(&bounds) {
                continue;
            }
            let mut is_near = false;
            for (ring, other) in ring_edges(polygon) {
                if !other.intersects(&bounds) {
                    continue;
                }
                is_near = true;
                let (along, reference) = if is_coincident(other, edge, crossing_edge) {
                    (&mut own, edge)
                } else if is_coincident(other, crossing_edge, edge) {
                    (&mut crossing, crossing_edge)
                } else {
                    continue;
                };
                let is_area_right = is_area_right(polygon, ring)?;
                let is_right = is_area_right == is_same_direction(other, reference);
                along.areas[usize::from(!is_right)] = true;
                ids.push(id);
                break;
            }
            if is_near && !ids.contains(&id) {
                if point.is_in_polygon(polygon)? {
                    own.areas = [true; 2];
                    ids.push(id);
                } else {
                    near_ids.push(id);
                }
            }
        }
        ids.append(&mut near_ids);
        if self.is_in_other_polygonal(p, &ids) {
            own.areas = [true; 2];
        }

        for (line, env) in self.lines() {
            if !env.intersects(&bounds) {
                continue;
            }
            for other in line.lines().filter(|other| other.intersects(&bounds)) {
                if is_coincident(other, edge, crossing_edge) {
                    own.is_line = Some(true);
                } else if is_coincident(other, crossing_edge, edge) {
                    crossing.is_line = Some(true);
                }
            }
        }
        Some((own, crossing))
    }

    /// Whether an edge of a linear element intersects a rectangle.
    pub fn is_on_line_edge(&self, rect: Rect<F>) -> bool {
        self.lines().any(|(line, env)| {
            env.intersects(&rect) && line.lines_iter().any(|edge| edge.intersects(&rect))
        })
    }

    fn locate_on_polygonal(
        &self,
        p: Coord<F>,
        parent_polygonal_id: Option<usize>,
        polygonal: &Polygonal<'a, F>,
        index: usize,
    ) -> CoordPos {
        if parent_polygonal_id == Some(index) {
            return CoordPos::OnBoundary;
        }
        match self.mode {
            Mode::Simple => match polygonal.polygons() {
                // The envelope of a sole polygon is the geometry envelope.
                [polygon] if self.elements.polygonals.len() == 1 => polygon.coordinate_position(&p),
                _ => polygonal.coordinate_position(p, &self.polygon_envelopes()[index]),
            },
            Mode::Prepared(cache) => {
                let cells = cache.area_locators.get_or_init(|| {
                    (0..self.elements.polygonals.len())
                        .map(|_| OnceCell::new())
                        .collect()
                });
                cells[index]
                    .get_or_init(|| Arc::new(polygonal.build_index()))
                    .containment_parity(p)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // Tests ported from JTS RelatePointLocatorTest.java (master, ab57bff).
    use super::*;
    use crate::GeometryCollection;
    use crate::wkt;

    fn gc_pla() -> GeometryCollection<f64> {
        wkt!(GEOMETRYCOLLECTION (
            POINT (1. 1.),
            POINT (2. 1.),
            LINESTRING (3. 1., 3. 9.),
            LINESTRING (4. 1., 5. 4., 7. 1., 4. 1.),
            LINESTRING (12. 12., 14. 14.),
            POLYGON ((6. 5., 6. 9., 9. 9., 9. 5., 6. 5.)),
            POLYGON ((10. 10., 10. 16., 16. 16., 16. 10., 10. 10.)),
            POLYGON ((11. 11., 11. 17., 17. 17., 17. 11., 11. 11.)),
            POLYGON ((12. 12., 12. 16., 16. 16., 16. 12., 12. 12.))
        ))
    }

    fn check_dim_location(
        gc: &GeometryCollection<f64>,
        x: f64,
        y: f64,
        expected: DimensionLocation,
    ) {
        let cow = GeometryCow::from(gc);
        let locator = RelatePointLocator::new(&cow, Mode::Simple);
        assert_eq!(locator.locate_with_dim(Coord { x, y }), expected);
        // Not in JTS: the prepared (indexed) mode must agree with the
        // simple mode, both when the cache is empty and when a second
        // locator reuses the cache filled by the first.
        let cache = LocatorCache::default();
        let prepared = RelatePointLocator::new(&cow, Mode::Prepared(&cache));
        assert_eq!(prepared.locate_with_dim(Coord { x, y }), expected);
        let reused = RelatePointLocator::new(&cow, Mode::Prepared(&cache));
        assert_eq!(reused.locate_with_dim(Coord { x, y }), expected);
    }

    fn check_line_end_dim_location(
        gc: &GeometryCollection<f64>,
        x: f64,
        y: f64,
        expected: DimensionLocation,
    ) {
        let cow = GeometryCow::from(gc);
        let locator = RelatePointLocator::new(&cow, Mode::Simple);
        assert_eq!(locator.locate_line_end_with_dim(Coord { x, y }), expected);
    }

    fn check_node_location(gc: &GeometryCollection<f64>, x: f64, y: f64, expected: CoordPos) {
        let cow = GeometryCow::from(gc);
        let locator = RelatePointLocator::new(&cow, Mode::Simple);
        assert_eq!(
            locator
                .locate_node_with_dim(Coord { x, y }, None)
                .location(),
            expected
        );
    }

    #[test]
    fn test_point() {
        let gc = gc_pla();
        check_dim_location(&gc, 1., 1., DimensionLocation::PointInterior);
        check_dim_location(&gc, 0., 1., DimensionLocation::Exterior);
    }

    #[test]
    fn test_point_in_line() {
        check_dim_location(&gc_pla(), 3., 8., DimensionLocation::LineInterior);
    }

    #[test]
    fn test_point_in_area() {
        check_dim_location(&gc_pla(), 8., 8., DimensionLocation::AreaInterior);
    }

    #[test]
    fn test_line() {
        let gc = gc_pla();
        check_dim_location(&gc, 3., 3., DimensionLocation::LineInterior);
        check_dim_location(&gc, 3., 1., DimensionLocation::LineBoundary);
    }

    #[test]
    fn test_line_in_area() {
        let gc = gc_pla();
        check_dim_location(&gc, 11., 11., DimensionLocation::AreaInterior);
        check_dim_location(&gc, 14., 14., DimensionLocation::AreaInterior);
    }

    #[test]
    fn test_area() {
        let gc = gc_pla();
        check_dim_location(&gc, 8., 8., DimensionLocation::AreaInterior);
        check_dim_location(&gc, 9., 9., DimensionLocation::AreaBoundary);
    }

    #[test]
    fn test_area_in_area() {
        let gc = gc_pla();
        check_dim_location(&gc, 11., 11., DimensionLocation::AreaInterior);
        check_dim_location(&gc, 12., 12., DimensionLocation::AreaInterior);
        check_dim_location(&gc, 10., 10., DimensionLocation::AreaBoundary);
        check_dim_location(&gc, 16., 16., DimensionLocation::AreaInterior);
    }

    #[test]
    fn test_line_node() {
        check_node_location(&gc_pla(), 3., 1., CoordPos::OnBoundary);
    }

    #[test]
    fn test_line_end_in_gc_la() {
        let gc: GeometryCollection<f64> = wkt!(GEOMETRYCOLLECTION (
            POLYGON ((0. 0., 10. 0., 10. 10., 0. 10., 0. 0.)),
            LINESTRING (12. 2., 0. 2., 0. 5., 5. 5.),
            LINESTRING (12. 10., 12. 2.)
        ));
        check_line_end_dim_location(&gc, 5., 5., DimensionLocation::AreaInterior);
        check_line_end_dim_location(&gc, 12., 2., DimensionLocation::LineInterior);
        check_line_end_dim_location(&gc, 12., 10., DimensionLocation::LineBoundary);
    }
}
