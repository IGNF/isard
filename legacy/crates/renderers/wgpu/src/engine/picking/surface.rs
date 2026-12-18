//! What is drawn under a screen point: the relief, or a surface standing on it (extrusions, 3D Tiles, models), from
//! the last copy of the camera's depth (`isard_scene::depth_copy`: copied small and read back a frame or two later,
//! any backend's), at once (`surface`, the camera's pivot and grab)
//!
//! What stands at a position (`surfaceAt`), the relief as drawn there, whether a point sees another (`lineOfSight`)
//! and the camera's own questions are measured by probes (`isard_engine::probe`: what is asked, when, the answers);
//! wgpu draws them: the solid scene's depth seen from the probe after the frame, into a target of its own, its block
//! read back through the GPU's memory

use crate::engine::{Engine, scene};
use crate::layer::Encode;
use isard_engine::probe::{Look, SIDE, SightMeasure};
use isard_map::camera::View;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// What is drawn under a screen point (CSS pixels): longitude, latitude and its height above the relief (metres),
    /// on a roof, a wall or a mesh as on the ground; undefined where nothing was drawn. From the last copy of the
    /// scene's depth (a frame or two old, one pixel in 4 CSS pixels): at once, without waiting for the GPU
    #[wasm_bindgen(unchecked_return_type = "[lon: number, lat: number, height: number] | undefined")]
    #[must_use]
    pub fn surface(&self, x: f64, y: f64) -> JsValue {
        let Some((m, altitude, ground)) = self
            .map
            .nav
            .surface_point((&self.ground_view(), &probes!(self, None)), x, y)
        else {
            return JsValue::UNDEFINED;
        };
        let at = isard_geodesy::crs::lon_lat(m);

        js_sys::Array::of3(&at.x.into(), &at.y.into(), &(altitude - ground).into()).into()
    }
}

/// What wgpu draws the probes into: the solid scene's depth (`SIDE` pixels square, packed in a color) and the view's
/// group the probe looks with
pub(in crate::engine) struct ProbeTarget {
    target: scene::SceneDepth,
    view: crate::render::shared::view::ViewGroup,
}

impl Engine {
    /// Reads the probe back once mapped, a frame asked for if its answer changed, or while it is on its way back
    /// (the next frame reads it)
    pub(in crate::engine) fn poll_probe(&mut self) {
        let Some(probe) = &mut self.probe else {
            return;
        };

        if probe.poll(&self.shared.memory, crate::host::now()) || probe.pending() {
            (self.redraw)();
        }
    }

    /// Draws the next probe asked for, after the frame (none while one is on its way back): the solid scene's depth as
    /// the probe sees it, a block round its middle read back
    pub(in crate::engine) fn run_probe(&mut self) {
        let Some(view) = self.map.nav.drawn.clone() else {
            return;
        };
        let center = self.map.nav.camera.center;
        let look = {
            let ground = crate::engine::ground!(self);

            self.probe
                .as_mut()
                .and_then(|probe| probe.next((&view, center), &ground, crate::host::now()))
        };

        if let Some(look) = look {
            let read = self.probe_with(&look);

            if let Some(probe) = &mut self.probe {
                probe.sent(look, view, read);
            }
        }
    }

    /// Draws the probe `look` and copies its block out: its read back through the GPU's memory
    fn probe_with(&mut self, look: &Look) -> isard_rhi::memory::Read {
        // Taken out while the scene draws into it, put back after
        let target = self.probe_target.take().unwrap_or_else(|| ProbeTarget {
            target: scene::SceneDepth::new(&self.shared.memory, (SIDE, SIDE)),
            view: self.view_binding.separate_group(&self.shared.memory),
        });
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);

        crate::render::shared::view::write_as(
            queue,
            &target.view.buffer,
            &look.view,
            (0, true),
            &crate::render::shared::view::NO_CLIP,
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("surface probe"),
        });
        let encode = Encode {
            view: &look.view,
            view_group: &target.view.group,
            view_uniforms: &target.view.uniforms,
            size: (SIDE, SIDE),
            ground: &self.raster_pass,
            ground_drawn: &self.map.ground,
            grid: &self.grid,
            // The scene as it stands (`NO_CLIP`)
            clipped: false,
            shared: &self.shared,
        };

        {
            let mut pass = target.target.pass(&mut encoder, true, None);

            // The floor: the meshes carrying their own ground alone, the relief left out; a ground: the relief alone
            self.encode_solid_depth(&mut pass, &encode, look.solid);
        }

        // Its block read back through the GPU's memory, copied after the pass
        let image = target
            .target
            .own_image()
            .unwrap_or_else(|| unreachable!("a probe's target is its own"));
        let read = isard_rhi::memory::Gpu::read(&self.shared.memory, image, Look::block());

        self.shared.memory.encode_reads(&mut encoder);
        queue.submit([encoder.finish()]);
        self.shared.memory.map_reads();
        self.probe_target = Some(target);

        read
    }

    /// The probes, made on first use
    fn probes(&mut self) -> &mut isard_engine::probe::Probe {
        self.probe.get_or_insert_with(Default::default)
    }
}

#[wasm_bindgen]
impl Engine {
    /// The height above the relief (metres) of the top of what stands at a position (degrees): a roof, a mesh, 0 on
    /// the bare ground; undefined where nothing of the last frame is there, or until measured: the scene is drawn
    /// looking down at it after a frame and read back a frame or two later (a frame is asked for), the answer kept and
    /// measured again every 250 ms at most
    #[wasm_bindgen(js_name = surfaceAt)]
    pub fn surface_at(&mut self, lon: f64, lat: f64) -> Option<f64> {
        self.poll_probe();
        self.probes();

        let ground = crate::engine::ground!(self);
        let probe = self.probe.as_mut()?;
        let (top, wants) = probe.surface_at((lon, lat), &ground, crate::host::now());

        if wants {
            (self.redraw)();
        }

        top
    }

    // Whether a point sees another: the ends' longitudes, latitudes and heights above the ground, `[fraction, metres,
    // seen, altitude, altitude]` (the fraction of the line before its first surface, Infinity for none; its length; 1
    // if the second point is seen, `isard_analysis::visibility::sight::sees`; the ends' altitudes, metres), undefined until measured as
    // `surfaceAt` (a frame asked for meanwhile). Only what the last frame loaded stands in the way. (A `//` comment:
    // the `///` ones are copied into the JavaScript bindings)
    /// A line of sight measured: `[fraction, metres, seen, altitude, altitude]`
    #[wasm_bindgen(js_name = lineOfSight)]
    pub fn line_of_sight(&mut self, line: &[f64]) -> Option<Vec<f64>> {
        let measure = self.measure_sight(<[f64; 6]>::try_from(line).ok()?, true)?;
        let [a, b] = measure.altitudes;

        Some(vec![
            measure.fraction,
            measure.metres,
            f64::from(u8::from(measure.seen)),
            a,
            b,
        ])
    }
}

impl Engine {
    /// A line of sight measured (as `lineOfSight`), the probes asked for what is due; `wake`: a frame asked for meanwhile
    /// (the page waits for it), else measured with the frames drawn anyway (the lines drawn: none drawn for them alone,
    /// the map left to rest once their answers stop changing)
    pub(in crate::engine) fn measure_sight(&mut self, ends: [f64; 6], wake: bool) -> Option<SightMeasure> {
        self.poll_probe();
        self.probes();

        let terrain = self.map.terrain.is_some();
        let ground = crate::engine::ground!(self);
        let probe = self.probe.as_mut()?;
        let (measure, wants) = probe.measure_sight(
            ends,
            (self.map.nav.drawn.as_ref(), &ground, terrain),
            crate::host::now(),
        );

        if wants && wake {
            (self.redraw)();
        }

        measure
    }

    /// A line of sight's ends in the camera's `view` (as `measure_sight`, on the surfaces measured so far)
    pub(in crate::engine) fn sight_ends(&self, ends: [f64; 6], view: &View) -> (glam::DVec3, glam::DVec3) {
        let ground = self.ground_view();

        self.probe.as_ref().map_or_else(
            || isard_engine::probe::Probe::default().sight_ends(ends, view, &ground),
            |probe| probe.sight_ends(ends, view, &ground),
        )
    }

    /// The relief's altitude at a position (degrees) as drawn there (`Probe::relief_drawn`), measured when due (a
    /// frame asked for)
    pub(in crate::engine) fn relief_drawn(&mut self, lon: f64, lat: f64) -> f64 {
        self.probes();

        let terrain = self.map.terrain.is_some();
        let ground = crate::engine::ground!(self);
        let Some(probe) = self.probe.as_mut() else {
            return 0.0;
        };
        let (drawn, wants) = probe.relief_drawn((lon, lat), (&ground, terrain), crate::host::now());

        if wants {
            (self.redraw)();
        }

        drawn
    }
}

/// What the camera asks of what was drawn (`isard_engine::probe::CameraProbes`), borrowing only the fields it uses:
/// the camera's state (`nav`) stays free to move by it. `probe`: `Some(&mut engine.probe)` in a frame or a gesture,
/// `None` for a question outside them (`&self`), which reads the depth copy alone
macro_rules! probes {
    ($engine:expr, $probe:expr) => {
        isard_engine::probe::CameraProbes {
            depth: (&$engine.depth_copy, &$engine.shared.memory, $engine.pixel_ratio),
            probe: $probe,
            now: $crate::host::now(),
            redraw: &*$engine.redraw,
            carries_ground: $engine.map.layers.iter().any(|(_, slot)| {
                matches!(slot, $crate::engine::Slot::Layer(layer) if layer.carries_ground())
            }),
            tiles_loading: $engine.map.tiles_loading,
        }
    };
}
pub(in crate::engine) use probes;
