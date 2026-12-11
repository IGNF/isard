//! The map's API without a GPU nor a page: what a host hands the map's layers (a vector tile come from its task, a
//! vector layer's style layers, a feature layer's style) from flat arrays, as the page and the native application give them, and
//! what the map tells back (the WFS tiles a view wants). Any backend's engine calls it on its map (wgpu's JavaScript
//! API, the native application on Metal); the layers are reached as the scene's (`Layers::scene_layer_mut`)

use crate::layer::LayerState;
use crate::map::LayerSlots;
use crate::map::{Map, Slot};
use glam::DVec2;
use isard_data::style::layer::LayerRule;
use isard_graphic_engine::renderer::feature_tables::FeatureTables;
use isard_graphic_engine::renderer::feature_texels_of_floats;
use isard_graphic_engine::renderer::picking::{Drawn, Hit, Nodes};
use isard_graphic_engine::renderer::tiles::UploadedTile;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::city::extrusion::Roofs;
use isard_layers::feature_layers::follow::{Follow, FollowWork};
use isard_layers::feature_layers::sources::wfs::GetFeature;
use isard_layers::vector_tiles::mesh::TileFills;
use isard_layers::vector_tiles::packed::Packed;
use isard_rhi::memory::Gpu;
use isard_scene::cartography::vectors::VectorLayer;
use isard_scene::cartography::vectors::tile::Tile;

/// A vector tile come from its task (the page's workers, the native application's threads), waiting for its upload
/// at a frame's upload step, in its budget (`upload_next_vector_tile`)
#[derive(Debug)]
pub struct ArrivedTile {
    /// The tile prepared and packed (`isard_layers::vector_tiles::packed`)
    pub packed: Box<[u64]>,
    /// The source tile it was cut from (level, column, row) and its MVT bytes (None: those another tile of the same
    /// source tile keeps), which the picking reads a feature's properties from
    pub source: ([u32; 3], Option<std::sync::Arc<[u8]>>),
    /// Where its patterns are in the icon atlas, five numbers each (x, y, width, height in texels, pixels per CSS
    /// pixel; zeros for one the atlas lacks); none natively
    pub places: Vec<f32>,
    /// Its features' styles evaluated again while it waited (a style changed), in place of its packed ones
    pub restyled: Option<Vec<f32>>,
}

/// What became of a tile handed to `upload_vector_tile`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    /// On the GPU, drawn from now on
    Yes,
    /// Dropped: no longer wanted (cancelled meanwhile)
    Dropped,
    /// To ask for again: cut without its source tile's bytes, which the layer let go meanwhile
    Again,
}

impl<L: LayerState + ?Sized, C> Map<L, C> {
    /// The rules of the style layers of vector tile layer `id`, in drawing order (`isard_layers::vector_tiles::rules`)
    pub fn set_vector_style_layers(&mut self, id: u32, rules: Vec<LayerRule>) {
        if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
            layer.rules = rules;
        }
    }

    /// Whether vector tile layer `id` is shown at all (the application's toggle), and whether its fills and lines are
    /// draped by a raster layer in their place (not drawn as geometry)
    pub fn set_vector_layer_shown(&mut self, id: u32, shown: bool, flat_draped: bool) {
        if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
            (layer.shown, layer.flat_draped) = (shown, flat_draped);
        }
    }

    /// Uploads `tile`, tile `key` of vector tile layer `id` (`isard_graphic_engine::renderer::tiles`), and makes it
    /// its node's content with its features' styles, its polygons and what the picking reads of it; nothing uploaded
    /// when the layer no longer waits for it (cancelled meanwhile) or neither the tile nor another of its source tile
    /// brings the source's bytes (let go meanwhile: to ask for again)
    ///
    /// # Errors
    ///
    /// The tile is malformed, or a buffer past the GPU's limits
    pub(crate) fn upload_vector_tile(
        &mut self,
        gpu: &dyn Gpu,
        (id, key): (u32, u32),
        tile: ArrivedTile,
    ) -> Result<Installed, String> {
        let packed = Packed::read(&tile.packed)?;

        // Its styles alone (a restyle task's): the tile drawn takes them, if it is still there
        if packed.restyled {
            let Some(texels) = feature_texels_of_floats(packed.styles, tile.places.as_chunks::<5>().0) else {
                return Err("a vector tile's styles are malformed".to_owned());
            };

            self.set_vector_tile_texels(gpu, (id, key), &texels);

            return Ok(Installed::Yes);
        }
        if !self.awaits_vector_tile(id, key) {
            return Ok(Installed::Dropped);
        }

        let layer_names = packed.layer_names()?;
        let styles = tile.restyled.as_deref().unwrap_or(packed.styles);
        let Some(texels) = feature_texels_of_floats(styles, tile.places.as_chunks::<5>().0) else {
            return Err("a vector tile's styles are malformed".to_owned());
        };
        let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) else {
            return Ok(Installed::Dropped);
        };
        let (source_tile, source) = tile.source;
        let Some(source) = source.or_else(|| layer.source_tile(source_tile)) else {
            return Ok(Installed::Again);
        };
        let ready = packed.ready()?;
        let points = isard_graphic_engine::scene::points(packed.fill_points);
        let fills = TileFills {
            polygons: Polygons {
                points: &points,
                ring_start: packed.ring_start,
                polygon_start: packed.polygon_start,
            },
            feature: packed.fill_feature,
            start: packed.fill_start,
            raised: &[],
            // Its blocks already made
            tile: None,
            roofs: Roofs::default(),
        };
        let uploaded = UploadedTile::upload(gpu, &ready)?;
        let mut content = Tile::new(
            gpu,
            uploaded,
            (&fills, packed.sublayer),
            (ready.extent(), layer.raised()),
        )?;

        content.features_read = Some(isard_layers::vector_tiles::pick::TileFeatures {
            source_tile,
            source,
            layer_names,
            features: packed.features.to_vec(),
        });

        let bytes = content.bytes();

        // Its node's content from now on; dropped if no longer wanted
        if layer.streaming.loaded(key, content, bytes).is_err() {
            return Ok(Installed::Dropped);
        }
        self.set_vector_tile_texels(gpu, (id, key), &texels);

        Ok(Installed::Yes)
    }

    /// The layers a picking pass draws (those of `only`, if given; with `ids`, those drawing the features' ids the
    /// effects read): their ids and places among the layers, in the frame's order; None without one or past 255 (their
    /// ordinal goes in the alpha channel)
    #[must_use]
    pub fn pick_slots(&self, only: Option<&[u32]>, ids: bool) -> Option<Vec<(u32, usize)>> {
        let slots: Vec<(u32, usize)> = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, (id, slot))| {
                only.is_none_or(|o| o.contains(id))
                    && matches!(slot, Slot::Layer(layer) if if ids { layer.has_ids() } else { layer.pickable() })
            })
            .map(|(i, (id, _))| (*id, i))
            .collect();

        (!slots.is_empty() && slots.len() <= 255).then_some(slots)
    }

    /// The layers of `slots` (`pick_slots`') with how the last frame numbered their features: what a picking pass
    /// drawn keeps until its answer (`picking::Drawn::layers`)
    #[must_use]
    pub fn pick_numbering(&self, slots: &[(u32, usize)]) -> Vec<(u32, Option<Nodes>)> {
        slots
            .iter()
            .map(|&(id, slot)| {
                let nodes = match self.layers.get(slot) {
                    Some((_, Slot::Layer(layer))) => layer.pick_nodes(),
                    _ => None,
                };

                (id, nodes)
            })
            .collect()
    }

    /// The feature a picking answers: the one `pixels` (the block of pass `drawn`, read back) show on a layer still
    /// there, else the one picked on the CPU on the ground at `ground` (Mercator: the fills), among `only` if given
    #[must_use]
    pub fn picked(&self, drawn: Option<(&Drawn, &[u8])>, ground: Option<DVec2>, only: Option<&[u32]>) -> Option<Hit> {
        drawn
            .filter(|(_, pixels)| !pixels.is_empty())
            .and_then(|(drawn, pixels)| drawn.hit(pixels))
            .filter(|hit| self.layers.iter().any(|(id, _)| *id == hit.layer))
            .or_else(|| self.picked_on_the_ground(ground?, only))
    }

    /// The feature picked on the CPU at Mercator `m` (the fills), the topmost layer's, among `only` if given
    fn picked_on_the_ground(&self, m: DVec2, only: Option<&[u32]>) -> Option<Hit> {
        let zoom = self.nav.camera.zoom;

        self.layers.iter().rev().find_map(|(id, slot)| match slot {
            Slot::Layer(layer) if only.is_none_or(|o| o.contains(id)) => {
                layer.pick_ground(m, zoom).map(|(node, index)| Hit {
                    layer: *id,
                    node,
                    index,
                })
            }
            Slot::Layer(_) | Slot::Raster(_) => None,
        })
    }

    /// Runs `f` on the features of feature layer `id` (lines, circles, fills, volumes: theirs; extrusions and vector
    /// tiles: those of batch or tile `key`, every one's without), `gpu` writing what they hold
    pub fn with_features(&mut self, id: u32, key: Option<u32>, mut f: impl FnMut(&mut FeatureTables)) {
        use isard_layers::feature_layers::{circles::CircleLayer, fills::FillLayer, lines::LineLayer};
        use isard_scene::city::extrusions::ExtrusionLayer;
        use isard_scene::city::volumes::VolumeLayer;

        let Some((_, Slot::Layer(layer))) = self.layers.iter_mut().find(|(i, _)| *i == id) else {
            return;
        };
        let Some(scene) = layer.scene_mut() else {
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

    /// The style of feature layer `id`'s features (`FeatureTables::set_style`)
    pub fn set_feature_style(&mut self, gpu: &dyn Gpu, (id, key): (u32, Option<u32>), style: &[f32]) {
        self.with_features(id, key, |features| features.set_style(gpu, style));
    }

    /// The texels of the features of tile `key` of vector tile layer `id`, as `isard_graphic_engine::renderer` packs
    /// their styles; ignored if they are not the tile's features
    pub fn set_vector_tile_texels(&mut self, gpu: &dyn Gpu, (id, key): (u32, u32), texels: &[[f32; 4]]) {
        self.with_features(id, Some(key), |features| features.set_texels(gpu, texels));
    }

    /// The tiles from `min_z` to `max_z` the view of the last frame (or the camera's) wants, `reach` its distance in
    /// tiles (`select_lifted`), those of `previous` (z, x, y each) held while their children load: z, x, y each, the most
    /// urgent first. The former `followWfs`'s, until its TypeScript goes through `add_follow`
    #[must_use]
    pub fn vector_tiles_in_view(&self, (min_z, max_z): (u8, u8), reach: f64, previous: &[u32]) -> Vec<u32> {
        let view = self.nav.drawn.clone().unwrap_or_else(|| self.nav.camera.view());
        let mut held = isard_core::view::tiles::Previous::default();

        held.hold(
            previous
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[z, x, y]| isard_map::camera::tiles::TileId::new(z as u8, x, y)),
        );

        let mut tiles = isard_core::view::tiles::select_lifted(
            &view,
            (min_z, max_z),
            2.0 * isard_layers::xyz::source::RASTER_PIXELS,
            reach,
            (&self.nav.relief_tops, &held),
        );

        tiles.sort_by(|a, b| a.priority.total_cmp(&b.priority));
        tiles
            .into_iter()
            .flat_map(|t| [u32::from(t.tile.z), t.tile.x, t.tile.y])
            .collect()
    }

    /// Follows the WFS features `request` asks for, by tiles of level `zoom`, `kept` tiles kept out of view
    /// (`isard_layers::feature_layers::follow`): its id
    pub fn add_follow(&mut self, request: GetFeature, zoom: u8, kept: usize) -> u32 {
        let id = self.follows.keys().next_back().map_or(0, |id| id + 1);

        self.follows.insert(id, Follow::new(request, zoom, kept));

        id
    }

    /// Brings follow `id`'s tiles to the view of the last frame (or the camera's) at `now` (ms): what the page
    /// downloads, cancels and drops; None for a follow stopped
    pub fn update_follow(&mut self, id: u32, now: f64) -> Option<FollowWork> {
        let view = self.nav.drawn.clone().unwrap_or_else(|| self.nav.camera.view());
        let follow = self.follows.get_mut(&id)?;

        Some(follow.update(&view, &self.nav.relief_tops, now))
    }

    /// Follow `id`'s tiles shown, loaded
    #[must_use]
    pub fn follow_shown(&self, id: u32) -> &[u32] {
        self.follows.get(&id).map_or(&[], |follow| follow.shown())
    }

    /// Follow `id`'s tile `node` arrived (`arrived`) or failed at `now` (ms); true when it arrived and is still wanted,
    /// false for the page to drop its features
    pub fn follow_answered(&mut self, id: u32, node: u32, arrived: bool, now: f64) -> bool {
        let Some(follow) = self.follows.get_mut(&id) else {
            return false;
        };

        if arrived {
            return follow.loaded(node);
        }
        follow.failed(node, now);

        false
    }
}
