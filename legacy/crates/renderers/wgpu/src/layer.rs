//! What the layers share: how tiles load and show, what they get to prepare and encode a frame, what they do

pub use crate::engine::{FramePass, PassTimes};
/// A layer of this crate wrapping a layer of `isard-layers` (`$field`: its field holding it) with what the page's
/// engine adds (a sorting, a page's callback, a loading): what it tells the map of itself is what the layer inside
/// tells (`isard_map::map::layer::Layer`), its update and its lists apart, which are the wrapper's own
macro_rules! delegate_state {
    ($wrapper:ty, $field:tt) => {
        impl isard_map::map::layer::Layer for $wrapper {
            fn commit_placement(&mut self) {
                self.$field.commit_placement();
            }

            fn forget_placement(&mut self) {
                self.$field.forget_placement();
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

            fn overlaid(
                &self,
                zoom: f64,
                bearing: f64,
                relief: bool,
            ) -> Option<isard_graphic_engine::renderer::draping::Overlaid> {
                // The scene layer's as a layer of the map: on flat ground a fill or line layer draws into no page
                isard_map::map::layer::Layer::overlaid(&self.$field, zoom, bearing, relief)
            }

            fn take_pages(&mut self, pages: Option<&isard_graphic_engine::renderer::draping::ComposedPages>) {
                isard_map::map::layer::Layer::take_pages(&mut self.$field, pages);
            }

            fn cuts_with_polygons(&self) -> bool {
                self.$field.cuts_with_polygons()
            }

            fn polygons_to_come(&self) -> Option<Vec<(glam::DVec2, glam::DVec2)>> {
                self.$field.polygons_to_come()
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
                out: &mut Vec<isard_graphic_engine::streaming::budgets::Unloadable<(usize, usize)>>,
            ) {
                self.$field.unloadable(frame, layer, out);
            }

            fn unload(&mut self, tile: usize) {
                self.$field.unload(tile);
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

            fn forget(&mut self, id: u32) {
                self.$field.forget(id);
            }

            fn pickable(&self) -> bool {
                self.$field.pickable()
            }

            fn drape(&self) -> Option<u32> {
                self.$field.drape()
            }

            fn set_drape(&mut self, drape: Option<isard_graphic_engine::renderer::overlay::DrapeStyle>) {
                self.$field.set_drape(drape);
            }
        }
    };
}

pub(crate) use delegate_state;

use crate::render::Shared;
use crate::render::draw::{self, Encoder};
use crate::render::layers::raster::{RasterLayer, RasterPass};
use crate::render::shared::grid::Grid;
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Resources};
use isard_graphic_engine::renderer::encode::StencilUse;
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::streaming::budgets::Memory;
use isard_map::camera::{Camera, View};
use isard_map::map::layer::Layer as MapLayer;
use isard_map::map::update::FrameLoading;
use std::any::Any;

/// What a layer says of a feature picked (`Layer::describe_pick`): a JavaScript value for the page
#[cfg(target_arch = "wasm32")]
pub type PickDetail = wasm_bindgen::JsValue;
/// What a layer says of a feature picked (`Layer::describe_pick`), natively: a point cloud's point
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub enum PickDetail {
    /// A point of a point cloud (`pointCloudFeature`)
    Point(isard_layers::lidar::pick::PointCloudPoint),
}

/// How tiles load and show: the engine's (`isard_graphic_engine::streaming::budgets::LoadingProfile`)
pub use isard_graphic_engine::streaming::budgets::LoadingProfile as Loading;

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
    /// The map's ground recorded so far this frame (`isard_map::map::Map::ground`)
    pub ground_drawn: &'a isard_graphic_engine::renderer::ground::Ground,
    /// The frame's view
    pub view: &'a View,
    /// The sun's view (its shadow map's), with a sun or a night (`setSun`): what casts a shadow seen
    pub sun: Option<&'a View>,
    /// The relief: its elevation source and vertical exaggeration; None on flat ground
    pub relief: Option<(&'a RasterLayer, f32)>,
    /// What the layers over the ground share
    pub shared: &'a Shared,
    /// The glyph and icon atlases of the symbol layers and patterns
    pub atlases: &'a isard_graphic_engine::renderer::glyph_atlas::Atlases,
    /// Fog of the atmosphere: color and range (see `Atmosphere::fog`)
    pub fog: Option<([f32; 3], [f32; 2])>,
    /// The frame's number
    pub number: u64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The destination of a camera flight with its generation (`Navigation::preload_view`): the 3D Tiles load its
    /// tiles in advance while the camera flies there, those of the views on the way only to cover
    pub flight: Option<(u64, &'a View)>,
    /// The highest ground of the relief under each tile (`Navigation::relief_tops`)
    pub relief_tops: &'a isard_map::camera::tiles::ReliefTops,
    /// How tiles load and show
    pub loading: Loading,
    /// What the layers' tiles hold on the GPU, and their budget (`isard_map::map::update::keep_to_budget`)
    pub memory: Memory,
    /// When the frame's uploads to the GPU stop (ms, `host::now`'s clock; `Map::uploads_until`)
    pub uploads_until: f64,
    /// The pages of the raster layer draped on this layer (`Layer::drape`), when it is on the map
    pub drape: Option<SourcePages<'a>>,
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
    pub ground_image: Option<isard_rhi::memory::Object>,
    /// The solid scene's depth, as a described group binds it
    pub scene_image: Option<isard_rhi::memory::Object>,
    /// The canvas (device pixels)
    pub canvas: (u32, u32),
    /// An effect reads the features' ids this frame (`Layer::encode_ids`)
    pub effect_ids: bool,
}

impl Frame<'_> {
    /// What the map tells a layer updating itself besides the frame (`isard_map::map::update::FrameLoading`)
    #[must_use]
    pub const fn loading(&self) -> FrameLoading<'_> {
        FrameLoading {
            number: self.number,
            moving: self.moving,
            flight: self.flight,
            loading: self.loading,
            memory: self.memory,
            uploads_until: self.uploads_until,
            relief_tops: self.relief_tops,
        }
    }

    /// The frame as the scene's layers prepare it (`isard_layers::Frame`): no GPU object but the memory's port
    #[must_use]
    pub fn scene(&self) -> isard_layers::Frame<'_> {
        isard_layers::Frame {
            gpu: &self.shared.memory,
            camera: isard_map::camera::visible::layer_camera(self.camera, self.view),
            view: self.view,
            sun: self.sun,
            pixel_ratio: self.pixel_ratio,
            relief: self
                .relief
                .and_then(|(source, exaggeration)| isard_map::ground::frame_relief(source, exaggeration)),
            drape: self.drape,
            night: self.night,
            canvas: self.canvas,
            effect_ids: self.effect_ids,
            now: isard_system::platform::now(),
            float_targets: self.shared.float_targets,
            images: isard_graphic_engine::renderer::frame::FrameImages {
                icons: self.atlases.icons.bound(),
                glyphs: self.atlases.glyphs.bound(),
                ground_depth: self.ground_image,
                scene_depth: self.scene_image,
            },
        }
    }
}

/// What a layer gets to encode its draws into the frame's pass
#[derive(Clone, Copy)]
pub struct Encode<'a> {
    pub view: &'a View,
    /// The view's group (0), and its uniforms as the draw lists' groups bind them
    pub view_group: &'a wgpu::BindGroup,
    pub view_uniforms: &'a isard_rhi::memory::Buffer,
    /// The size of the pass's target (device pixels): its scissor's whole
    pub size: (u32, u32),
    /// The ground of the frame, to draw again
    pub ground: &'a RasterPass,
    /// The map's ground recorded so far this frame (`isard_map::map::Map::ground`)
    pub ground_drawn: &'a isard_graphic_engine::renderer::ground::Ground,
    /// The tile mesh
    pub grid: &'a Grid,
    /// A clipping volume cuts the 3D layers: their pipelines' variants cut by it (`Material::clipped`, `Kernel::clipped`)
    pub clipped: bool,
    /// What the layers share: the draw lists' materials (`render::draw::Materials`)
    pub shared: &'a Shared,
}

/// A layer drawn over the ground. Its frame comes in two halves: `prepare` loads what the view needs and writes its
/// buffers (every layer's before the pass), `encode` records its draws into the frame's pass, in the layers' order. A
/// layer whose `prepare` makes a draw list (`draws`) encodes nothing itself: the backend encodes its list in each pass
/// it takes part in (`render::draw::encode`, the defaults of `encode`, `encode_depth`, `encode_lights`, `encode_pick`)
pub trait Layer: Any + MapLayer {
    /// Its draw list of the frame and its resources as the core describes them, when it draws from them alone (none of
    /// its hooks its own): the scene's list the frame graph walks (`isard_graphic_engine::renderer::frame::walk`), as any backend draws
    /// it; None: the backend's part, a placeholder in its place (`Engine::placeholders`)
    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        None
    }

    /// Its lists drawn off the frame before its own (`scene_draws`), in order, each into its target
    /// (`Resources::offscreen`): a network's heat map, its lines then its blur
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Vec::new()
    }

    /// Its dispatches of the frame and what their handles name (`isard_graphic_engine::renderer::compute`), run in one compute pass
    /// before anything is drawn off the frame: a 3D Tiles layer's splats sorted and projected
    fn scene_dispatches(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::compute::DispatchList,
        &dyn isard_graphic_engine::renderer::compute::Dispatched,
    )> {
        None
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

    /// Encodes its list into `pass` (a pass of its own, its stencil never cleared) in `at`
    fn encode_in(&self, pass: &mut wgpu::RenderPass<'_>, at: Pass, encode: &Encode) {
        if let Some(draws) = self.draws() {
            let into = Encoder {
                pass,
                stencil: &mut StencilUse::default(),
                clear: None,
                size: encode.size,
            };

            draw::encode(into, draws, at, encode);
        }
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
        self.encode_in(pass, Pass::Depth, encode);
    }

    /// The page draws it, into targets of its own, with the frame's `view` (the engine's work so far submitted, the
    /// page submitting its own)
    fn draw_page(&self, _gpu: (&wgpu::Device, &wgpu::Queue), _view: &View) {}

    /// Its lights at night (`night`: how dark, 0 to 1), added to the frame once the night has darkened it, before the
    /// labels: lit windows, glowing streets; depth tested against the frame, blended additively
    fn encode_lights(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, _night: f32) {
        self.encode_in(pass, Pass::Lights, encode);
    }

    /// Records its draws into a picking pass: each feature in `pick_color` of its number (`view.wgsl`; the view's
    /// group of `encode` carries the layer's ordinal). The pass's target is `render::PICK_FORMAT`, single sampled, its
    /// depth the frame's format
    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        self.encode_in(pass, Pass::Pick, encode);
    }

    /// Records its draws into the features' ids the effects read: a picking pass over the whole canvas. Its picking
    /// draws, and what the picking tests on the CPU instead (`pick_ground`: the fills)
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        self.encode_pick(pass, encode);
    }

    /// Where the data of its feature picked (`hit`) lies on the GPU, to read back once picked (a point cloud's point:
    /// its vertex in its node's buffer): the buffer, the offset and the size (bytes, multiples of 4)
    fn pick_bytes(
        &self,
        _hit: &isard_graphic_engine::renderer::picking::Hit,
        _shared: &crate::render::Shared,
    ) -> Option<(wgpu::Buffer, u64, u64)> {
        None
    }

    /// What those bytes say of its feature picked (a point cloud's point: `pointCloudFeature`)
    fn describe_pick(&self, _hit: &isard_graphic_engine::renderer::picking::Hit, _bytes: &[u8]) -> Option<PickDetail> {
        None
    }
}

/// Records a layer's list into the frame's pass, the stencil prepared for its materials' steps (the frame's, kept
/// between its layers: `isard_graphic_engine::renderer::encode::StencilUse`)
pub fn encode_list(pass: &mut FramePass<'_>, draws: (&DrawList, &dyn Resources), encode: &Encode) {
    let (render, stencil, clear) = pass.parts();
    let into = Encoder {
        pass: render,
        stencil,
        clear: Some(clear),
        size: encode.size,
    };

    draw::encode(into, draws, Pass::Color, encode);
}
