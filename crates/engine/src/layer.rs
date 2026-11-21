//! A layer as the engine holds it, without a GPU: what it tells of itself (solid, above the shadows, carrying its
//! ground, laid on the ground…), its loading (the tiles held, unloaded, cached) and what picking asks it on the CPU.
//! A renderer's layer adds its hooks over it (`isard-wgpu`'s `Layer: LayerState`): its preparation, its draws, its
//! passes
use isard_core::loading::Unloadable;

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

    /// Its feature at a Mercator position on the ground, for those picked on the CPU (fills), at `zoom`
    fn pick_ground(&self, _m: glam::DVec2, _zoom: f64) -> Option<u32> {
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
        self.list().passes.has(isard_core::draw::Pass::Pick)
    }

    fn solid(&self) -> bool {
        true
    }
}

/// A circle layer of the scene's: picked when its list takes part in picking
impl LayerState for isard_scene::data::circles::CircleLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(isard_core::draw::Pass::Pick)
    }
}
