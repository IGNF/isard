//! The engine exported to JavaScript, as the WebGL2 engine's: made asynchronously (the device), then the camera, the
//! settings and the frame loop; its methods ported from `crates/engine` one by one

use crate::gpu::{Gpu, js};
use geo::view::camera::{self, Camera};
use wasm_bindgen::prelude::*;

/// A map on one canvas: its device, its camera, what it draws
#[wasm_bindgen]
pub struct Engine {
    gpu: Gpu,
    camera: Camera,
    pixel_ratio: f64,
    background: [f32; 3],
    /// Called when the engine needs a new frame
    redraw: js_sys::Function,
    frame: u64,
}

#[wasm_bindgen]
impl Engine {
    /// The engine of `canvas`, `redraw` called when it needs a new frame; `antialias`: the 3D multisampled (default
    /// true). Asynchronous: the device is asked for
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the canvas gives no device ("WebGPU is not available" through WebGPU)
    pub async fn create(
        canvas: web_sys::HtmlCanvasElement,
        #[wasm_bindgen(unchecked_param_type = "() => void")] redraw: js_sys::Function,
        antialias: Option<bool>,
    ) -> Result<Engine, JsValue> {
        let _ = antialias;
        let gpu = Gpu::new(canvas)
            .await
            .map_err(|e| js(format!("{}: {}", "no device", e.as_string().unwrap_or_default())))?;

        Ok(Self {
            gpu,
            camera: Camera::new(0.0, 0.0, 1.0),
            pixel_ratio: 1.0,
            background: [0.95, 0.95, 0.95],
            redraw,
            frame: 0,
        })
    }

    /// The backend drawing: "browserwebgpu" or "gl"
    #[must_use]
    pub fn backend(&self) -> String {
        self.gpu.backend.clone()
    }

    /// Viewport in CSS pixels and device pixel ratio
    pub fn resize(&mut self, width: f64, height: f64, pixel_ratio: f64) {
        // A size that is not a number keeps the last one
        if width.is_finite() && height.is_finite() {
            self.camera.width = width.max(1.0);
            self.camera.height = height.max(1.0);
        }
        if pixel_ratio.is_finite() && pixel_ratio > 0.0 {
            self.pixel_ratio = pixel_ratio;
        }
    }

    /// Sets the camera (degrees, the conventions of `MapLibre`)
    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        self.camera.set_view(lon, lat, zoom, pitch, bearing);
        let _ = self.redraw.call0(&JsValue::NULL);
    }

    /// The camera as set: center (degrees), zoom, pitch and bearing (degrees)
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "Camera")]
    pub fn camera(&self) -> JsValue {
        let c = camera::lon_lat(self.camera.center);
        let object = js_sys::Object::new();
        let set = |key: &str, value: JsValue| {
            let _ = js_sys::Reflect::set(&object, &key.into(), &value);
        };

        set("center", js_sys::Array::of2(&c.x.into(), &c.y.into()).into());
        set("zoom", self.camera.zoom.into());
        set("pitch", self.camera.pitch.into());
        set("bearing", self.camera.bearing.into());

        object.into()
    }

    /// The color under everything (RGB 0-1)
    #[wasm_bindgen(js_name = setBackground)]
    pub fn set_background(&mut self, r: f32, g: f32, b: f32) {
        self.background = [r, g, b];
    }

    /// Draws a frame; true while something is still loading (a new frame will be asked through `redraw`)
    pub fn render(&mut self) -> bool {
        self.frame += 1;

        let (w, h) = (
            (self.camera.width * self.pixel_ratio).round() as u32,
            (self.camera.height * self.pixel_ratio).round() as u32,
        );

        self.gpu.resize(w, h);

        let (wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame)) =
            self.gpu.surface.get_current_texture()
        else {
            return false;
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let [r, g, b] = self.background.map(f64::from);

        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("frame"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);

        false
    }
}
