//! Immersive sessions (`WebXR`, #185). Each eye's view is the frame's drawn as the camera's is (`ViewFrame::draw_view`),
//! into a texture of the eye's size, then laid at the eye's place in the session's target (`renderXrTexture`): the
//! texture of the session's projection layer (`XRGPUBinding`), a layer of its array an eye, wrapped as a wgpu texture.
//!
//! The map stands in the session's reference space (metres, y up, the viewer looking down -z) as `placement` sets it:
//! a point of the map (longitude, latitude, altitude) at the space's origin, `lift` metres above the floor, its north
//! turned by `heading`, `scale` map metres a metre of the room (1: the city round you; 1000: a kilometre on a table).

use crate::engine::Engine;
use crate::engine::shared::Shared;
use glam::DMat4;
use isard_graphic_engine::renderer::draw::Pass;
use isard_graphic_engine::renderer::encode::{Encoding, MaterialPipelines, StencilUse, encode_list};
use isard_graphic_engine::renderer::immersive::LaidEye;
use isard_graphic_engine::renderer::material::EyeLayer;
use isard_layers::labels::placing::Placing;
use isard_layers::layered_map::frame::ViewFrame;
use isard_layers::layered_map::host::LayersHost;
use isard_map::camera::eyes::{eye_view, ray_vertices};
use isard_rhi::memory::{Buffer, Gpu, Image};
use isard_rhi::wgpu::encode::WgpuPass;
use wasm_bindgen::prelude::*;

/// Numbers an eye takes in `renderXrTexture`: its viewport (x, y, width, height, device pixels of the
/// layer), its projection (OpenGL's depth, -1 to 1) and its view (the inverse of its transform), column major
const EYE_NUMBERS: usize = 4 + 16 + 16;

/// What an immersive session draws with: the draws laying an eye into the session's layer, the eye's texture (made
/// again at another size)
pub struct Xr {
    laid: LaidEye,
    /// What a list is encoded with for the materials reading a view: the eye's and its rays' read none
    view: Buffer,
    /// The pipelines of the eye's two materials, which no frame draws: made with the first eye laid
    pipelines: MaterialPipelines<isard_rhi::wgpu::encode::WgpuPipelines>,
    eye: Option<((u32, u32), wgpu::TextureView, Image)>,
}

impl Xr {
    fn new(memory: &dyn Gpu) -> Self {
        Self {
            laid: LaidEye::default(),
            view: memory.uniforms(16),
            pipelines: MaterialPipelines::default(),
            eye: None,
        }
    }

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
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let image = shared.memory.keep_view(view.clone());

        self.eye = Some((size, view.clone(), image));

        view
    }

    /// Lays the eye drawn at `viewport` (x, y from the target's top left, width, height) of the target, cleared first
    /// with `clear`, the controllers' `rays` over it
    fn lay(
        &mut self,
        (shared, encoder): (&Shared, &mut wgpu::CommandEncoder),
        target: &Target,
        [x, y, w, h]: [f32; 4],
        rays: &[f32],
    ) -> Result<(), String> {
        let (size, _, image) = self.eye.as_ref().ok_or("no eye drawn")?;

        self.laid.prepare(&*shared.memory, image, target.format, rays);

        let listed = self.laid.listed();
        let pipelines = &mut self.pipelines;

        for (material, _) in listed.list.runs() {
            pipelines.make(&*shared.backend, (material, Pass::Offscreen), (1, false))?;
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("xr layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if target.clear {
                        wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });

        pass.set_viewport(x, y, w, h, 0.0, 1.0);

        encode_list(
            &mut WgpuPass::new(&mut pass, None, (&*shared.memory, &*shared.backend), *size),
            &mut StencilUse::default(),
            (listed.list, listed.resources),
            (
                Pass::Offscreen,
                &Encoding {
                    pipelines,
                    samples: 1,
                    clipped: false,
                    view: &self.view,
                },
            ),
        )
    }
}

/// Where an eye is laid: a view of the session's target, its format, whether the pass clears it first
struct Target {
    view: wgpu::TextureView,
    format: EyeLayer,
    clear: bool,
}

impl Engine {
    /// Draws each eye of `eyes` (`EYE_NUMBERS` each) into a texture of its size, then lays it into its target
    /// (`target`: of the eye's index, its viewport from the top left, and the eye's numbers), the controllers' `rays`
    /// over it. Whether tiles are still loading
    fn draw_eyes(
        &mut self,
        xr: &mut Xr,
        (eyes, placement, rays): (&[f64], [f64; 6], &[f64]),
        target: impl Fn(usize, [f64; 4]) -> Option<(Target, [f64; 4])>,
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

        // The vector tiles the native threads finished, uploaded by each eye's frame within its own budget
        let host = LayersHost::<crate::host::Platform>::new(self.map_view.redraw.clone());

        self.map_view.layered.vector_tiles.take_results(
            &mut self.map_view.layered.map.layers,
            isard_system::platform::now(),
            &host,
        );
        for (k, eye) in eyes.as_chunks::<EYE_NUMBERS>().0.iter().enumerate() {
            let Some((target, [x, y, w, h])) = target(k, [eye[0], eye[1], eye[2], eye[3]]) else {
                continue;
            };
            let matrix = |at: usize| DMat4::from_cols_slice(&eye[at..at + 16]);
            let size = (w.max(1.0) as u32, h.max(1.0) as u32);
            let eye_texture = xr.eye((&device, &self.shared), size, self.wgpu.device.config.format);
            let view = eye_view(&base, (matrix(4), matrix(20)), placement, h / self.map_view.pixel_ratio);
            let rays = ray_vertices((matrix(4), matrix(20)), rays);

            // The eye's size as the camera's while it is drawn (the labels placed, the tiles sized on it)
            (
                self.map_view.layered.map.nav.camera.width,
                self.map_view.layered.map.nav.camera.height,
            ) = (w / self.map_view.pixel_ratio, h / self.map_view.pixel_ratio);
            let mut frame = ViewFrame(&mut *self);

            isard_graphic_engine::renderer::frame::upload(&mut frame);
            // A target or a pipeline wgpu does not make is the engine's own fault: wgpu reports its errors itself
            loading |= frame
                .draw_view(
                    &view,
                    size,
                    Some(&eye_texture),
                    if k == 0 { Placing::Eye } else { Placing::Kept },
                )
                .unwrap_or_else(|e| unreachable!("wgpu reports its errors itself: {e}"));

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

            let laid = xr.lay(
                (&self.shared, &mut encoder),
                &target,
                [x as f32, y as f32, w as f32, h as f32],
                &rays,
            );

            if let Err(error) = laid {
                isard_system::platform::error(&format!("an eye not laid into the session's layer: {error}"));
            }
            self.wgpu.device.queue.submit([encoder.finish()]);
        }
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
            },
            None,
        );
        let mut xr = self.xr.take().unwrap_or_else(|| Xr::new(&*self.shared.memory));
        // Each eye into its layer, cleared by the first eye laid in it
        let target = |k: usize, viewport: [f64; 4]| {
            let layer = *eye_layers.get(k)?;
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("xr eye layer"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            });

            Some((
                Target {
                    view,
                    format: eye_layer,
                    clear: !eye_layers[..k].contains(&layer),
                },
                viewport,
            ))
        };
        let loading = self.draw_eyes(&mut xr, (eyes, placement, rays), target);

        self.xr = Some(xr);

        loading
    }
}
