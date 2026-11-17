//! Flow layer: particles carried by a field of velocities (`isard_core::flow`: the field, the particles, the ring of their
//! trails), their trails drawn on the globe and the relief, animated: wind maps, currents. The ring is a table (one
//! slot of rows uploaded per step), drawn as segments from the oldest to the newest, fading with their age, colored by
//! the speed (`flow.wgsl`). Drawn in 3D, the trails stay where they are as the camera moves.

use crate::engine::Engine;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::shared::overlay::{self, Overlay};
use crate::render::{Shared, shared::table, shared::view};
use isard_core::flow::{Flow, ROW, Spawn};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Most speeds (and their colors) a style holds: as many as `flow.wgsl` reads
const MAX_SPEEDS: usize = 8;

/// The layer's uniforms, as `flow.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FlowUniforms {
    ring: [u32; 4],
    counts: [u32; 4],
    look: [f32; 4],
    speeds: [f32; MAX_SPEEDS],
    colors: [[f32; 4]; MAX_SPEEDS],
}

/// The pipeline of the flow layers, made with the first, and the layout of their group (2: the uniforms, the ring)
pub struct Pipelines {
    layout: wgpu::BindGroupLayout,
    trails: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("flow"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                table::layout_entry(1),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("flow"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}",
                    view::WGSL,
                    overlay::wgsl(),
                    table::WGSL,
                    include_str!("flow.wgsl")
                )
                .into(),
            ),
        });
        let pipeline_layout = shared.pipeline_layout(device, "flow", &[&shared.overlay_layout, &layout]);
        let trails = crate::render::pipeline(
            device,
            &pipeline_layout,
            &module,
            shared.target(),
            crate::render::PipelineParts {
                label: "flow",
                vertex: "vertex",
                buffers: &[],
                fragment: "fragment",
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                // Hidden by the relief, and by the buildings in front of the particles of a street
                depth_stencil: crate::render::occluded(wgpu::StencilState::default()),
                write_mask: wgpu::ColorWrites::ALL,
                pick: false,
            },
        );

        Self { layout, trails }
    }

    /// The pipeline of the engine's flow layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared.flow.get_or_init(|| Rc::new(Self::new(device, shared))).clone()
    }
}

/// A flow layer: its particles, the ring of their positions on the GPU
pub struct FlowLayer {
    flow: Flow,
    pipelines: Rc<Pipelines>,
    overlay: Overlay,
    uniforms: wgpu::Buffer,
    /// The ring: a slot of rows a step (RGBA32F: Mercator offset, speed, whether it goes on)
    history: wgpu::Texture,
    /// Group 2: the uniforms and the ring
    group: wgpu::BindGroup,
    /// Segments drawn this frame (none: nothing drawn)
    segments: u32,
}

impl FlowLayer {
    /// A layer of `particles` particles (rounded up to whole rows of the table) with trails of `slots` positions
    ///
    /// # Errors
    ///
    /// When the trails need a table past the GPU's largest texture
    pub fn new(engine: &Engine, particles: usize, slots: usize) -> Result<Self, String> {
        let (device, shared) = (&engine.gpu.device, &engine.shared);
        let flow = Flow::new(particles, slots);
        let pipelines = Pipelines::of(device, shared);
        let history = table::texture(
            device,
            "flow trails",
            wgpu::TextureFormat::Rgba32Float,
            flow.particles() * flow.ring().0,
        )?;
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("flow"),
            size: size_of::<FlowUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("flow"),
            layout: &pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &history.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
            ],
        });

        Ok(Self {
            flow,
            pipelines,
            overlay: Overlay::new(device, shared),
            uniforms,
            history,
            group,
            segments: 0,
        })
    }

    /// Moves the particles by `seconds` of the page's time, each slot uploaded; whether they moved
    fn step(&mut self, queue: &wgpu::Queue, seconds: f64, spawn: &Spawn) -> bool {
        let history = &self.history;

        self.flow.step(seconds, spawn, |row, floats| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: history,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: row as u32,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(floats),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some((ROW * 16) as u32),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: ROW as u32,
                    height: (floats.len() / 4 / ROW) as u32,
                    depth_or_array_layers: 1,
                },
            );
        })
    }
}

impl Layer for FlowLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        // The trails of the particles that moved in any slot of the ring: the others have none
        let drawn = self.flow.drawn();
        let (slots, head, filled) = self.flow.ring();
        let style = &self.flow.style;

        self.segments = 0;
        if filled < 2 || style.opacity <= 0.0 || drawn == 0 {
            return false;
        }

        let speed_count = style.speeds.len().min(MAX_SPEEDS);
        let mut uniforms = FlowUniforms {
            ring: [slots as u32, head as u32, filled as u32, self.flow.rows() as u32],
            counts: [drawn as u32, speed_count as u32, 0, 0],
            look: [style.width * frame.pixel_ratio as f32, style.height, style.opacity, 0.0],
            speeds: [0.0; MAX_SPEEDS],
            colors: [[0.0; 4]; MAX_SPEEDS],
        };

        uniforms.speeds[..speed_count].copy_from_slice(&style.speeds[..speed_count]);
        for (color, rgba) in uniforms.colors.iter_mut().zip(style.colors.as_chunks::<4>().0) {
            *color = *rgba;
        }

        frame
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.overlay.prepare(frame, self.flow.origin(), self.flow.extent());
        self.segments = (drawn * (slots - 1)) as u32;

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if self.segments == 0 {
            return;
        }

        let pass = frame.render();

        pass.set_pipeline(&self.pipelines.trails);
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, self.overlay.group(), &[]);
        pass.set_bind_group(2, &self.group, &[]);
        pass.draw(0..4, 0..self.segments);
    }
}

#[wasm_bindgen]
impl Engine {
    /// A flow layer of `particles` particles (rounded up to a multiple of 4096) with trails of `trail` positions; its
    /// field comes with `setFlowField`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the trails need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addFlow)]
    pub fn add_flow(&mut self, particles: usize, trail: usize) -> Result<u32, JsValue> {
        let layer = FlowLayer::new(self, particles, trail).map_err(crate::gpu::js)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The field of a flow layer: `width` × `height` points over `bounds` (west, south, east, north, degrees: the
    /// longitudes and latitudes of the corner points; a last column one step short of 360° round the world), their
    /// east and north components (m/s, row after row from the north; not a number: none there). On the grid of the
    /// field before, the particles go on (its next field and blend kept); on another one, they start again
    #[wasm_bindgen(js_name = setFlowField)]
    pub fn set_flow_field(&mut self, id: u32, width: usize, height: usize, u: Vec<f32>, v: Vec<f32>, bounds: &[f64]) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id)
            && layer.flow.set_field(width, height, u, v, bounds)
        {
            // Started again: the relief read over its new extent
            layer.overlay.invalidate();
        }
    }

    /// A flow layer's second field, on its grid (the model's next hour, or the flow of a wind towards the north: east
    /// and north components, row after row; empty: none), mixed in by `setFlowBlend` or `setFlowWeights`
    #[wasm_bindgen(js_name = setFlowNext)]
    pub fn set_flow_next(&mut self, id: u32, u: Vec<f32>, v: Vec<f32>) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.set_next(u, v);
        }
    }

    /// How far a flow layer's field has gone towards its next one, 0 to 1 (the time between the model's two hours)
    #[wasm_bindgen(js_name = setFlowBlend)]
    pub fn set_flow_blend(&mut self, id: u32, blend: f64) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.set_blend(blend);
        }
    }

    /// A flow layer's velocity as `a` times its field plus `b` times its second one (a wind of `a` m/s towards the east
    /// and `b` towards the north, from the flows of 1 m/s each way): nothing sent again but two numbers
    #[wasm_bindgen(js_name = setFlowWeights)]
    pub fn set_flow_weights(&mut self, id: u32, a: f64, b: f64) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.set_weights(a, b);
        }
    }

    /// A flow layer's second field becomes its field (the model's next hour reached): only the hour after it is then
    /// sent (`setFlowNext`)
    #[wasm_bindgen(js_name = promoteFlowNext)]
    pub fn promote_flow_next(&mut self, id: u32) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.promote_next();
        }
    }

    /// The look of a flow layer's trails: speeds (m/s) and their colors (RGBA 0-1, four numbers each), up to 8;
    /// width (CSS pixels), opacity, height over the ground (metres), speed on screen (pixels a second for 10 m/s),
    /// particles moving for each 100 × 100 CSS pixels of the view (at most the layer's)
    #[wasm_bindgen(js_name = setFlowStyle)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_flow_style(
        &mut self,
        id: u32,
        speeds: &[f32],
        colors: &[f32],
        width: f32,
        opacity: f32,
        height: f32,
        speed: f64,
        density: f64,
    ) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer
                .flow
                .set_style(speeds, colors, [width, opacity, height], speed, density);
        }
    }

    /// Moves a flow layer's particles by `seconds` of the page's time (one animation frame), in the current view;
    /// whether they moved (none in view, or no field: the map need not be drawn again)
    #[wasm_bindgen(js_name = stepFlow)]
    pub fn step_flow(&mut self, id: u32, seconds: f64) -> bool {
        let spawn = Spawn::new(&self.camera, self.view_bounds());
        let queue = self.gpu.queue.clone();

        self.layer_mut::<FlowLayer>(id)
            .is_some_and(|layer| layer.step(&queue, seconds, &spawn))
    }
}
