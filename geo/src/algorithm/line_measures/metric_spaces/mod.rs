mod euclidean;
pub use euclidean::Euclidean;
#[cfg(feature = "simd")]
pub(crate) use euclidean::min_segment_distance_f64;

mod geodesic;
pub use geodesic::{Geodesic, GeodesicMeasure};

mod haversine;
pub use haversine::{Haversine, HaversineMeasure};

mod rhumb;
pub use rhumb::Rhumb;
