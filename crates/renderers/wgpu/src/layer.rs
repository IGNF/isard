//! What the layers share: how tiles load and show, what they get to prepare and encode a frame, what they do

pub use crate::engine::{FramePass, PassTimes};
use crate::render::Shared;
use crate::render::draw::{self, Resources};
use crate::render::layers::raster::{RasterPass, RasterSource};
use crate::render::layers::symbols::{GlyphAtlas, IconAtlas};
use crate::render::shared::grid::Grid;
use isard_core::draw::{DrawList, Pass};
use isard_core::view::camera::{Camera, View};
pub use isard_engine::layer::LayerState;
use isard_engine::loading::Memory;
use std::any::Any;

/// What a layer says of a feature picked (`Layer::describe_pick`): a JavaScript value for the page
#[cfg(target_arch = "wasm32")]
pub type PickDetail = wasm_bindgen::JsValue;
/// What a layer says of a feature picked (`Layer::describe_pick`), natively: a point cloud's point
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub enum PickDetail {
    /// A point of a point cloud (`pointCloudPoint`)
    Point(crate::render::layers::points::copc::PointCloudPoint),
}

/// How tiles load and show: the engine's two profiles
#[derive(Clone, Copy, Debug)]
pub struct Loading {
    /// New tiles fade in over their stand-in during this time (ms); 0: they show at once
    pub fade_ms: f64,
    /// During a camera flight, the rasters' levels flown through are skipped (Cesium's skip LOD; the 3D Tiles' always)
    pub skip_levels_in_flight: bool,
    /// While the camera moves, covered tiles off the screen center wait (foveated loading)
    pub defer_off_center: bool,
    /// Time spent uploading arrived tiles to the GPU per frame and layer (ms; at least one tile)
    pub upload_budget_ms: f64,
    /// Requests in flight per raster layer at most
    pub raster_requests: usize,
    /// Requests in flight per 3D Tiles layer at most
    pub mesh_requests: usize,
}

impl Loading {
    /// Everything visible loads and shows as soon as it arrives (the default)
    pub const IMMEDIATE: Self = Self {
        fade_ms: 0.0,
        skip_levels_in_flight: false,
        defer_off_center: false,
        upload_budget_ms: 8.0,
        raster_requests: 24,
        mesh_requests: 20,
    };
    /// Fewer downloads while moving, tiles fading in: smoother on slow networks and GPUs
    pub const SMOOTH: Self = Self {
        fade_ms: 200.0,
        skip_levels_in_flight: true,
        defer_off_center: true,
        upload_budget_ms: 3.0,
        raster_requests: 16,
        mesh_requests: 12,
    };
}

/// What a layer gets to prepare a frame
pub struct Frame<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    /// The layout of the view's group (0), shared by the pipelines
    pub view_layout: &'a wgpu::BindGroupLayout,
    /// The engine's camera (its size in CSS pixels)
    pub camera: &'a Camera,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The ground recorded so far this frame: its tiles can be drawn again (`RasterPass::ground_runs`)
    pub ground: &'a RasterPass,
    /// The frame's view
    pub view: &'a View,
    /// The sun's view (its shadow map's), with a sun or a night (`setSun`): what casts a shadow seen
    pub sun: Option<&'a View>,
    /// The relief: its elevation source and vertical exaggeration; None on flat ground
    pub relief: Option<(&'a RasterSource, f32)>,
    /// What the layers over the ground share
    pub shared: &'a Shared,
    /// The glyph and icon atlases of the symbol layers, once the page gave them
    pub glyphs: Option<&'a GlyphAtlas>,
    pub icons: Option<&'a IconAtlas>,
    /// Fog of the atmosphere: color and range (see `Atmosphere::fog`)
    pub fog: Option<([f32; 3], [f32; 2])>,
    /// The frame's number
    pub number: u64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The destination of a camera flight, while the camera flies there (`preload`): the 3D Tiles load its tiles in
    /// advance, those of the views on the way only to cover (the rasters skip those levels with
    /// `Loading::skip_levels_in_flight` only)
    pub flight: Option<&'a View>,
    /// How tiles load and show
    pub loading: Loading,
    /// What the layers' tiles hold on the GPU, and their budget (`Engine::keep_to_budget`)
    pub memory: Memory,
    /// The budget of the tiles kept on the CPU as decoded (bytes, `Engine::keep_cache_to_budget`): 0, none kept
    pub tiles_cache: usize,
    /// The raster layer draped on this layer (`Layer::drape`), when it is on the map
    pub drape: Option<&'a RasterSource>,
    /// How dark the night is (0 to 1: the layers' lights, `Layer::encode_lights`)
    pub night: f32,
    /// The solid scene's depth from the camera in a color (`engine::scene`), when a layer asks for it or the sun's
    /// shadows draw it: the page's custom layers' (the others bind the scene's `images.scene_depth`)
    #[cfg(target_arch = "wasm32")]
    pub scene_depth: Option<&'a wgpu::TextureView>,
    /// The relief's ground alone from the camera in a color (`engine::scene`), in relief when a layer asks for it
    /// (`Layer::wants_ground_depth`)
    pub ground_depth: Option<&'a wgpu::TextureView>,
    /// The same, as a described group binds it (`gpu::Image`)
    pub ground_image: Option<isard_core::draw::gpu::Object>,
    /// The solid scene's depth, as a described group binds it
    pub scene_image: Option<isard_core::draw::gpu::Object>,
    /// The canvas (device pixels)
    pub canvas: (u32, u32),
    /// An effect reads the features' ids this frame (`Layer::encode_ids`)
    pub effect_ids: bool,
}

impl Frame<'_> {
    /// The frame as the scene's layers prepare it (`isard_scene::Frame`): no GPU object but the memory's port
    #[must_use]
    pub fn scene(&self) -> isard_scene::Frame<'_> {
        isard_scene::Frame {
            gpu: &self.shared.memory,
            camera: self.camera,
            view: self.view,
            sun: self.sun,
            pixel_ratio: self.pixel_ratio,
            relief: self
                .relief
                .map(|(source, exaggeration)| (source as &dyn isard_core::draw::overlay::TilePool, exaggeration)),
            drape: self
                .drape
                .map(|source| source as &dyn isard_core::draw::overlay::TilePool),
            night: self.night,
            canvas: self.canvas,
            effect_ids: self.effect_ids,
            now: crate::host::now(),
            float_targets: self.shared.float_targets,
            images: isard_scene::Images {
                icons: self.icons.map(IconAtlas::bound),
                glyphs: self.glyphs.map(GlyphAtlas::bound),
                ground_depth: self.ground_image,
                scene_depth: self.scene_image,
            },
        }
    }
}

/// What a layer gets to encode its draws into the frame's pass
pub struct Encode<'a> {
    pub view: &'a View,
    /// The view's group (0)
    pub view_group: &'a wgpu::BindGroup,
    /// The ground of the frame, to draw again
    pub ground: &'a RasterPass,
    /// The tile mesh
    pub grid: &'a Grid,
    /// A clipping volume cuts the 3D layers: their pipelines' variants cut by it (`render::Clippable`)
    pub clipped: bool,
    /// What the layers share: the draw lists' materials (`render::draw::Materials`)
    pub shared: &'a Shared,
}

/// A layer drawn over the ground. Its frame comes in two halves: `prepare` loads what the view needs and writes its
/// buffers (every layer's before the pass), `encode` records its draws into the frame's pass, in the layers' order. A
/// layer whose `prepare` makes a draw list (`draws`) encodes nothing itself: the backend encodes its list in each pass
/// it takes part in (`render::draw::encode`, the defaults of `encode`, `encode_depth`, `encode_lights`, `encode_pick`)
pub trait Layer: Any + LayerState {
    /// Its draw list of the frame and its resources as the core describes them, when it draws from them alone (none of
    /// its hooks its own): the scene's list the frame graph walks (`isard_scene::graph::walk`), as any backend draws
    /// it; None: the backend's part, a placeholder in its place (`Engine::placeholders`)
    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_core::draw::Resources)> {
        None
    }

    /// Its lists drawn off the frame before its own (`scene_draws`), in order, each into its target
    /// (`Resources::offscreen`): a network's heat map, its lines then its blur
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_core::draw::Resources)> {
        Vec::new()
    }

    /// Its dispatches of the frame and what their handles name (`isard_core::draw::compute`), run in one compute pass
    /// before anything is drawn off the frame: a 3D Tiles layer's splats sorted and projected (WebGPU, natively)
    #[cfg(not(feature = "webgl"))]
    fn scene_dispatches(
        &self,
    ) -> Option<(
        &isard_core::draw::compute::DispatchList,
        &dyn isard_core::draw::compute::Dispatched,
    )> {
        None
    }

    /// Places its labels before the frame is prepared, from the top layer down, against the `grid` the layers above
    /// left (`full`: worked out anew, else the labels shown following the camera); whether it waits for a frame
    fn place(
        &mut self,
        _frame: &Frame,
        _grid: &mut isard_core::cartography::symbols::collision::Grid,
        _full: bool,
    ) -> bool {
        false
    }

    /// Goes on with a placement of its labels worked out over several frames while the camera moves (`place`
    /// following the camera with the last one meanwhile), for `at` (the camera and view of the frame it started in),
    /// against the `grid` the layers above left, until `stop` says the time is up; whether it is whole
    fn place_step(
        &mut self,
        _frame: &Frame,
        _at: (&isard_core::view::camera::Camera, &isard_core::view::camera::View),
        _grid: &mut isard_core::cartography::symbols::collision::Grid,
        _stop: &mut dyn FnMut() -> bool,
    ) -> bool {
        true
    }

    /// Loads what the view needs and writes its buffers; true while content is still loading (a new frame will be
    /// asked through `redraw`)
    fn prepare(&mut self, frame: &Frame) -> bool;

    /// Records what it draws off the frame, before the frame's pass: a target it lays over the frame in `encode`; each
    /// pass with its timestamps from `times` (a timed frame)
    fn offscreen(&self, _encoder: &mut wgpu::CommandEncoder, _encode: &Encode, _times: &mut PassTimes<'_, '_>) {}

    /// Its draw list of the frame (`prepare`'s) and what its handles name on the GPU; None: it encodes its own draws
    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        None
    }

    /// Records its draws into the frame's pass, the stencil prepared for its materials' steps: a reference of its own
    /// for each pixel drawn once (`Stencil::Once`: a translucent line's joins), a clear one to count in
    /// (`Stencil::Count`), a clear one left with its values (`Stencil::Level`: the 3D tiles' levels)
    fn encode(&self, pass: &mut FramePass<'_>, encode: &Encode) {
        if let Some(draws) = self.draws() {
            encode_list(pass, draws, encode);
        }
    }

    /// Records its solid surfaces' depth (blocks, meshes, models) into a scene's depth (`engine::scene`: the sun's map,
    /// the camera's, a probe's, a viewshed's cube): the view's group of `encode` is the camera's or another sharing its
    /// local frame (`off_camera()` in WGSL), what is drawn is what the frame selected. The pass has no color, its depth
    /// the frame's format, single sampled (`render::depth_pipeline`)
    fn encode_depth(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if let Some(draws) = self.draws() {
            draw::encode(pass, draws, Pass::Depth, encode);
        }
    }

    /// The page draws it, into targets of its own, with the frame's `view` (the engine's work so far submitted, the
    /// page submitting its own)
    fn draw_page(&self, _gpu: (&wgpu::Device, &wgpu::Queue), _view: &View) {}

    /// Its lights at night (`night`: how dark, 0 to 1), added to the frame once the night has darkened it, before the
    /// labels: lit windows, glowing streets; depth tested against the frame, blended additively
    fn encode_lights(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, _night: f32) {
        if let Some(draws) = self.draws() {
            draw::encode(pass, draws, Pass::Lights, encode);
        }
    }

    /// Records its draws into a picking pass: each feature in `pick_color` of its number (`view.wgsl`; the view's
    /// group of `encode` carries the layer's ordinal). The pass's target is `render::PICK_FORMAT`, single sampled, its
    /// depth the frame's format
    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if let Some(draws) = self.draws() {
            draw::encode(pass, draws, Pass::Pick, encode);
        }
    }

    /// Records its draws into the features' ids the effects read: a picking pass over the whole canvas. Its picking
    /// draws, and what the picking tests on the CPU instead (`pick_ground`: the fills)
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        self.encode_pick(pass, encode);
    }

    /// Where the data of its feature `index` picked lies on the GPU, to read back once picked (a point cloud's point:
    /// its vertex in its node's buffer): the buffer, the offset and the size (bytes, multiples of 4)
    fn pick_bytes(&self, _index: u32, _shared: &crate::render::Shared) -> Option<(wgpu::Buffer, u64, u64)> {
        None
    }

    /// What those bytes say of its feature `index` (a point cloud's point: `pointCloudPoint`)
    fn describe_pick(&self, _index: u32, _bytes: &[u8]) -> Option<PickDetail> {
        None
    }
}

/// Records a layer's list into the frame's pass, the stencil prepared for its materials' steps: a reference of its own
/// for each pixel drawn once (`Stencil::Once`: a translucent line's joins), a clear one to count in
/// (`Stencil::Count`), a clear one left with its values (`Stencil::Level`: the 3D tiles' levels, each draw its own)
pub fn encode_list(pass: &mut FramePass<'_>, (list, resources): (&DrawList, &dyn Resources), encode: &Encode) {
    use isard_core::draw::material::Stencil;

    // A layer leaving its levels in the stencil (the 3D Tiles): the stencil its own
    if list.runs().any(|(material, _)| {
        material
            .steps(Pass::Color)
            .iter()
            .any(|step| matches!(step.stencil, Stencil::Level | Stencil::Leveled))
    }) {
        pass.own_stencil();
    }

    let mut start = 0;

    // Each run its stencil prepared (as Metal's): a count from a clear stencil, each pixel blended once with a
    // reference of its own
    for (material, draws) in list.runs() {
        let end = start + draws.len();
        let steps = material.steps(Pass::Color);

        if steps.iter().any(|step| step.stencil == Stencil::Count) {
            pass.clear_stencil();
        }

        let reference = if steps.iter().any(|step| step.stencil == Stencil::Once) {
            pass.stencil_reference()
        } else {
            0
        };
        let render = pass.render();

        render.set_stencil_reference(reference);
        draw::encode_part(render, (list, resources), start..end, Pass::Color, encode);
        start = end;
    }
}
