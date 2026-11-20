//! Symbol layer: text labels at points, drawn from signed distance field glyphs (in the format of `MapLibre`'s glyph
//! ranges), with a halo, and their icons (a style's sprite, the application's images). The page shapes the text
//! (`glyphs.ts`), lays the icons out (`icons.ts`) and fills both atlases; the labels, their placement against the
//! collision grid the symbol layers share (from the top layer down) and their fading are `isard_core::cartography::symbols`'s; this draws
//! each glyph and icon as an instanced quad facing the screen (`symbols.wgsl`). In relief a label stands on the
//! ground, and the hills hide it; on the globe, a label past its horizon is not placed.
//!
//! The glyph atlas has pages of one size (the layers of a texture array), so it never runs out: the atlas coordinates
//! of a glyph count its page's rows first (`v + page × height`, as if the pages were stacked), and the shader takes the
//! page back from them.

use crate::engine::Engine;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::Shared;
use crate::render::draw::groups::Described;
use crate::render::shaders::{self, Shader};
use crate::render::shared::overlay::{DRAPE_MARGIN, Overlay};
use crate::render::shared::table::Table;
use glam::DVec2;
use isard_core::cartography::symbols::collision;
use isard_core::cartography::symbols::{Built, Labels, Quad, Relief, Scene, TEXELS, build};
use isard_core::style::{stops, stops_of};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Most pages of the glyph atlas (the least `MAX_ARRAY_TEXTURE_LAYERS` of WebGL2)
const MAX_PAGES: u32 = 256;
/// The attributes of a quad: label, rect, atlas rect, scale, angle
const ATTRIBUTES: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![0 => Uint32, 1 => Float32x4, 2 => Float32x4, 3 => Float32, 4 => Float32];
const _: () = assert!(size_of::<Quad>() == 44);

/// Runs `place` on the scene of `camera` and `view` (the frame's, or those a placement over several frames started
/// with), over the frame's relief
fn with_scene<T>(
    frame: &Frame,
    (camera, view): (&isard_core::view::camera::Camera, &isard_core::view::camera::View),
    place: impl FnOnce(&Scene) -> T,
) -> T {
    let altitude = |m: DVec2| frame.relief.and_then(|(source, _)| source.altitude(m));
    let copies = view.copies();

    place(&Scene {
        camera,
        view,
        copies: &copies,
        relief: frame.relief.map(|(source, exaggeration)| Relief {
            altitude: &altitude,
            generation: source.generation(),
            exaggeration,
        }),
    })
}

/// The glyph atlas of an engine: signed distances, one byte per texel, in pages of one size (a texture array)
pub struct GlyphAtlas {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Size of a page
    size: (u32, u32),
    /// Pages in use
    pages: u32,
}

/// The icon atlas of an engine: RGBA, premultiplied (distance field icons: the distance in alpha)
pub struct IconAtlas {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Its view kept by the GPU's memory, as a described group binds it
    image: isard_core::draw::gpu::Image,
    /// Its size, pixels
    size: (u32, u32),
}

impl IconAtlas {
    /// What a described group binds (`gpu::Image`)
    pub fn object(&self) -> isard_core::draw::gpu::Object {
        self.image.object()
    }

    /// Its size, pixels
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
}

/// The layer's uniforms, as `symbols.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SymbolUniforms {
    sizes: [f32; 4],
    misc: [f32; 4],
    depths: [f32; 4],
}

/// The pipelines of the symbol layers, made with the first: over the ground, or tested against its depth (in relief)
pub struct Pipelines {
    /// Group 2: the uniforms, the tables, the atlases
    layout: wgpu::BindGroupLayout,
    /// Group 3: the solid scene's depth from the camera (`Frame::scene_depth`)
    scene_layout: wgpu::BindGroupLayout,
    /// [over the ground, tested against the depth]
    render: [wgpu::RenderPipeline; 2],
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let texture = |binding, filterable, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let d2 = wgpu::TextureViewDimension::D2;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("symbols"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, false, d2),
                texture(2, false, d2),
                texture(3, false, d2),
                texture(4, false, d2),
                texture(5, true, wgpu::TextureViewDimension::D2Array),
                texture(6, true, d2),
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = shaders::module(device, &Shader::Symbols);
        let scene_layout = scene_depth_layout(device);
        let pipeline_layout =
            shared.pipeline_layout(device, "symbols", &[&shared.overlay_layout, &layout, &scene_layout]);
        let pipeline = |depth_stencil| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("symbols"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Quad>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fragment"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: shared.format,
                        blend: Some(crate::render::BLEND),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: Some(depth_stencil),
                multisample: crate::render::multisample(shared.samples),
                multiview_mask: None,
                cache: None,
            })
        };

        Self {
            render: [
                pipeline(crate::render::no_depth()),
                pipeline(crate::render::occluded(wgpu::StencilState::default())),
            ],
            layout,
            scene_layout,
        }
    }

    /// The pipelines of the engine's symbol layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .symbols
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A symbol layer: its labels (`isard_core::cartography::symbols::Labels`), their quads and the tables the shader reads
pub struct SymbolLayer {
    /// The labels, their placement and fading (`style` set by `setSymbolLayer`)
    pub labels: Labels,
    pipelines: Rc<Pipelines>,
    overlay: Overlay,
    uniforms: wgpu::Buffer,
    quads: wgpu::Buffer,
    quad_count: u32,
    /// Per label: offset, fill, halo, halo width, icon color (`TEXELS` texels)
    labels_table: Table,
    /// Per label, this frame: its state (`Labels::visible`)
    visible_table: Table,
    /// Per glyph of the curved texts, this frame: its offset from its anchor and its angle
    glyphs_table: Table,
    /// Per label: its text's and its icon's opacity now
    fade_table: Table,
    /// Group 2, and the atlases it binds; made again when they or the tables change
    group: Option<wgpu::BindGroup>,
    bound: (Option<wgpu::TextureView>, Option<wgpu::TextureView>),
    /// Group 3, and the scene's depth it binds (an empty texture without)
    scene_group: Option<(Option<wgpu::TextureView>, wgpu::BindGroup)>,
    redraw: Rc<dyn Fn()>,
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    /// This frame: drawn, tested against the depth
    draw: bool,
    tested: bool,
}

impl SymbolLayer {
    /// An empty layer: no label until `set_labels`; `redraw` asks for the frames of its labels' fading
    ///
    /// # Errors
    ///
    /// Never in practice: its tables start empty
    pub fn new(engine: &Engine) -> Result<Self, String> {
        let (device, shared) = (&engine.gpu.device, &engine.shared);
        let float4 = wgpu::TextureFormat::Rgba32Float;

        Ok(Self {
            labels: Labels::default(),
            pipelines: Pipelines::of(device, shared),
            overlay: Overlay::new(&shared.memory),
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("symbol layer"),
                size: size_of::<SymbolUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            quads: crate::render::layers::features::lines::buffer(device, wgpu::BufferUsages::VERTEX, &[]),
            quad_count: 0,
            labels_table: Table::new(device, "labels", float4, 0)?,
            visible_table: Table::new(device, "label states", float4, 0)?,
            glyphs_table: Table::new(device, "curved glyphs", float4, 0)?,
            fade_table: Table::new(device, "label fades", float4, 0)?,
            group: None,
            bound: (None, None),
            scene_group: None,
            redraw: engine.redraw.clone(),
            origin: DVec2::ZERO,
            min: DVec2::ZERO,
            max: DVec2::ZERO,
            draw: false,
            tested: false,
        })
    }

    /// Replaces the labels: anchors (Mercator, interleaved), their boxes (4 floats each), styles (`LABEL_FLOATS` each),
    /// glyph quads (`QUAD_FLOATS` each) and the lines of their curved texts (`paths`, see `isard_core::cartography::symbols::build`)
    ///
    /// # Errors
    ///
    /// When the labels need a table past the GPU's largest texture: the layer then keeps its labels
    pub fn set_labels(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (anchors, boxes, styles): (&[f64], &[f32], &[f32]),
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), String> {
        let Built {
            labels,
            table,
            quads: data,
            min,
            max,
            origin,
            curved,
        } = build(anchors, boxes, styles, quads, paths);
        let count = labels.len();
        // Larger tables first if they do not fit: if one cannot be made, the layer keeps its labels
        let grown = [
            self.labels_table.grown(device, count * TEXELS)?,
            self.visible_table.grown(device, count)?,
            self.glyphs_table.grown(device, curved)?,
            self.fade_table.grown(device, count)?,
        ];

        for (table, grown) in [
            &mut self.labels_table,
            &mut self.visible_table,
            &mut self.glyphs_table,
            &mut self.fade_table,
        ]
        .into_iter()
        .zip(grown)
        {
            if let Some(grown) = grown {
                *table = grown;
                self.group = None;
            }
        }
        self.labels_table.write(queue, bytemuck::cast_slice(&table));
        self.quads = crate::render::layers::features::lines::buffer(
            device,
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&data),
        );
        self.quad_count = data.len() as u32;
        (self.min, self.max, self.origin) = (min, max, origin);
        self.labels.set(labels, data.len(), curved);
        // The extent changed: a new page table
        self.overlay.invalidate();

        Ok(())
    }

    /// Group 2: the uniforms, the tables, the atlases (the empty ones without)
    fn make_group(&self, frame: &Frame) -> wgpu::BindGroup {
        let shared = frame.shared;
        let views = [
            self.labels_table.view(),
            self.visible_table.view(),
            self.glyphs_table.view(),
            self.fade_table.view(),
        ];
        let glyphs = frame.glyphs.map_or(&shared.empty_glyphs, |g| &g.view);
        let icons = frame.icons.map_or(&shared.empty_icons, |i| &i.view);
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: self.uniforms.as_entire_binding(),
        }];

        entries.extend(views.iter().zip(1..).map(|(view, binding)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        }));
        entries.extend([
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(glyphs),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(icons),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
        ]);

        frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("symbols"),
            layout: &self.pipelines.layout,
            entries: &entries,
        })
    }
}

impl Layer for SymbolLayer {
    fn above_shadows(&self) -> bool {
        true
    }

    fn wants_scene_depth(&self) -> bool {
        self.labels.style.occluded
    }

    fn place(&mut self, frame: &Frame, grid: &mut collision::Grid, full: bool) -> bool {
        let labels = &mut self.labels;

        with_scene(frame, (frame.camera, frame.view), |scene| {
            labels.place(scene, grid, full)
        })
    }

    fn place_step(
        &mut self,
        frame: &Frame,
        at: (&isard_core::view::camera::Camera, &isard_core::view::camera::View),
        grid: &mut collision::Grid,
        stop: &mut dyn FnMut() -> bool,
    ) -> bool {
        let labels = &mut self.labels;

        with_scene(frame, at, |scene| labels.place_step(scene, grid, stop))
    }

    fn commit_placement(&mut self) {
        self.labels.commit();
    }

    fn forget_placement(&mut self) {
        self.labels.forget_placement();
    }

    fn prepare(&mut self, frame: &Frame) -> bool {
        let (glyphs, icons) = (frame.glyphs, frame.icons);

        self.draw = (glyphs.is_some() || icons.is_some()) && self.labels.shows(frame.camera.zoom);
        if !self.draw {
            return false;
        }

        let pad = DVec2::splat(DRAPE_MARGIN);

        self.overlay
            .prepare(&frame.scene(), self.origin, (self.min - pad, self.max + pad));

        let labels = &mut self.labels;

        if labels.step_fade(crate::host::now()) {
            (self.redraw)();
        }
        if labels.fade_changed {
            self.fade_table.write(frame.queue, bytemuck::cast_slice(&labels.fade));
            labels.fade_changed = false;
        }
        if labels.states_changed {
            // The states changed: one write
            self.visible_table
                .write(frame.queue, bytemuck::cast_slice(&labels.visible));
            self.glyphs_table
                .write(frame.queue, bytemuck::cast_slice(&labels.glyph_state));
            labels.states_changed = false;
        }

        let atlas = glyphs.map_or((1, 1), |g| g.size);
        let icon = icons.map_or((1, 1), |i| i.size);

        // Hidden whole behind the solid scene when its depth is there, else cut by the depth test
        let behind = frame.scene_depth.filter(|_| labels.style.occluded);

        frame.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&SymbolUniforms {
                sizes: [atlas.0 as f32, atlas.1 as f32, icon.0 as f32, icon.1 as f32],
                misc: [
                    frame.pixel_ratio as f32,
                    stops(&labels.style.opacity, frame.camera.zoom) as f32,
                    frame.night,
                    if frame.view.orthographic { 1.0 } else { 0.0 },
                ],
                depths: [
                    frame.view.near as f32,
                    frame.view.far as f32,
                    frame.view.vertical as f32,
                    if behind.is_some() { 1.0 } else { 0.0 },
                ],
            }),
        );

        // Cut by the depth in relief (the hills), and by the buildings when the scene's depth is not there
        self.tested = frame.relief.is_some() || (labels.style.occluded && behind.is_none());
        if self
            .scene_group
            .as_ref()
            .is_none_or(|(bound, _)| bound.as_ref() != behind)
        {
            let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("symbols scene depth"),
                layout: &self.pipelines.scene_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(behind.unwrap_or(&frame.shared.empty_icons)),
                }],
            });

            self.scene_group = Some((behind.cloned(), group));
        }

        let bound = (glyphs.map(|g| g.view.clone()), icons.map(|i| i.view.clone()));

        if self.group.is_none() || bound != self.bound {
            self.group = Some(self.make_group(frame));
            self.bound = bound;
        }

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        let pass = frame.render();

        let Some(group) = self.group.as_ref().filter(|_| self.draw && self.quad_count > 0) else {
            return;
        };
        let Some((_, scene_group)) = &self.scene_group else {
            return;
        };

        pass.set_pipeline(&self.pipelines.render[usize::from(self.tested)]);
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, &self.overlay.group(encode.shared), &[]);
        pass.set_bind_group(2, group, &[]);
        pass.set_bind_group(3, scene_group, &[]);
        pass.set_vertex_buffer(0, self.quads.slice(..));
        pass.draw(0..4, 0..self.quad_count);
    }
}

/// The layout of group 3: the solid scene's depth in a color, read by the vertices
fn scene_depth_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("symbols scene depth"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

/// The size of an atlas of `width` × `height`, if positive and within the GPU's largest texture (`most`)
fn atlas_size(width: i32, height: i32, most: u32) -> Option<(u32, u32)> {
    let side = |length: i32| {
        u32::try_from(length)
            .ok()
            .filter(|&length| length > 0 && length <= most)
    };

    Some((side(width)?, side(height)?))
}

/// Whether a region of `width` × `height` at (`x`, `y`) lies in an image of `size`
fn region_fits(x: i32, y: i32, width: i32, height: i32, size: (u32, u32)) -> bool {
    let inside =
        |at: i32, length: i32, size: u32| at >= 0 && length > 0 && i64::from(at) + i64::from(length) <= i64::from(size);

    inside(x, width, size.0) && inside(y, height, size.1)
}

/// Bytes of a region of `width` × `height` texels of `texel` bytes, if positive and not overflowing
fn region_bytes(width: i32, height: i32, texel: usize) -> Option<usize> {
    usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(texel)
}

/// Writes a region of an atlas (`texel` bytes a texel) at a layer: `data`, its texels row after row
fn write_region(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    layer: u32,
    (x, y): (i32, i32),
    (width, height): (i32, i32),
    texel: usize,
    data: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: x as u32,
                y: y as u32,
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width as u32 * texel as u32),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
    );
}

/// An atlas texture: `layers` of `width` × `height`
fn atlas_texture(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
    layers: u32,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

#[wasm_bindgen]
impl Engine {
    /// An empty symbol layer
    ///
    /// # Errors
    ///
    /// Never in practice: its tables start empty
    #[wasm_bindgen(js_name = addSymbols)]
    pub fn add_symbols(&mut self) -> Result<u32, crate::host::Error> {
        let layer = SymbolLayer::new(self)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Labels of a symbol layer, shaped by the page: anchors (Mercator, interleaved), their texts' boxes (min x, min y,
    /// max x, max y, CSS pixels from the anchor), styles (37 floats each, see `LABEL_FLOATS`), glyph and icon quads
    /// (11 floats each, see `QUAD_FLOATS`) and the lines their curved texts follow (`paths`: for each label, its number
    /// of points, the index of its anchor among them, then the points, Mercator; 0, 0 and none for the others)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the labels need a table past the GPU's largest texture; the layer then keeps its
    /// labels
    #[wasm_bindgen(js_name = setSymbols)]
    pub fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), crate::host::Error> {
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<SymbolLayer>(id) {
            layer.set_labels(&device, &queue, (anchors, boxes, styles), quads, paths)?;
        }

        Ok(())
    }

    /// Layer-wide style of a symbol layer: size scale and opacity as zoom stops (four zooms then four values each),
    /// zoom range, visibility, hidden by the buildings
    #[wasm_bindgen(js_name = setSymbolLayer)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    ) {
        if let Some(layer) = self.layer_mut::<SymbolLayer>(id) {
            let style = &mut layer.labels.style;

            if let Some(size) = stops_of(size) {
                style.size = size;
            }
            if let Some(opacity) = stops_of(opacity) {
                style.opacity = opacity;
            }
            style.min_zoom = min_zoom;
            style.max_zoom = max_zoom;
            style.visible = visible;
            style.occluded = occluded;
        }
    }

    /// The glyph atlas shared by the symbol layers, one page: `width` × `height` bytes of signed distances
    /// (allocated again, filled with `data` if given)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) as `setGlyphPages` does
    #[wasm_bindgen(js_name = setGlyphAtlas)]
    pub fn set_glyph_atlas(
        &mut self,
        width: i32,
        height: i32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), crate::host::Error> {
        self.set_glyph_pages(width, height, 1)?;
        if let Some(data) = data {
            self.update_glyph_page(0, 0, 0, width, height, &data);
        }

        Ok(())
    }

    /// The glyph atlas shared by the symbol layers, `pages` pages of `width` × `height` bytes of signed distances,
    /// allocated again and empty (`updateGlyphPage` fills them). A glyph on page `p` at row `v` has the atlas
    /// coordinate `v + p × height`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `width` or `height` is not positive or past the GPU's largest texture, or `pages`
    /// is not 1 to 256
    #[wasm_bindgen(js_name = setGlyphPages)]
    pub fn set_glyph_pages(&mut self, width: i32, height: i32, pages: i32) -> Result<(), crate::host::Error> {
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let pages = u32::try_from(pages).unwrap_or(0);
        let Some(size) = atlas_size(width, height, most).filter(|_| (1..=MAX_PAGES).contains(&pages)) else {
            return Err("glyph atlas: a positive size and 1 to 256 pages expected".into());
        };

        let texture = atlas_texture(
            &self.gpu.device,
            "glyph atlas",
            wgpu::TextureFormat::R8Unorm,
            size,
            crate::render::array_layers(pages),
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });

        self.glyphs = Some(GlyphAtlas {
            texture,
            view,
            size,
            pages,
        });

        Ok(())
    }

    /// The icon atlas shared by the symbol layers: `width` × `height` RGBA texels, premultiplied, allocated again
    /// and empty (`updateIconAtlas` fills it)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `width` or `height` is not positive or past the GPU's largest texture
    #[wasm_bindgen(js_name = setIconAtlas)]
    pub fn set_icon_atlas(&mut self, width: i32, height: i32) -> Result<(), crate::host::Error> {
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let Some(size) = atlas_size(width, height, most) else {
            return Err("icon atlas: a positive size expected".into());
        };

        let texture = atlas_texture(&self.gpu.device, "icon atlas", wgpu::TextureFormat::Rgba8Unorm, size, 1);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let image = self.shared.memory.image(view.clone());

        self.icons = Some(IconAtlas {
            texture,
            view,
            image,
            size,
        });

        Ok(())
    }

    /// A region of the icon atlas: `width` × `height` RGBA texels (premultiplied) at (`x`, `y`)
    #[wasm_bindgen(js_name = updateIconAtlas)]
    pub fn update_icon_atlas(&mut self, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        let Some(atlas) = &self.icons else {
            return;
        };
        let Some(len) = region_bytes(width, height, 4) else {
            return;
        };

        if data.len() >= len && region_fits(x, y, width, height, atlas.size) {
            write_region(
                &self.gpu.queue,
                &atlas.texture,
                0,
                (x, y),
                (width, height),
                4,
                &data[..len],
            );
        }
    }

    /// A region of the first page of the glyph atlas: `width` × `height` bytes at (`x`, `y`)
    #[wasm_bindgen(js_name = updateGlyphAtlas)]
    pub fn update_glyph_atlas(&mut self, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        self.update_glyph_page(0, x, y, width, height, data);
    }

    /// A region of a page of the glyph atlas: `width` × `height` bytes at (`x`, `y`) of the page
    #[wasm_bindgen(js_name = updateGlyphPage)]
    pub fn update_glyph_page(&mut self, page: i32, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        let Some(atlas) = &self.glyphs else {
            return;
        };
        let Some(len) = region_bytes(width, height, 1) else {
            return;
        };
        let Ok(page) = u32::try_from(page) else {
            return;
        };

        if data.len() >= len && page < atlas.pages && region_fits(x, y, width, height, atlas.size) {
            write_region(
                &self.gpu.queue,
                &atlas.texture,
                page,
                (x, y),
                (width, height),
                1,
                &data[..len],
            );
        }
    }
}
