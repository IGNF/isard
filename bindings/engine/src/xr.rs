//! Immersive sessions (`WebXR`, #185). Each eye's view is the frame's drawn as the camera's is (`ViewFrame::draw_view`),
//! into a texture of the eye's size, then laid at the eye's place in the session's target (`renderXrTexture`): the
//! texture of the session's projection layer (`XRGPUBinding`), a layer of its array an eye, kept in the GPU's memory
//! as a target the renderer draws into (`Renderer::draw_off_frame`). Nothing is encoded here.
//!
//! The map stands in the session's reference space (metres, y up, the viewer looking down -z) as `placement` sets it:
//! a point of the map (longitude, latitude, altitude) at the space's origin, `lift` metres above the floor, the bearing
//! `heading` in front of the viewer, `scale` map metres a metre of the room (1: the city round you; 1000: a kilometre
//! on a table).

use crate::engine::Engine;
use crate::engine::shared::Shared;
use glam::DMat4;
use isard_graphic_engine::renderer::draw::Pass;
use isard_graphic_engine::renderer::frame::nodes::Renderer;
use isard_graphic_engine::renderer::graph::{Drawn, Part, Target};
use isard_graphic_engine::renderer::immersive::LaidEye;
use isard_graphic_engine::renderer::material::EyeLayer;
use isard_graphic_engine::renderer::view::NO_CLIP;
use isard_layers::labels::placing::Placing;
use isard_layers::layered_map::frame::{ViewFrame, ViewHost};
use isard_map::camera::View;
use isard_map::camera::eyes::{eye_view, ray_vertices};
use isard_rhi::encode::Backend;
use isard_rhi::memory::Image;
use isard_rhi::wgpu::frame::Wgpu;
use wasm_bindgen::prelude::*;

/// Numbers an eye takes in `renderXrTexture`: its viewport (x, y, width, height, device pixels of the
/// layer), its projection (OpenGL's depth, -1 to 1) and its view (the inverse of its transform), column major
const EYE_NUMBERS: usize = 4 + 16 + 16;

/// What an immersive session draws with: the draws laying an eye into the session's layer, the eye's texture (made
/// again at another size)
#[derive(Default)]
pub struct Xr {
    laid: LaidEye,
    /// Its size, its view as the frame is drawn into it, its handle as the eye is laid from it
    eye: Option<((u32, u32), wgpu::TextureView, Image)>,
}

impl Xr {
    /// The eye's texture at `size`, in the canvas's format (the frame's pipelines draw into it)
    fn eye(
        &mut self,
        (device, shared): (&wgpu::Device, &Shared),
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
        if let Some((at, view, _)) = &self.eye
            && *at == size
        {
            return view.clone();
        }

        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("xr eye"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let image = shared.memory.keep_view(view.clone());

        self.eye = Some((size, view.clone(), image));

        view
    }

    /// Lays the eye drawn at `viewport` (x, y from the target's top left, width, height) of the layer `into.layer` of
    /// the session's `layers`, cleared first when `into.clear`, the controllers' `rays` over it: a pass of the
    /// renderer's off the frame (`view`: the eye's, which neither material reads)
    fn lay(
        &mut self,
        (renderer, backend): (&mut Renderer<Wgpu>, &Wgpu),
        (layers, into): (&Image, &EyeTarget),
        (view, viewport): (&View, [f32; 4]),
        rays: &[f32],
    ) -> Result<(), String> {
        let (_, _, image) = self.eye.as_ref().ok_or("no eye drawn")?;

        self.laid.prepare(backend.memory(), image, into.format, rays);
        renderer.draw_off_frame(
            backend,
            &[Drawn {
                view,
                off_camera: false,
                clip: NO_CLIP,
                target: Some(Target {
                    layer: into.layer,
                    load_colors: !into.clear,
                    viewport: Some(viewport),
                    ..Target::new(vec![layers], None)
                }),
                parts: vec![Part {
                    node: "eye",
                    pass: Pass::Offscreen,
                    lists: vec![self.laid.listed()],
                    copies: &[],
                }],
            }],
        )
    }
}

/// Where an eye is laid in the session's texture: its layer, the layer's format, whether the pass clears it first
struct EyeTarget {
    layer: u32,
    format: EyeLayer,
    clear: bool,
}

impl Engine {
    /// Draws each eye of `eyes` (`EYE_NUMBERS` each) into a texture of its size, then lays it at its viewport (from
    /// the top left) of its layer of the session's `layers` (`target`: of the eye's index), the controllers' `rays`
    /// over it. Whether tiles are still loading
    fn draw_eyes(
        &mut self,
        xr: &mut Xr,
        (eyes, placement, rays): (&[f64], [f64; 6], &[f64]),
        (layers, target): (&Image, impl Fn(usize) -> Option<EyeTarget>),
    ) -> bool {
        // The objects the layers gave back freed since the page's last frame, before the eyes are drawn: no list
        // names them once the layers make their lists again
        isard_rhi::memory::Gpu::release(&*self.shared.memory);

        let device = self.wgpu.device.device.clone();
        self.map_view.layered.map.nav.update_views();
        let base = self.map_view.layered.map.nav.view.clone();
        let (css_width, css_height) = (
            self.map_view.layered.map.nav.camera.width,
            self.map_view.layered.map.nav.camera.height,
        );
        let mut loading = false;

        // The frame's steps (`renderer::frame::frame`), each run once: the first eye's view selects the tiles, which are
        // then uploaded and the labels placed; the second selects the relief's and the raster layers' its own edge
        // wants, among those there
        let mut frame = ViewFrame::new(&mut *self);

        frame.receive_tiles();
        for (k, eye) in eyes.as_chunks::<EYE_NUMBERS>().0.iter().enumerate() {
            let Some(target) = target(k) else {
                continue;
            };
            let [x, y, w, h] = [eye[0], eye[1], eye[2], eye[3]];
            let matrix = |at: usize| DMat4::from_cols_slice(&eye[at..at + 16]);
            let size = (w.max(1.0) as u32, h.max(1.0) as u32);
            let engine = &mut *frame.host;
            let pixel_ratio = engine.map_view.pixel_ratio;
            let eye_texture = xr.eye((&device, &engine.shared), size, engine.wgpu.device.config.format);
            let view = eye_view(&base, (matrix(4), matrix(20)), placement, h / pixel_ratio);
            let rays = ray_vertices((matrix(4), matrix(20)), rays);

            // The eye's size as the camera's while it is drawn (the labels placed, the tiles sized on it)
            let camera = &mut engine.map_view.layered.map.nav.camera;

            (camera.width, camera.height) = (w / pixel_ratio, h / pixel_ratio);

            let now = frame.host.now();

            if k == 0
                && let Some(at) = frame.stream_vector_tiles(&view, now)
            {
                frame.host.wake_at(at);
            }
            frame.stream_layers(&view, now);
            if k == 0 {
                isard_graphic_engine::renderer::frame::upload(&mut frame);
                // The glyphs' atlas not taken: the eyes are drawn all the same
                if let Err(error) = frame.place_labels_for(&view, Placing::Eye) {
                    isard_system::platform::error(&format!("the labels not placed: {error}"));
                }
            }
            match frame.draw_view(&view, size, Some(&eye_texture)) {
                Ok(still) => loading |= still,
                // A target the GPU does not make: this eye keeps what it showed, the session goes on
                Err(error) => {
                    isard_system::platform::error(&format!("an eye not drawn: {error}"));
                    continue;
                }
            }

            let laid = xr.lay(
                (&mut frame.host.map_view.renderer.borrow_mut(), &frame.host.wgpu),
                (layers, &target),
                (&view, [x as f32, y as f32, w as f32, h as f32]),
                &rays,
            );

            if let Err(error) = laid {
                isard_system::platform::error(&format!("an eye not laid into the session's layer: {error}"));
            }
        }
        self.map_view.frame_drawn();
        self.map_view.layered.map.tiles_loading = loading;
        (
            self.map_view.layered.map.nav.camera.width,
            self.map_view.layered.map.nav.camera.height,
        ) = (css_width, css_height);

        loading
    }
}

#[wasm_bindgen]
impl Engine {
    /// Draws an immersive session's frame into the texture of its projection layer (`texture`, the `GPUTexture` an
    /// `XRGPUBinding` gives: `width` × `height` device pixels, `layers` layers, of `format`, e.g. `"rgba8unorm"`): each
    /// eye of `eyes` (`EYE_NUMBERS` each: its viewport from the top left, its projection with OpenGL's depth, its view)
    /// into the layer `eye_layers` gives it, the map placed by `placement` (longitude, latitude, altitude, scale,
    /// heading, lift; see `engine::xr`), the controllers' `rays` over it (`isard_map::camera::eyes::ray_vertices`:
    /// origin, end, whether on the ground). Whether tiles are still loading. Through WebGPU only (its device the binding's)
    #[wasm_bindgen(js_name = renderXrTexture)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: the layer's texture as WebXR gives it"
    )]
    pub fn render_xr_texture(
        &mut self,
        texture: wgpu::webgpu::GpuTexture,
        format: &str,
        width: u32,
        height: u32,
        layers: u32,
        eyes: &[f64],
        eye_layers: &[u32],
        placement: &[f64],
        rays: &[f64],
    ) -> bool {
        let Ok(placement) = <[f64; 6]>::try_from(placement) else {
            return false;
        };
        // The color formats a projection layer may have
        let (format, eye_layer) = match format {
            "rgba8unorm" => (wgpu::TextureFormat::Rgba8Unorm, EyeLayer::Rgba8),
            "bgra8unorm" => (wgpu::TextureFormat::Bgra8Unorm, EyeLayer::Bgra8),
            "rgba16float" => (wgpu::TextureFormat::Rgba16Float, EyeLayer::Rgba16Float),
            _ => return false,
        };

        if self.wgpu.device.device.as_webgpu().is_none() {
            return false;
        }

        // Of the binding's device, as WebXR made it: alive through the session's frame, whose commands are submitted
        // within it; never destroyed by wgpu
        let texture = self.wgpu.device.device.create_texture_from_webgpu_handle(
            texture,
            &wgpu::TextureDescriptor {
                label: Some("xr layer"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: layers.max(1),
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            None,
        );
        // Kept in the memory while its eyes are laid: let go with its handle, at the next frame
        let layers = self.shared.memory.keep_image(texture);
        let mut xr = self.xr.take().unwrap_or_default();
        // Each eye into its layer, cleared by the first eye laid in it
        let target = |k: usize| {
            let layer = *eye_layers.get(k)?;

            Some(EyeTarget {
                layer,
                format: eye_layer,
                clear: !eye_layers[..k].contains(&layer),
            })
        };
        let loading = self.draw_eyes(&mut xr, (eyes, placement, rays), (&layers, target));

        self.xr = Some(xr);

        loading
    }

    /// Lets go of the immersive session's textures, once it is over
    #[wasm_bindgen(js_name = endXr)]
    pub fn end_xr(&mut self) {
        self.xr = None;
    }
}
