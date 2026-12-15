//! The flow layers stepped in each frame, whatever draws them (wgpu's and Metal's alike): a street wind layer's square
//! following the view first (`isard_layers::fields::street_wind`, its tasks the map's `street_wind_tasks`), then the
//! particles of every flow layer that plays.

use crate::layer::LayerState;
use crate::map::{Map, Slot};
use isard_layers::fields::layer::FlowLayer;
use isard_layers::fields::street_wind::StreetWindLayer;
use isard_rhi::memory::Gpu;

/// What the flow layers' step asks of the frame loop
#[derive(Debug, Default)]
pub struct FlowStep {
    /// Another frame now: a flow plays, or a street wind layer's square changed
    pub again: bool,
    /// A frame at this time (ms, the host's clock) though nothing moves: a square that failed asked for again then
    pub wake_at: Option<f64>,
    /// The squares that failed, to say on the console
    pub errors: Vec<String>,
}

impl<L: LayerState + ?Sized, C> Map<L, C> {
    /// The flow layers' step at `now` (ms, the host's clock), `gpu` writing their particles
    pub fn advance_flows(&mut self, gpu: &dyn Gpu, now: f64) -> FlowStep {
        let camera = &self.nav.camera;
        let mut step = FlowStep::default();

        for (_, slot) in self.layers.iter_mut() {
            let Some(layer) = (match slot {
                Slot::Layer(layer) => layer.scene_mut(),
                Slot::Raster(_) => None,
            }) else {
                continue;
            };
            let flow = if layer.is::<StreetWindLayer>() {
                let Some(street) = layer.downcast_mut::<StreetWindLayer>() else {
                    continue;
                };

                match street.follow(&mut self.street_wind_tasks, camera, now) {
                    Ok(changed) => step.again |= changed,
                    Err(error) => {
                        step.errors.push(error);
                        step.wake_at = Some(step.wake_at.map_or(street.retry_at(), |at| at.min(street.retry_at())));
                    }
                }
                &mut street.flow
            } else if let Some(flow) = layer.downcast_mut::<FlowLayer>() {
                flow
            } else {
                continue;
            };

            step.again |= flow.advance(gpu, now, camera);
        }

        step
    }
}
