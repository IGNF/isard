//! Ground layer: a fragment shader of the application's, run over the ground itself: the tiles the raster pass just
//! drew are drawn once more with it, so it lies on the relief exactly as the basemap does, at any tilt, and costs one
//! fragment per pixel of ground where it shows. For fields the application computes and the GPU draws: water depth
//! from a terrain grid and levels per section, a heat map…
//!
//! The application gives a WGSL function `fn ground(offset: vec2f) -> vec4f`: the color (premultiplied alpha) of the
//! ground at `offset`, the Mercator offset of the pixel from the layer's anchor, exact to the millimetre (worked out
//! from the position relative to the camera, never from absolute f32 coordinates). Its uniforms are declared with
//! their types when the layer is made and read as `u.<name>`; its textures are globals by their names, sampled with
//! `isard_linear` or `isard_nearest` (or read with `textureLoad`); `isard.zoom`, `isard.pixel_ratio` and
//! `ISARD_CIRCUMFERENCE` come with them. Only the ground tiles that meet the layer's bounds are drawn.

use crate::engine::Engine;
use crate::gpu::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::layers::raster::VERTEX;
use crate::render::shared::inputs::{Inputs, Region};
use crate::render::shared::view;
use glam::DVec2;
use std::ops::Range;
use wasm_bindgen::prelude::*;

/// What follows the application's code: the fragment shader, its bounds and fog
const MAIN: &str = r"
// Mercator offset of this pixel from the layer's anchor, on the copy of the world its bounds start on: drawn on the
// copy nearest the camera's center, a layer across the antimeridian vanished once the center crossed it
fn isard_offset(plane: vec2<f32>) -> vec2<f32> {
  var offset = isard.anchor_offset + plane / view.up.w;
  offset.x = isard.bounds.x + (offset.x - isard.bounds.x - floor(offset.x - isard.bounds.x));
  return offset;
}

@fragment
fn isard_fragment(in: Out) -> @location(0) vec4<f32> {
  let offset = isard_offset(in.plane);
  var c = ground(offset);
  if (any(offset < isard.bounds.xy) || any(offset > isard.bounds.zw) || c.a <= 0.0) {
    discard;
  }
  if (isard.range.y > 0.0) {
    c = vec4<f32>(mix(c.rgb, isard.fog.rgb * c.a, smoothstep(isard.range.x, isard.range.y, in.distance)), c.a);
  }
  return c;
}
";

/// The engine's uniforms of a ground layer (`isard` in its shader)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IsardUniforms {
    anchor_offset: [f32; 2],
    zoom: f32,
    pixel_ratio: f32,
    bounds: [f32; 4],
    fog: [f32; 4],
    range: [f32; 4],
}

const ISARD_STRUCT: &str = "struct Isard {
  anchor_offset: vec2<f32>,
  zoom: f32,
  pixel_ratio: f32,
  bounds: vec4<f32>,
  fog: vec4<f32>,
  range: vec4<f32>,
}
@group(2) @binding(0) var<uniform> isard: Isard;
";

/// What draws the layer: its pipeline and group, made again when its textures change or the relief comes or goes
struct Pipeline {
    render: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    /// Made for a ground in relief (its depth tested)
    lifted: bool,
}

/// A ground layer: the application's WGSL `ground(offset)` over the ground's tiles, its own uniforms and textures,
/// inside its Mercator bounds
pub struct GroundLayer {
    code: String,
    circumference: f64,
    /// The application's uniforms and textures
    inputs: Inputs,
    isard: wgpu::Buffer,
    /// None until made, and again when the textures change
    pipeline: Option<Pipeline>,
    /// Mercator anchor of the offsets, and bounds (Mercator)
    anchor: DVec2,
    min: DVec2,
    max: DVec2,
    /// Drawn at all (the application's toggle)
    pub visible: bool,
    /// This frame's runs of ground tiles in its bounds
    runs: Vec<Range<u32>>,
}

impl GroundLayer {
    /// `circumference`: the body's, in metres (`ISARD_CIRCUMFERENCE`); `uniforms`: their names and WGSL types
    fn new(
        device: &wgpu::Device,
        code: &str,
        uniforms: &[(String, String)],
        circumference: f64,
        anchor: DVec2,
        (min, max): (DVec2, DVec2),
    ) -> Result<Self, String> {
        Ok(Self {
            code: code.to_owned(),
            circumference,
            inputs: Inputs::new(device, uniforms, wgpu::ShaderStages::FRAGMENT)
                .map_err(|error| format!("ground layer: {error}"))?,
            isard: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ground isard"),
                size: size_of::<IsardUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            pipeline: None,
            anchor,
            min,
            max,
            visible: true,
            runs: Vec::new(),
        })
    }

    /// Its pipeline and group for the textures it has; the compilation's errors reported in the console
    fn make_pipeline(&self, frame: &Frame, lifted: bool) -> Pipeline {
        let device = frame.device;
        let source = format!(
            "{}\n{VERTEX}\n{ISARD_STRUCT}{}const ISARD_CIRCUMFERENCE: f32 = {:.3};\n\n{}\n{MAIN}",
            view::WGSL,
            self.inputs.wgsl(2),
            self.circumference,
            self.code,
        );
        let entries: Vec<wgpu::BindGroupLayoutEntry> = std::iter::once(wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .chain(self.inputs.layout_entries())
        .collect();
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground layer"),
            entries: &entries,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ground layer"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ground layer"),
            bind_group_layouts: &[Some(frame.view_layout), Some(frame.ground.layout()), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = pipeline(device, &pipeline_layout, &module, frame.shared.target(), lifted);
        let group_entries: Vec<wgpu::BindGroupEntry> = std::iter::once(wgpu::BindGroupEntry {
            binding: 0,
            resource: self.isard.as_entire_binding(),
        })
        .chain(self.inputs.group_entries())
        .collect();
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground layer"),
            layout: &layout,
            entries: &group_entries,
        });

        // Popped now, its answer awaited: the scopes are a stack, another pushed before the task ran would be on top
        let popped = errors.pop();

        wasm_bindgen_futures::spawn_local(async move {
            if let Some(error) = popped.await {
                web_sys::console::error_1(&format!("isard: the ground shader does not compile: {error}").into());
            }
        });

        Pipeline {
            render: pipeline,
            group,
            lifted,
        }
    }
}

/// A ground layer's pipeline: the ground's vertex shader, the layer's fragment, premultiplied; in relief, depth tested
/// against the ground drawn just before (the same depth: `@invariant`), not written
fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    (format, samples): (wgpu::TextureFormat, u32),
    lifted: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ground layer"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &crate::render::layers::raster::VERTEX_BUFFERS,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("isard_fragment"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            front_face: wgpu::FrontFace::Cw,
            cull_mode: (!lifted).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(if lifted {
            wgpu::DepthStencilState {
                format: crate::gpu::DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }
        } else {
            crate::render::no_depth()
        }),
        multisample: crate::render::multisample(samples),
        multiview_mask: None,
        cache: None,
    })
}

impl Layer for GroundLayer {
    fn draws_on_ground(&self) -> bool {
        true
    }

    fn prepare(&mut self, frame: &Frame) -> bool {
        self.runs.clear();
        if !self.visible {
            return false;
        }

        let (min, max) = (self.min, self.max);

        self.runs = frame.ground.ground_runs(|tile_min, tile_max| {
            tile_min.x <= max.x && tile_min.y <= max.y && tile_max.x >= min.x && tile_max.y >= min.y
        });
        // Made for the relief or not: depth tested in relief only
        let lifted = frame.ground.ground_lifted();

        if self.pipeline.as_ref().is_none_or(|p| p.lifted != lifted) {
            self.pipeline = Some(self.make_pipeline(frame, lifted));
        }

        let offset = frame.camera.center - self.anchor;
        let (low, high) = (self.min - self.anchor, self.max - self.anchor);
        let ([red, green, blue], [start, end]) = frame.fog.unwrap_or(([0.0; 3], [0.0; 2]));

        frame.queue.write_buffer(
            &self.isard,
            0,
            bytemuck::bytes_of(&IsardUniforms {
                anchor_offset: [offset.x as f32, offset.y as f32],
                zoom: frame.camera.zoom as f32,
                pixel_ratio: frame.pixel_ratio as f32,
                bounds: [low.x as f32, low.y as f32, high.x as f32, high.y as f32],
                fog: [red, green, blue, 0.0],
                range: [start, end, 0.0, 0.0],
            }),
        );
        self.inputs.write(frame.queue);

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        let pass = frame.render();

        let Some(Pipeline { render, group, .. }) = &self.pipeline else {
            return;
        };

        if self.runs.is_empty() {
            return;
        }
        pass.set_pipeline(render);
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(2, group, &[]);
        encode.ground.encode_ground(pass, encode.view, encode.grid, &self.runs);
    }
}

#[wasm_bindgen]
impl Engine {
    /// Ground layer running `code` (WGSL defining `fn ground(offset: vec2f) -> vec4f`, see `render::ground`) over the
    /// ground; `names` and `types`: its uniforms (`f32`, `vec2f`, `vec4<u32>`, `mat4x4f`…), read as `u.<name>`;
    /// `anchor`: Mercator point the offsets are taken from; bounds: Mercator box it shows in. Compilation errors are
    /// reported in the console when the layer is first drawn
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on a uniform's name or type WGSL does not take
    #[wasm_bindgen(js_name = addGround)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_ground(
        &mut self,
        code: &str,
        names: Vec<String>,
        types: Vec<String>,
        anchor_x: f64,
        anchor_y: f64,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
    ) -> Result<u32, JsValue> {
        let uniforms: Vec<(String, String)> = names.into_iter().zip(types).collect();
        let layer = GroundLayer::new(
            &self.gpu.device,
            code,
            &uniforms,
            self.camera.body.circumference(),
            DVec2::new(anchor_x, anchor_y),
            (DVec2::new(min_x, min_y), DVec2::new(max_x, max_y)),
        )
        .map_err(js)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Moves the Mercator box (0-1) a ground layer shows in
    #[wasm_bindgen(js_name = setGroundBounds)]
    pub fn set_ground_bounds(&mut self, id: u32, min_x: f64, min_y: f64, max_x: f64, max_y: f64) {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            (layer.min, layer.max) = (DVec2::new(min_x, min_y), DVec2::new(max_x, max_y));
        }
    }

    /// Shows or hides a ground layer (kept, with its uniforms and textures)
    #[wasm_bindgen(js_name = setGroundVisible)]
    pub fn set_ground_visible(&mut self, id: u32, visible: bool) {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer.visible = visible;
        }
    }

    /// A uniform of a ground layer's code, as numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when no uniform `name` was declared, or for a count of numbers not its type's
    #[wasm_bindgen(js_name = setGroundUniform)]
    pub fn set_ground_uniform(&mut self, id: u32, name: &str, values: &[f64]) -> Result<(), JsValue> {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer.inputs.set_uniform(name, values).map_err(js)?;
        }

        Ok(())
    }

    /// Creates the texture `name` of a ground layer (`format`: r8, r8ui, r16ui, r16i, r32ui, r32f, rg16ui, rg32f,
    /// rgba8, rgba8ui, rgba16ui, rgba32f; `depth` 0 for 2D, else a 2D array of that many layers); `data`: its texels
    /// as bytes, or undefined for an empty texture
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on an unknown `format`, a size of 0, `data` shorter than the texels, a name WGSL does not
    /// take, or more textures than the layer takes
    #[wasm_bindgen(js_name = setGroundTexture)]
    #[expect(
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API, handed over"
    )]
    pub fn set_ground_texture(
        &mut self,
        id: u32,
        name: &str,
        format: &str,
        width: u32,
        height: u32,
        depth: u32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), JsValue> {
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer
                .inputs
                .set_texture(&device, &queue, name, format, (width, height, depth), data.as_deref())
                .map_err(js)?;
            // The shader declares it: made again with it
            layer.pipeline = None;
        }

        Ok(())
    }

    /// Replaces a region of a ground layer's texture (one layer of a 2D array)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when there is no texture `name`, or when the region is out of its bounds or `data` holds
    /// too few bytes
    #[wasm_bindgen(js_name = updateGroundTexture)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn update_ground_texture(
        &mut self,
        id: u32,
        name: &str,
        x: u32,
        y: u32,
        layer: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<(), JsValue> {
        let queue = self.gpu.queue.clone();

        if let Some(ground) = self.layer_mut::<GroundLayer>(id) {
            let region = Region {
                x,
                y,
                layer,
                width,
                height,
            };

            ground.inputs.update_texture(&queue, name, region, data).map_err(js)?;
        }

        Ok(())
    }
}
