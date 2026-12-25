//! The layers as the engine's hosts hold them: a host's layer wrapping a scene's layer forwards what the map asks of
//! it (`delegate_state`). The contract itself is the map's (`isard_map::map::layer::Layer`).

/// A host's layer wrapping a scene's layer (`$field`: its field holding it) with what its host adds (a renderer's
/// sorting, a page's callback, a loading): what it tells of itself the scene layer's (`isard_map::map::layer::Layer`, its update and its lists apart: its
/// host's own)
#[macro_export]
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

/// The engine's side of a layer loading its own data: its clock, its console, a frame asked for now or later (`redraw`)
pub struct EngineHost {
    /// Asks for a frame
    pub redraw: std::rc::Rc<dyn Fn()>,
}

impl isard_map::map::host::LayerHost for EngineHost {
    fn now(&self) -> f64 {
        isard_system::platform::now()
    }

    fn redraw(&self) {
        (self.redraw)();
    }

    fn redraw_at(&self, at: f64) {
        let redraw = self.redraw.clone();
        let delay = at - isard_system::platform::now();

        isard_system::platform::spawn(async move {
            if delay > 0.0 {
                isard_system::platform::sleep(delay).await;
            }
            redraw();
        });
    }

    fn error(&self, message: &str) {
        isard_system::platform::error(message);
    }

    fn warn(&self, message: &str) {
        isard_system::platform::warn(message);
    }
}
