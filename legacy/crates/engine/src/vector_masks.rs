//! The masks of raster layers made of a vector tile layer's polygons (`RasterLayer::set_data_mask` naming such a
//! layer): the polygons are drawn into pages of their own, one for each page of the ground a raster layer they cut is
//! drawn into, and the raster layer is cut by these pages' alpha as by another raster layer's tiles
//! (`isard_graphic_engine::renderer::draping::MaskPages`).
//!
//! Such a vector layer shows nothing itself: it is at the bottom of the stack, its pages drawn before everything else in
//! the frame. The pages wanted are those the raster layer asked for in the frame before (`RasterLayer::mask_asked`):
//! a page of the ground new in a frame reads the mask of its nearest ancestor, its own in the next.

use crate::map::{FrameHooks, LayerSlots, Layers, Map, Step, data_masked};
use glam::DVec2;
use isard_graphic_engine::renderer::draping::MaskPages;
use isard_graphic_engine::renderer::ground::OVERLAID_SIDE;
use isard_graphic_engine::renderer::pages::{Tile, bounds};
use isard_layers::xyz::host::RasterHost;
use isard_map::map::layer::Layer;
use isard_rhi::memory::Gpu;
use isard_scene::cartography::vectors::VectorLayer;

/// The vector layers that cut a raster layer in a frame, the first of the stack
#[derive(Default)]
pub(crate) struct VectorMasks {
    /// Each one's id, and the tiles its polygons were asked over
    pub drawn: Vec<(u32, Vec<Tile>)>,
    /// One of them still loads
    pub loading: bool,
}

impl VectorMasks {
    /// Whether a raster layer was drawn into a page its mask was not asked over: the mask's page is drawn in the next
    /// frame
    pub fn late<L: Layer + ?Sized, H: RasterHost, C>(&self, layers: &Layers<L, H, C>) -> bool {
        self.drawn.iter().any(|(id, tiles)| {
            asked_of(layers, *id)
                .iter()
                .any(|tile| tiles.binary_search(tile).is_err())
        })
    }
}

/// Whether layer `id` is a vector tile layer: as a mask, its polygons cut
pub(crate) fn is_vector_mask<L: Layer + ?Sized, H: RasterHost, C>(layers: &Layers<L, H, C>, id: u32) -> bool {
    layers.scene_layer::<VectorLayer>(id).is_some()
}

/// The tiles of the pages the raster layers cut by layer `mask` were drawn into last, in order, each once
fn asked_of<L: Layer + ?Sized, H: RasterHost, C>(layers: &Layers<L, H, C>, mask: u32) -> Vec<Tile> {
    let mut tiles: Vec<Tile> = data_masked(layers)
        .into_iter()
        .filter(|&(_, by)| by == mask)
        .filter_map(|(id, _)| layers.raster(id))
        .flat_map(|source| source.mask_asked().to_vec())
        .collect();

    tiles.sort_unstable();
    tiles.dedup();

    tiles
}

impl<L: Layer + ?Sized, H: RasterHost, C> Map<L, H, C> {
    /// Draws the polygons of each vector layer that cuts a raster layer into their pages, their steps the first of the
    /// frame, and gives the pages to the raster layers they cut. These vector layers are moved to the bottom of
    /// `layers`. No page is drawn where a vector tile is still to come: the raster layer waits there, rather than show
    /// whole outside a mask not known yet
    pub(crate) fn draw_vector_masks(
        &mut self,
        memory: &dyn Gpu,
        layers: &mut Layers<L, H, C>,
        hooks: &mut impl FrameHooks<L, H, C>,
        steps: &mut Vec<Step>,
    ) -> VectorMasks {
        let mut ids: Vec<u32> = data_masked(layers)
            .into_iter()
            .map(|(_, by)| by)
            .filter(|&by| is_vector_mask(layers, by))
            .collect();

        ids.sort_unstable();
        ids.dedup();
        if !ids.iter().eq(layers.iter().take(ids.len()).map(|(id, _)| id)) {
            for &id in ids.iter().rev() {
                layers.move_to_bottom(id);
            }
        }

        let mut masks = VectorMasks::default();

        for (i, id) in ids.into_iter().enumerate() {
            let asked = asked_of(layers, id);
            let Some(vector) = layers.scene_layer::<VectorLayer>(id) else {
                continue;
            };
            // Its style or its source not known yet: nothing drawn, no page
            let known = !vector.rules().is_empty() && self.vector_tiles.contains_key(&id);
            let to_come = to_come(vector);
            let tiles: Vec<Tile> = asked
                .iter()
                .copied()
                .filter(|&tile| known && !to_come.iter().any(|&area| meet(area, bounds(tile))))
                .collect();
            let camera = &self.nav.camera;
            let overlaid = vector.overlaid(camera.zoom, camera.bearing).unwrap_or_default();
            let draw = self
                .ground
                .draw_mask(memory, OVERLAID_SIDE, &tiles, &overlaid, self.frame);
            let pages = draw.and_then(|draw| self.ground.pages(draw));

            if let Some(crate::map::Slot::Layer(layer)) = layers.get_mut(i) {
                layer.take_pages(pages);
                masks.loading |= hooks.prepare_layer(self, layer, None);
            }
            steps.extend(draw.map(Step::Rasters));
            steps.push(Step::Layer(i));

            for (raster, _) in data_masked(layers).into_iter().filter(|&(_, by)| by == id) {
                let Some(source) = layers.raster_mut(raster) else {
                    continue;
                };
                let changed = pages.is_none_or(|pages| source.mask_changed(pages.pool()));

                if changed && let Some(mask) = source.data_mask() {
                    source.set_mask_pages(pages.map(|pages| MaskPages::of(pages.pool(), mask.cut)));
                }
            }
            masks.drawn.push((id, asked));
        }

        masks
    }
}

/// The areas (min, max; Mercator) of the tiles `vector` wants that are still to come, none of its tiles drawn in their
/// place
fn to_come(vector: &VectorLayer) -> Vec<(DVec2, DVec2)> {
    let streaming = &vector.streaming;

    streaming
        .wanted()
        .iter()
        .filter(|&&node| streaming.may_come(node))
        .map(|&node| bounds(isard_map::camera::tiles::key_tile(streaming.tree().key(node))))
        .filter(|&(min, max)| {
            let center = (min + max) / 2.0;

            !vector.tiles().any(|(_, tile)| {
                center.cmpge(tile.grid.min).all() && center.cmplt(tile.grid.min + DVec2::splat(tile.grid.size)).all()
            })
        })
        .collect()
}

/// Whether two extents (min, max) overlap
fn meet((a_min, a_max): (DVec2, DVec2), (b_min, b_max): (DVec2, DVec2)) -> bool {
    a_min.cmplt(b_max).all() && a_max.cmpgt(b_min).all()
}
