# Changes

## UNRELEASED

- FIX: &geo_types::Triangle returned the incorrect vertices for TriangleTrait
  - <https://github.com/georust/geo/pull/1509>
- Add `std` as a default feature, allowing `no_std` usage when disabled
- FIX: Raise the declared `rust-version` (MSRV) from 1.65 to 1.75, the actual minimum.
  `LineStringTrait::coords()` and similar methods return `impl Trait` from a trait method,
  which requires Rust 1.75.
- Add free-function converters to `to_geo` (e.g. `to_geo::try_to_geometry(&geom)`), one for each
  method on the `ToGeo*` traits. The trait methods now forward to these functions. This fixes an
  `E0275` "overflow evaluating the requirement" error in release builds when converting
  geometries known only through generic bounds, seen with rustc older than 1.94.
  - <https://github.com/georust/geo/issues/1385>

## 0.3.0 - 2025-05-08

- BREAKING: All traits now extend `GeometryTrait`.
  - <https://github.com/georust/geo/pull/1346>
- BREAKING: Return owned coords for PointTrait and LineStringTrait `geo-types` impls
  - <https://github.com/georust/geo/pull/1351>

## 0.2.0 - 2024-11-06

- BREAKING: Mark `CoordTrait::nth_unchecked` as `unsafe` and add `CoordTrait::nth_or_panic`.
  - <https://github.com/georust/geo/pull/1242>
- Make `geo-types` dependency optional for `geo-traits`.
  - <https://github.com/georust/geo/pull/1241>
- Add converter functions for `geo-traits` to `geo-types`.
  - <https://github.com/georust/geo/pull/1255>

## 0.1.1

- Fix `TriangleTrait::second` and `TriangleTrait::third` to return the second and third coordinates instead of the first.
  - <https://github.com/georust/geo/pull/1236>

## 0.1.0

- Initial release
