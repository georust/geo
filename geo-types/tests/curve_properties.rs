//! Property tests for the curved geometry types.
//!
//! Raw input coordinates come from the full domain of each coordinate type, NaN and
//! infinities included. Valid values are finite, as the types require. Extra weight goes to
//! the values where exact comparison is delicate: signed zeros, infinities, subnormals and
//! neighbouring floats.
use std::fmt::Debug;

use geo_types::curve::{
    CircularArc, CircularString, CompoundCurve, CompoundCurveSegment, Curve, CurveError,
    CurvePolygon, Finite, MultiCurve, MultiSurface, Surface,
};
use geo_types::{Coord, CoordNum, LineString, MultiLineString, MultiPolygon, Polygon};
use hegel::generators::{self as gs, BoxedGenerator, Generator};
use hegel::TestCase;

// ---------------------------------------------------------------------------------------------
// Coordinate types
// ---------------------------------------------------------------------------------------------

/// The part of a coordinate type's domain to draw from.
#[derive(Clone, Copy, Debug)]
enum Domain {
    All,
    Finite,
}

trait Num: CoordNum + Debug + Send + Sync + serde::Serialize + serde::de::DeserializeOwned {
    fn values(domain: Domain) -> BoxedGenerator<'static, Self>;
    fn specials() -> Vec<Self>;
    fn admits(domain: Domain, x: Self) -> bool;
    /// Exact equality: NaN equals NaN, and `0.0` differs from `-0.0`.
    fn same(a: Self, b: Self) -> bool;
}

macro_rules! float_num {
    ($t:ident) => {
        impl Num for $t {
            fn values(domain: Domain) -> BoxedGenerator<'static, Self> {
                match domain {
                    Domain::All => gs::floats::<$t>().boxed(),
                    Domain::Finite => gs::floats::<$t>()
                        .allow_nan(false)
                        .allow_infinity(false)
                        .boxed(),
                }
            }
            fn specials() -> Vec<Self> {
                vec![
                    0.0,
                    -0.0,
                    1.0,
                    $t::from_bits((1.0 as $t).to_bits() + 1),
                    $t::MIN_POSITIVE / 2.0,
                    $t::MAX,
                    $t::NAN,
                    $t::INFINITY,
                    $t::NEG_INFINITY,
                ]
            }
            fn admits(domain: Domain, x: Self) -> bool {
                match domain {
                    Domain::All => true,
                    Domain::Finite => x.is_finite(),
                }
            }
            fn same(a: Self, b: Self) -> bool {
                a.total_cmp(&b).is_eq()
            }
        }
    };
}

float_num!(f64);
float_num!(f32);

impl Num for i32 {
    fn values(_: Domain) -> BoxedGenerator<'static, Self> {
        gs::integers::<i32>().boxed()
    }
    fn specials() -> Vec<Self> {
        vec![0, 1, -1, i32::MIN, i32::MAX]
    }
    fn admits(_: Domain, _: Self) -> bool {
        true
    }
    fn same(a: Self, b: Self) -> bool {
        a == b
    }
}

fn is_finite<T: Num>(c: Coord<T>) -> bool {
    T::admits(Domain::Finite, c.x) && T::admits(Domain::Finite, c.y)
}

// ---------------------------------------------------------------------------------------------
// Draw helpers. They draw silently; each property prints the finished value as WKT.
// ---------------------------------------------------------------------------------------------

fn num<T: Num>(tc: &TestCase, domain: Domain) -> T {
    let specials: Vec<T> = T::specials()
        .into_iter()
        .filter(|x| T::admits(domain, *x))
        .collect();
    tc.draw_silent(hegel::one_of!(
        gs::sampled_from(specials),
        T::values(domain)
    ))
}

fn coord<T: Num>(tc: &TestCase, domain: Domain) -> Coord<T> {
    Coord {
        x: num(tc, domain),
        y: num(tc, domain),
    }
}

fn size(tc: &TestCase, min: usize, max: usize) -> usize {
    tc.draw_silent(gs::integers::<usize>().min_value(min).max_value(max))
}

fn flip(tc: &TestCase) -> bool {
    tc.draw_silent(gs::booleans())
}

/// A coordinate equal to `c` under `==`, with the sign of each zero component sometimes
/// flipped.
fn alias<T: Num>(tc: &TestCase, c: Coord<T>) -> Coord<T> {
    let minus_one = T::zero() - T::one();
    let flip_zero = |v: T| {
        if v == T::zero() && flip(tc) {
            v * minus_one
        } else {
            v
        }
    };
    Coord {
        x: flip_zero(c.x),
        y: flip_zero(c.y),
    }
}

fn coords<T: Num>(tc: &TestCase, domain: Domain, min: usize, max: usize) -> Vec<Coord<T>> {
    (0..size(tc, min, max)).map(|_| coord(tc, domain)).collect()
}

/// The control points of a `CircularString` with `min_arcs..=3` arcs.
fn arc_points<T: Num>(tc: &TestCase, domain: Domain, min_arcs: usize) -> Vec<Coord<T>> {
    let arcs = size(tc, min_arcs, 3);
    let n = if arcs == 0 { 0 } else { 2 * arcs + 1 };
    (0..n).map(|_| coord(tc, domain)).collect()
}

fn circular_string<T: Num>(tc: &TestCase, min_arcs: usize) -> CircularString<T> {
    CircularString::try_new(arc_points(tc, Domain::Finite, min_arcs)).unwrap()
}

fn line_string<T: Num>(tc: &TestCase, domain: Domain, min: usize, max: usize) -> LineString<T> {
    LineString(coords(tc, domain, min, max))
}

/// A segment before it is built: its kind and control points.
struct Draft<T: CoordNum> {
    line: bool,
    pts: Vec<Coord<T>>,
}

impl<T: Num> Draft<T> {
    /// A `valid` draft has at least 2 points (a line) or 1 arc.
    fn draw(tc: &TestCase, valid: bool) -> Self {
        let line = flip(tc);
        let pts = if line {
            coords(tc, Domain::Finite, if valid { 2 } else { 0 }, 4)
        } else {
            arc_points(tc, Domain::Finite, usize::from(valid))
        };
        Self { line, pts }
    }

    fn build(self) -> CompoundCurveSegment<T> {
        if self.line {
            CompoundCurveSegment::try_from(LineString(self.pts)).unwrap()
        } else {
            CircularString::try_new(self.pts).unwrap().into()
        }
    }
}

/// Segments of any size, with each start often equal to the previous end. Not validated.
fn raw_segments<T: Num>(tc: &TestCase) -> Vec<CompoundCurveSegment<T>> {
    let mut drafts: Vec<Draft<T>> = Vec::new();
    for _ in 0..size(tc, 0, 4) {
        let mut d = Draft::draw(tc, false);
        let prev_end = drafts.last().and_then(|p| p.pts.last().copied());
        if let (Some(end), Some(start)) = (prev_end, d.pts.first_mut()) {
            if flip(tc) {
                *start = alias(tc, end);
            }
        }
        drafts.push(d);
    }
    drafts.into_iter().map(Draft::build).collect()
}

/// The drafts of a valid `CompoundCurve` with at least `min` segments.
fn segment_drafts<T: Num>(tc: &TestCase, min: usize) -> Vec<Draft<T>> {
    let mut drafts: Vec<Draft<T>> = Vec::new();
    for _ in 0..size(tc, min, 4) {
        let mut d = Draft::draw(tc, true);
        if let Some(prev) = drafts.last_mut() {
            let junction = coord(tc, Domain::Finite);
            *prev.pts.last_mut().unwrap() = junction;
            d.pts[0] = alias(tc, junction);
        }
        drafts.push(d);
    }
    drafts
}

fn compound_curve<T: Num>(tc: &TestCase) -> CompoundCurve<T> {
    let segs = segment_drafts(tc, 0)
        .into_iter()
        .map(Draft::build)
        .collect();
    CompoundCurve::try_new(segs).unwrap()
}

/// Any curve, closed or not, empty or not.
fn curve<T: Num>(tc: &TestCase) -> Curve<T> {
    match size(tc, 0, 2) {
        0 => Curve::try_from(line_string(tc, Domain::Finite, 0, 5)).unwrap(),
        1 => circular_string(tc, 0).into(),
        _ => compound_curve(tc).into(),
    }
}

/// A closed, non-empty curve. A `LineString` ring has at least `min_line_points` points.
fn ring<T: Num>(tc: &TestCase, min_line_points: usize) -> Curve<T> {
    let start = coord(tc, Domain::Finite);
    let end = alias(tc, start);
    let close = |pts: &mut Vec<Coord<T>>| {
        pts[0] = start;
        *pts.last_mut().unwrap() = end;
    };
    match size(tc, 0, 2) {
        0 => {
            let mut pts = coords(tc, Domain::Finite, min_line_points.max(1), 6);
            close(&mut pts);
            Curve::try_from(LineString(pts)).unwrap()
        }
        1 => {
            let mut pts = arc_points(tc, Domain::Finite, 1);
            close(&mut pts);
            CircularString::try_new(pts).unwrap().into()
        }
        _ => {
            let mut drafts = segment_drafts(tc, 1);
            drafts[0].pts[0] = start;
            *drafts.last_mut().unwrap().pts.last_mut().unwrap() = end;
            let segs = drafts.into_iter().map(Draft::build).collect();
            CompoundCurve::try_new(segs).unwrap().into()
        }
    }
}

/// A ring candidate: closed, open or empty, possibly a one-point `LineString`.
fn any_ring<T: Num>(tc: &TestCase) -> Curve<T> {
    if flip(tc) {
        ring(tc, 1)
    } else {
        curve(tc)
    }
}

fn polygon<T: Num>(tc: &TestCase, domain: Domain) -> Polygon<T> {
    let exterior = line_string(tc, domain, 0, 5);
    let interiors = (0..size(tc, 0, 3))
        .map(|_| line_string(tc, domain, 0, 5))
        .collect();
    Polygon::new(exterior, interiors)
}

/// A generator that runs a draw helper.
struct Drawn<F>(F);

impl<T, F: Fn(&TestCase) -> T + Send + Sync> Generator<T> for Drawn<F> {
    fn do_draw(&self, tc: &TestCase) -> T {
        (self.0)(tc)
    }
}

/// Draw with `f` and print the result.
fn draw<T: Debug>(tc: &TestCase, f: impl Fn(&TestCase) -> T + Send + Sync) -> T {
    tc.draw(Drawn(f).print_as_debug())
}

// ---------------------------------------------------------------------------------------------
// Exact structural comparison
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Line,
    Arcs,
    Compound,
    Ring,
    Polygon,
    CurvePolygon,
    Member,
}

/// Every coordinate sequence in a value, in order, with markers for the structure around it.
trait Parts<T: CoordNum> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>);

    fn flat(&self) -> Vec<(Part, Vec<Coord<T>>)> {
        let mut out = Vec::new();
        self.parts(&mut out);
        out
    }
}

impl<T: CoordNum, P: Parts<T>> Parts<T> for [P] {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        for p in self {
            out.push((Part::Member, vec![]));
            p.parts(out);
        }
    }
}

impl<T: CoordNum, P: Parts<T>> Parts<T> for Vec<P> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        self.as_slice().parts(out);
    }
}

impl<T: CoordNum> Parts<T> for CircularString<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        out.push((Part::Arcs, self.control_points().to_vec()));
    }
}

impl<T: CoordNum> Parts<T> for CompoundCurveSegment<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        let kind = match self {
            CompoundCurveSegment::LineString(_) => Part::Line,
            CompoundCurveSegment::CircularString(_) => Part::Arcs,
            _ => unreachable!(),
        };
        out.push((kind, self.control_points().to_vec()));
    }
}

impl<T: CoordNum> Parts<T> for CompoundCurve<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        out.push((Part::Compound, vec![]));
        for s in self.segments() {
            s.parts(out);
        }
    }
}

impl<T: CoordNum> Parts<T> for Curve<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        match self {
            Curve::LineString(x) => out.push((Part::Line, x.0.clone())),
            Curve::CircularString(x) => x.parts(out),
            Curve::CompoundCurve(x) => x.parts(out),
            _ => unreachable!(),
        }
    }
}

impl<T: CoordNum> Parts<T> for CurvePolygon<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        out.push((Part::CurvePolygon, vec![]));
        for r in std::iter::once(self.exterior()).chain(self.interiors()) {
            out.push((Part::Ring, vec![]));
            r.parts(out);
        }
    }
}

impl<T: CoordNum> Parts<T> for Polygon<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        out.push((Part::Polygon, vec![]));
        for r in std::iter::once(self.exterior()).chain(self.interiors()) {
            out.push((Part::Line, r.0.clone()));
        }
    }
}

fn same_coord<T: Num>(a: Coord<T>, b: Coord<T>) -> bool {
    T::same(a.x, b.x) && T::same(a.y, b.y)
}

fn same_seq<T: Num>(a: &[Coord<T>], b: &[Coord<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| same_coord(*p, *q))
}

fn same<T: Num>(a: &impl Parts<T>, b: &impl Parts<T>) -> bool {
    let (a, b) = (a.flat(), b.flat());
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|((ka, ca), (kb, cb))| ka == kb && same_seq(ca, cb))
}

macro_rules! assert_same {
    ($a:expr, $b:expr) => {{
        let (a, b) = (&$a, &$b);
        assert!(same(a, b), "{a:?}\n  differs from\n{b:?}")
    }};
}

/// The control points of a value, flattened, with junctions kept twice.
fn points<T: CoordNum>(x: &impl Parts<T>) -> Vec<Coord<T>> {
    x.flat().into_iter().flat_map(|(_, cs)| cs).collect()
}

// ---------------------------------------------------------------------------------------------
// Models of the GEOS construction rules (`validateConstruction` in GEOS's LineString,
// CircularString, CompoundCurve and Surface).
// ---------------------------------------------------------------------------------------------

/// GEOS checks every segment for emptiness before it checks contiguity.
fn compound_model<T: CoordNum>(segs: &[CompoundCurveSegment<T>]) -> Result<(), CurveError> {
    let min_points = |s: &CompoundCurveSegment<T>| match s {
        CompoundCurveSegment::LineString(_) => 2,
        CompoundCurveSegment::CircularString(_) => 3,
        _ => unreachable!(),
    };
    if let Some(i) = segs
        .iter()
        .position(|s| s.control_points().len() < min_points(s))
    {
        return Err(CurveError::DegenerateSegment(i));
    }
    let gap = segs.windows(2).position(|w| {
        let end = *w[0].control_points().last().unwrap();
        end != w[1].control_points()[0]
    });
    match gap {
        Some(i) => Err(CurveError::Discontinuous(i + 1)),
        None => Ok(()),
    }
}

fn closed<T: CoordNum>(c: &Curve<T>) -> bool {
    let pts = points(c);
    match (pts.first(), pts.last()) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// GEOS reads an untagged ring as a `LineString` (0 or > 1 points), then applies
/// `Surface::validateConstruction`.
fn polygon_model<T: CoordNum>(
    exterior: &Curve<T>,
    interiors: &[Curve<T>],
) -> Result<(), CurveError> {
    let one_point = |r: &Curve<T>| match r {
        Curve::LineString(ls) => ls.0.len() == 1,
        _ => false,
    };
    if let Some(i) = std::iter::once(exterior)
        .chain(interiors)
        .position(one_point)
    {
        return Err(CurveError::DegenerateRing(i));
    }
    let shell_empty = points(exterior).is_empty();
    if !shell_empty && !closed(exterior) {
        return Err(CurveError::UnclosedRing(0));
    }
    for (i, hole) in interiors.iter().enumerate() {
        if shell_empty && !points(hole).is_empty() {
            return Err(CurveError::EmptyExteriorWithInteriors);
        }
        if !closed(hole) {
            return Err(CurveError::UnclosedRing(i + 1));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Instantiation
// ---------------------------------------------------------------------------------------------

/// One test module per property, with one test per coordinate type.
macro_rules! properties {
    ($($name:ident),* $(,)?) => {$(
        mod $name {
            #[hegel::test(test_cases = 2000)]
            fn on_f64(tc: hegel::TestCase) {
                super::$name::<f64>(tc)
            }
            #[hegel::test(test_cases = 2000)]
            fn on_f32(tc: hegel::TestCase) {
                super::$name::<f32>(tc)
            }
            #[hegel::test(test_cases = 2000)]
            fn on_i32(tc: hegel::TestCase) {
                super::$name::<i32>(tc)
            }
        }
    )*};
}

// ---------------------------------------------------------------------------------------------
// A. Construction
// ---------------------------------------------------------------------------------------------

properties!(
    circular_string_count_rule,
    circular_string_try_from_agrees,
    single_arc_round_trips,
    line_string_conversions_agree,
    polygon_conversions_agree,
    compound_curve_follows_geos,
    curve_polygon_follows_geos,
    polygon_conversion_follows_docs,
);

/// `try_new` accepts 0 or an odd number >= 3 of finite points, and keeps them unchanged. The
/// count is checked first.
fn circular_string_count_rule<T: Num>(tc: TestCase) {
    let pts: Vec<Coord<T>> = draw(&tc, |tc| coords(tc, Domain::All, 0, 9));
    let n = pts.len();
    let expected = if n != 0 && (n < 3 || n % 2 == 0) {
        Err(CurveError::InvalidControlPointCount(n))
    } else if !pts.iter().all(|c| is_finite(*c)) {
        Err(CurveError::NonFiniteCoordinate)
    } else {
        Ok(())
    };
    match CircularString::try_new(pts.clone()) {
        Ok(cs) => {
            assert_eq!(expected, Ok(()));
            assert!(same_seq(cs.control_points(), &pts));
        }
        Err(e) => assert_eq!(expected, Err(e)),
    }
}

fn circular_string_try_from_agrees<T: Num>(tc: TestCase) {
    let pts: Vec<Coord<T>> = draw(&tc, |tc| coords(tc, Domain::All, 0, 9));
    match (
        CircularString::try_new(pts.clone()),
        CircularString::try_from(pts),
    ) {
        (Ok(a), Ok(b)) => assert_same!(a, b),
        (a, b) => assert_eq!(a.err(), b.err()),
    }
}

fn single_arc_round_trips<T: Num>(tc: TestCase) {
    let [a, b, c]: [Coord<T>; 3] = draw(&tc, |tc| {
        let start = coord(tc, Domain::All);
        let end = if flip(tc) {
            alias(tc, start)
        } else {
            coord(tc, Domain::All)
        };
        [start, coord(tc, Domain::All), end]
    });
    let arc = CircularArc::new(a, b, c);
    assert_eq!(arc.is_full_circle(), a == c);
    match CircularString::try_from(arc) {
        Ok(cs) => {
            let arcs: Vec<_> = cs.arcs().collect();
            assert_eq!(arcs.len(), 1);
            assert!(same_seq(&arcs[0].control_points(), &arc.control_points()));
            assert_eq!(cs.is_closed(), arc.is_full_circle());
        }
        Err(e) => {
            assert_eq!(e, CurveError::NonFiniteCoordinate);
            assert!(![a, b, c].into_iter().all(is_finite));
        }
    }
}

/// Every conversion from `LineString` accepts exactly the finite ones, and keeps the
/// coordinates.
fn line_string_conversions_agree<T: Num>(tc: TestCase) {
    let lines: Vec<LineString<T>> = draw(&tc, |tc| {
        (0..size(tc, 1, 3))
            .map(|_| line_string(tc, Domain::All, 0, 5))
            .collect()
    });
    let finite = |ls: &LineString<T>| ls.0.iter().all(|c| is_finite(*c));
    let ls = lines[0].clone();
    let expected = if finite(&ls) {
        Ok(())
    } else {
        Err(CurveError::NonFiniteCoordinate)
    };
    match Finite::try_new(ls.clone()) {
        Ok(f) => {
            assert_eq!(expected, Ok(()));
            assert!(same_seq(&f.into_inner().0, &ls.0));
        }
        Err(e) => assert_eq!(expected, Err(e)),
    }
    match Curve::try_from(ls.clone()) {
        Ok(c) => {
            assert_eq!(expected, Ok(()));
            assert!(same_seq(&points(&c), &ls.0));
        }
        Err(e) => assert_eq!(expected, Err(e)),
    }
    match CompoundCurveSegment::try_from(ls.clone()) {
        Ok(s) => {
            assert_eq!(expected, Ok(()));
            assert!(same_seq(s.control_points(), &ls.0));
        }
        Err(e) => assert_eq!(expected, Err(e)),
    }
    match MultiCurve::try_from(MultiLineString(lines.clone())) {
        Ok(mc) => {
            assert!(lines.iter().all(finite));
            let pts: Vec<Vec<Coord<T>>> = mc.curves().iter().map(points).collect();
            assert_eq!(pts.len(), lines.len());
            for (p, l) in pts.iter().zip(&lines) {
                assert!(same_seq(p, &l.0));
            }
        }
        Err(e) => {
            assert_eq!(e, CurveError::NonFiniteCoordinate);
            assert!(!lines.iter().all(finite));
        }
    }
}

/// Every conversion from `Polygon` to `Surface` accepts exactly the finite ones, and keeps the
/// polygon.
fn polygon_conversions_agree<T: Num>(tc: TestCase) {
    let polygons: Vec<Polygon<T>> = draw(&tc, |tc| {
        (0..size(tc, 1, 3))
            .map(|_| polygon(tc, Domain::All))
            .collect()
    });
    let finite = |p: &Polygon<T>| {
        std::iter::once(p.exterior())
            .chain(p.interiors())
            .all(|r| r.0.iter().all(|c| is_finite(*c)))
    };
    let p = polygons[0].clone();
    let expected = if finite(&p) {
        Ok(())
    } else {
        Err(CurveError::NonFiniteCoordinate)
    };
    match Finite::try_new(p.clone()) {
        Ok(f) => {
            assert_eq!(expected, Ok(()));
            assert_same!(f.into_inner(), p);
        }
        Err(e) => assert_eq!(expected, Err(e)),
    }
    match Surface::try_from(p.clone()) {
        Ok(Surface::Polygon(f)) => {
            assert_eq!(expected, Ok(()));
            assert_same!(f.into_inner(), p);
        }
        Ok(other) => panic!("expected a Polygon, found {other:?}"),
        Err(e) => assert_eq!(expected, Err(e)),
    }
    match MultiSurface::try_from(MultiPolygon(polygons.clone())) {
        Ok(ms) => {
            assert!(polygons.iter().all(finite));
            assert_eq!(ms.surfaces().len(), polygons.len());
            for (s, p) in ms.surfaces().iter().zip(&polygons) {
                match s {
                    Surface::Polygon(f) => assert_same!(f.as_ref().clone(), *p),
                    other => panic!("expected a Polygon, found {other:?}"),
                }
            }
        }
        Err(e) => {
            assert_eq!(e, CurveError::NonFiniteCoordinate);
            assert!(!polygons.iter().all(finite));
        }
    }
}

fn compound_curve_follows_geos<T: Num>(tc: TestCase) {
    let segs: Vec<CompoundCurveSegment<T>> = draw(&tc, raw_segments);
    let result = CompoundCurve::try_new(segs.clone());
    assert_eq!(result.as_ref().err().copied(), compound_model(&segs).err());
    if let Ok(cc) = result {
        let stored = cc.into_inner();
        assert_same!(stored, segs);
    }
}

fn curve_polygon_follows_geos<T: Num>(tc: TestCase) {
    let (exterior, interiors): (Curve<T>, Vec<Curve<T>>) = draw(&tc, |tc| {
        let exterior = any_ring(tc);
        let interiors = (0..size(tc, 0, 3)).map(|_| any_ring(tc)).collect();
        (exterior, interiors)
    });
    let expected = polygon_model(&exterior, &interiors);
    let result = CurvePolygon::try_new(exterior.clone(), interiors.clone());
    assert_eq!(result.as_ref().err().copied(), expected.err());
    if let Ok(p) = result {
        let (e, i) = p.into_inner();
        assert_same!(e, exterior);
        assert_same!(i, interiors);
    }
}

/// The `TryFrom<Polygon>` docs: it fails for a non-finite coordinate, a one-point ring, an
/// empty interior ring, or an empty exterior with a non-empty interior. Other `Polygon`s built
/// with `Polygon::new` convert without loss.
fn polygon_conversion_follows_docs<T: Num>(tc: TestCase) {
    let p: Polygon<T> = draw(&tc, |tc| polygon(tc, Domain::All));
    let rings = || std::iter::once(p.exterior()).chain(p.interiors());
    let documented_failure = rings().any(|r| !r.0.iter().all(|c| is_finite(*c)))
        || rings().any(|r| r.0.len() == 1)
        || p.interiors().iter().any(|r| r.0.is_empty())
        || (p.exterior().0.is_empty() && !p.interiors().is_empty());
    match CurvePolygon::try_from(p.clone()) {
        Ok(cp) => {
            assert!(!documented_failure);
            let line = |r: Curve<T>| Finite::<LineString<T>>::try_from(r).unwrap().into_inner();
            let (exterior, interiors) = cp.into_inner();
            let back = Polygon::new(line(exterior), interiors.into_iter().map(line).collect());
            assert_same!(back, p);
        }
        Err(e) => assert!(documented_failure, "{e}"),
    }
}

// ---------------------------------------------------------------------------------------------
// B. Accessors and variants
// ---------------------------------------------------------------------------------------------

properties!(
    arcs_rebuild_control_points,
    curve_accessors_agree_with_inner,
    has_curved_components_agrees_with_walk,
    curve_variants_round_trip,
    surface_variants_round_trip,
);

fn curve_polygon<T: Num>(tc: &TestCase) -> CurvePolygon<T> {
    if size(tc, 0, 5) == 0 {
        return CurvePolygon::empty();
    }
    let exterior = ring(tc, 2);
    let interiors = (0..size(tc, 0, 3)).map(|_| ring(tc, 2)).collect();
    CurvePolygon::try_new(exterior, interiors).unwrap()
}

fn surface<T: Num>(tc: &TestCase) -> Surface<T> {
    if flip(tc) {
        Surface::try_from(polygon(tc, Domain::Finite)).unwrap()
    } else {
        curve_polygon(tc).into()
    }
}

fn multi_surface<T: Num>(tc: &TestCase) -> MultiSurface<T> {
    MultiSurface::new((0..size(tc, 0, 3)).map(|_| surface(tc)).collect())
}

fn multi_curve<T: Num>(tc: &TestCase) -> MultiCurve<T> {
    MultiCurve::new((0..size(tc, 0, 3)).map(|_| curve(tc)).collect())
}

impl<T: CoordNum> Parts<T> for Surface<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        match self {
            Surface::Polygon(x) => x.as_ref().parts(out),
            Surface::CurvePolygon(x) => x.parts(out),
            _ => unreachable!(),
        }
    }
}

impl<T: CoordNum> Parts<T> for MultiCurve<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        self.curves().parts(out);
    }
}

impl<T: CoordNum> Parts<T> for MultiSurface<T> {
    fn parts(&self, out: &mut Vec<(Part, Vec<Coord<T>>)>) {
        self.surfaces().parts(out);
    }
}

fn arcs_rebuild_control_points<T: Num>(tc: TestCase) {
    let cs: CircularString<T> = draw(&tc, |tc| circular_string(tc, 0));
    let arcs: Vec<_> = cs.arcs().collect();
    assert_eq!(cs.arcs().len(), arcs.len());
    assert_eq!(cs.num_arcs(), arcs.len());
    let mut rebuilt: Vec<Coord<T>> = arcs.first().map(|a| a.start).into_iter().collect();
    for a in &arcs {
        rebuilt.extend([a.mid, a.end]);
    }
    assert!(same_seq(&rebuilt, cs.control_points()));
    for w in arcs.windows(2) {
        assert!(same_coord(w[0].end, w[1].start));
    }
}

fn curve_accessors_agree_with_inner<T: Num>(tc: TestCase) {
    let c: Curve<T> = draw(&tc, curve);
    let pts = points(&c);
    let opt_same = |a: Option<Coord<T>>, b: Option<&Coord<T>>| match (a, b) {
        (Some(a), Some(b)) => same_coord(a, *b),
        (None, None) => true,
        _ => false,
    };
    assert!(opt_same(c.start(), pts.first()));
    assert!(opt_same(c.end(), pts.last()));
    assert_eq!(c.is_empty(), pts.is_empty());
    assert_eq!(c.is_closed(), closed(&c));
    match &c {
        Curve::LineString(x) => assert_eq!(c.is_closed(), x.is_closed() && !x.0.is_empty()),
        Curve::CircularString(x) => {
            assert_eq!(c.is_closed(), x.is_closed());
            assert_eq!(c.is_empty(), x.is_empty());
        }
        Curve::CompoundCurve(x) => {
            assert_eq!(c.is_closed(), x.is_closed());
            assert_eq!(c.is_empty(), x.is_empty());
        }
        _ => unreachable!(),
    }
}

fn curved<T: CoordNum>(x: &impl Parts<T>) -> bool {
    x.flat().iter().any(|(kind, _)| *kind == Part::Arcs)
}

fn has_curved_components_agrees_with_walk<T: Num>(tc: TestCase) {
    let (ms, mc): (MultiSurface<T>, MultiCurve<T>) =
        draw(&tc, |tc| (multi_surface(tc), multi_curve(tc)));
    assert_eq!(ms.has_curved_components(), curved(&ms));
    assert_eq!(mc.has_curved_components(), curved(&mc));
    for s in ms.surfaces() {
        assert_eq!(s.has_curved_components(), curved(s));
        if let Surface::CurvePolygon(p) = s {
            assert_eq!(p.has_curved_components(), curved(p));
        }
    }
    for c in mc.curves() {
        assert_eq!(c.has_curved_components(), curved(c));
        if let Curve::CompoundCurve(x) = c {
            assert_eq!(x.has_curved_components(), curved(x));
        }
    }
}

fn mismatch<X: Debug>(r: Result<X, geo_types::Error>, expected: &str, found: &str) {
    match r {
        Err(geo_types::Error::MismatchedGeometry {
            expected: e,
            found: f,
        }) => {
            assert_eq!((e, f), (expected, found));
        }
        other => panic!("expected a mismatch error, found {other:?}"),
    }
}

fn curve_variants_round_trip<T: Num>(tc: TestCase) {
    use std::any::type_name;
    let c: Curve<T> = draw(&tc, curve);
    let ls = type_name::<Finite<LineString<T>>>();
    let cs = type_name::<CircularString<T>>();
    let cc = type_name::<CompoundCurve<T>>();
    match c.clone() {
        Curve::LineString(x) => {
            assert_same!(Curve::from(x), c);
            let back = Finite::<LineString<T>>::try_from(c.clone()).unwrap();
            assert_same!(Curve::from(back), c);
            mismatch(CircularString::try_from(c.clone()), cs, ls);
            mismatch(CompoundCurve::try_from(c), cc, ls);
        }
        Curve::CircularString(x) => {
            assert_same!(Curve::from(x.clone()), c);
            assert_same!(CircularString::try_from(c.clone()).unwrap(), x);
            mismatch(Finite::<LineString<T>>::try_from(c.clone()), ls, cs);
            mismatch(CompoundCurve::try_from(c), cc, cs);
        }
        Curve::CompoundCurve(x) => {
            assert_same!(Curve::from(x.clone()), c);
            assert_same!(CompoundCurve::try_from(c.clone()).unwrap(), x);
            mismatch(Finite::<LineString<T>>::try_from(c.clone()), ls, cc);
            mismatch(CircularString::try_from(c), cs, cc);
        }
        _ => unreachable!(),
    }
}

fn surface_variants_round_trip<T: Num>(tc: TestCase) {
    use std::any::type_name;
    let s: Surface<T> = draw(&tc, surface);
    let p = type_name::<Finite<Polygon<T>>>();
    let cp = type_name::<CurvePolygon<T>>();
    match s.clone() {
        Surface::Polygon(x) => {
            assert_same!(Surface::from(x), s);
            let back = Finite::<Polygon<T>>::try_from(s.clone()).unwrap();
            assert_same!(Surface::from(back), s);
            mismatch(CurvePolygon::try_from(s), cp, p);
        }
        Surface::CurvePolygon(x) => {
            assert_same!(Surface::from(x.clone()), s);
            assert_same!(CurvePolygon::try_from(s.clone()).unwrap(), x);
            mismatch(Finite::<Polygon<T>>::try_from(s), p, cp);
        }
        _ => unreachable!(),
    }
}

// ---------------------------------------------------------------------------------------------
// C. map_control_points
// ---------------------------------------------------------------------------------------------

properties!(
    identity_map_is_exact_on_compound_curve,
    identity_map_is_exact_on_curve_polygon,
    map_keeps_compound_curve_valid,
    map_keeps_curve_polygon_valid,
    maps_compose,
    map_is_pointwise_except_copies,
    curve_map_agrees_with_inner,
);

/// A family of maps with a parameter. Some return non-finite values for finite input.
trait Maps: Num {
    const KINDS: u8;
    fn map(kind: u8, k: Self, x: Self) -> Self;
}

macro_rules! float_maps {
    ($t:ident) => {
        impl Maps for $t {
            const KINDS: u8 = 7;
            fn map(kind: u8, k: Self, x: Self) -> Self {
                match kind {
                    0 => x,
                    1 => k,
                    2 => 1.0 / x,
                    3 => x * k,
                    4 => x + k,
                    5 => x.signum(),
                    _ => -x,
                }
            }
        }
    };
}

float_maps!(f64);
float_maps!(f32);

impl Maps for i32 {
    const KINDS: u8 = 6;
    fn map(kind: u8, k: Self, x: Self) -> Self {
        match kind {
            0 => x,
            1 => k,
            2 => x.checked_div(k).unwrap_or(0),
            3 => x.wrapping_mul(k),
            4 => x.wrapping_add(k),
            _ => x.wrapping_neg(),
        }
    }
}

/// A map from the family in [`Maps`], with its parameters drawn from the full domain.
fn coord_map<T: Maps>(tc: &TestCase) -> impl Fn(Coord<T>) -> Coord<T> + Copy {
    let kind = || gs::integers::<u8>().max_value(T::KINDS - 1);
    let (kx, ky) = (tc.draw_silent(kind()), tc.draw_silent(kind()));
    let (px, py): (T, T) = (num(tc, Domain::All), num(tc, Domain::All));
    tc.note(&format!(
        "map: x -> kind {kx} ({px:?}), y -> kind {ky} ({py:?})"
    ));
    move |c: Coord<T>| Coord {
        x: T::map(kx, px, c.x),
        y: T::map(ky, py, c.y),
    }
}

fn identity_map_is_exact_on_compound_curve<T: Num>(tc: TestCase) {
    let cc: CompoundCurve<T> = draw(&tc, compound_curve);
    assert_same!(cc.map_control_points(|c| c).unwrap(), cc);
}

fn identity_map_is_exact_on_curve_polygon<T: Num>(tc: TestCase) {
    let p: CurvePolygon<T> = draw(&tc, curve_polygon);
    assert_same!(p.map_control_points(|c| c).unwrap(), p);
}

/// The map fails only if a coordinate of the result is not finite, and otherwise gives a
/// value that `try_new` accepts.
fn map_keeps_compound_curve_valid<T: Maps>(tc: TestCase) {
    let cc: CompoundCurve<T> = draw(&tc, compound_curve);
    let f = coord_map::<T>(&tc);
    match cc.map_control_points(f) {
        Ok(mapped) => {
            assert!(CompoundCurve::try_new(mapped.clone().into_inner()).is_ok());
            assert!(points(&mapped).into_iter().all(is_finite));
        }
        Err(e) => {
            assert_eq!(e, CurveError::NonFiniteCoordinate);
            assert!(!points(&cc).into_iter().all(|c| is_finite(f(c))));
        }
    }
}

fn map_keeps_curve_polygon_valid<T: Maps>(tc: TestCase) {
    let p: CurvePolygon<T> = draw(&tc, curve_polygon);
    let f = coord_map::<T>(&tc);
    match p.map_control_points(f) {
        Ok(mapped) => {
            let (exterior, interiors) = mapped.clone().into_inner();
            assert!(CurvePolygon::try_new(exterior, interiors).is_ok());
            assert!(points(&mapped).into_iter().all(is_finite));
        }
        Err(e) => {
            assert_eq!(e, CurveError::NonFiniteCoordinate);
            assert!(!points(&p).into_iter().all(|c| is_finite(f(c))));
        }
    }
}

/// Up to `==`: a copy made to keep a junction or ring exact can differ in the sign of zero.
fn maps_compose<T: Maps>(tc: TestCase) {
    let p: CurvePolygon<T> = draw(&tc, curve_polygon);
    let f = coord_map::<T>(&tc);
    let g = coord_map::<T>(&tc);
    if let Ok(twice) = p
        .map_control_points(f)
        .and_then(|q| q.map_control_points(g))
    {
        assert_eq!(p.map_control_points(|c| g(f(c))), Ok(twice));
    }
}

/// Every mapped point is `f` of the original, except a copy that keeps a junction or a ring
/// exact: the start of a later segment, or the last point of a ring, takes the value of the
/// point it must equal when the two images differ.
fn map_is_pointwise_except_copies<T: Maps>(tc: TestCase) {
    let p: CurvePolygon<T> = draw(&tc, curve_polygon);
    let f = coord_map::<T>(&tc);
    let Ok(mapped) = p.map_control_points(f) else {
        return;
    };
    let rings = std::iter::once(p.exterior()).chain(p.interiors());
    let mapped_rings = std::iter::once(mapped.exterior()).chain(mapped.interiors());
    for (r, m) in rings.zip(mapped_rings) {
        let (r, m) = (r.flat(), m.flat());
        assert_eq!(r.len(), m.len());
        let total: usize = r.iter().map(|(_, cs)| cs.len()).sum();
        let mut prev_end: Option<Coord<T>> = None;
        let mut first: Option<Coord<T>> = None;
        let mut k = 0;
        for ((kind_r, cr), (kind_m, cm)) in r.iter().zip(&m) {
            assert_eq!(kind_r, kind_m);
            assert_eq!(cr.len(), cm.len());
            for (i, (a, b)) in cr.iter().zip(cm).enumerate() {
                k += 1;
                let image = f(*a);
                let target = match (i, prev_end, first) {
                    (0, Some(end), _) => Some(end),
                    (_, _, Some(start)) if k == total => Some(start),
                    _ => None,
                };
                let expected = match target {
                    Some(t) if image != t => t,
                    _ => image,
                };
                assert!(same_coord(*b, expected), "{b:?} != {expected:?}");
                first.get_or_insert(*b);
            }
            if let Some(last) = cm.last() {
                prev_end = Some(*last);
            }
        }
    }
}

/// `Curve::map_control_points` is the inner type's map, rewrapped.
fn curve_map_agrees_with_inner<T: Maps>(tc: TestCase) {
    let c: Curve<T> = draw(&tc, curve);
    let f = coord_map::<T>(&tc);
    let expected: Result<Curve<T>, CurveError> = match &c {
        Curve::LineString(x) => Curve::try_from(LineString(x.0.iter().map(|p| f(*p)).collect())),
        Curve::CircularString(x) => x.map_control_points(f).map(Curve::from),
        Curve::CompoundCurve(x) => x.map_control_points(f).map(Curve::from),
        _ => unreachable!(),
    };
    match (c.map_control_points(f), expected) {
        (Ok(a), Ok(b)) => assert_same!(a, b),
        (a, b) => assert_eq!(a.err(), b.err()),
    }
}

mod similarity_keeps_arcs {
    #[hegel::test(test_cases = 2000)]
    fn on_f64(tc: hegel::TestCase) {
        super::similarity_keeps_arcs::<f64>(tc, 1e-9)
    }
    #[hegel::test(test_cases = 2000)]
    fn on_f32(tc: hegel::TestCase) {
        super::similarity_keeps_arcs::<f32>(tc, 1e-2)
    }
}

trait Real: Num {
    fn to_f64(self) -> f64;
    fn from_f64(x: f64) -> Self;
}

impl Real for f64 {
    fn to_f64(self) -> f64 {
        self
    }
    fn from_f64(x: f64) -> Self {
        x
    }
}

impl Real for f32 {
    fn to_f64(self) -> f64 {
        self as f64
    }
    fn from_f64(x: f64) -> Self {
        x as f32
    }
}

/// The circumcentre and the signed area of the triangle `a b c`, in `f64`.
fn circle(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> ((f64, f64), f64) {
    let (bx, by) = (b.0 - a.0, b.1 - a.1);
    let (cx, cy) = (c.0 - a.0, c.1 - a.1);
    let d = 2.0 * (bx * cy - by * cx);
    let (b2, c2) = (bx * bx + by * by, cx * cx + cy * cy);
    let centre = (a.0 + (cy * b2 - by * c2) / d, a.1 + (bx * c2 - cx * b2) / d);
    (centre, d / 4.0)
}

/// `map_control_points` gives the image arc under a similarity: the mapped control points lie
/// on the image circle, and the direction is kept unless the map reflects.
///
/// The arcs are well conditioned: centre and translation within 10 of the origin, radius in
/// [1, 10], scale in [0.5, 2], and at least 0.2 rad between consecutive control points. The
/// tolerance, relative to the image radius, covers rounding to `T` and the conditioning of the
/// circumcentre.
fn similarity_keeps_arcs<T: Real>(tc: TestCase, tol: f64) {
    let f = |lo: f64, hi: f64| gs::floats::<f64>().min_value(lo).max_value(hi);
    let (cx, cy) = (tc.draw(f(-10.0, 10.0)), tc.draw(f(-10.0, 10.0)));
    let r = tc.draw(f(1.0, 10.0));
    let arcs = tc.draw(gs::integers::<usize>().min_value(1).max_value(3));
    // 2 * arcs gaps of at least 0.2 rad, with a sum below 2π.
    let gaps: Vec<f64> = tc.draw(
        gs::vecs(f(0.2, 6.0 / (2 * arcs) as f64))
            .min_size(2 * arcs)
            .max_size(2 * arcs),
    );
    let theta0 = tc.draw(f(0.0, std::f64::consts::TAU));
    let (phi, s, reflect) = (
        tc.draw(f(0.0, std::f64::consts::TAU)),
        tc.draw(f(0.5, 2.0)),
        tc.draw(gs::booleans()),
    );
    let (tx, ty) = (tc.draw(f(-10.0, 10.0)), tc.draw(f(-10.0, 10.0)));

    let mut theta = theta0;
    let mut pts = vec![(cx + r * theta.cos(), cy + r * theta.sin())];
    for g in &gaps {
        theta += g;
        pts.push((cx + r * theta.cos(), cy + r * theta.sin()));
    }
    let cs = CircularString::try_new(
        pts.iter()
            .map(|&(x, y)| Coord {
                x: T::from_f64(x),
                y: T::from_f64(y),
            })
            .collect(),
    )
    .unwrap();

    let sim = |(x, y): (f64, f64)| {
        let y = if reflect { -y } else { y };
        (
            s * (phi.cos() * x - phi.sin() * y) + tx,
            s * (phi.sin() * x + phi.cos() * y) + ty,
        )
    };
    let mapped = cs
        .map_control_points(|c| {
            let (x, y) = sim((c.x.to_f64(), c.y.to_f64()));
            Coord {
                x: T::from_f64(x),
                y: T::from_f64(y),
            }
        })
        .unwrap();

    let image_centre = sim((cx, cy));
    let image_r = s * r;
    for arc in mapped.arcs() {
        let [a, b, c] = arc.control_points().map(|p| (p.x.to_f64(), p.y.to_f64()));
        let (centre, area) = circle(a, b, c);
        let err = (centre.0 - image_centre.0).hypot(centre.1 - image_centre.1);
        assert!(
            err <= tol * image_r,
            "centre {centre:?}, expected {image_centre:?}"
        );
        assert_eq!(area < 0.0, reflect, "signed area {area}");
    }
}

// ---------------------------------------------------------------------------------------------
// D. Debug, serde and scale
// ---------------------------------------------------------------------------------------------

properties!(
    multi_curve_debug_agrees_with_multi_line_string,
    multi_surface_debug_agrees_with_multi_polygon,
    curve_polygon_debug_agrees_with_polygon,
);

fn multi_curve_debug_agrees_with_multi_line_string<T: Num>(tc: TestCase) {
    let mls: MultiLineString<T> = draw(&tc, |tc| {
        MultiLineString(
            (0..size(tc, 0, 3))
                .map(|_| line_string(tc, Domain::Finite, 0, 4))
                .collect(),
        )
    });
    let linear = format!("{mls:?}");
    assert_eq!(
        format!("{:?}", MultiCurve::try_from(mls).unwrap()),
        linear.replacen("MULTILINESTRING", "MULTICURVE", 1)
    );
}

fn multi_surface_debug_agrees_with_multi_polygon<T: Num>(tc: TestCase) {
    let mp: MultiPolygon<T> = draw(&tc, |tc| {
        MultiPolygon(
            (0..size(tc, 0, 3))
                .map(|_| polygon(tc, Domain::Finite))
                .collect(),
        )
    });
    let linear = format!("{mp:?}");
    assert_eq!(
        format!("{:?}", MultiSurface::try_from(mp).unwrap()),
        linear.replacen("MULTIPOLYGON", "MULTISURFACE", 1)
    );
}

fn curve_polygon_debug_agrees_with_polygon<T: Num>(tc: TestCase) {
    let p: Polygon<T> = draw(&tc, |tc| polygon(tc, Domain::Finite));
    if let Ok(cp) = CurvePolygon::try_from(p.clone()) {
        assert_eq!(
            format!("{cp:?}"),
            format!("{p:?}").replacen("POLYGON", "CURVEPOLYGON", 1)
        );
    }
}

#[cfg(feature = "serde")]
properties!(
    circular_string_serde_agrees,
    compound_curve_serde_agrees,
    curve_polygon_serde_agrees,
    serde_round_trips,
);

/// Deserialising a raw value agrees with building it through `try_new`. JSON cannot carry
/// NaN or infinities, so the raw values are finite.
#[cfg(feature = "serde")]
fn serde_agrees<X: Debug + serde::de::DeserializeOwned>(
    raw: serde_json::Value,
    built: Result<X, CurveError>,
    same: impl Fn(&X, &X) -> bool,
) {
    let read = serde_json::from_value::<X>(raw);
    match (read, built) {
        (Ok(a), Ok(b)) => assert!(same(&a, &b), "{a:?} != {b:?}"),
        (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string()),
        (a, b) => panic!("serde: {a:?}, try_new: {b:?}"),
    }
}

#[cfg(feature = "serde")]
fn circular_string_serde_agrees<T: Num>(tc: TestCase) {
    let pts: Vec<Coord<T>> = draw(&tc, |tc| coords(tc, Domain::Finite, 0, 9));
    serde_agrees(
        serde_json::to_value(&pts).unwrap(),
        CircularString::try_new(pts),
        |a, b| same(a, b),
    );
}

#[cfg(feature = "serde")]
fn compound_curve_serde_agrees<T: Num>(tc: TestCase) {
    let segs: Vec<CompoundCurveSegment<T>> = draw(&tc, raw_segments);
    serde_agrees(
        serde_json::to_value(&segs).unwrap(),
        CompoundCurve::try_new(segs),
        |a, b| same(a, b),
    );
}

#[cfg(feature = "serde")]
fn curve_polygon_serde_agrees<T: Num>(tc: TestCase) {
    let (exterior, interiors): (Curve<T>, Vec<Curve<T>>) = draw(&tc, |tc| {
        let exterior = any_ring(tc);
        let interiors = (0..size(tc, 0, 3)).map(|_| any_ring(tc)).collect();
        (exterior, interiors)
    });
    let raw = serde_json::json!({ "exterior": exterior, "interiors": interiors });
    serde_agrees(raw, CurvePolygon::try_new(exterior, interiors), |a, b| {
        same(a, b)
    });
}

/// Every value is finite, so JSON can carry all of them.
#[cfg(feature = "serde")]
fn serde_round_trips<T: Num>(tc: TestCase) {
    let (ms, mc): (MultiSurface<T>, MultiCurve<T>) =
        draw(&tc, |tc| (multi_surface(tc), multi_curve(tc)));
    let read: MultiSurface<T> = serde_json::from_str(&serde_json::to_string(&ms).unwrap()).unwrap();
    assert_same!(read, ms);
    let read: MultiCurve<T> = serde_json::from_str(&serde_json::to_string(&mc).unwrap()).unwrap();
    assert_same!(read, mc);
}

#[test]
fn large_values() {
    let n = 250_000;
    let c = |i: usize| Coord {
        x: i as f64,
        y: (i % 7) as f64,
    };
    let cs = CircularString::try_new((0..2 * n + 1).map(c).collect()).unwrap();
    let m = 100_000;
    let segs: Vec<CompoundCurveSegment> = (0..m)
        .map(|i| {
            // The last segment ends at the start, to close the ring.
            let end = if i == m - 1 { c(0) } else { c(2 * i + 2) };
            if i % 2 == 0 {
                CompoundCurveSegment::try_from(LineString(vec![c(2 * i), end])).unwrap()
            } else {
                CircularString::try_new(vec![c(2 * i), c(2 * i + 1), end])
                    .unwrap()
                    .into()
            }
        })
        .collect();
    let cc = CompoundCurve::try_new(segs).unwrap();
    assert_eq!(
        CurvePolygon::try_new(cc.clone().into(), vec![cs.clone().into()]).err(),
        Some(CurveError::UnclosedRing(1))
    );
    let p = CurvePolygon::try_new(cc.clone().into(), vec![]).unwrap();
    let ms = MultiSurface::new(vec![p.clone().into(); 10]);
    let mc = MultiCurve::new(vec![cs.clone().into(), cc.clone().into()]);

    assert!(format!("{ms:?}").starts_with("MULTISURFACE(CURVEPOLYGON(COMPOUNDCURVE("));
    assert!(format!("{mc:?}").starts_with("MULTICURVE(CIRCULARSTRING("));
    assert_eq!(ms.clone(), ms);
    assert_eq!(cs.arcs().count(), n);
    assert!(same(&p.map_control_points(|c| c).unwrap(), &p));
    assert!(same(
        &CompoundCurve::try_new(cc.clone().into_inner()).unwrap(),
        &cc
    ));
    #[cfg(feature = "serde")]
    {
        let read: MultiSurface =
            serde_json::from_str(&serde_json::to_string(&ms).unwrap()).unwrap();
        assert!(same(&read, &ms));
    }
    drop((ms, mc));
}
