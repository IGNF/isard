//! The masks of raster layers made of a vector tile layer's polygons (`RasterLayer::set_data_mask` naming such a
//! layer): the polygons are drawn into pages of their own, one for each page of the ground a raster layer they cut is
//! drawn into, and the raster layer is cut by these pages' alpha as by another raster layer's tiles
//! (`isard_graphic_engine::renderer::draping::MaskPages`).
//!
//! Such a vector layer shows nothing itself: it is at the bottom of the stack, its pages drawn before everything else in
//! the frame. The pages wanted are those of the tiles the raster layer is drawn over in this frame, on the ground
//! (`Map::tiles_under`) and on the 3D layers it is draped on.

use crate::map::{FrameHooks, LayerSlots, Layers, Map, Step, as_raster, data_masked, is_draped, raster_mut};
use glam::DVec2;
use isard_graphic_engine::renderer::draping::MaskPages;
use isard_graphic_engine::renderer::ground::{GroundSource, OVERLAID_SIDE};
use isard_graphic_engine::renderer::pages::{Tile, bounds};
use isard_layers::xyz::host::RasterHost;
use isard_map::map::layer::Layer;
use isard_rhi::memory::Gpu;
use isard_scene::cartography::vectors::VectorLayer;

/// The vector layers that cut a raster layer in a frame
#[derive(Default)]
pub(crate) struct VectorMasks {
    /// How many: the first of the stack
    pub count: usize,
    /// One of them still loads
    pub loading: bool,
}

/// Whether layer `id` is a vector tile layer: as a mask, its polygons cut
pub(crate) fn is_vector_mask<L: Layer + ?Sized>(layers: &Layers<L>, id: u32) -> bool {
    layers.scene_layer::<VectorLayer>(id).is_some()
}

impl<L: Layer + ?Sized, H: RasterHost, C: 'static> Map<L, H, C> {
    /// Draws the polygons of each vector layer that cuts a raster layer into their pages, their steps the first of the
    /// frame, and gives the pages to the raster layers they cut. These vector layers are moved to the bottom of
    /// `layers`. No page is drawn where a vector tile is still to come: the raster layer waits there, rather than show
    /// whole outside a mask not known yet
    pub(crate) fn draw_vector_masks(
        &mut self,
        memory: &dyn Gpu,
        layers: &mut Layers<L>,
        frame: (&crate::map::FrameInputs<'_>, (f64, f64, bool)),
        hooks: &mut impl FrameHooks<L, H, C>,
        steps: &mut Vec<Step>,
    ) -> VectorMasks {
        let mut ids: Vec<u32> = data_masked::<L, H, C>(layers)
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
            let asked = self.tiles_cut_by(layers, id, frame, hooks);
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

            if let Some(layer) = layers.get_mut(i) {
                layer.take_pages(pages);
                masks.loading |= hooks.prepare_layer(self, layer, None);
            }
            steps.extend(draw.map(Step::Rasters));
            steps.push(Step::Layer(i));

            for (raster, _) in data_masked::<L, H, C>(layers).into_iter().filter(|&(_, by)| by == id) {
                let Some(source) = raster_mut::<L, H, C>(layers, raster) else {
                    continue;
                };
                let changed = pages.is_none_or(|pages| source.mask_changed(pages.pool()));

                if changed && let Some(mask) = source.data_mask() {
                    source.set_mask_pages(pages.map(|pages| MaskPages::of(pages.pool(), mask.cut)));
                }
            }
            masks.count += 1;
        }

        masks
    }

    /// The tiles the raster layers cut by layer `mask` are drawn over in this frame, in order, each once
    fn tiles_cut_by(
        &mut self,
        layers: &Layers<L>,
        mask: u32,
        frame: (&crate::map::FrameInputs<'_>, (f64, f64, bool)),
        hooks: &impl FrameHooks<L, H, C>,
    ) -> Vec<Tile> {
        let mut tiles = Vec::new();

        for (i, (id, slot)) in layers.iter().enumerate() {
            let Some(source) = as_raster::<L, H, C>(slot) else {
                continue;
            };

            if source.data_mask().is_none_or(|by| by.by != mask) {
                continue;
            }
            if source.options.ground {
                tiles.extend(self.tiles_under(layers, i, frame, hooks));
            }
            if is_draped(layers, *id) {
                tiles.extend_from_slice(GroundSource::tiles(source));
            }
        }
        tiles.sort_unstable();
        tiles.dedup();

        tiles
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::FrameInputs;
    use crate::vector_tiles::VectorTileMap;
    use isard_data::style::layer::{Kind, LayerRule};
    use isard_graphic_engine::renderer::draping::Cut;
    use isard_graphic_engine::renderer::frame::LayerFrame;
    use isard_graphic_engine::renderer::ground::Look;
    use isard_graphic_engine::renderer::overlay::DrapeStyle;
    use isard_graphic_engine::renderer::pages::SourcePages;
    use isard_graphic_engine::streaming::budgets::LoadingProfile;
    use isard_layers::vector_tiles::source::VectorTileSource;
    use isard_layers::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED};
    use isard_layers::xyz::mask::DataMask;
    use isard_layers::xyz::native::Native;
    use isard_map::map::update::FrameLoading;
    use isard_rhi::memory::Numbers;
    use std::rc::Rc;

    type Vectors = Map<dyn Layer, Native, ()>;

    /// A host that prepares nothing, and keeps the tiles of the raster draped on each layer
    #[derive(Default)]
    struct Host(Vec<Vec<Tile>>);

    impl FrameHooks<dyn Layer, Native, ()> for Host {
        fn redraw(&self) {}

        fn place_labels(&mut self, _: &Vectors, _: &mut Layers<dyn Layer>) {}

        fn prepare_layer(
            &mut self,
            _: &Vectors,
            _: &mut (dyn Layer + 'static),
            drape: Option<SourcePages<'_>>,
        ) -> bool {
            self.0
                .extend(drape.map(|pages| sorted(pages.pool.loaded().map(|(tile, _)| tile))));

            false
        }
    }

    fn sorted(tiles: impl IntoIterator<Item = Tile>) -> Vec<Tile> {
        let mut tiles: Vec<Tile> = tiles.into_iter().collect();

        tiles.sort_unstable();

        tiles
    }

    /// A map of a raster layer cut by a vector tile layer's polygons: it, the raster layer's id and the vector one's
    fn cut_raster(gpu: &Numbers, ground: bool) -> (Vectors, u32, u32) {
        let mut map = Vectors::default();
        let mut vector = VectorLayer::new(gpu);

        vector.set_rules(vec![LayerRule::new(Kind::Fill)]);

        let mask = map.add_vector_tiles(Box::new(vector));
        let options = RasterOptions {
            url: "https://tiles.test/{z}/{x}/{y}.png".into(),
            min_z: 0,
            max_z: 19,
            ground,
            relief: None,
            body: isard_geodesy::body::Body::EARTH,
            geoid: false,
            size: 256,
            loader: None,
            grid: None,
            cog: None,
            blank: Rc::from([]),
        };
        let look = Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: UNCLIPPED,
        };
        let mut raster = RasterLayer::<Native, ()>::new(gpu, options, look, Rc::new(|| {}));

        raster.set_data_mask(Some(DataMask {
            by: mask,
            cut: Cut {
                outside: false,
                altitudes: None,
            },
        }));

        let raster = map.layers.add(Box::new(raster));

        map.set_vector_tile_loading(mask, VectorTileSource::new(0, 14), f64::INFINITY);

        (map, raster, mask)
    }

    /// The next frame of `map`, seen from `center`: the tiles its mask has a page of. `answered`: the source of the
    /// vector tiles said of each it wants that it has none
    fn frame(map: &mut Vectors, gpu: &Numbers, center: (f64, f64), mask: u32, answered: bool) -> (Vec<Tile>, Host) {
        let camera = &mut map.nav.camera;

        (camera.width, camera.height) = (1280.0, 800.0);
        camera.set_view(center.0, center.1, 12.0, 0.0, 0.0);

        let view = map.nav.camera.view();
        let mut host = Host::default();

        map.frame += 1;
        map.stream_vector_tiles(&view, false, 0.0);
        if answered {
            let layer = map
                .layers
                .scene_layer_mut::<VectorLayer>(mask)
                .expect("the vector layer");

            for node in layer.streaming.wanted().to_vec() {
                layer.streaming.missing(node);
            }
        }

        let loading = FrameLoading {
            number: map.frame,
            loading: LoadingProfile::IMMEDIATE,
            uploads_until: f64::INFINITY,
            ..FrameLoading::alone(0.0)
        };
        let inputs = FrameInputs {
            frame: &LayerFrame::of_view(gpu, &view, 0.0),
            loading: &loading,
        };
        let (steps, _) = map.prepare_slots(&inputs, (&[], Vec::new()), &mut host);
        let Some(Step::Rasters(draw)) = steps.first() else {
            return (Vec::new(), host);
        };
        let pages = map.ground.pages(*draw).expect("the mask's pages");

        (sorted(pages.composed().map(|(tile, _)| tile)), host)
    }

    fn tiles_of(map: &Vectors, raster: u32) -> Vec<Tile> {
        let source = crate::map::raster::<dyn Layer, Native, ()>(&map.layers, raster).expect("the raster layer");

        sorted(GroundSource::tiles(source).iter().copied())
    }

    #[test]
    fn a_mask_has_the_pages_of_a_view_in_the_view_s_own_frame() {
        let gpu = Numbers::default();
        let (mut map, raster, mask) = cut_raster(&gpu, true);

        for center in [(-2.03, 48.63), (2.35, 48.85)] {
            let (pages, _) = frame(&mut map, &gpu, center, mask, true);

            assert_ne!(pages, []);
            assert_eq!(pages, tiles_of(&map, raster));
        }
    }

    #[test]
    fn a_mask_has_no_page_where_a_vector_tile_is_still_to_come() {
        let gpu = Numbers::default();
        let (mut map, raster, mask) = cut_raster(&gpu, true);
        let center = (-2.03, 48.63);

        let (pages, _) = frame(&mut map, &gpu, center, mask, false);

        assert_eq!(pages, Vec::<Tile>::new());

        let (pages, _) = frame(&mut map, &gpu, center, mask, true);

        assert_eq!(pages, tiles_of(&map, raster));
    }

    #[test]
    fn a_raster_off_the_ground_is_cut_where_it_is_draped() {
        let gpu = Numbers::default();
        let (mut map, raster, mask) = cut_raster(&gpu, false);
        let center = (-2.03, 48.63);

        // Draped on nothing: no page of its mask asked for
        assert_eq!(frame(&mut map, &gpu, center, mask, true).0, Vec::<Tile>::new());

        let mut draped = VectorLayer::new(&gpu);

        draped.drape = Some(DrapeStyle {
            raster,
            all_faces: false,
            opacity: 1.0,
        });
        map.layers.add(Box::new(draped));

        let (pages, host) = frame(&mut map, &gpu, center, mask, true);

        assert_eq!(pages, tiles_of(&map, raster));
        assert_eq!(host.0.len(), 1, "one layer is given the raster draped on it");
    }

    #[test]
    fn extents_side_by_side_do_not_meet() {
        let extent = |x: f64| (DVec2::new(x, 0.0), DVec2::new(x + 1.0, 1.0));

        assert!(meet(extent(0.0), extent(0.5)));
        assert!(!meet(extent(0.0), extent(1.0)));
    }
}
