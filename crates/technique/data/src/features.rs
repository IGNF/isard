//! The features the engine draws: what a feature's attributes hold, whatever format they were read from (a vector
//! tile's properties, a 3D tile's batch or property table, an IFC element's property sets).

/// The value of a feature's property
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    /// No value: not given, its no-data value, or a type kept out (a vector, a matrix, a list, a table)
    Null,
    /// A boolean
    Bool(bool),
    /// A number (integers widened to f64)
    Number(f64),
    /// A text: a string, an identifier, an enumeration's name
    Text(String),
}

pub mod attributes;
pub mod formats;
pub mod gather;
pub mod geometry;
pub mod mixed_geometries;
pub mod writer;

pub use attributes::{Attributes, Column};
pub use geometry::{Geometry, GeometryWriter, Kind, Position};
pub use writer::FeaturesWriter;

/// A layer's features in columns: its geometry, its attributes, and each one's id when the data gives one. A feature
/// is its index in the data's order: what picking returns, what a layer's values and filter are given by
#[derive(Clone, Debug, PartialEq)]
pub struct Features {
    /// Their geometry, its positions in `crs`
    pub geometry: Geometry,
    /// Their properties, a column each
    pub attributes: Attributes,
    /// Each one's id (GeoJSON's `id`), Null where one has none; None when none has one. What tells two copies of a
    /// feature apart when it comes again (a WFS read by tiles), never its index
    pub ids: Option<Vec<PropertyValue>>,
    /// The name of the CRS their positions are in (`EPSG:2154`, a URN); None for longitudes and latitudes
    pub crs: Option<String>,
}
