//! A layer as the engine holds it, without a GPU: what it tells of itself (solid, above the shadows, carrying its
//! ground, laid on the ground…), its loading (the tiles held, unloaded, cached) and what picking asks it on the CPU.
//! A renderer's layer adds its hooks over it (`isard-wgpu`'s `Layer: LayerState`): its preparation, its draws, its
//! passes
use isard_core::loading::Unloadable;
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Resources};

/// A host's layer wrapping a scene's layer (`$field`: its field holding it) with what its host adds (a renderer's
/// sorting, a page's callback, a loading): its state the scene layer's, every method of `LayerState` forwarded
#[macro_export]
macro_rules! delegate_state {
    ($wrapper:ty, $field:tt) => {
        impl $crate::layer::LayerState for $wrapper {
            fn commit_placement(&mut self) {
                self.$field.commit_placement();
            }

            fn forget_placement(&mut self) {
                self.$field.forget_placement();
            }

            fn forget(&mut self, id: u32) {
                self.$field.forget(id);
            }

            fn above_shadows(&self) -> bool {
                self.$field.above_shadows()
            }

            fn solid(&self) -> bool {
                self.$field.solid()
            }

            fn draws_page(&self) -> bool {
                self.$field.draws_page()
            }

            fn carries_ground(&self) -> bool {
                self.$field.carries_ground()
            }

            fn wants_ground_depth(&self, zoom: f64) -> bool {
                self.$field.wants_ground_depth(zoom)
            }

            fn wants_scene_depth(&self) -> bool {
                self.$field.wants_scene_depth()
            }

            fn held(&self) -> usize {
                self.$field.held()
            }

            fn unloadable(
                &self,
                frame: u64,
                layer: usize,
                out: &mut Vec<isard_core::loading::Unloadable<(usize, usize)>>,
            ) {
                self.$field.unloadable(frame, layer, out);
            }

            fn unload(&mut self, tile: usize) {
                self.$field.unload(tile);
            }

            fn cached(&self) -> usize {
                self.$field.cached()
            }

            fn cache_candidates(&self, layer: usize, out: &mut Vec<isard_core::loading::Unloadable<(usize, usize)>>) {
                self.$field.cache_candidates(layer, out);
            }

            fn uncache(&mut self, tile: usize) {
                self.$field.uncache(tile);
            }

            fn pickable(&self) -> bool {
                self.$field.pickable()
            }

            fn has_ids(&self) -> bool {
                self.$field.has_ids()
            }

            fn pick_ground(&self, m: glam::DVec2, zoom: f64) -> Option<(Option<u32>, u32)> {
                self.$field.pick_ground(m, zoom)
            }

            fn pick_nodes(&self) -> Option<isard_graphic_engine::renderer::picking::Nodes> {
                self.$field.pick_nodes()
            }

            fn drape(&self) -> Option<u32> {
                self.$field.drape()
            }

            fn repeats(&self) -> bool {
                self.$field.repeats()
            }

            fn draws_on_ground(&self) -> bool {
                self.$field.draws_on_ground()
            }

            fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
                self.$field.scene_mut()
            }

            fn scene(&self) -> Option<&dyn std::any::Any> {
                self.$field.scene()
            }
        }
    };
}

/// A layer's state the engine reads, the renderer's hooks apart
pub trait LayerState {
    /// Shows the placement `place_step` worked out, once every layer's is whole
    fn commit_placement(&mut self) {}

    /// Forgets a placement `place_step` left under way (another one starts)
    fn forget_placement(&mut self) {}

    /// The layer `id` was removed: what it held of it let go (a link to it)
    fn forget(&mut self, _id: u32) {}

    /// Whether it is drawn over the sun's shadows and the night, untouched by them (the labels): with a sun, such
    /// layers are drawn last, in their order, over everything else darkened and lit
    fn above_shadows(&self) -> bool {
        false
    }

    /// Whether it draws a solid surface into the scene's depth (`encode_depth`): what is under a screen point
    /// (`Engine::surface`) is read from that depth
    fn solid(&self) -> bool {
        false
    }

    /// Whether the page draws it (a custom layer: `draw_page` before the frame's pass)
    fn draws_page(&self) -> bool {
        false
    }

    /// Whether it carries its own ground (a textured mesh of a city: its streets as its roofs), which a camera
    /// without relief settles on; the layers standing on the map's ground (blocks, models) do not
    fn carries_ground(&self) -> bool {
        false
    }

    /// Whether it needs the depth of the relief's ground to draw at this zoom (`Frame::ground_depth`: the patterns of
    /// fills over the relief, the ground under each pixel)
    fn wants_ground_depth(&self, _zoom: f64) -> bool {
        false
    }

    /// Whether it needs the solid scene's depth (`Frame::scene_depth`, drawn by `encode_depth`): the labels hidden
    /// behind the buildings
    fn wants_scene_depth(&self) -> bool {
        false
    }

    /// GPU memory of its tiles (bytes): what the map's budget counts (`Engine::keep_to_budget`)
    fn held(&self) -> usize {
        0
    }

    /// Its tiles not drawn in `frame`, into `out` with its index among the layers (`layer`): what the map may unload
    /// past its budget
    fn unloadable(&self, _frame: u64, _layer: usize, _out: &mut Vec<Unloadable<(usize, usize)>>) {}

    /// Unloads one of its tiles (`unloadable`'s)
    fn unload(&mut self, _tile: usize) {}

    /// Memory of its tiles kept on the CPU (bytes): what the map's cache budget counts (`Engine::keep_cache_to_budget`)
    fn cached(&self) -> usize {
        0
    }

    /// Its tiles kept on the CPU, into `out` with its index among the layers (`layer`) and the last frame each was
    /// drawn: what the map gives back past its cache budget
    fn cache_candidates(&self, _layer: usize, _out: &mut Vec<Unloadable<(usize, usize)>>) {}

    /// Gives back one of its tiles kept on the CPU (`cache_candidates`')
    fn uncache(&mut self, _tile: usize) {}

    /// Whether it draws into the picking pass (`encode_pick`)
    fn pickable(&self) -> bool {
        false
    }

    /// Whether it draws into the features' ids the effects read (`render::effects`, `encode_ids`)
    fn has_ids(&self) -> bool {
        self.pickable()
    }

    /// Its feature at a Mercator position on the ground, for those picked on the CPU (fills), at `zoom`: the tile
    /// holding it in a layer of tiles, and its index there (else in the layer)
    fn pick_ground(&self, _m: glam::DVec2, _zoom: f64) -> Option<(Option<u32>, u32)> {
        None
    }

    /// How the last frame numbered its features in the picking pass, tile after tile, for a layer of tiles: a picking
    /// request keeps it until its answer (`isard_graphic_engine::renderer::picking::Nodes`); None for a layer numbering
    /// its features once
    fn pick_nodes(&self) -> Option<isard_graphic_engine::renderer::picking::Nodes> {
        None
    }

    /// The raster layer draped on its faces (its id), given to its `prepare` as `Frame::drape`
    fn drape(&self) -> Option<u32> {
        None
    }

    /// Whether it is drawn again on the copies of the world the view reaches (`View::copies`): not a layer laying over
    /// the frame what it drew off it (a point cloud's lit points, splats, a heat map, the page's own drawing), which
    /// would cover the frame twice
    fn repeats(&self) -> bool {
        true
    }

    /// Whether it draws on the ground's tiles of the frame (`RasterPass::encode_ground`), which are then drawn even
    /// with no raster layer nor relief under it
    fn draws_on_ground(&self) -> bool {
        false
    }

    /// The scene's layer it is or wraps (`isard_scene`'s), for the map's API reaching it whatever the backend
    /// (`Map::scene_layer_mut`); none for a layer of the backend's alone
    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }

    /// The scene's layer it is or wraps, to read (`Map::scene_layer`)
    fn scene(&self) -> Option<&dyn std::any::Any> {
        None
    }
}

/// An extrusion layer of the scene's: its links to the networks, its drape, picked, solid
impl LayerState for isard_scene::city::extrusions::ExtrusionLayer {
    fn forget(&mut self, id: u32) {
        self.forget_network(id);
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }

    fn solid(&self) -> bool {
        true
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A circle layer of the scene's: picked when its list takes part in picking
impl LayerState for isard_scene::data::circles::CircleLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A volume layer of the scene's: picked when its list takes part in picking
impl LayerState for isard_scene::city::volumes::VolumeLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A line layer of the scene's: picked when its list takes part in picking
impl LayerState for isard_scene::data::lines::LineLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A fill layer of the scene's: its patterns over the relief reading the relief's depth, picked on the CPU, its
/// features' ids drawn for the effects
impl LayerState for isard_scene::data::fills::FillLayer {
    fn wants_ground_depth(&self, zoom: f64) -> bool {
        isard_scene::data::fills::FillLayer::wants_ground_depth(self, zoom)
    }

    fn pick_ground(&self, m: glam::DVec2, zoom: f64) -> Option<(Option<u32>, u32)> {
        self.pick(m, zoom).map(|index| (None, index))
    }

    fn has_ids(&self) -> bool {
        true
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A flow layer of the scene's (the winds' particles)
impl LayerState for isard_scene::weather::flow::FlowLayer {
    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A network layer of the scene's: drawn once (its halo laid over the frame as a heat map), picked
impl LayerState for isard_scene::networks::network::NetworkLayer {
    fn repeats(&self) -> bool {
        false
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A symbol layer of the scene's: over the shadows, hidden behind the buildings if its style says so, its labels'
/// placement worked out over several frames
impl LayerState for isard_scene::cartography::symbols::SymbolLayer {
    fn above_shadows(&self) -> bool {
        true
    }

    fn wants_scene_depth(&self) -> bool {
        self.labels.style.occluded
    }

    fn commit_placement(&mut self) {
        self.labels.commit();
    }

    fn forget_placement(&mut self) {
        self.labels.forget_placement();
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A model layer of the scene's (glTF): its drape, picked, solid
impl LayerState for isard_scene::city::models::ModelLayer {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }

    fn solid(&self) -> bool {
        true
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// What a layer loading its own tiles reads besides the frame (`SceneLayer::prepare_loading`): the frame's number, the
/// camera's motion and the destination of its flight, how tiles load, what the layers' tiles hold on the GPU and their
/// budget, the budget of the tiles kept on the CPU as decoded (`Map::frame_loading`)
#[derive(Clone, Copy)]
pub struct FrameLoading<'a> {
    /// The frame's number
    pub number: u64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The destination of a camera flight, while it flies there
    pub flight: Option<&'a isard_core::view::camera::View>,
    /// How tiles load and show
    pub loading: crate::loading::LoadingProfile,
    /// What the layers' tiles hold on the GPU, and their budget
    pub memory: crate::loading::Memory,
    /// The budget of the tiles kept on the CPU as decoded (bytes): 0, none kept
    pub tiles_cache: usize,
    /// When the frame's uploads to the GPU stop (ms, `host::now`'s clock; `Map::uploads_until`)
    pub uploads_until: f64,
}

/// A layer of the scene's as any host holds it, whatever its backend: its state (`LayerState`), its preparation for a
/// frame without a GPU (its buffers written through the GPU's memory, `Frame::gpu`) and the lists a backend draws.
/// The page's raw WebGPU layers, the point clouds and the 3D Tiles stay their renderer's for now
pub trait SceneLayer: LayerState {
    /// Lists the frame's draws and writes what they read; whether it asks for another frame (still loading, still
    /// fading)
    fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool;

    /// The same, given what a layer loading its own tiles reads besides the frame (a 3D Tiles layer's budgets,
    /// `FrameLoading`); the frame's alone by default
    fn prepare_loading(&mut self, frame: &isard_scene::Frame<'_>, _loading: &FrameLoading<'_>) -> bool {
        self.prepare(frame)
    }

    /// Its computations of the frame, before its draws (a 3D Tiles layer's splats sorted and projected), and what
    /// their groups bind; none by default
    fn dispatches(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::compute::DispatchList,
        &dyn isard_graphic_engine::renderer::compute::Dispatched,
    )> {
        None
    }

    /// Its list of the frame (`prepare`'s) and what its handles name
    fn list(&self) -> (&DrawList, &dyn Resources);

    /// Its lists drawn off the frame before its own (a network's heat map), each with what its handles name
    fn stages(&self) -> Vec<(&DrawList, &dyn Resources)> {
        Vec::new()
    }
}

/// The scene's layers drawing one list, prepared from the frame alone: whether they ask for another frame as their
/// own preparation says
macro_rules! scene_layer {
    ($($layer:ty),* $(,)?) => {$(
        impl SceneLayer for $layer {
            fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
                <$layer>::prepare(self, frame)
            }

            fn list(&self) -> (&DrawList, &dyn Resources) {
                (<$layer>::list(self), self)
            }
        }
    )*};
}

scene_layer!(
    isard_scene::city::extrusions::ExtrusionLayer,
    isard_scene::data::fills::FillLayer,
);

/// The scene's layers drawing one list whose preparation's answer says whether it draws: none asks for another frame
macro_rules! drawing_layer {
    ($($layer:ty),* $(,)?) => {$(
        impl SceneLayer for $layer {
            fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
                <$layer>::prepare(self, frame);

                false
            }

            fn list(&self) -> (&DrawList, &dyn Resources) {
                (<$layer>::list(self), self)
            }
        }
    )*};
}

drawing_layer!(
    isard_scene::data::circles::CircleLayer,
    isard_scene::data::lines::LineLayer,
    isard_scene::city::volumes::VolumeLayer,
    isard_scene::weather::flow::FlowLayer,
    isard_scene::city::models::ModelLayer,
);

/// A network: its halo as a heat map where the GPU draws into half floats, drawn off the frame first
impl SceneLayer for isard_scene::networks::network::NetworkLayer {
    fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
        let heat = frame
            .float_targets
            .then(isard_scene::networks::network::heat_line_width);

        isard_scene::networks::network::NetworkLayer::prepare(self, frame, heat);

        false
    }

    fn list(&self) -> (&DrawList, &dyn Resources) {
        (isard_scene::networks::network::NetworkLayer::list(self), self)
    }

    fn stages(&self) -> Vec<(&DrawList, &dyn Resources)> {
        isard_scene::networks::network::NetworkLayer::stages(self)
            .into_iter()
            .map(|list| (list, self as &dyn Resources))
            .collect()
    }
}

/// Labels: their fades stepped to the frame's time, another frame asked while they fade
impl SceneLayer for isard_scene::cartography::symbols::SymbolLayer {
    fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
        isard_scene::cartography::symbols::SymbolLayer::prepare(self, frame, frame.now)
    }

    fn list(&self) -> (&DrawList, &dyn Resources) {
        (isard_scene::cartography::symbols::SymbolLayer::list(self), self)
    }
}

/// A vector tile layer of the scene's: its tiles drawn and kept (those kept the map may unload past its budget), its drape,
/// its blocks solid, its fills over the relief reading the relief's depth and picked on the CPU
impl LayerState for isard_scene::cartography::vectors::VectorLayer {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn held(&self) -> usize {
        self.bytes()
    }

    fn unloadable(&self, _frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        out.extend(
            self.kept()
                .map(|(node, tile)| (tile.drawn_in, tile.bytes(), (layer, node as usize))),
        );
    }

    // Its streaming lets go of the tile, freed once the source's tasks are told
    fn unload(&mut self, tile: usize) {
        self.streaming.unload(tile as u32);
    }

    fn pickable(&self) -> bool {
        self.draw
    }

    fn solid(&self) -> bool {
        isard_scene::cartography::vectors::VectorLayer::solid(self)
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        isard_scene::cartography::vectors::VectorLayer::wants_ground_depth(self, zoom)
    }

    fn pick_ground(&self, m: glam::DVec2, zoom: f64) -> Option<(Option<u32>, u32)> {
        isard_scene::cartography::vectors::VectorLayer::pick_fill(self, m, zoom).map(|(key, index)| (Some(key), index))
    }

    fn pick_nodes(&self) -> Option<isard_graphic_engine::renderer::picking::Nodes> {
        Some(self.pick_nodes.clone())
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// Vector tiles: listed, then their pieces' buffers written (`finish`); another frame asked while their fills of colors
/// of their own over the relief wait for the relief's ground. Their lines over the relief unsorted by their parts (a
/// backend sorting them, as wgpu through WebGPU, prepares the layer itself between the two)
impl SceneLayer for isard_scene::cartography::vectors::VectorLayer {
    fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
        if !isard_scene::cartography::vectors::VectorLayer::prepare(self, frame) {
            return false;
        }

        let waits = !self.varied.is_empty() && frame.images.ground_depth.is_none();

        self.finish(frame);
        waits
    }

    fn list(&self) -> (&DrawList, &dyn Resources) {
        (&self.list, self)
    }

    fn stages(&self) -> Vec<(&DrawList, &dyn Resources)> {
        isard_scene::cartography::vectors::VectorLayer::stages(self)
            .into_iter()
            .map(|list| (list, self as &dyn Resources))
            .collect()
    }
}

/// A custom layer of the scene's (an application's own WGSL): solid if its material is, picked, its preparation
/// writing its uniforms and listing its draw
impl LayerState for isard_scene::custom::CustomLayer {
    fn solid(&self) -> bool {
        isard_scene::custom::CustomLayer::solid(self)
    }

    fn pickable(&self) -> bool {
        isard_scene::custom::CustomLayer::pickable(self)
    }

    // Its frame is at the anchor's copy of the world nearest the view's center
    fn repeats(&self) -> bool {
        false
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A custom layer prepared from the frame alone: it asks for no other frame
impl SceneLayer for isard_scene::custom::CustomLayer {
    fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
        isard_scene::custom::CustomLayer::prepare(self, frame);

        false
    }

    fn list(&self) -> (&DrawList, &dyn Resources) {
        (isard_scene::custom::CustomLayer::list(self), self)
    }
}
