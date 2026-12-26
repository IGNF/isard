//! What the layers share: how tiles load and show, what they get to prepare and encode a frame, what they do

use isard_map::camera::{Camera, View};
use isard_map::map::layer::Layer as MapLayer;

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
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(dead_code, reason = "read on the web only: by the layers the page draws itself")
)]
pub struct Frame<'a> {
    pub device: &'a wgpu::Device,
    /// The engine's camera (its size in CSS pixels)
    pub camera: &'a Camera,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The solid scene's depth from the camera in a color (`engine::scene`), when a layer asks for it or the sun's
    /// shadows draw it: the page's custom layers' (the others bind the scene's `images.scene_depth`)
    #[cfg(target_arch = "wasm32")]
    pub scene_depth: Option<&'a wgpu::TextureView>,
}

/// A layer the engine draws through wgpu itself, in place of a draw list: the page's own WebGPU drawing laid over the
/// frame (`CustomLayer`, `CanvasLayer`); none natively. The map
/// holds it as any of its layers; the engine finds what it is by its type (`own`, `own_mut`) to prepare and draw it
pub trait OwnLayer {
    /// Writes its buffers and makes its targets for the frame; true while it still loads
    fn prepare(&mut self, frame: &Frame) -> bool;

    /// Records into the frame's pass what it draws, at its place among the layers; `view_group`: the view's group (0)
    fn encode(&self, _pass: &mut wgpu::RenderPass<'_>, _view_group: &wgpu::BindGroup) {}

    /// The page draws it, into targets of its own, with the frame's `view` (the engine's work so far submitted, the
    /// page submitting its own)
    fn draw_page(&self, _gpu: (&wgpu::Device, &wgpu::Queue), _view: &View) {}

    /// Records into a picking pass what it draws (a layer of the page it picks): each feature in `pick_color` of its
    /// number (`view.wgsl`; `view_group` carries the layer's ordinal). The pass's target is
    /// `engine::shared::PICK_FORMAT`, single sampled, its depth the frame's format
    fn encode_pick(&self, _pass: &mut wgpu::RenderPass<'_>, _view_group: &wgpu::BindGroup) {}
}

/// `layer` as the engine draws it itself, when it is one of the layers it does (`OwnLayer`)
#[must_use]
pub fn own(layer: &dyn MapLayer) -> Option<&dyn OwnLayer> {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::custom::page_layers::{CanvasLayer, CustomLayer};

        let layer = layer.as_any()?;

        if let Some(custom) = layer.downcast_ref::<CustomLayer>() {
            return Some(custom);
        }

        layer
            .downcast_ref::<CanvasLayer>()
            .map(|canvas| canvas as &dyn OwnLayer)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = layer;

        None
    }
}

/// `layer` as the engine draws it itself, to prepare
pub fn own_mut(layer: &mut dyn MapLayer) -> Option<&mut dyn OwnLayer> {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::custom::page_layers::{CanvasLayer, CustomLayer};

        let layer = layer.as_any_mut()?;

        if layer.is::<CustomLayer>() {
            return layer
                .downcast_mut::<CustomLayer>()
                .map(|custom| custom as &mut dyn OwnLayer);
        }

        layer
            .downcast_mut::<CanvasLayer>()
            .map(|canvas| canvas as &mut dyn OwnLayer)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = layer;

        None
    }
}
