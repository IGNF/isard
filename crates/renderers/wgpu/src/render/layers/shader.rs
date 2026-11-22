//! Shader layers: geometry the page gives (its vertices' attributes, indices) drawn with its own WGSL among the layers,
//! through the engine's pipelines: on WebGPU and on the WebGL2 fallback alike (naga translates the WGSL to GLSL there),
//! with the frame's depth and antialiasing, picked as the other layers; a solid one drawn into the scene's depth too
//! (`Layer::encode_depth`): it casts the sun's shadows and hides the labels behind it. A custom layer draws with the page's own
//! `GPUDevice`, which the fallback has not; this one hands the engine the shader and the buffers instead.
//!
//! The page's WGSL defines `@vertex fn vertex(v: Vertex) -> …` and `@fragment fn fragment(…) -> @location(0) vec4f`.
//! Before it come the view's WGSL (`view.wgsl`), `struct Vertex` (the attributes in the order given, at locations 0
//! and up, then `vertex_index` and `instance_index`), the engine's uniforms (`isard`: the matrix from the frame at
//! the layer's anchor, in metres east, north, up, to the view's local frame, made in f64 relative to the camera; the
//! canvas, the time, the pixel ratio, the zoom), `isard_clip(p)` (through the view drawn: the camera's, the sun's, a
//! probe's), `isard_color(color, feature)` (the color, or in
//! the picking pass the feature's), and the page's uniforms and textures (`render::shared::inputs`).

use crate::engine::Engine;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::shaders::{self, Shader};
use crate::render::shared::inputs::{Inputs, Region};
use glam::DVec3;
use std::fmt::Write as _;
use wasm_bindgen::prelude::*;
use wgpu::util::DeviceExt as _;

/// Attributes a layer takes at most: the vertex buffers of WebGL2
const MAX_ATTRIBUTES: usize = 8;

/// The engine's uniforms of a shader layer (`isard` in its shader)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IsardUniforms {
    local: [f32; 16],
    size: [f32; 2],
    time: f32,
    pixel_ratio: f32,
    zoom: f32,
    pad: [f32; 3],
}

/// How a layer's colors are laid over the frame
#[derive(Clone, Copy, PartialEq, Eq)]
enum Blend {
    /// Over what is behind, by their alpha (as the other layers)
    Alpha,
    /// Added to what is behind (glows, particles)
    Additive,
    /// Replacing it
    Opaque,
}

impl Blend {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "alpha" => Ok(Self::Alpha),
            "additive" => Ok(Self::Additive),
            "opaque" => Ok(Self::Opaque),
            _ => Err(format!(
                "shader layer: unknown blend {name:?} (alpha, additive, opaque)"
            )),
        }
    }

    fn state(self) -> Option<wgpu::BlendState> {
        let add = |src_factor, dst_factor| wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };

        match self {
            Self::Alpha => Some(crate::render::BLEND),
            Self::Additive => Some(wgpu::BlendState {
                color: add(wgpu::BlendFactor::SrcAlpha, wgpu::BlendFactor::One),
                alpha: add(wgpu::BlendFactor::Zero, wgpu::BlendFactor::One),
            }),
            Self::Opaque => None,
        }
    }
}

/// The topology by its name
fn topology(name: &str) -> Result<wgpu::PrimitiveTopology, String> {
    match name {
        "triangles" => Ok(wgpu::PrimitiveTopology::TriangleList),
        "triangle-strip" => Ok(wgpu::PrimitiveTopology::TriangleStrip),
        "lines" => Ok(wgpu::PrimitiveTopology::LineList),
        "line-strip" => Ok(wgpu::PrimitiveTopology::LineStrip),
        "points" => Ok(wgpu::PrimitiveTopology::PointList),
        _ => Err(format!(
            "shader layer: unknown topology {name:?} (triangles, triangle-strip, lines, line-strip, points)"
        )),
    }
}

/// An attribute of the vertices (or of the instances): its name in `Vertex`, its numbers a vertex (1 to 4: `f32`,
/// `vec2f`…), its buffer and how many vertices it holds
struct Attribute {
    name: String,
    size: u32,
    instanced: bool,
    buffer: wgpu::Buffer,
    count: u32,
}

impl Attribute {
    fn wgsl_type(&self) -> &'static str {
        ["f32", "vec2<f32>", "vec3<f32>", "vec4<f32>"][self.size as usize - 1]
    }

    fn format(&self) -> wgpu::VertexFormat {
        [
            wgpu::VertexFormat::Float32,
            wgpu::VertexFormat::Float32x2,
            wgpu::VertexFormat::Float32x3,
            wgpu::VertexFormat::Float32x4,
        ][self.size as usize - 1]
    }
}

/// What draws the layer: its pipelines (the frame's, the picking pass's) and group, made again when its attributes'
/// layout or its textures change
struct Pipelines {
    frame: wgpu::RenderPipeline,
    pick: Option<wgpu::RenderPipeline>,
    /// Into the scene's depth, a solid layer
    depth: Option<wgpu::RenderPipeline>,
    group: wgpu::BindGroup,
}

/// How a shader layer draws: its topology, blending, depth and faces
struct Look {
    topology: wgpu::PrimitiveTopology,
    blend: Blend,
    /// Solid: writes the frame's depth (hides what is drawn after it) and the scene's (casts the sun's shadows, hides
    /// the labels behind it)
    solid: bool,
    /// Its back faces culled (triangles counter-clockwise on screen are its front)
    cull: bool,
}

/// A shader layer: the page's geometry and WGSL, its uniforms and textures, at its anchor
pub struct ShaderLayer {
    code: String,
    look: Look,
    pickable: bool,
    inputs: Inputs,
    isard: wgpu::Buffer,
    attributes: Vec<Attribute>,
    /// Its indices and their count; None: drawn in the vertices' order
    indices: Option<(wgpu::Buffer, u32)>,
    /// Vertices and instances drawn when given (else as many as the attributes hold, one instance)
    vertices: Option<u32>,
    instances: Option<u32>,
    /// The anchor: longitude, latitude (degrees), altitude (metres above the ellipsoid, as the relief is drawn)
    anchor: DVec3,
    /// None until made, and again when the layout changes
    pipelines: Option<Pipelines>,
    /// Drawn at all (the page's toggle)
    pub visible: bool,
}

impl ShaderLayer {
    fn new(
        device: &wgpu::Device,
        code: &str,
        uniforms: &[(String, String)],
        look: Look,
        pickable: bool,
        anchor: DVec3,
    ) -> Result<Self, String> {
        Ok(Self {
            code: code.to_owned(),
            look,
            pickable,
            inputs: Inputs::new(device, uniforms, wgpu::ShaderStages::VERTEX_FRAGMENT)
                .map_err(|error| format!("shader layer: {error}"))?,
            isard: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shader layer isard"),
                size: size_of::<IsardUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            attributes: Vec::new(),
            indices: None,
            vertices: None,
            instances: None,
            anchor,
            pipelines: None,
            visible: true,
        })
    }

    /// Creates or replaces attribute `name`: `size` numbers a vertex (or an instance, `instanced`)
    fn set_attribute(
        &mut self,
        device: &wgpu::Device,
        name: &str,
        data: &[f32],
        size: u32,
        instanced: bool,
    ) -> Result<(), String> {
        let valid = !name.is_empty()
            && !name.starts_with("isard")
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit());

        if !valid || name == "vertex_index" || name == "instance_index" {
            return Err(format!("shader layer: attribute {name:?} is not a name it takes"));
        }
        if !(1..=4).contains(&size) {
            return Err(format!(
                "shader layer: attribute {name}: {size} numbers a vertex (1 to 4)"
            ));
        }

        let at = self.attributes.iter().position(|a| a.name == name);

        if at.is_none() && self.attributes.len() >= MAX_ATTRIBUTES {
            return Err(format!("shader layer: too many attributes ({MAX_ATTRIBUTES} at most)"));
        }

        // A buffer of at least one vertex: an empty one cannot be bound
        let padded: Vec<f32> = data
            .iter()
            .copied()
            .chain(std::iter::repeat_n(0.0, (size as usize).saturating_sub(data.len())))
            .collect();
        let attribute = Attribute {
            name: name.to_owned(),
            size,
            instanced,
            buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(name),
                contents: bytemuck::cast_slice(&padded),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            count: (data.len() / size as usize) as u32,
        };

        if let Some(at) = at {
            let old = &self.attributes[at];

            // Its type or step changed: the shader and pipeline with it
            if old.size != size || old.instanced != instanced {
                self.pipelines = None;
            }
            self.attributes[at] = attribute;
        } else {
            self.attributes.push(attribute);
            self.pipelines = None;
        }

        Ok(())
    }

    /// The vertices of a draw: the indices', the page's count, or as many as every attribute of the vertices holds
    fn vertex_count(&self) -> u32 {
        self.indices.as_ref().map_or_else(
            || {
                self.vertices.unwrap_or_else(|| {
                    self.attributes
                        .iter()
                        .filter(|a| !a.instanced)
                        .map(|a| a.count)
                        .min()
                        .unwrap_or(0)
                })
            },
            |(_, count)| *count,
        )
    }

    /// The instances of a draw: the page's count, or as many as every attribute of the instances holds, else one
    fn instance_count(&self) -> u32 {
        self.instances.unwrap_or_else(|| {
            self.attributes
                .iter()
                .filter(|a| a.instanced)
                .map(|a| a.count)
                .min()
                .unwrap_or(1)
        })
    }

    /// `struct Vertex` of the attributes
    fn vertex_struct(&self) -> String {
        let members = (0..)
            .zip(&self.attributes)
            .fold(String::new(), |mut out, (location, a)| {
                let _ = writeln!(out, "  @location({location}) {}: {},", a.name, a.wgsl_type());

                out
            });

        format!(
            "struct Vertex {{\n{members}  @builtin(vertex_index) vertex_index: u32,\n  @builtin(instance_index) instance_index: u32,\n}}\n"
        )
    }

    /// Its pipelines and group for the attributes and textures it has; the compilation's errors reported in the
    /// console
    fn make_pipelines(&self, frame: &Frame) -> Pipelines {
        let device = frame.device;
        let entries: Vec<wgpu::BindGroupLayoutEntry> = std::iter::once(wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
            label: Some("shader layer"),
            entries: &entries,
        });
        let module = shaders::module(
            device,
            &Shader::PageGeometry {
                vertex: &self.vertex_struct(),
                inputs: &self.inputs.wgsl(1),
                code: &self.code,
            },
        );
        let pipeline_layout = frame.shared.pipeline_layout(device, "shader layer", &[&layout]);
        let attributes: Vec<[wgpu::VertexAttribute; 1]> = (0..)
            .zip(&self.attributes)
            .map(|(location, a)| {
                [wgpu::VertexAttribute {
                    format: a.format(),
                    offset: 0,
                    shader_location: location,
                }]
            })
            .collect();
        let buffers: Vec<Option<wgpu::VertexBufferLayout>> = self
            .attributes
            .iter()
            .zip(&attributes)
            .map(|(a, attribute)| {
                Some(wgpu::VertexBufferLayout {
                    array_stride: u64::from(a.size) * 4,
                    step_mode: if a.instanced {
                        wgpu::VertexStepMode::Instance
                    } else {
                        wgpu::VertexStepMode::Vertex
                    },
                    attributes: attribute,
                })
            })
            .collect();
        let pipeline = |pick| {
            render_pipeline(
                device,
                frame.shared,
                (&pipeline_layout, &module, &buffers),
                &self.look,
                pick,
            )
        };
        let group_entries: Vec<wgpu::BindGroupEntry> = std::iter::once(wgpu::BindGroupEntry {
            binding: 0,
            resource: self.isard.as_entire_binding(),
        })
        .chain(self.inputs.group_entries())
        .collect();
        let pipelines = Pipelines {
            frame: pipeline(false),
            pick: self.pickable.then(|| pipeline(true)),
            depth: self.look.solid.then(|| {
                crate::render::depth_pipeline(
                    device,
                    &pipeline_layout,
                    (&module, "vertex", "fragment_depth", false),
                    &buffers,
                    primitive(&self.look),
                    wgpu::StencilState::default(),
                )
            }),
            group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shader layer"),
                layout: &layout,
                entries: &group_entries,
            }),
        };
        // Popped now, its answer awaited: the scopes are a stack, another pushed before the task ran would be on top
        let popped = errors.pop();

        crate::host::spawn(async move {
            if let Some(error) = popped.await {
                crate::host::error(&format!("isard: the shader layer does not compile: {error}"));
            }
        });

        pipelines
    }

    /// Records its draw with `pipeline`
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, pipeline: &wgpu::RenderPipeline) {
        let Some(Pipelines { group, .. }) = &self.pipelines else {
            return;
        };
        let (vertices, instances) = (self.vertex_count(), self.instance_count());

        if vertices == 0 || instances == 0 {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, group, &[]);
        for (slot, attribute) in (0..).zip(&self.attributes) {
            pass.set_vertex_buffer(slot, attribute.buffer.slice(..));
        }
        match &self.indices {
            Some((indices, count)) => {
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*count, 0, 0..instances);
            }
            None => pass.draw(0..vertices, 0..instances),
        }
    }
}

/// Its primitives: the topology, its triangles counter-clockwise on screen its front, the back culled if asked
fn primitive(look: &Look) -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        topology: look.topology,
        front_face: wgpu::FrontFace::Ccw,
        cull_mode: look.cull.then_some(wgpu::Face::Back),
        ..Default::default()
    }
}

/// A shader layer's pipeline into the frame, or into the picking pass (`pick`: not blended, single sampled)
fn render_pipeline(
    device: &wgpu::Device,
    shared: &crate::render::Shared,
    (layout, module, buffers): (
        &wgpu::PipelineLayout,
        &wgpu::ShaderModule,
        &[Option<wgpu::VertexBufferLayout>],
    ),
    look: &Look,
    pick: bool,
) -> wgpu::RenderPipeline {
    let target = wgpu::ColorTargetState {
        blend: if pick { None } else { look.blend.state() },
        ..shared.color_target(pick)
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("shader layer"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fragment"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(target)],
        }),
        primitive: primitive(look),
        // Hidden by what stands before it; hiding what is drawn after it when it writes the depth (and always in the
        // picking pass: the nearest is picked)
        depth_stencil: Some(wgpu::DepthStencilState {
            format: crate::gpu::DEPTH,
            depth_write_enabled: Some(pick || look.solid),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: shared.multisample(pick),
        multiview_mask: None,
        cache: None,
    })
}

impl isard_engine::layer::LayerState for ShaderLayer {
    fn solid(&self) -> bool {
        self.look.solid && self.visible
    }

    fn pickable(&self) -> bool {
        self.pickable && self.visible
    }

    // Its frame is at the anchor's copy of the world nearest the view's center
    fn repeats(&self) -> bool {
        false
    }
}

impl Layer for ShaderLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        if !self.visible {
            return false;
        }
        if self.pipelines.is_none() {
            self.pipelines = Some(self.make_pipelines(frame));
        }

        let local = frame.view.enu_matrix(self.anchor).as_mat4().to_cols_array();

        frame.queue.write_buffer(
            &self.isard,
            0,
            bytemuck::bytes_of(&IsardUniforms {
                local,
                size: [frame.canvas.0 as f32, frame.canvas.1 as f32],
                time: (crate::host::now() / 1000.0) as f32,
                pixel_ratio: frame.pixel_ratio as f32,
                zoom: frame.camera.zoom as f32,
                pad: [0.0; 3],
            }),
        );
        self.inputs.write(frame.queue);

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if !self.visible {
            return;
        }
        if let Some(pipelines) = &self.pipelines {
            self.draw(frame.render(), encode, &pipelines.frame);
        }
    }

    fn encode_depth(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if let Some(depth) = self
            .pipelines
            .as_ref()
            .and_then(|p| p.depth.as_ref())
            .filter(|_| self.visible)
        {
            self.draw(pass, encode, depth);
        }
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if let Some(pick) = self.pipelines.as_ref().and_then(|p| p.pick.as_ref()) {
            self.draw(pass, encode, pick);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Shader layer drawing the page's geometry with `code` (WGSL defining `vertex` and `fragment`, see
    /// `render::layers::shader`); `names` and `types`: its uniforms, read as `u.<name>`; anchored at `lon`, `lat`,
    /// `altitude`; `topology`: triangles, triangle-strip, lines, line-strip, points; `blend`: alpha, additive,
    /// opaque; `solid`: drawn into the frame's depth and the scene's. Compilation errors are reported in the console
    /// when the layer is first drawn
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on a uniform's name or type WGSL does not take, an unknown topology or blend
    #[wasm_bindgen(js_name = addShaderLayer)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_shader_layer(
        &mut self,
        code: &str,
        names: Vec<String>,
        types: Vec<String>,
        lon: f64,
        lat: f64,
        altitude: f64,
        topology_name: &str,
        blend: &str,
        solid: bool,
        cull: bool,
        pickable: bool,
    ) -> Result<u32, crate::host::Error> {
        let uniforms: Vec<(String, String)> = names.into_iter().zip(types).collect();
        let look = Look {
            topology: topology(topology_name)?,
            blend: Blend::parse(blend)?,
            solid,
            cull,
        };
        let layer = ShaderLayer::new(
            &self.gpu.device,
            code,
            &uniforms,
            look,
            pickable,
            DVec3::new(lon, lat, altitude),
        )?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Creates or replaces attribute `name` of a shader layer: `size` numbers (1 to 4) a vertex, or an instance
    /// (`instanced`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on a name WGSL does not take, a size out of 1 to 4, or more attributes than a layer takes
    #[wasm_bindgen(js_name = setShaderAttribute)]
    pub fn set_shader_attribute(
        &mut self,
        id: u32,
        name: &str,
        data: &[f32],
        size: u32,
        instanced: bool,
    ) -> Result<(), crate::host::Error> {
        let device = self.gpu.device.clone();

        if let Some(layer) = self.layer_mut::<ShaderLayer>(id) {
            layer.set_attribute(&device, name, data, size, instanced)?;
        }

        Ok(())
    }

    /// The indices of a shader layer's vertices; undefined: drawn in their order
    #[wasm_bindgen(js_name = setShaderIndices)]
    pub fn set_shader_indices(&mut self, id: u32, indices: Option<Box<[u32]>>) {
        let device = self.gpu.device.clone();

        if let Some(layer) = self.layer_mut::<ShaderLayer>(id) {
            layer.indices = indices.map(|indices| {
                // A buffer of at least one index: an empty one cannot be bound
                let contents: Vec<u32> = if indices.is_empty() { vec![0] } else { indices.to_vec() };

                (
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("shader layer indices"),
                        contents: bytemuck::cast_slice(&contents),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    indices.len() as u32,
                )
            });
        }
    }

    /// The vertices and instances a shader layer draws (undefined: as many as its attributes hold, one instance)
    #[wasm_bindgen(js_name = setShaderCounts)]
    pub fn set_shader_counts(&mut self, id: u32, vertices: Option<u32>, instances: Option<u32>) {
        if let Some(layer) = self.layer_mut::<ShaderLayer>(id) {
            (layer.vertices, layer.instances) = (vertices, instances);
        }
    }

    /// Moves a shader layer's anchor (degrees, metres above the ellipsoid)
    #[wasm_bindgen(js_name = setShaderAnchor)]
    pub fn set_shader_anchor(&mut self, id: u32, lon: f64, lat: f64, altitude: f64) {
        if let Some(layer) = self.layer_mut::<ShaderLayer>(id) {
            layer.anchor = DVec3::new(lon, lat, altitude);
        }
    }

    /// Shows or hides a shader layer (kept, with its buffers, uniforms and textures)
    #[wasm_bindgen(js_name = setShaderVisible)]
    pub fn set_shader_visible(&mut self, id: u32, visible: bool) {
        if let Some(layer) = self.layer_mut::<ShaderLayer>(id) {
            layer.visible = visible;
        }
    }

    /// A uniform of a shader layer's code, as numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when no uniform `name` was declared, or for a count of numbers not its type's
    #[wasm_bindgen(js_name = setShaderUniform)]
    pub fn set_shader_uniform(&mut self, id: u32, name: &str, values: &[f64]) -> Result<(), crate::host::Error> {
        if let Some(layer) = self.layer_mut::<ShaderLayer>(id) {
            layer
                .inputs
                .set_uniform(name, values)
                .map_err(|error| format!("shader layer: {error}"))?;
        }

        Ok(())
    }

    /// Creates the texture `name` of a shader layer, as `setGroundTexture`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on an unknown `format`, a size of 0, `data` shorter than the texels, a name WGSL does not
    /// take, or more textures than the layer takes
    #[wasm_bindgen(js_name = setShaderTexture)]
    #[expect(
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API, handed over"
    )]
    pub fn set_shader_texture(
        &mut self,
        id: u32,
        name: &str,
        format: &str,
        width: u32,
        height: u32,
        depth: u32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), crate::host::Error> {
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<ShaderLayer>(id) {
            layer
                .inputs
                .set_texture(&device, &queue, name, format, (width, height, depth), data.as_deref())
                .map_err(|error| format!("shader layer: {error}"))?;
            // The shader declares it: made again with it
            layer.pipelines = None;
        }

        Ok(())
    }

    /// Replaces a region of a shader layer's texture (one layer of a 2D array)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when there is no texture `name`, or when the region is out of its bounds or `data` holds
    /// too few bytes
    #[wasm_bindgen(js_name = updateShaderTexture)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn update_shader_texture(
        &mut self,
        id: u32,
        name: &str,
        x: u32,
        y: u32,
        layer: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<(), crate::host::Error> {
        let queue = self.gpu.queue.clone();

        if let Some(shader) = self.layer_mut::<ShaderLayer>(id) {
            let region = Region {
                x,
                y,
                layer,
                width,
                height,
            };

            shader
                .inputs
                .update_texture(&queue, name, region, data)
                .map_err(|error| format!("shader layer: {error}"))?;
        }

        Ok(())
    }
}

/// A custom layer of the scene's (`isard_scene::custom`: an application's own WGSL, any backend's), drawn from its list:
/// a native host's (the page has its shader layers, `ShaderLayer`)
#[cfg(not(target_arch = "wasm32"))]
impl Layer for isard_scene::custom::CustomLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        isard_engine::layer::SceneLayer::prepare(self, &frame.scene())
    }

    fn draws(&self) -> Option<(&isard_core::draw::DrawList, &dyn crate::render::draw::Resources)> {
        Some((isard_engine::layer::SceneLayer::list(self).0, self))
    }

    fn scene_draws(&self) -> Option<(&isard_core::draw::DrawList, &dyn isard_core::draw::Resources)> {
        Some(isard_engine::layer::SceneLayer::list(self))
    }
}

/// The custom layers of a native host (Rust): an application's own WGSL drawn as any layer (`isard_core::draw::custom`)
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// A custom layer of `material` at `anchor` (longitude, latitude in degrees, altitude in metres above the
    /// ellipsoid); its id. Its attributes, indices and uniforms given through `wgsl_layer_mut`
    ///
    /// # Errors
    ///
    /// Its material not well described (`custom::intern`)
    pub fn add_wgsl_layer(
        &mut self,
        material: isard_core::draw::custom::CustomMaterial,
        anchor: DVec3,
    ) -> Result<u32, String> {
        let layer = isard_scene::custom::CustomLayer::new(&self.shared.memory, material, anchor)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The custom layer of this id, with the GPU's memory its buffers are written into
    pub fn wgsl_layer_mut(
        &mut self,
        id: u32,
    ) -> Option<(&mut isard_scene::custom::CustomLayer, &dyn isard_core::draw::gpu::Gpu)> {
        let layer = self
            .map
            .layers
            .scene_layer_mut::<isard_scene::custom::CustomLayer>(id)?;

        Some((layer, &self.shared.memory))
    }
}
