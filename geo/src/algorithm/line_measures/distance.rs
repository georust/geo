/// Calculate the minimum distance between two geometries.
///
/// # Performance Note
///
/// For Euclidean distances from many points to the same `LineString`, store its segments in an [`RTree`] and measure the
/// distance to the nearest one. See [`ClosestPoint`] for an example.
///
/// To find the nearest of many geometries to a point, store them in an [`RTree`], or a [`BallTree`] if they are all points.
/// `Polygon` and `MultiPolygon` do not support nearest-neighbour queries.
///
/// [`RTree`]: rstar::RTree
/// [`ClosestPoint`]: crate::ClosestPoint
/// [`BallTree`]: crate::BallTree
pub trait Distance<F, Origin, Destination> {
    /// Note that not all implementations support all geometry combinations, but at least `Point` to `Point`
    /// is supported.
    /// See [specific implementations](#implementors) for details.
    ///
    /// # Units
    ///
    /// - `origin`, `destination`: geometry where the units of x/y depend on the trait implementation.
    /// - returns: depends on the trait implementation.
    ///
    /// # Examples
    ///
    /// ```
    /// use geo::{Haversine, Euclidean, Distance, Point};
    /// let p1: Point = Point::new(0.0, 0.0);
    /// let p2: Point = Point::new(0.0, 2.0);
    ///
    /// assert_eq!(Euclidean.distance(p1, p2), 2.0);
    ///
    /// // The units of the output depend on the metric space.
    /// // In the case of [`Haversine`], it's meters.
    /// // See the documentation for each metric space for details.
    /// assert_eq!(Haversine.distance(p1, p2).round(), 222_390.0);
    /// ```
    fn distance(&self, origin: Origin, destination: Destination) -> F;

    /// Returns `true` if the minimum distance between `origin` and `destination` is less than
    /// or equal to `distance`
    ///
    /// # Notes
    /// When the calculated distance is 0 (intersecting / touching / overlapping geometries), _any_ positive `distance` value will return `True`
    ///
    /// # Performance Note
    ///
    /// To find which of many geometries are within a Euclidean distance of a point, store them in an [`RTree`] and use
    /// [`locate_within_distance`], which takes the **squared** distance. `Polygon` and `MultiPolygon` do not support this query.
    /// If they are all points, [`BallTree::within_radius`] takes the distance itself.
    ///
    /// [`RTree`]: rstar::RTree
    /// [`locate_within_distance`]: rstar::RTree::locate_within_distance
    /// [`BallTree::within_radius`]: crate::BallTree::within_radius
    fn distance_within(&self, origin: Origin, destination: Destination, distance: F) -> bool
    where
        F: PartialOrd,
    {
        self.distance(origin, destination) <= distance
    }
}
