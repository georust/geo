# RelateNG follow-ups

Work identified while simplifying the RelateNG stack (#1627: #1587 – #1591,
#1599) that does not belong in that stack. Findings that were measured and
rejected are listed so that they are not repeated.

## Open

### Ignore the sign of zero in `winding_order`

`winding_order` returns `None` for some valid rings that contain both `0.0` and
`-0.0`, on `main` and on #1627. `relate` then gives a wrong matrix. These two
polygons are equal, but the result is not `2FFF1FFF2`:

    POLYGON((0 0,4 0,0 4,-0.0 2,0 0)) relate POLYGON((0 0,4 0,0 4,0 0))

`least_index` in `geo/src/utils.rs` finds the lowest vertex with `total_cmp`, which
orders `-0.0` before `0.0`. The vertex can then be in the middle of a straight
edge, where the orientation test is collinear. The change affects every caller of
`winding_order`, so it needs its own PR against `main`.

### Check the point-on-segment bounding box first

`Intersects<Coord> for Line` in `geo/src/algorithm/intersects/line.rs` runs
`orient2d` before `point_in_rect`. RelateNG reaches it per segment through
`RelatePointLocator::locate_on_line` and `AdjacentEdgeLocator`.

Swap the operands, so that most segments are rejected without the orientation
test. The `&&` operands have no side effects, so the answer does not change. The
change affects every caller, so measure it on the `geo-benches` suite. Not
measured yet.

### Use the short-circuiting macro for `MultiPolygon` containment

`geo/src/algorithm/contains/polygon.rs` has eight hand-written
`rhs.relate(self).is_within()` impls for `MultiPolygon`. They compute the full
matrix. `impl_contains_from_relate!`, already used for `Polygon` in the same
file, short-circuits, and would remove about 60 lines.

This needs #1627, which provides the short-circuiting predicates. The change is
#1681.

### Reduce the `winding_order` cost of ring extraction

`RelateGeometry::extract_segment_strings` takes 57% of `poly_poly_matrix`, a
20,000-vertex polygon against a 2,000-vertex polygon, where the boundaries do not
interact. The cost is in orientation, not in copying:

| Operation on a 20,000-vertex ring | Time (µs) |
|---|---|
| `clone` | 6.3 |
| `winding_order` | 58.7 |
| `clone_to_winding_order`, already oriented | 63.7 |
| `clone_to_winding_order`, reversed | 68.9 |

Extraction takes under 4% of every other case measured, so first confirm that
inputs of this shape matter.

### Route the remaining named predicates through public traits

`disjoint`, `within`, `covered_by`, `crosses`, `equals_topo`, `overlaps` and
`touches` in `relateng/relate_predicate.rs` have no non-test caller. They are
`#[cfg(test)]`, and `PredicateKind` carries `#[cfg_attr(not(test),
expect(dead_code))]` because the tests alone construct six of its variants.

Routing them through public traits is an API decision. A blanket impl over
`Contains` already prevents a `Within` impl for `PreparedGeometry`. When a
predicate is routed, remove its `#[cfg(test)]`. The `expect` then reports itself
when the last variant is in use.

### Decide how `relate` handles NaN

`relate` returns a matrix for NaN inputs on #1627, but no document defines what
the matrix means. On `main` it panics in debug builds on some of them, because
`NodeKey` debug-asserts against NaN.

Choose one of these, and record the choice in the known-defects list in
`CLAUDE.md`:

- Accept NaN and return a defined result.
- Reject NaN at the `relate` entry point.

Results on `main` and #1627 for NaN inputs:

| Input | `main`, debug | `main`, release | #1627, debug | #1627, release |
|---|---|---|---|---|
| One-coordinate NaN line, relate point | Panic | `FF0FFF0F2` | `FF1FFF0F2` | `FF1FFF0F2` |
| One-coordinate NaN line, relate line | Panic | `FF0FFF102` | `FF1FFF102` | `FF1FFF102` |
| Ring with a NaN first vertex, relate line | Panic | `102FF1102` | `FF2FF1102` | `FF2FF1102` |
| Ring with a NaN interior vertex, relate line | `1F2001102` | `1F2001102` | `1F2001102` | `1F2001102` |

`NodeSection` keeps `Option` vertices for this reason. A NaN ring fails
`is_closed`, so its vertices can be absent. Required vertices would add a panic.

### Locate crossings near an axis against overlapping polygons

`error_bounds` in `relateng/node_sections.rs` scales with the rounded crossing, so
it can miss the exact crossing where one coordinate is many orders of magnitude
smaller than the ends of the edges. `relate` can then put the crossing on the
wrong side of another polygon of the same collection. This collection covers the
line, but `is_covers` returns `false`:

    A: GEOMETRYCOLLECTION(
         POLYGON((-0.4654741698486584 -1.6339595660533197,
                  0.6039081650884625 4.076192621593412,-20 0.7,
                  -0.4654741698486584 -1.6339595660533197)),
         POLYGON((-5.2131098781885766e-18 -20,20 -20,20 20,
                  -5.2131098781885766e-18 20,-5.2131098781885766e-18 -20)))
    B: LINESTRING(-0.7071569996503871 0.6553248219802463,
                  0.7416653853402886 1.057290040357007)

The result is right if the edge at `x = -5.2e-18` moves by 1e-25 either way. An
absolute term in `error_bounds`, from the coordinates of the edges, does not
correct the result. `main` does not support overlapping polygons in a collection.

### Port `is_interior_segment` with the coverage validator

`PolygonNodeTopology::is_interior_segment` is not in #1627, because nothing there
calls it. `COVERAGE_PLAN.md` names it, so port it with `InvalidSegmentDetector`,
together with its helper `is_between` and the JTS tests `testInteriorSegment` and
`testExteriorSegment`.

## Measured and rejected

Timed against the tip of #1627 with seven interleaved rounds, on an idle machine,
taking the minimum per case. Spread across rounds was at most 1.08x.

| Change | Best result | Reason |
|---|---|---|
| Skip `is_crossing` once the interiors are known to cross | 2.5% faster, on a star polygon built to favour it | No gain on the other 14 cases |
| `node_map` as a sorted `Vec` | 3% faster on `poly_self_matrix_shared_edges` | Too small; unchanged on most cases |
| `Cow` coordinates in `RelateSegmentString` | At most 6.3 of 63.7 µs per ring | `winding_order` dominates; lines take 0.1% in extraction |

## Not pursued

These have no measurement, because the reason does not depend on one.

- **Prepared envelope method on `Relate`:** it adds to a public trait for a small
  saving.
- **Removing the A-first swap in `EdgeSegmentIntersector`:** it diverges from JTS.
- **`intersect_all` self-join through
  `intersection_candidates_with_other_tree`:** it changes the traversal order for
  little gain.
- **`IMPatternMatcher::value_im` through `matches`:** it needs the pattern string,
  which was removed.
- **`add_line_segment` taking a `Line`, and the nested loops in
  `jts-test-runner/src/runner.rs`:** these are minor.
