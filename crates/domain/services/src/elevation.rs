//! Elevation: the ground's altitude at points, asked of a service, without loading any tile (a profile along a line, a
//! building's foot). What the map's relief tiles give where they are loaded is `map.elevationAt`, not this. The
//! Géoplateforme's is the default (`geoplateforme::Geoplateforme`).

use crate::ServiceError;

/// The ground's altitude at points
pub trait Elevation {
    /// The altitudes (metres) at `lon_lat`, longitudes and latitudes interleaved (degrees), one per point, in order;
    /// NaN where the service has none (the sea, outside its coverage)
    ///
    /// # Errors
    ///
    /// The service failed or its answer is unreadable
    fn elevations(&self, lon_lat: &[f64]) -> impl Future<Output = Result<Vec<f64>, ServiceError>>;
}
