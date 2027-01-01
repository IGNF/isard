//! The flow layers stepped in each frame, whatever draws them (wgpu's and Metal's alike): a street wind layer's square
//! following the view first (`crate::fields::street_wind`, its tasks the map's `street_wind_tasks`), then the
//! particles of every flow layer that plays.

use crate::fields::layer::FlowLayer;
use crate::fields::street_wind::StreetWindLayer;
use isard_map::camera::Camera;
use isard_rhi::memory::Gpu;
use isard_system::HostedTasks;
use std::any::Any;

/// What the flow layers' step asks of the frame loop
#[derive(Debug, Default)]
pub struct FlowStep {
    /// Another frame now: a flow plays, or a street wind layer's square changed
    pub again: bool,
    /// A frame at this time (ms, the host's clock) though nothing moves: a square that failed asked for again then
    pub wake_at: Option<f64>,
    /// What failed of the squares, to say on the console (`street_wind::Followed::to_say`)
    pub errors: Vec<String>,
}

/// The step at `now` (ms, the host's clock) of the flow layers among the map's `layers`, seen by `camera`, `gpu` writing
/// their particles; the street wind layers' squares solved by `tasks`
pub fn advance<'a>(
    layers: impl Iterator<Item = &'a mut dyn Any>,
    tasks: &mut HostedTasks,
    (gpu, camera, now): (&dyn Gpu, &Camera, f64),
) -> FlowStep {
    let mut step = FlowStep::default();

    for layer in layers {
        if layer.is::<StreetWindLayer>() {
            let Some(street) = layer.downcast_mut::<StreetWindLayer>() else {
                continue;
            };

            let followed = street.follow(tasks, camera, now);

            step.again |= followed.changed;
            step.errors.extend(followed.to_say);
            // Asked at every step until then: a host may keep only the earliest of the frames asked of it
            if now < street.retry_at() {
                step.wake_at = Some(step.wake_at.map_or(street.retry_at(), |at| at.min(street.retry_at())));
            }
            step.again |= street.advance(gpu, now, camera);
        } else if let Some(flow) = layer.downcast_mut::<FlowLayer>() {
            step.again |= flow.advance(gpu, now, camera);
        }
    }

    step
}
