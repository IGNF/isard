//! What the layers share: how tiles load and show, what they get to prepare and encode a frame, what they do

use crate::render::Shared;
use crate::render::layers::ground::GroundLayer;
use crate::render::layers::raster::{RasterPass, ReliefLayer};
use crate::render::shared::grid::Grid;
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::streaming::budgets::Memory;
use isard_map::camera::{Camera, View};
use isard_map::map::layer::Layer as MapLayer;
use isard_map::map::update::FrameLoading;

/// What a point cloud says of its point picked: a JavaScript value for the page
#[cfg(target_arch = "wasm32")]
pub type PickDetail = wasm_bindgen::JsValue;
/// What a point cloud says of its point picked, natively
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
    pub relief: Option<(&'a ReliefLayer, f32)>,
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
    /// When the frame's uploads to the GPU stop (ms, `isard_system::platform::now`'s clock; `Map::uploads_until`)
    pub uploads_until: f64,
    /// The pages of the raster layer draped on this layer (`Layer::drape`), when it is on the map
    pub drape: Option<SourcePages<'a>>,
    /// How dark the night is (0 to 1: the layers' lights)
    pub night: f32,
    /// The solid scene's depth from the camera in a color (`engine::scene`), when a layer asks for it or the sun's
    /// shadows draw it: the page's custom layers' (the others bind the scene's `images.scene_depth`)
    #[cfg(target_arch = "wasm32")]
    pub scene_depth: Option<&'a wgpu::TextureView>,
    /// The same, as a described group binds it (`gpu::Image`)
    pub ground_image: Option<isard_rhi::memory::Object>,
    /// The solid scene's depth, as a described group binds it
    pub scene_image: Option<isard_rhi::memory::Object>,
    /// The canvas (device pixels)
    pub canvas: (u32, u32),
    /// An effect reads the features' ids this frame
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
            gpu: &*self.shared.memory,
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
    /// The view's group (0)
    pub view_group: &'a wgpu::BindGroup,
    /// The ground of the frame, to draw again
    pub ground: &'a RasterPass,
    /// The map's ground recorded so far this frame (`isard_map::map::Map::ground`)
    pub ground_drawn: &'a isard_graphic_engine::renderer::ground::Ground,
    /// The tile mesh
    pub grid: &'a Grid,
}

/// A layer the engine draws through wgpu itself, in place of a draw list: the page's own WebGPU drawing laid over the
/// frame (`CustomLayer`, `CanvasLayer`) and a ground layer's WGSL over the ground's tiles (`GroundLayer`). The map
/// holds it as any of its layers; the engine finds what it is by its type (`own`, `own_mut`) to prepare and draw it
pub trait OwnLayer {
    /// Writes its buffers and makes its targets for the frame; true while it still loads
    fn prepare(&mut self, frame: &Frame) -> bool;

    /// Records into the frame's pass what it draws, at its place among the layers
    fn encode(&self, _pass: &mut wgpu::RenderPass<'_>, _encode: &Encode) {}

    /// The page draws it, into targets of its own, with the frame's `view` (the engine's work so far submitted, the
    /// page submitting its own)
    fn draw_page(&self, _gpu: (&wgpu::Device, &wgpu::Queue), _view: &View) {}

    /// Records into a picking pass what it draws (a layer of the page it picks): each feature in `pick_color` of its
    /// number (`view.wgsl`; the view's group of `encode` carries the layer's ordinal). The pass's target is
    /// `render::PICK_FORMAT`, single sampled, its depth the frame's format
    fn encode_pick(&self, _pass: &mut wgpu::RenderPass<'_>, _encode: &Encode) {}
}

/// `layer` as the engine draws it itself, when it is one of the layers it does (`OwnLayer`)
#[must_use]
pub fn own(layer: &dyn MapLayer) -> Option<&dyn OwnLayer> {
    let layer = layer.as_any()?;

    #[cfg(target_arch = "wasm32")]
    {
        use crate::render::layers::custom::{CanvasLayer, CustomLayer};

        if let Some(custom) = layer.downcast_ref::<CustomLayer>() {
            return Some(custom);
        }
        if let Some(canvas) = layer.downcast_ref::<CanvasLayer>() {
            return Some(canvas);
        }
    }

    layer
        .downcast_ref::<GroundLayer>()
        .map(|ground| ground as &dyn OwnLayer)
}

/// `layer` as the engine draws it itself, to prepare
pub fn own_mut(layer: &mut dyn MapLayer) -> Option<&mut dyn OwnLayer> {
    let layer = layer.as_any_mut()?;

    #[cfg(target_arch = "wasm32")]
    {
        use crate::render::layers::custom::{CanvasLayer, CustomLayer};

        if layer.is::<CustomLayer>() {
            return layer
                .downcast_mut::<CustomLayer>()
                .map(|custom| custom as &mut dyn OwnLayer);
        }
        if layer.is::<CanvasLayer>() {
            return layer
                .downcast_mut::<CanvasLayer>()
                .map(|canvas| canvas as &mut dyn OwnLayer);
        }
    }

    layer
        .downcast_mut::<GroundLayer>()
        .map(|ground| ground as &mut dyn OwnLayer)
}
