//! What a map draws besides its frames to answer a question: the probes (the surface under the camera's arm, the
//! highest round its eye, what stands at a position) and the picking pass round a screen point. Both read back a small
//! block of pixels, on a later frame.

use super::view::{MapView, Swipe};
use crate::xyz::host::RasterHost;
use isard_analysis::visibility::probe::{Look, SIDE, Solid};
use isard_graphic_engine::renderer::draw::{Pass, Passes, Placeholder, Resources};
use isard_graphic_engine::renderer::frame::nodes::HostParts;
use isard_graphic_engine::renderer::frame::{Scene, depth_node};
use isard_graphic_engine::renderer::graph::{Layering, Listed};
use isard_graphic_engine::renderer::picking::{Block, Drawn};
use isard_map::camera::View;
use isard_map::map::layer::write_frame_list;
use isard_rhi::encode::{Backend, Commands};
use isard_rhi::memory::TargetFormat;

impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// Draws the next probe asked for after the frame, at `now` (ms); none while one is on its way back, or before a
    /// first frame. The solid scene's depth as the probe sees it goes into the probes' target, a block round its
    /// middle read back through the GPU's memory. What of the scene it measures (`Look::solid`): the relief (round
    /// the probe alone for a ground asked for), the layers' solid surfaces, or for a floor only the layers carrying
    /// their own ground. `tiles_loading`: the frame's tiles still load
    ///
    /// # Errors
    ///
    /// The probes' target, a module or a pipeline the backend does not make
    pub fn run_probe(&mut self, backend: &B, (now, tiles_loading): (f64, bool)) -> Result<(), String> {
        let Some(view) = self.layered.map.nav.drawn.clone() else {
            return Ok(());
        };
        let map = &self.layered.map;
        let look = {
            let ground = isard_map::ground::relief_ground(&map.terrain);

            self.probe
                .as_mut()
                .and_then(|probe| probe.next((&view, map.nav.camera.center), &ground, now))
        };
        let Some(look) = look else {
            return Ok(());
        };
        let gpu = backend.memory();

        if self.probe_target.is_none() {
            self.probe_target = Some((
                gpu.target(TargetFormat::Packed, (SIDE, SIDE))?,
                gpu.target(TargetFormat::Depth, (SIDE, SIDE))?,
            ));
        }

        let Some((color, depth)) = &self.probe_target else {
            return Ok(());
        };
        let relief = (!matches!(look.solid, Solid::Floor | Solid::Layers) && map.terrain.is_some())
            .then(|| map.ground.relief_list(look.solid == Solid::Relief));
        // The relief, then each layer's list of the frame
        let mut seen = Scene::of(&look.view);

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

        // Asked before it is drawn: the commands drawing it copy it once done
        let read = gpu.read(color, Look::block());
        let node = depth_node(&look.view, (color, depth), seen.layers, "probe");

        self.renderer.get_mut().draw_off_frame(backend, &[node])?;
        if let Some(probe) = &mut self.probe {
            probe.sent(look, view, read, tiles_loading);
        }

        Ok(())
    }

    /// The layers a point at `x` (CSS pixels from the left of the canvas) may be picked on, among `only` if given: those
    /// the swipe shows there; `only` as it is without a swipe
    #[must_use]
    pub fn shown_at(&self, x: f64, only: Option<Vec<u32>>) -> Option<Vec<u32>> {
        let Some(swipe) = &self.swipe else {
            return only;
        };
        let layers = self.layered.map.layers.iter().map(|(id, _)| *id);

        Some(
            layers
                .filter(|id| only.as_ref().is_none_or(|only| only.contains(id)) && swipe.shows(*id, x))
                .collect(),
        )
    }

    /// Draws the picking pass around the screen point `at` (CSS pixels) within `radius`, after a frame drawn from
    /// `view` and the `copies` of the world it reaches: the pickable layers (those of `only`, when given), each the
    /// list it draws in the frame or, for one its host draws itself, a placeholder `host` draws in its place, over the
    /// relief's depth (the hills hide what lies behind them), on a canvas of `canvas` device pixels at `pixel_ratio`
    /// device pixels per CSS pixel, each layer of the `swipe` on its side of the line (None: a view that is not the
    /// canvas's, a controller's ray). The pass drawn, its pixels on their way back; None with no layer to draw or a
    /// point off the canvas
    ///
    /// # Errors
    ///
    /// More layers than ordinals, a module or a pipeline the backend does not make
    pub fn draw_pick<'f, P>(
        &self,
        backend: &'f B,
        (view, copies): (&View, &[View]),
        ((x, y), radius, only): ((f64, f64), f64, Option<&[u32]>),
        (canvas, pixel_ratio): ((u32, u32), f64),
        swipe: Option<&Swipe>,
        host: &P,
    ) -> Result<Option<Drawn>, String>
    where
        P: for<'p> HostParts<<B::Commands<'f> as Commands<B::Pipelines>>::Pass<'p>>,
    {
        let map = &self.layered.map;
        let Some(pickable) = map.pick_layers(only) else {
            return Ok(None);
        };
        let size = (canvas.0 as i32, canvas.1 as i32);
        let cursor = ((x * pixel_ratio) as i32, (y * pixel_ratio) as i32);

        if !x.is_finite() || !y.is_finite() || cursor.0 < 0 || cursor.1 < 0 || cursor.0 >= size.0 || cursor.1 >= size.1
        {
            return Ok(None);
        }

        let block = Block::around(cursor, radius * pixel_ratio, size);
        let relief = map.terrain.is_some().then(|| map.ground.relief_list(false));
        let ground = relief.as_ref().map(|list| (list, &map.ground as &dyn Resources).into());
        // A layer its host draws itself has no list: a placeholder numbered by its place among the layers
        let own: Vec<Placeholder> = pickable
            .iter()
            .map(|&(_, index)| Placeholder::new(index as u32, Passes::NONE.with(Pass::Pick)))
            .collect();
        // One list a layer, in the pass's order: the one it draws in the frame, or its placeholder
        let mut picked = Scene::of(view);

        for (&(_, index), own) in pickable.iter().zip(&own) {
            let Some((id, layer)) = map.layers.get(index) else {
                continue;
            };
            let layering = Layering {
                repeats: layer.repeats_on_world_copies(),
                columns: swipe.and_then(|swipe| swipe.columns(*id, pixel_ratio)),
                ..Layering::PLAIN
            };

            if !write_frame_list(&**layer, &mut picked, layering) {
                picked.layers.push(Listed {
                    list: &own.list,
                    resources: own,
                    layering,
                });
            }
        }

        let read = self.renderer.borrow_mut().pick_with(
            backend,
            (view, copies, &self.layered.clip_in(view)),
            (ground, &picked.layers),
            (canvas, &block),
            host,
        )?;

        // Each layer's numbering of the frame whose buffers the pass drew: a tile loaded or dropped before the answer
        // shifts nothing
        Ok(Some(Drawn {
            layers: map.pick_numbering(&pickable),
            block,
            read,
        }))
    }
}
