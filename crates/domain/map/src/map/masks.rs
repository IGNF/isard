//! The raster layers cut by a mask of data (another raster layer's tiles, or a vector tile layer's polygons): which
//! they are, the tiles their mask's layer loads for them, the mask's pages given to them when they change.
//!
//! A mask of polygons is drawn into pages of its own, one for each page of the ground a raster layer it cuts is drawn
//! into, and the raster layer is cut by these pages' alpha as by another raster layer's tiles
//! (`isard_graphic_engine::renderer::ground_pages::MaskPages`). Such a vector layer shows nothing itself: it is at the
//! bottom of the stack, its pages drawn before everything else in the frame. The pages wanted are those of the tiles
//! the raster layer is drawn over in this frame, on the ground (`Map::tiles_under`) and on the 3D layers it is draped
//! on.

use super::Map;
use super::layer::Layer;
use super::layers::Layers;
use super::update::{FrameHooks, FrameInputs, PagesAt, Step};
use crate::camera::tiles::TileId;
use crate::ground::{Raster, Relief};
use glam::DVec2;
use isard_graphic_engine::renderer::ground::VECTOR_PAGE_SIDE;
use isard_graphic_engine::renderer::ground_pages::MaskPages;
use isard_graphic_engine::renderer::pages::{Tile, bounds};
use std::collections::HashMap;

/// The raster layer of this id, shown or hidden
#[must_use]
pub fn raster<L: Layer + ?Sized>(layers: &Layers<Box<L>>, id: u32) -> Option<&dyn Raster> {
    let (_, layer) = layers.all().find(|(i, _)| *i == id)?;

    layer.ground_source()
}

/// The raster layer of this id, shown or hidden, to change
pub fn raster_mut<L: Layer + ?Sized>(layers: &mut Layers<Box<L>>, id: u32) -> Option<&mut dyn Raster> {
    layers.by_id_mut(id)?.ground_source_mut()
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

/// Whether layer `id`, hidden or not, masks a shown raster layer: its tiles are needed then
#[must_use]
pub fn masks_a_shown_layer<T: Layer>(layers: &Layers<T>, id: u32) -> bool {
    layers.iter().any(|(_, layer)| {
        layer
            .ground_source()
            .and_then(Raster::data_mask)
            .is_some_and(|(by, _)| by == id)
    })
}

/// The hidden raster layers a shown one is cut by: a mask is not a display, so they load their tiles as if shown
pub(super) fn hidden_masks<L: Layer + ?Sized>(layers: &Layers<Box<L>>) -> Vec<u32> {
    let mut ids: Vec<u32> = data_masked(layers)
        .into_iter()
        .map(|(_, by)| by)
        .filter(|&by| layers.index_of(by).is_none() && raster(layers, by).is_some())
        .collect();

    ids.sort_unstable();
    ids.dedup();

    ids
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
    // Those left are of the masks hidden, or of a layer that is no raster
    for (id, tiles) in wanted {
        if let Some(source) = raster_mut(layers, id) {
            source.set_around(tiles);
        }
    }
}

/// Gives each raster layer cut by a mask of data the tiles its mask's layer holds, copied again only when they changed
/// (`Raster::set_mask_pages`). A mask of polygons gives its pages once they are drawn (`draw_polygon_masks`)
pub(super) fn read_data_masks<L: Layer + ?Sized>(layers: &mut Layers<Box<L>>) {
    for (id, by) in data_masked(layers) {
        if cuts_with_polygons(layers, by) {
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

/// The layers that cut a raster layer with their polygons in a frame
#[derive(Clone, Copy, Default)]
pub(super) struct PolygonMasks {
    /// How many: the first of the stack (the frame's loop starts after them)
    pub count: usize,
    /// One of them still loads
    pub loading: bool,
}

/// Whether layer `id` cuts with its polygons when a raster layer names it as its mask of data
fn cuts_with_polygons<L: Layer + ?Sized>(layers: &Layers<Box<L>>, id: u32) -> bool {
    layers.iter().any(|(i, layer)| *i == id && layer.cuts_with_polygons())
}

/// Draws the polygons of each vector layer that cuts a raster layer into their pages, their steps the first of the
/// frame, and gives the pages to the raster layers they cut. These vector layers are moved to the bottom of
/// `layers`. No page is drawn where a vector tile is still to come: the raster layer waits there, rather than show
/// whole outside a mask not known yet
pub(super) fn draw_polygon_masks<L: Layer + ?Sized, R: Relief + 'static>(
    map: &mut Map<L, R>,
    layers: &mut Layers<Box<L>>,
    inputs: &FrameInputs<'_>,
    at: PagesAt,
    hooks: &mut impl FrameHooks<L, R>,
    steps: &mut Vec<Step>,
) -> PolygonMasks {
    let mut ids: Vec<u32> = data_masked(layers)
        .into_iter()
        .map(|(_, by)| by)
        .filter(|&by| cuts_with_polygons(layers, by))
        .collect();

    ids.sort_unstable();
    ids.dedup();
    if !ids.iter().eq(layers.iter().take(ids.len()).map(|(id, _)| id)) {
        for &id in ids.iter().rev() {
            layers.move_to_bottom(id);
        }
    }

    let mut masks = PolygonMasks::default();

    for (i, id) in ids.into_iter().enumerate() {
        let asked = tiles_cut_by(map, layers, id, inputs, at, hooks);
        let Some((_, vector)) = layers.iter().find(|(layer, _)| *layer == id) else {
            continue;
        };
        // Its style or its source not known yet: nothing drawn, no page
        let to_come = vector.polygons_to_come();
        let tiles: Vec<Tile> = asked
            .iter()
            .copied()
            .filter(|&tile| {
                to_come
                    .as_ref()
                    .is_some_and(|to_come| !to_come.iter().any(|&area| meet(area, bounds(tile))))
            })
            .collect();
        let page_content = vector
            .page_content(at.zoom, at.bearing, at.over_relief)
            .unwrap_or_default();
        let draw = map
            .ground
            .draw_mask(inputs.frame.gpu, VECTOR_PAGE_SIDE, &tiles, &page_content, map.frame);
        let pages = draw.and_then(|draw| map.ground.pages(draw));

        if let Some(layer) = layers.get_mut(i) {
            layer.take_pages(pages);
            masks.loading |= hooks.prepare_layer(map, layer, None);
        }
        steps.extend(draw.map(Step::Rasters));
        steps.push(Step::Layer(i));

        for (raster, _) in data_masked(layers).into_iter().filter(|&(_, by)| by == id) {
            let Some(source) = raster_mut(layers, raster) else {
                continue;
            };
            let changed = pages.is_none_or(|pages| source.mask_changed(pages.pool()));

            if changed && let Some((_, cut)) = source.data_mask() {
                source.set_mask_pages(pages.map(|pages| MaskPages::of(pages.pool(), cut)));
            }
        }
        masks.count += 1;
    }

    masks
}

/// The tiles the raster layers cut by layer `mask` are drawn over in this frame, in order, each once
fn tiles_cut_by<L: Layer + ?Sized, R: Relief + 'static>(
    map: &mut Map<L, R>,
    layers: &Layers<Box<L>>,
    mask: u32,
    inputs: &FrameInputs<'_>,
    at: PagesAt,
    hooks: &impl FrameHooks<L, R>,
) -> Vec<Tile> {
    let mut tiles = Vec::new();

    for (i, (id, layer)) in layers.iter().enumerate() {
        let Some(source) = layer.ground_source() else {
            continue;
        };

        if source.data_mask().is_none_or(|(by, _)| by != mask) {
            continue;
        }
        if source.on_ground() {
            tiles.extend(map.tiles_under(layers, i, inputs, at, hooks));
        }
        if is_draped(layers, *id) {
            tiles.extend_from_slice(source.tiles());
        }
    }
    tiles.sort_unstable();
    tiles.dedup();

    tiles
}

/// Whether two extents (min, max) overlap
fn meet((a_min, a_max): (DVec2, DVec2), (b_min, b_max): (DVec2, DVec2)) -> bool {
    a_min.cmplt(b_max).all() && a_max.cmpgt(b_min).all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extents_side_by_side_do_not_meet() {
        let extent = |x: f64| (DVec2::new(x, 0.0), DVec2::new(x + 1.0, 1.0));

        assert!(meet(extent(0.0), extent(0.5)));
        assert!(!meet(extent(0.0), extent(1.0)));
    }
}
