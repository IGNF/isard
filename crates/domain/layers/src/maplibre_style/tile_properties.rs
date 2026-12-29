//! The properties of a vector tile's feature as a style's expressions read them.

use super::expression::{Name, Properties};
use super::value::Value;
use crate::mvt::TileLayer;

/// A feature's properties as its layer holds them, found by the numbers of the style's names
pub(crate) struct TileProperties<'a> {
    pub layer: &'a TileLayer,
    /// The feature's keys and values, by their indices in the layer
    pub tags: &'a [[u32; 2]],
    /// Per name of the style, its key's index in the layer (`key_indices`)
    pub keys: &'a [Option<u32>],
}

/// Per name of a style, its key's index in a tile's layer: the features' properties found without comparing texts
pub(crate) fn key_indices(layer: &TileLayer, names: &[String]) -> Vec<Option<u32>> {
    let mut index: Vec<(&str, u32)> = layer.keys().enumerate().map(|(i, key)| (key, i as u32)).collect();

    index.sort_unstable();
    names
        .iter()
        .map(|name| {
            let at = index.binary_search_by(|(key, _)| (*key).cmp(name)).ok()?;

            Some(index[at].1)
        })
        .collect()
}

/// A key given twice has its last value, as in the object `MapLibre` makes of the properties
impl Properties for TileProperties<'_> {
    fn get(&self, name: &Name) -> Option<Value<'_>> {
        let key = (*self.keys.get(name.id as usize)?)?;
        let &[_, value] = self.tags.iter().rfind(|[k, _]| *k == key)?;

        self.layer.value(value as usize).map(Value::from)
    }

    fn get_text(&self, name: &str) -> Option<Value<'_>> {
        let &[_, value] = self
            .tags
            .iter()
            .rfind(|&&[k, _]| self.layer.key(k as usize) == Some(name))?;

        self.layer.value(value as usize).map(Value::from)
    }
}
