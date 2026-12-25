//! The raster layers cut by a mask of data (another raster layer's tiles, or pages a host draws: a vector layer's
//! polygons): which they are, the tiles their mask's layer loads for them, the mask's pages given to them when they
//! change.

use super::layer::Layer;
use super::layers::Layers;
use crate::camera::tiles::TileId;
use crate::ground::Raster;
use isard_graphic_engine::renderer::draping::MaskPages;
use std::collections::HashMap;

/// The raster layer of this id
#[must_use]
pub fn raster<L: Layer + ?Sized>(layers: &Layers<Box<L>>, id: u32) -> Option<&dyn Raster> {
    let (_, layer) = layers.iter().find(|(i, _)| *i == id)?;

    layer.ground_source()
}

/// The raster layer of this id, to change
pub fn raster_mut<L: Layer + ?Sized>(layers: &mut Layers<Box<L>>, id: u32) -> Option<&mut dyn Raster> {
    let (_, layer) = layers.iter_mut().find(|(i, _)| *i == id)?;

    layer.ground_source_mut()
}

/// Whether a 3D layer of `layers` has raster layer `raster` draped on it
#[must_use]
pub fn is_draped<L: Layer + ?Sized>(layers: &Layers<Box<L>>, raster: u32) -> bool {
    layers.iter().any(|(_, layer)| layer.drape() == Some(raster))
}

/// The raster layers cut by a mask of data, each with its mask's layer
#[must_use]
pub fn data_masked<L: Layer + ?Sized>(layers: &Layers<Box<L>>) -> Vec<(u32, u32)> {
    layers
        .iter()
        .filter_map(|(id, layer)| Some((*id, layer.ground_source()?.data_mask()?.0)))
        .collect()
}

/// Has the layer of each mask of data load the tiles the raster layer it cuts is drawn over, besides its own view's
/// (another tile size: other levels). A layer that cuts none keeps none
pub(super) fn load_data_masks<L: Layer + ?Sized>(layers: &mut Layers<Box<L>>) {
    let mut wanted: HashMap<u32, Vec<TileId>> = HashMap::new();

    for (id, by) in data_masked(layers) {
        let drawn = raster(layers, id).map(|source| source.tiles().to_vec());
        let tiles = drawn
            .unwrap_or_default()
            .into_iter()
            .map(|(z, x, y)| TileId::new(z, x, y));

        wanted.entry(by).or_default().extend(tiles);
    }
    for (id, layer) in layers.iter_mut() {
        if let Some(source) = layer.ground_source_mut() {
            source.set_around(wanted.remove(&id).unwrap_or_default());
        }
    }
}

/// Gives each raster layer cut by a mask of data the tiles its mask's layer holds, copied again only when they changed
/// (`Raster::set_mask_pages`). `drawn_by_host`: whether the mask of this id is pages the host draws (a vector layer's
/// polygons, `FrameHooks::draw_masks`), given once they are drawn
pub(super) fn read_data_masks<L: Layer + ?Sized>(
    layers: &mut Layers<Box<L>>,
    drawn_by_host: impl Fn(&Layers<Box<L>>, u32) -> bool,
) {
    for (id, by) in data_masked(layers) {
        if drawn_by_host(layers, by) {
            continue;
        }

        let (Some(source), by) = (raster(layers, id), raster(layers, by)) else {
            continue;
        };

        if by.is_some_and(|by| !source.mask_changed(by.pool())) {
            continue;
        }

        let cut = source.data_mask().map(|(_, cut)| cut);
        let pages = by.zip(cut).map(|(by, cut)| MaskPages::of(by.pool(), cut));

        if let Some(source) = raster_mut(layers, id) {
            source.set_mask_pages(pages);
        }
    }
}

/// Whether the tiles of a mask's layer changed since the layer it cuts read them (`read_data_masks`)
pub(super) fn data_masks_changed<L: Layer + ?Sized>(layers: &Layers<Box<L>>) -> bool {
    data_masked(layers).into_iter().any(|(id, by)| {
        let (Some(source), Some(by)) = (raster(layers, id), raster(layers, by)) else {
            return false;
        };

        source.mask_changed(by.pool())
    })
}
