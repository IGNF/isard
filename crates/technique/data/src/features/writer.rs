//! Features written one after the other by a format's reader: each feature's geometry into a `GeometryWriter`, its
//! properties by name and its id, then the columns (`Features`) once all are read. What every format writes, whatever
//! it reads.

use super::attributes::{Attributes, Column};
use super::geometry::{GeometryWriter, Kind};
use super::{Features, PropertyValue};
use std::collections::HashMap;

/// The columns being written, feature after feature (`feature`, then its geometry, `set` and `set_id`), closed by
/// `finish`
#[derive(Debug)]
pub struct FeaturesWriter {
    /// The geometry of the features so far
    pub geometry: GeometryWriter,
    /// The name of the CRS the positions are in, when the data names one
    pub crs: Option<String>,
    /// Each property's values so far, by the order its name was first met
    names: Vec<String>,
    values: Vec<Vec<PropertyValue>>,
    column_of: HashMap<String, usize>,
    /// Each feature's id so far, Null where it has none
    ids: Vec<PropertyValue>,
    features: usize,
}

impl FeaturesWriter {
    /// No feature yet, their geometry to be written in `kind`
    #[must_use]
    pub fn new(kind: Kind) -> Self {
        Self {
            geometry: GeometryWriter::new(kind),
            crs: None,
            names: Vec::new(),
            values: Vec::new(),
            column_of: HashMap::new(),
            ids: Vec::new(),
            features: 0,
        }
    }

    /// The next feature starts: its geometry and properties are those written until the next
    pub fn feature(&mut self) {
        self.geometry.feature();
        self.features += 1;
    }

    /// A value of the current feature: its column made when its name is first met, the features before without it.
    /// Called before the first feature, it does nothing
    pub fn set(&mut self, name: String, value: PropertyValue) {
        let Some(feature) = self.features.checked_sub(1) else {
            return;
        };
        let column = if let Some(&column) = self.column_of.get(&name) {
            column
        } else {
            self.column_of.insert(name.clone(), self.names.len());
            self.names.push(name);
            self.values.push(Vec::new());
            self.values.len() - 1
        };
        let values = &mut self.values[column];

        values.resize(feature, PropertyValue::Null);
        // The same name twice in a feature: the last value stands
        values.truncate(feature);
        values.push(value);
    }

    /// The id of the current feature
    pub fn set_id(&mut self, id: PropertyValue) {
        let Some(feature) = self.features.checked_sub(1) else {
            return;
        };

        self.ids.resize(feature, PropertyValue::Null);
        self.ids.push(id);
    }

    /// The features in columns
    #[must_use]
    pub fn finish(mut self) -> Features {
        let n = self.features;

        for values in &mut self.values {
            values.resize(n, PropertyValue::Null);
        }
        let ids = (!self.ids.is_empty()).then(|| {
            self.ids.resize(n, PropertyValue::Null);
            self.ids
        });

        Features {
            geometry: self.geometry.finish(),
            attributes: Attributes {
                names: self.names,
                columns: self.values.into_iter().map(Column::from_values).collect(),
            },
            ids,
            crs: self.crs,
        }
    }
}
