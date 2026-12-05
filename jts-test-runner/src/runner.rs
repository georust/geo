use geo::monotone_chain::MonotoneChainGeometry;
use std::collections::{BTreeSet, HashMap};
use std::iter::once;

use approx::relative_eq;
use geo::relate::IntersectionMatrix;
use include_dir::{include_dir, Dir, DirEntry};
use log::{debug, info};
use wkt::ToWkt;

use super::{check_buffer_test_case, input, Operation, Result};
use geo::algorithm::{
    BooleanOps, Contains, ContainsProperly, Covers, HasDimensions, Intersects, Relate, Within,
};
use geo::geometry::*;
use geo::{ConvexHull, GeoNum};

const GENERAL_TEST_XML: Dir = include_dir!("$CARGO_MANIFEST_DIR/resources/testxml/general");
const VALIDATE_TEST_XML: Dir = include_dir!("$CARGO_MANIFEST_DIR/resources/testxml/validate");
const MISC_TEST_XML: Dir = include_dir!("$CARGO_MANIFEST_DIR/resources/testxml/misc");
const ROBUST_TEST_XML: Dir = include_dir!("$CARGO_MANIFEST_DIR/resources/testxml/robust");

#[derive(Debug, Default, Clone)]
pub struct TestRunner {
    filename_filter: Option<String>,
    desc_filter: Option<String>,
    cases: Option<Vec<TestCase>>,
    unexpected_failures: Vec<TestFailure>,
    expected_failures: Vec<ExpectedFailure>,
    unsupported: Vec<TestCase>,
    successes: Vec<TestCase>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TestId {
    file_name: String,
    case_idx: usize,
    /// The number of earlier cases in the file that have the same description.
    desc_index: usize,
    test_idx: usize,
}

#[derive(Debug, Clone)]
pub struct TestCase {
    pub(crate) test_id: TestId,
    description: String,
    operation: Operation,
}

/// A test that is known to fail.
///
/// The test is identified by its file, its case description and its position in the case, not by
/// the position of the case in the file. Thus a case that JTS adds to a fixture file does not
/// make an entry identify a different test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedFailure {
    file_name: &'static str,
    /// The case description, with each sequence of whitespace replaced by one space.
    case_desc: &'static str,
    /// Selects among cases in the file that have the same description.
    desc_index: usize,
    test_idx: usize,
}

impl ExpectedFailure {
    const fn new(file_name: &'static str, case_desc: &'static str, test_idx: usize) -> Self {
        Self {
            file_name,
            case_desc,
            desc_index: 0,
            test_idx,
        }
    }

    const fn desc_index(mut self, desc_index: usize) -> Self {
        self.desc_index = desc_index;
        self
    }

    pub(crate) fn matches(&self, test_case: &TestCase) -> bool {
        let id = &test_case.test_id;
        id.file_name == self.file_name
            && test_case.description == self.case_desc
            && id.desc_index == self.desc_index
            && id.test_idx == self.test_idx
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("failed {:?}: \"{}\" with error: {}", .test_case.test_id, .test_case.description, .error_description)]
pub struct TestFailure {
    error_description: String,
    test_case: TestCase,
}

/// The description of five cases in each of `robust/TestRobustOverlayFloat.xml` and
/// `robust/overlay/TestOverlay-misc-3.xml`.
const OLD_ROBUSTNESS_FAILURE: &str = "AA - OLD robustness failure (works with snapping)";

impl TestRunner {
    pub fn new() -> Self {
        Self {
            // Please document any expected failures as you add them.
            expected_failures: vec![
                // Degenerate cases we don't yet handle: buffering a collapsed (flat) polygon
                ExpectedFailure::new(
                    "general/TestBuffer.xml",
                    "Degenerate polygon - ring is flat. This case tests a fix made in ver 1.12",
                    1,
                ),
                ExpectedFailure::new(
                    "general/TestBuffer.xml",
                    "Degenerate Polygon with too few points in ring",
                    2,
                ),
                // JTS buffered these with one segment per quarter circle (arg3='1'), geo doesn't
                // yet support customizing the number of segments for arc approximation.
                ExpectedFailure::new(
                    "misc/TestBufferExternal.xml",
                    "JTS List reported error - Jan 4, 2007 Causes return of tiny polygon in Ver 1.8 and earlier",
                    0,
                ),
                ExpectedFailure::new(
                    "misc/TestBufferExternal.xml",
                    "JTS List reported error - Jan 4, 2007 Causes return of tiny polygon in Ver 1.8 and earlier",
                    0,
                )
                .desc_index(1),
                // GEOS ticket 841: the fixture expects `contains` = false
                // because the DECIMAL point (0.95, 0.05) lies on the
                // triangle's hypotenuse. After f64 parsing the point lies
                // strictly inside (0.95_f64 rounds below 0.95), so exact
                // arithmetic on the parsed doubles answers true. The
                // fixture documents a limitation of float parsing, not of
                // the relate engine.
                ExpectedFailure::new(
                    "robust/TestRobustRelateFloat.xml",
                    "A/P - Point is on boundary of polygon. Orientation algorithms (including CGAlgorithmsDD) fail by incorrectly reporting the point to not be on the boundary. See https://trac.osgeo.org/geos/ticket/841",
                    0,
                ),
                // "OLD robustness failure (works with snapping)" overlay
                // cases: JTS passes these only via its snap-rounding
                // fallback. i_overlay's integer-grid overlay produces the
                // same slivers with quantised vertices (cases 0 and 1) or
                // collapses a hairline sliver to empty (case 4). The same
                // three cases appear in two fixture files.
                ExpectedFailure::new(
                    "robust/TestRobustOverlayFloat.xml",
                    OLD_ROBUSTNESS_FAILURE,
                    0,
                ),
                ExpectedFailure::new(
                    "robust/TestRobustOverlayFloat.xml",
                    OLD_ROBUSTNESS_FAILURE,
                    0,
                )
                .desc_index(1),
                ExpectedFailure::new(
                    "robust/TestRobustOverlayFloat.xml",
                    OLD_ROBUSTNESS_FAILURE,
                    0,
                )
                .desc_index(4),
                ExpectedFailure::new(
                    "robust/overlay/TestOverlay-misc-3.xml",
                    OLD_ROBUSTNESS_FAILURE,
                    0,
                ),
                ExpectedFailure::new(
                    "robust/overlay/TestOverlay-misc-3.xml",
                    OLD_ROBUSTNESS_FAILURE,
                    0,
                )
                .desc_index(1),
                ExpectedFailure::new(
                    "robust/overlay/TestOverlay-misc-3.xml",
                    OLD_ROBUSTNESS_FAILURE,
                    0,
                )
                .desc_index(4),
                // The following files were previously skipped in their
                // entirety, because a single unparseable case (e.g. POINT
                // EMPTY) failed the whole-file deserialisation. Lenient
                // per-case parsing now runs their remaining cases, which
                // exposes these pre-existing gaps:
                //
                // geo has no LinearRing type: LINEARRING WKT parses as a
                // LineString, and a self-intersecting LineString is valid,
                // so the linear-ring bowtie cannot be reported invalid.
                ExpectedFailure::new(
                    "general/TestValid.xml",
                    "LR - linear-ring bowtie (self-intersection)",
                    0,
                ),
                // i_overlay output differs from the JTS expectation in
                // sliver-precision cases (near-degenerate geometry;
                // vertices differ at the precision limit).
                ExpectedFailure::new(
                    "misc/TestOverlay.xml",
                    "http://trac.osgeo.org/geos/ticket/275",
                    0,
                ),
                ExpectedFailure::new(
                    "robust/overlay/TestOverlay-pg-list.xml",
                    "http://postgis.refractions.net/pipermail/postgis-users/2006-March/011316.html",
                    0,
                ),
            ],
            ..Self::default()
        }
    }

    pub fn successes(&self) -> &[TestCase] {
        &self.successes
    }

    pub fn add_failure(&mut self, failure: TestFailure) {
        if self
            .expected_failures
            .iter()
            .any(|expected| expected.matches(&failure.test_case))
        {
            return;
        }
        self.unexpected_failures.push(failure);
    }

    pub fn unexpected_failures(&self) -> &[TestFailure] {
        &self.unexpected_failures
    }

    pub fn expected_failures(&self) -> &[ExpectedFailure] {
        &self.expected_failures
    }

    /// `desc`: when specified runs just the test described by `desc`, otherwise all tests are run
    pub fn matching_desc(mut self, desc: &str) -> Self {
        self.desc_filter = Some(desc.to_string());
        self
    }

    pub fn matching_filename_glob(mut self, filename: &str) -> Self {
        self.filename_filter = Some(filename.to_string());
        self
    }

    pub fn prepare_cases(&mut self) -> Result<()> {
        self.cases = Some(self.parse_cases()?);
        Ok(())
    }

    pub fn run(&mut self) -> Result<()> {
        let cases = if let Some(cases) = self.cases.take() {
            cases
        } else {
            self.parse_cases()?
        };
        self.check_expected_failures(&cases)?;

        debug!("cases.len(): {}", cases.len());

        for test_case in cases {
            match &test_case.operation {
                Operation::Buffer {
                    subject,
                    distance,
                    expected,
                } => {
                    use geo::algorithm::Buffer;
                    let actual = Geometry::from(subject.buffer(*distance));
                    if let Err(error_description) =
                        check_buffer_test_case(&actual, expected, *distance)
                    {
                        debug!(
                            "Buffer failure {:?}. {error_description}",
                            test_case.test_id
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else {
                        self.successes.push(test_case);
                    }
                }
                Operation::Centroid { subject, expected } => {
                    use geo::prelude::Centroid;
                    match (subject.centroid(), expected) {
                        (None, None) => {
                            debug!("Centroid success: None == None");
                            self.successes.push(test_case);
                        }
                        (Some(actual), Some(expected)) if relative_eq!(actual, expected) => {
                            debug!("Centroid success: actual == expected");
                            self.successes.push(test_case);
                        }
                        (actual, expected) => {
                            debug!("Centroid failure: actual != expected");
                            let error_description =
                                format!("expected {expected:?}, actual: {actual:?}");
                            self.add_failure(TestFailure {
                                test_case,
                                error_description,
                            });
                        }
                    }
                }
                Operation::Contains {
                    subject,
                    target,
                    expected,
                } => {
                    let relate_actual = subject.relate(target).is_contains();
                    let direct_actual = subject.contains(target);

                    if relate_actual != *expected {
                        debug!("Contains failure: Relate doesn't match expected");
                        let error_description = format!(
                            "Contains failure: expected {expected:?}, relate: {relate_actual:?}"
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else if relate_actual != direct_actual {
                        debug!(
                            "Contains failure: Relate doesn't match Contains trait implementation"
                        );
                        let error_description = format!(
                            "Contains failure - Relate.is_contains: {expected:?} doesn't match Contains trait: {direct_actual:?}"
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else {
                        debug!("Contains success: actual == expected");
                        self.successes.push(test_case);
                    }
                }
                Operation::Covers {
                    subject,
                    target,
                    expected,
                } => {
                    let relate_actual = subject.relate(target).is_covers();
                    let direct_actual = subject.covers(target);

                    if relate_actual != *expected {
                        debug!("Covers failure: Relate doesn't match expected");
                        let error_description = format!(
                            "Covers failure: expected {expected:?}, relate: {relate_actual:?}"
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else if relate_actual != direct_actual {
                        debug!("Covers failure: Relate doesn't match Covers trait implementation");
                        let error_description = format!(
                            "Covers failure - Relate.is_covers: {expected:?} doesn't match Covers trait: {direct_actual:?}"
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else {
                        debug!("Covers success: actual == expected");
                        self.successes.push(test_case);
                    }
                }
                Operation::EqualsTopo { a, b, expected } => {
                    let im = a.relate(b);
                    let actual = im.is_equal_topo();
                    if actual == *expected {
                        debug!("Passed: EqualsTopo was {actual}");
                        self.successes.push(test_case);
                    } else {
                        debug!("is_equal_topo was {actual}, but expected {expected}");
                        let error_description =
                            format!("is_equal_topo was {actual}, but expected {expected}");
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    }
                }
                Operation::IsValidOp { subject, expected } => {
                    use geo::algorithm::Validation;
                    let actual = subject.is_valid();
                    if actual == *expected {
                        debug!("IsValidOp success: actual == expected");
                        self.successes.push(test_case);
                    } else {
                        debug!("IsValidOp failure: actual != expected");
                        let error_description =
                            format!("expected {expected:?}, actual: {actual:?}",);
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    }
                }
                Operation::Within {
                    subject,
                    target,
                    expected,
                } => {
                    let relate_within_result = subject.relate(target).is_within();
                    let within_trait_result = subject.is_within(target);

                    if relate_within_result != *expected {
                        debug!("Within failure: Relate doesn't match expected");
                        let error_description = format!(
                            "Within failure: expected {expected:?}, relate: {relate_within_result:?}"
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else if relate_within_result != within_trait_result {
                        debug!("Within failure: Relate doesn't match Within trait implementation");
                        let error_description = format!(
                            "Within failure: Relate: {expected:?}, Within trait: {within_trait_result:?}"
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else {
                        debug!("Within success: actual == expected");
                        self.successes.push(test_case);
                    }
                }
                Operation::ConvexHull { subject, expected } => {
                    let actual_polygon = subject.convex_hull();

                    // JTS returns a variety of Geometry types depending on the convex hull
                    // whereas geo *always* returns a polygon.
                    let expected_polygon = match expected {
                        // Collinear
                        Geometry::LineString(line) => Polygon::new(line.clone(), vec![]),
                        // Single point
                        Geometry::Point(p) => Polygon::new(LineString::new(vec![p.0, p.0]), vec![]),
                        // Everything else
                        Geometry::Polygon(p) => p.clone(),
                        _ => {
                            let error_description =
                                format!("unhandled type of result for convex_hull: {expected:?}");
                            self.add_failure(TestFailure {
                                test_case,
                                error_description,
                            });
                            continue;
                        }
                    };
                    assert_eq!(expected.dimensions(), actual_polygon.dimensions());
                    if actual_polygon
                        .is_rotated_eq(&expected_polygon, |c1, c2| relative_eq!(c1, c2))
                    {
                        debug!("ConvexHull success: actual == expected");
                        self.successes.push(test_case);
                    } else {
                        debug!("ConvexHull failure: actual != expected");
                        let error_description =
                            format!("expected {expected_polygon:?}, actual: {actual_polygon:?}");
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    }
                }
                Operation::Intersects {
                    subject,
                    clip,
                    expected,
                } => {
                    let direct_actual = subject.intersects(clip);
                    let relate_actual = subject.relate(clip).is_intersects();
                    let monotone_actual = {
                        let subject_mono = TryInto::<MonotoneChainGeometry<f64>>::try_into(subject);
                        let clip_mono = TryInto::<MonotoneChainGeometry<f64>>::try_into(clip);
                        match (subject_mono, clip_mono) {
                            (Ok(subject), Ok(clip)) => subject.intersects(&clip),
                            _ => direct_actual,
                        }
                    };

                    if monotone_actual != *expected {
                        debug!("Intersects failure: monotone_actual != expected");
                        let error_description =
                            format!("expected {expected:?}, monotone_actual: {monotone_actual:?}",);
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else if direct_actual != *expected {
                        debug!("Intersects failure: direct_actual != expected");
                        let error_description =
                            format!("expected {expected:?}, direct_actual: {direct_actual:?}",);
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else if relate_actual != *expected {
                        debug!("Intersects failure: relate_actual != expected");
                        let error_description =
                            format!("expected {expected:?}, relate_actual: {relate_actual:?}",);
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    } else {
                        debug!("Intersects success: actual == expected");
                        self.successes.push(test_case);
                    }
                }
                Operation::Relate { a, b, expected } => {
                    let actual = a.relate(b);
                    if actual == *expected {
                        debug!("Relate success: actual == expected");
                        self.successes.push(test_case.clone());
                    } else {
                        debug!("Relate failure: actual != expected");
                        let error_description =
                            format!("expected {expected:?}, actual: {actual:?}");
                        self.add_failure(TestFailure {
                            test_case: test_case.clone(),
                            error_description,
                        });
                    }

                    #[allow(clippy::type_complexity)]
                    let op_pairs: Vec<(
                        &str,
                        Box<dyn Fn(&IntersectionMatrix) -> bool>,
                        Box<dyn Fn(&Geometry, &Geometry) -> bool>,
                    )> = vec![
                        (
                            "contains",
                            Box::new(IntersectionMatrix::is_contains),
                            Box::new(|a: &Geometry, b: &Geometry| a.contains(b)),
                        ),
                        (
                            "within",
                            Box::new(IntersectionMatrix::is_within),
                            Box::new(|a: &Geometry, b: &Geometry| a.is_within(b)),
                        ),
                        (
                            "intersects",
                            Box::new(IntersectionMatrix::is_intersects),
                            Box::new(|a: &Geometry, b: &Geometry| a.intersects(b)),
                        ),
                        (
                            "intersects monotone",
                            Box::new(IntersectionMatrix::is_intersects),
                            Box::new(|a: &Geometry, b: &Geometry| {
                                let a_mono = TryInto::<MonotoneChainGeometry<f64>>::try_into(a);
                                let b_mono = TryInto::<MonotoneChainGeometry<f64>>::try_into(b);
                                match (a_mono, b_mono) {
                                    (Ok(a), Ok(b)) => a.intersects(&b),
                                    _ => a.intersects(b),
                                }
                            }),
                        ),
                        (
                            "contains_properly",
                            Box::new(IntersectionMatrix::is_contains_properly),
                            Box::new(|a: &Geometry, b: &Geometry| a.contains_properly(b)),
                        ),
                        (
                            "contains_properly monotone",
                            Box::new(IntersectionMatrix::is_contains_properly),
                            Box::new(|a: &Geometry, b: &Geometry| {
                                let Some(a_mono) =
                                    TryInto::<MonotoneChainGeometry<f64>>::try_into(a).ok()
                                else {
                                    return a.contains_properly(b);
                                };
                                let Some(b_mono) =
                                    TryInto::<MonotoneChainGeometry<f64>>::try_into(b).ok()
                                else {
                                    return a.contains_properly(b);
                                };

                                match (a_mono, b_mono) {
                                    (_, MonotoneChainGeometry::LineString(_)) => {
                                        a.contains_properly(b)
                                    }
                                    (_, MonotoneChainGeometry::MultiLineString(_)) => {
                                        a.contains_properly(b)
                                    }
                                    (MonotoneChainGeometry::LineString(_), _) => {
                                        a.contains_properly(b)
                                    }
                                    (MonotoneChainGeometry::MultiLineString(_), _) => {
                                        a.contains_properly(b)
                                    }
                                    (
                                        MonotoneChainGeometry::Polygon(a),
                                        MonotoneChainGeometry::Polygon(b),
                                    ) => a.contains_properly(&b),
                                    (
                                        MonotoneChainGeometry::Polygon(a),
                                        MonotoneChainGeometry::MultiPolygon(b),
                                    ) => a.contains_properly(&b),
                                    (
                                        MonotoneChainGeometry::MultiPolygon(a),
                                        MonotoneChainGeometry::Polygon(b),
                                    ) => a.contains_properly(&b),
                                    (
                                        MonotoneChainGeometry::MultiPolygon(a),
                                        MonotoneChainGeometry::MultiPolygon(b),
                                    ) => a.contains_properly(&b),
                                }
                            }),
                        ),
                        // add more here as required
                    ];

                    let forward_relate = actual;
                    let backward_relate = b.relate(a);

                    // zip the trait operations together with relate results and geometry arguments
                    let args = once((&forward_relate, a, b, ""))
                        .cycle()
                        .zip(&op_pairs)
                        .chain(
                            once((&backward_relate, b, a, "(reversed)"))
                                .cycle()
                                .zip(&op_pairs),
                        );

                    for ((matrix, first, second, direction), (op_name, relate_fn, trait_fn)) in args
                    {
                        let actual_result = relate_fn(matrix);
                        let trait_result = trait_fn(first, second);

                        if actual_result == trait_result {
                            debug!(
                                "{op_name} {direction} sucess: Relate matches {op_name} trait implementation"
                            );
                            self.successes.push(test_case.clone());
                        } else {
                            debug!("{op_name} {direction} failure: Relate doesn't match {op_name} trait implementation");
                            let error_description = format!(
                            "{op_name} {direction} failure: Relate: {actual_result:?}, {op_name} trait: {trait_result:?}"
                        );
                            self.add_failure(TestFailure {
                                test_case: test_case.clone(),
                                error_description,
                            });
                        }
                    }
                }
                Operation::BooleanOp { a, b, op, expected } => {
                    match expected {
                        Geometry::MultiPolygon(_) | Geometry::Polygon(_) => {}
                        _ => {
                            info!("skipping unsupported Union expectation: {expected:?}");
                            self.unsupported.push(test_case);
                            continue;
                        }
                    };

                    let actual = match (a, b) {
                        (Geometry::Polygon(a), Geometry::Polygon(b)) => a.boolean_op(b, *op),
                        (Geometry::Polygon(a), Geometry::MultiPolygon(b)) => a.boolean_op(b, *op),
                        (Geometry::MultiPolygon(a), Geometry::MultiPolygon(b)) => {
                            a.boolean_op(b, *op)
                        }
                        (Geometry::MultiPolygon(a), Geometry::Polygon(b)) => a.boolean_op(b, *op),
                        _ => {
                            info!("skipping unsupported Union combination: {a:?}, {b:?}");
                            self.unsupported.push(test_case);
                            continue;
                        }
                    };

                    if actual.relate(expected).is_equal_topo() {
                        debug!(
                            "BooleanOp success (topo eq) - expected: {:?}",
                            expected.wkt_string()
                        );
                        self.successes.push(test_case);
                    } else {
                        let error_description = format!(
                            "op: {:?}, expected {:?}, actual: {:?}",
                            op,
                            expected.wkt_string(),
                            actual.wkt_string()
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    }
                }
                Operation::ClipOp {
                    a,
                    b,
                    invert,
                    expected,
                } => {
                    match expected {
                        Geometry::MultiLineString(_) | Geometry::LineString(_) => {}
                        other => {
                            info!("skipping unsupported ClipOp output: {other:?}");
                            self.unsupported.push(test_case);
                            continue;
                        }
                    };

                    let actual = match (a, b) {
                        (Geometry::Polygon(polygon), Geometry::LineString(line_string))
                        | (Geometry::LineString(line_string), Geometry::Polygon(polygon)) => {
                            // REVIEW: add a line_string flavor
                            polygon.clip(&MultiLineString(vec![line_string.clone()]), *invert)
                        }
                        (
                            Geometry::Polygon(polygon),
                            Geometry::MultiLineString(multi_line_string),
                        )
                        | (
                            Geometry::MultiLineString(multi_line_string),
                            Geometry::Polygon(polygon),
                        ) => polygon.clip(multi_line_string, *invert),
                        (
                            Geometry::LineString(line_string),
                            Geometry::MultiPolygon(multi_polygon),
                        )
                        | (
                            Geometry::MultiPolygon(multi_polygon),
                            Geometry::LineString(line_string),
                        ) => {
                            multi_polygon.clip(&MultiLineString(vec![line_string.clone()]), *invert)
                        }
                        (
                            Geometry::MultiLineString(multi_line_string),
                            Geometry::MultiPolygon(multi_polygon),
                        )
                        | (
                            Geometry::MultiPolygon(multi_polygon),
                            Geometry::MultiLineString(multi_line_string),
                        ) => multi_polygon.clip(multi_line_string, *invert),

                        // We should be filtering the input test cases in such a way that we don't get here.
                        _ => todo!("Handle {:?} and {:?}", a, b),
                    };

                    if actual.relate(expected).is_equal_topo() {
                        debug!(
                            "ClipOp success (topo eq) - expected: {:?}",
                            expected.wkt_string()
                        );
                        self.successes.push(test_case);
                    } else {
                        let error_description = format!(
                            "expected {:?}, actual: {:?}",
                            expected.wkt_string(),
                            actual.wkt_string()
                        );
                        self.add_failure(TestFailure {
                            test_case,
                            error_description,
                        });
                    }
                }
                Operation::Unsupported { reason: _ } => self.unsupported.push(test_case),
            }
        }
        debug!("unsupported: {:?}", self.unsupported);
        info!(
            "run summary: successes: {}, unexpected failures: {}, expected_failures: {}, unsupported: {}",
            self.successes.len(),
            self.unexpected_failures.len(),
            self.expected_failures.len(),
            self.unsupported.len(),
        );

        Ok(())
    }

    /// Returns an error if an expected failure identifies no test in a file that was parsed.
    fn check_expected_failures(&self, cases: &[TestCase]) -> Result<()> {
        if self.desc_filter.is_some() {
            return Ok(());
        }
        for expected in &self.expected_failures {
            let file_parsed = cases
                .iter()
                .any(|case| case.test_id.file_name == expected.file_name);
            if file_parsed && !cases.iter().any(|case| expected.matches(case)) {
                return Err(format!("expected failure identifies no test: {expected:?}").into());
            }
        }
        Ok(())
    }

    fn parse_cases(&self) -> Result<Vec<TestCase>> {
        let mut cases = vec![];

        let filename_filter = if let Some(filter) = &self.filename_filter {
            filter.to_string()
        } else {
            "**/*.xml".to_string()
        };

        let corpora: [(&str, &Dir); 4] = [
            ("general", &GENERAL_TEST_XML),
            ("validate", &VALIDATE_TEST_XML),
            ("misc", &MISC_TEST_XML),
            ("robust", &ROBUST_TEST_XML),
        ];
        for (corpus, entry) in corpora
            .iter()
            .map(|(name, dir)| Ok((*name, dir.find(&filename_filter)?)))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flat_map(|(name, entries)| entries.map(move |e| (name, e)))
        {
            let file = match entry {
                DirEntry::Dir(_) => {
                    debug_assert!(false, "unexpectedly found dir.xml");
                    continue;
                }
                DirEntry::File(file) => file,
            };
            debug!("deserializing from {:?}", file.path());
            let file_reader = std::io::BufReader::new(file.contents());
            let run: input::Run = match serde_xml_rs::from_reader(file_reader) {
                Ok(r) => r,
                Err(err) => {
                    debug!(
                        "skipping invalid test input: {:?}. error: {:?}",
                        file.path(),
                        err
                    );
                    continue;
                }
            };

            let mut desc_counts: HashMap<String, usize> = HashMap::new();
            for (case_idx, mut case) in run.cases.into_iter().enumerate() {
                let description = case.desc.split_whitespace().collect::<Vec<_>>().join(" ");
                let desc_count = desc_counts.entry(description.clone()).or_default();
                let desc_index = *desc_count;
                *desc_count += 1;
                if let Some(desc_filter) = &self.desc_filter {
                    if case.desc.as_str().contains(desc_filter) {
                        debug!("filter matched case: {}", case.desc);
                    } else {
                        debug!("filter skipped case: {}", case.desc);
                        continue;
                    }
                } else {
                    debug!("parsing case {}:", case.desc);
                }
                let tests = std::mem::take(&mut case.tests);
                for (test_idx, test) in tests.into_iter().enumerate() {
                    let description = description.clone();

                    // Qualify with the corpus directory: bare file
                    // names are ambiguous (e.g. TestValid.xml exists in
                    // both general/ and misc/).
                    let test_file_name = format!("{}/{}", corpus, file.path().display());

                    let test_id = TestId {
                        file_name: test_file_name.clone(),
                        case_idx,
                        desc_index,
                        test_idx,
                    };
                    match test.operation_input.into_operation(&case) {
                        Ok(operation) => {
                            if matches!(
                                operation,
                                Operation::BooleanOp { .. } | Operation::ClipOp { .. }
                            ) && run.precision_model.is_some()
                                && &run.precision_model.as_ref().unwrap().ty != "FLOATING"
                            {
                                cases.push(TestCase {
                                    description,
                                    test_id,
                                    operation: Operation::Unsupported {
                                        reason: "unsupported BooleanOp precision model".to_string(),
                                    },
                                });
                            } else {
                                cases.push(TestCase {
                                    description,
                                    test_id,
                                    operation,
                                });
                            }
                        }
                        Err(e) => {
                            cases.push(TestCase {
                                description,
                                test_id,
                                operation: Operation::Unsupported {
                                    reason: e.to_string(),
                                },
                            });
                        }
                    }
                }
            }
        }
        Ok(cases)
    }
}

trait RotatedEq<T: GeoNum> {
    fn is_rotated_eq<F>(&self, other: &Self, coord_matcher: F) -> bool
    where
        F: Fn(&Coord<T>, &Coord<T>) -> bool;
}

impl<T: GeoNum> RotatedEq<T> for MultiPolygon<T> {
    fn is_rotated_eq<F>(&self, other: &Self, coord_matcher: F) -> bool
    where
        F: Fn(&Coord<T>, &Coord<T>) -> bool,
    {
        if self.0.len() != other.0.len() {
            // We have some discrepancies about having a multipolygon with nothing in it vs a multipolygon with an empty polygon.
            return self.is_empty() && other.is_empty();
        }
        let mut matched_in_other: BTreeSet<usize> = BTreeSet::new();

        for self_poly in self {
            let did_match = other.iter().enumerate().find(|(j, other_poly)| {
                !matched_in_other.contains(j) && self_poly.is_rotated_eq(other_poly, &coord_matcher)
            });
            if let Some((j, _)) = did_match {
                matched_in_other.insert(j);
            } else {
                return false;
            }
        }
        true
    }
}

/// Test if two polygons are equal upto rotation, and
/// permutation of interiors.
impl<T: GeoNum> RotatedEq<T> for Polygon<T> {
    fn is_rotated_eq<F>(&self, other: &Self, coord_matcher: F) -> bool
    where
        F: Fn(&Coord<T>, &Coord<T>) -> bool,
    {
        if self.interiors().len() != other.interiors().len() {
            return false;
        }
        if !self
            .exterior()
            .is_rotated_eq(other.exterior(), &coord_matcher)
        {
            return false;
        }

        let mut matched_in_other: BTreeSet<usize> = BTreeSet::new();
        for r1 in self.interiors().iter() {
            let did_match = other.interiors().iter().enumerate().find(|(j, other)| {
                !matched_in_other.contains(j) && r1.is_rotated_eq(other, &coord_matcher)
            });
            if let Some((j, _)) = did_match {
                matched_in_other.insert(j);
            } else {
                return false;
            }
        }
        true
    }
}

/// Test if two rings are equal upto rotation / reversal
impl<T: GeoNum> RotatedEq<T> for LineString<T> {
    fn is_rotated_eq<F>(&self, other: &Self, coord_matcher: F) -> bool
    where
        F: Fn(&Coord<T>, &Coord<T>) -> bool,
    {
        assert!(self.is_closed(), "self is not closed");
        assert!(other.is_closed(), "other is not closed");
        if self.0.len() != other.0.len() {
            return false;
        }
        let len = self.0.len() - 1;
        (0..len).any(|shift| {
            (0..len).all(|i| coord_matcher(&self.0[i], &other.0[(i + shift) % len]))
                || (0..len).all(|i| coord_matcher(&self.0[len - i], &other.0[(i + shift) % len]))
        })
    }
}
