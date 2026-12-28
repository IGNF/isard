//! What a style's expressions read of a layer's features beside their properties: their geometry's type
//! (`["geometry-type"]`, a filter's `$type`) and their id (`["id"]`). The page gives them only for a style that reads
//! them.

use crate::mvt::GeometryType;

/// The geometry type and the id of each feature of a list, in its order; of none until given
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identities {
    types: Vec<GeometryType>,
    ids: Vec<f64>,
}

impl Identities {
    /// `types`: per feature, its geometry's type as `GeometryType` numbers it, a multi geometry's as its parts'; 0 for
    /// a collection or no geometry. `ids`: per feature, its id, not a number for one without
    #[must_use]
    pub fn new(types: &[u8], ids: Vec<f64>) -> Self {
        let types = types
            .iter()
            .map(|number| match number {
                1 => GeometryType::Point,
                2 => GeometryType::Line,
                3 => GeometryType::Polygon,
                _ => GeometryType::Unknown,
            })
            .collect();

        Self { types, ids }
    }

    /// The geometry type of a feature, unknown when not given
    #[must_use]
    pub fn geometry_type(&self, index: usize) -> GeometryType {
        self.types.get(index).copied().unwrap_or(GeometryType::Unknown)
    }

    /// The id of a feature, if it has one
    #[must_use]
    pub fn id(&self, index: usize) -> Option<f64> {
        self.ids.get(index).copied().filter(|id| !id.is_nan())
    }
}
