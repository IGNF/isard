//! The engine exported to JavaScript, as the WebGL2 engine's (`crates/engine`): made asynchronously (the device), then
//! the camera and its interactions, the settings and the frame loop; its methods ported one by one. Grouped by
//! concern: the camera in `camera`, the settings in `settings`, the frame loop in `frame`; here the engine itself.

mod camera;
mod frame;
mod settings;

use crate::gpu::{Gpu, js};
use crate::render::backdrop::globe::GlobeBase;
use crate::render::backdrop::sky::Sky;
use crate::render::grid::Grid;
use geo::view::camera::Camera;
use glam::DVec2;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** Camera, with the conventions of MapLibre */
export interface Camera {
  center: [lon: number, lat: number];
  zoom: number;
  /** Degrees from the vertical, 0 to 70 */
  pitch: number;
  /** Degrees clockwise from the north */
  bearing: number;
}
"#;

/// Who last placed the camera
enum Control {
    /// Set by the application (`setCamera`, `setFirstPerson`): it keeps its center as the relief comes in
    App,
    /// Moved by the user (drag, zoom, turn): finer relief keeps the eye in place (`Camera::settle_elevation`)
    User {
        /// The camera as the user's last move left it (center, zoom, elevation): each settle onto finer relief starts
        /// from it, so that where the camera ends depends on the relief only, not on the order its tiles arrived in
        base: Option<(DVec2, f64, f64)>,
    },
}

/// A map on one canvas: its device, its camera, what it draws. Draws only when `render` is called (the JavaScript
/// side calls it after `redraw` asks for a frame)
#[wasm_bindgen]
pub struct Engine {
    gpu: Gpu,
    camera: Camera,
    pixel_ratio: f64,
    /// Asks the page for a new frame (the `redraw` callback of `create`)
    redraw: Rc<dyn Fn()>,
    frame: u64,
    background: [f32; 3],
    /// The tile mesh shared by the ground and the globe base
    grid: Grid,
    globe: GlobeBase,
    sky: Sky,
    /// Tiles load immediately (everything visible, no fade), else smoothly (`setImmediateLoading`)
    immediate: bool,
    /// Destination of a camera flight, with a generation number
    preload: Option<(u64, Camera)>,
    preload_generation: u64,
    /// Last drag or zoom point (CSS pixels) and the altitude of the ground grabbed there (metres, exaggeration
    /// included): the next move from that point keeps the same ground point under the cursor
    grab: Option<(DVec2, f64)>,
    /// The point a drag turns the camera around (`setPivot`): Mercator, and its altitude (metres, exaggeration
    /// included); the center without one
    pivot: Option<(DVec2, f64)>,
    /// Who last placed the camera, which says how it follows finer relief (`follow_relief`)
    control: Control,
    /// Camera of the last frame and when it last changed (ms)
    last_camera: [u64; 5],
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
        let redraw: Rc<dyn Fn()> = Rc::new(move || {
            let _ = redraw.call0(&JsValue::NULL);
        });
        let format = gpu.config.format;

        Ok(Self {
            grid: Grid::new(&gpu.device),
            globe: GlobeBase::new(&gpu.device, format),
            sky: Sky::new(&gpu.device, format),
            gpu,
            camera: Camera::new(2.424_573, 48.845_726, 13.0),
            pixel_ratio: 1.0,
            redraw,
            frame: 0,
            background: [0.95, 0.95, 0.94],
            immediate: true,
            preload: None,
            preload_generation: 0,
            grab: None,
            pivot: None,
            control: Control::App,
            last_camera: [0; 5],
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
}

impl Engine {
    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU; None without relief there
    #[expect(clippy::unused_self, reason = "the relief, ported with the rasters")]
    fn relief_at(&self, _m: DVec2) -> Option<f64> {
        None
    }

    /// What the last frame drew under a screen point (CSS pixels): its Mercator point, its altitude and its normal;
    /// None over nothing
    #[expect(clippy::unused_self, reason = "the picking, ported with the layers")]
    fn surface_point(&self, _x: f64, _y: f64) -> Option<(DVec2, f64, glam::DVec3)> {
        None
    }
}
