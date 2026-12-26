//! What is drawn under a screen point: the relief, or a surface standing on it (extrusions, 3D Tiles, models), from
//! the last copy of the camera's depth (`isard_graphic_engine::renderer::depth_copy`: copied small and read back a frame or two later,
//! any backend's), at once (`surface`, the camera's pivot and grab)
//!
//! What stands at a position (`surfaceAt`), the relief as drawn there, whether a point sees another (`lineOfSight`)
//! and the camera's own questions are measured by probes (`isard_analysis::visibility::probe`: what is asked, when, the answers);
//! wgpu draws them: the solid scene's depth seen from the probe after the frame, into a target of its own, its block
//! read back through the GPU's memory

use crate::engine::Engine;
use isard_analysis::visibility::probe::{Look, SIDE, Solid};
#[cfg(target_arch = "wasm32")]
use isard_analysis::visibility::sight::SightMeasure;
use isard_graphic_engine::renderer::draw::Resources;
use isard_graphic_engine::renderer::frame::depth_node;
use isard_graphic_engine::renderer::graph::{Layering, Listed};
use isard_map::camera::View;
use isard_map::map::layer::write_frame_list;
use isard_rhi::memory::TargetFormat;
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
        let Some((m, altitude, ground)) =
            self.map_view
                .map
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

impl Engine {
    /// Reads the probe back once mapped, a frame asked for if its answer changed, or while it is on its way back
    /// (the next frame reads it)
    pub(in crate::engine) fn poll_probe(&mut self) {
        let Some(probe) = &mut self.map_view.probe else {
            return;
        };

        if probe.poll(&*self.shared.memory, isard_system::platform::now()) || probe.pending() {
            (self.redraw)();
        }
    }

    /// Draws the next probe asked for, after the frame (none while one is on its way back): the solid scene's depth as
    /// the probe sees it, a block round its middle read back
    pub(in crate::engine) fn run_probe(&mut self) {
        let Some(view) = self.map_view.map.map.nav.drawn.clone() else {
            return;
        };
        let center = self.map_view.map.map.nav.camera.center;
        let look = {
            let ground = crate::engine::ground!(self);

            self.map_view
                .probe
                .as_mut()
                .and_then(|probe| probe.next((&view, center), &ground, isard_system::platform::now()))
        };

        if let Some(look) = look {
            let read = self.probe_with(&look);

            if let Some(probe) = &mut self.map_view.probe {
                probe.sent(look, view, read);
            }
        }
    }

    /// Draws the probe `look` with the renderer, off the frame, and copies its block out: its read back through the
    /// GPU's memory. What of the solid scene it measures (`Look::solid`): the relief (round the probe alone for a
    /// ground asked for), the layers' solid surfaces, or for a floor only the layers carrying their own ground
    fn probe_with(&mut self, look: &Look) -> isard_rhi::memory::Read {
        let memory: &dyn isard_rhi::memory::Gpu = &*self.shared.memory;
        let (color, depth) = self.map_view.probe_target.get_or_insert_with(|| {
            let made = |format| {
                memory
                    .target(format, (SIDE, SIDE))
                    .unwrap_or_else(|e| unreachable!("a probe's target within the device's textures: {e}"))
            };

            (made(TargetFormat::Packed), made(TargetFormat::Depth))
        });
        let map = &self.map_view.map.map;
        let relief = (!matches!(look.solid, Solid::Floor | Solid::Layers) && map.terrain.is_some())
            .then(|| map.ground.relief_list(look.solid == Solid::Relief));
        // The relief, then each layer's list of the frame
        let mut seen = isard_graphic_engine::renderer::frame::Scene::of(&look.view);

        seen.layers.extend(
            relief
                .as_ref()
                .map(|list| Listed::from((list, &map.ground as &dyn Resources))),
        );
        for (_, layer) in &map.layers {
            let measured = match look.solid {
                Solid::All | Solid::Layers => true,
                Solid::Floor => layer.carries_ground(),
                Solid::Relief => false,
            };

            if measured {
                write_frame_list(&**layer, &mut seen, Layering::PLAIN);
            }
        }

        let lists = seen.layers;
        // Asked before it is drawn: the commands drawing it copy it once done
        let read = memory.read(color, Look::block());
        let node = depth_node(&look.view, (&*color, &*depth), lists, "probe");

        // A pipeline wgpu does not make is the engine's own fault: its errors on the device are reported by wgpu
        if let Err(error) = self.map_view.renderer.get_mut().draw_off_frame(&self.wgpu, &[node]) {
            panic!("a probe's depth: {error}");
        }

        read
    }

    /// The probes, made on first use
    fn probes(&mut self) -> &mut isard_analysis::visibility::probe::Probe {
        self.map_view.probe.get_or_insert_with(Default::default)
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
        let probe = self.map_view.probe.as_mut()?;
        let (top, wants) = probe.surface_at((lon, lat), &ground, isard_system::platform::now());

        if wants {
            (self.redraw)();
        }

        top
    }
}

impl Engine {
    /// A line of sight measured between `ends` (each its longitude, latitude and metres above what is drawn there):
    /// only what the last frame loaded stands in the way; None until measured, as `surfaceAt` (the scene drawn from
    /// the first point looking at the second, read back a frame or two later, a frame asked for meanwhile: the page
    /// waits for it)
    #[cfg(target_arch = "wasm32")]
    pub(in crate::engine) fn measure_sight(&mut self, ends: [f64; 6]) -> Option<SightMeasure> {
        self.poll_probe();
        self.probes();

        let terrain = self.map_view.map.map.terrain.is_some();
        let ground = crate::engine::ground!(self);
        let probe = self.map_view.probe.as_mut()?;
        let (measure, wants) = probe.measure_sight(
            ends,
            (self.map_view.map.map.nav.drawn.as_ref(), &ground, terrain),
            isard_system::platform::now(),
        );

        if wants {
            (self.redraw)();
        }

        measure
    }

    /// The frame's outlines of the lines of sight drawn, seen from `view` (`size`: the canvas, device pixels), each
    /// line from the probes' last measure of it (`SightLines::prepare`)
    pub(in crate::engine) fn prepare_sights(&mut self, view: &View, size: (u32, u32)) {
        if self.map_view.map.sights.lines().is_empty() {
            return;
        }
        self.poll_probe();

        let terrain = self.map_view.map.map.terrain.is_some();
        let ground = crate::engine::ground!(self);
        let probe = self.map_view.probe.get_or_insert_with(Default::default);

        self.map_view.map.sights.prepare(
            &*self.shared.memory,
            (view, size, self.pixel_ratio as f32),
            probe,
            (&ground, terrain, isard_system::platform::now()),
        );
    }

    /// The relief's altitude at a position (degrees) as drawn there (`Probe::relief_drawn`), measured when due (a
    /// frame asked for)
    pub(in crate::engine) fn relief_drawn(&mut self, lon: f64, lat: f64) -> f64 {
        self.probes();

        let terrain = self.map_view.map.map.terrain.is_some();
        let ground = crate::engine::ground!(self);
        let Some(probe) = self.map_view.probe.as_mut() else {
            return 0.0;
        };
        let (drawn, wants) = probe.relief_drawn((lon, lat), (&ground, terrain), isard_system::platform::now());

        if wants {
            (self.redraw)();
        }

        drawn
    }
}

/// What the camera asks of what was drawn (`isard_analysis::visibility::probe::CameraProbes`), borrowing only the fields it uses:
/// the camera's state (`nav`) stays free to move by it. `probe`: `Some(&mut engine.map_view.probe)` in a frame or a gesture,
/// `None` for a question outside them (`&self`), which reads the depth copy alone
macro_rules! probes {
    ($engine:expr, $probe:expr) => {
        isard_analysis::visibility::probe::CameraProbes {
            depth: (
                &$engine.map_view.depth_copy,
                &*$engine.shared.memory,
                $engine.pixel_ratio,
            ),
            probe: $probe,
            now: isard_system::platform::now(),
            redraw: &*$engine.redraw,
            carries_ground: $engine
                .map_view
                .map
                .map
                .layers
                .iter()
                .any(|(_, slot)| slot.carries_ground()),
            tiles_loading: $engine.map_view.map.map.tiles_loading,
        }
    };
}
pub(in crate::engine) use probes;
