//! The feature tables of a map's layer, whatever its kind: what the application's styles and values are written into
//! (`setFeatureStyle`, `setFeatureValues`, a vector tile's styles).

use crate::city::extrusion::ExtrusionLayer;
use crate::city::volumes::VolumeLayer;
use crate::feature_layers::{circles::CircleLayer, fills::FillLayer, lines::LineLayer};
use crate::vector_tiles::drawn::VectorLayer;
use isard_graphic_engine::renderer::feature_tables::FeatureTables;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Layers;

/// Runs `f` on the features of layer `id` among `layers` (lines, circles, fills, volumes: theirs; extrusions and vector
/// tiles: those of batch or tile `key`, every one's without); nothing for a layer without features
pub fn with_features<T: Layer>(
    layers: &mut Layers<T>,
    id: u32,
    key: Option<u32>,
    mut f: impl FnMut(&mut FeatureTables),
) {
    let Some((_, layer)) = layers.iter_mut().find(|(i, _)| *i == id) else {
        return;
    };
    let Some(scene) = layer.as_any_mut() else {
        return;
    };

    if let Some(layer) = scene.downcast_mut::<LineLayer>() {
        f(&mut layer.features);
    } else if let Some(layer) = scene.downcast_mut::<CircleLayer>() {
        f(&mut layer.features);
    } else if let Some(layer) = scene.downcast_mut::<FillLayer>() {
        f(&mut layer.features);
    } else if let Some(layer) = scene.downcast_mut::<VolumeLayer>() {
        f(&mut layer.features);
    } else if let Some(layer) = scene.downcast_mut::<ExtrusionLayer>() {
        layer.features(key).into_iter().for_each(&mut f);
    } else if let Some(layer) = scene.downcast_mut::<VectorLayer>() {
        layer.features(key).into_iter().for_each(&mut f);
    }
}
