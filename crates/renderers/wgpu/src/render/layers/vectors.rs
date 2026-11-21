//! Vector tiles drawn as geometry on wgpu: the scene's layer (`isard_scene::cartography::vectors`: its tiles, its sublayers, its
//! draw list) with the passes of its own the backend adds: the pixels' colors of its fills over the relief (each
//! pixel's ground point, then each tile's triangles of the varied sublayers, `offscreen`), the sorting of its lines by
//! their parts over the relief (`sort`, through WebGPU only), its fills into the features' ids the effects read.
//!
//! The pipelines are the engine's (`Pipelines`), shared by the layers: the tiles' draws are materials of the draw
//! lists (`Materials::tiles`), these the passes of their own. The JavaScript API is in `bindings`.

mod bindings;
#[cfg(not(feature = "webgl"))]
mod sort;

use crate::layer::{Encode, Frame, FramePass, Layer, PassTimes};
use crate::render::draw::groups::{self, Described};
use crate::render::draw::steps::{self, Steps};
use crate::render::draw::{self, Resources};
use crate::render::shaders::{self, Shader};
use crate::render::shared::loading::Unloadable;
use crate::render::{PipelineParts, Shared};
use glam::DVec2;
use isard_core::cartography::vector_layer::Kind;
use isard_core::draw::gpu::Image;
use isard_core::draw::{Blocks, DrawList, Group, Material, Pass};
use isard_scene::cartography::vectors::{SLOT, TILE_BLOCKS, tile::Tile};
use std::rc::Rc;

/// The pixels' colors over the relief of fill sublayers of colors of their own: a layer of the array per sublayer
const PIXEL_COLORS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The ground point under each pixel (`vectors/ground.wgsl`): its offset from the camera center, as f32 bits
const GROUND_POINTS: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;

/// The uniforms of the pass of the ground points (`vectors/ground.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PointUniforms {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    inverse: [f32; 16],
    screen: [f32; 4],
}

/// The pixels' colors over the relief (`PIXEL_COLORS`) at the canvas's size: the array, a view of each of its layers
/// (one a fill sublayer of colors of their own); the ground point under each pixel (`GROUND_POINTS`), its pass's
/// uniforms and group (the relief's depth it reads)
struct PixelColors {
    size: (u32, u32),
    array: wgpu::TextureView,
    /// The array kept by the GPU's memory, as the layer's group (3) binds it (`gpu::Image`)
    image: Option<isard_core::draw::gpu::Image>,
    /// The ground points kept by the GPU's memory, as a tile's group of the pass of the pixels' colors binds them
    points_image: Option<isard_core::draw::gpu::Image>,
    layers: Vec<wgpu::TextureView>,
    points: wgpu::TextureView,
    /// The ground's depth, and each pixel's tile marked in the stencil (`pixel_states`)
    depth: wgpu::TextureView,
    point_uniforms: wgpu::Buffer,
    point_group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

/// Layers of the pixels' colors at least: the WebGL2 fallback makes a texture of one layer a plain 2D texture, which
/// the shader's array then never reads
const MIN_PIXEL_LAYERS: u32 = 2;

impl PixelColors {
    fn new(device: &wgpu::Device, size: (u32, u32), layers: u32) -> Self {
        let layers = layers.max(MIN_PIXEL_LAYERS);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vector fill pixels"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: PIXEL_COLORS,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let points = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("vector ground points"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: GROUND_POINTS,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        let depth = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("vector fill pixels depth"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::gpu::DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            size,
            points,
            depth,
            point_uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vector ground points"),
                size: size_of::<PointUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            point_group: None,
            image: None,
            points_image: None,
            array: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            layers: (0..layers)
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect(),
        }
    }

    /// Writes the ground points' uniforms (`center`: the camera center's coordinates in two parts) and makes their
    /// group again for another relief's depth (`ground`)
    fn prepare_points(
        &mut self,
        frame: &Frame,
        ground: &wgpu::TextureView,
        layout: &wgpu::BindGroupLayout,
        ((xh, xl), (yh, yl)): ((f32, f32), (f32, f32)),
    ) {
        frame.queue.write_buffer(
            &self.point_uniforms,
            0,
            bytemuck::bytes_of(&PointUniforms {
                center_hi: [xh, yh],
                center_lo: [xl, yl],
                inverse: crate::render::matrix(&frame.view.inverse),
                screen: [frame.canvas.0 as f32, frame.canvas.1 as f32, 0.0, 0.0],
            }),
        );
        if self.point_group.as_ref().is_none_or(|(bound, _)| bound != ground) {
            let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vector ground points"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.point_uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(ground),
                    },
                ],
            });

            self.point_group = Some((ground.clone(), group));
        }
    }
}

/// The layout of a vector tile layer's group (3): a sublayer's uniforms (dynamic offset), the icon atlas, the relief's
/// ground depth (`Frame::ground_depth`)
fn sublayer_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector sublayer"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The layout of a tile's group (3) in the pass of its pixels' colors: its uniforms, the ground points, its triangles
/// and each square's range of them
fn pixels_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector fill pixels"),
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
            texture(1, wgpu::TextureSampleType::Uint),
            texture(2, wgpu::TextureSampleType::Uint),
            texture(3, wgpu::TextureSampleType::Uint),
        ],
    })
}

/// The layout of the ground points' group (1): their uniforms, the relief's depth
fn points_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector ground points"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The pipelines of the vector tile layers, made with the first: their draws' are materials of the draw lists
/// (`Materials::tiles`, made with them: blocks, fills, lines, glow, circles), these the passes of their own
pub struct Pipelines {
    /// Group 3: a sublayer's uniforms (dynamic offset), the icon atlas, the relief's ground depth
    layout: wgpu::BindGroupLayout,
    /// The fills on flat ground into the features' ids the effects read (`Layer::encode_ids`)
    fill_ids: wgpu::RenderPipeline,
    /// The pixels' colors of a fill sublayer over the relief, a tile's box at a time; its tiles' group (3); the
    /// array bound while none is drawn
    pixels: [wgpu::RenderPipeline; 3],
    pixels_layout: wgpu::BindGroupLayout,
    no_pixels: wgpu::TextureView,
    /// The ground point under each pixel, a pass over the screen before the pixels' colors; its group (1)
    points: wgpu::RenderPipeline,
    points_layout: wgpu::BindGroupLayout,
    /// The parts of a tile's pieces over the relief, to sort them by (`sort`); through WebGPU only: the WebGL2
    /// fallback reads back on its main thread (frames of 7 to 17 ms as the tiles come), its lines drawn as they come
    #[cfg(not(feature = "webgl"))]
    parts: crate::render::layers::features::parts::PartsPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = sublayer_layout(device);
        let pipeline_layout = shared.pipeline_layout(
            device,
            "vector tiles",
            &[&shared.overlay_layout, &shared.tile_features_layout, &layout],
        );
        let fill_attributes = steps::attributes(&Material::TileFills { volume: false }.vertices().buffers[0]);
        let fill_ids = crate::render::pipeline(
            device,
            &pipeline_layout,
            &shaders::module(device, &Shader::VectorFills),
            shared.target(),
            PipelineParts {
                label: "vector fill ids",
                vertex: "vertex",
                buffers: &[Some(steps::buffer(
                    &Material::TileFills { volume: false }.vertices().buffers[0],
                    &fill_attributes,
                ))],
                fragment: "fragment_ids",
                topology: wgpu::PrimitiveTopology::TriangleList,
                depth_stencil: crate::render::no_depth(),
                write_mask: wgpu::ColorWrites::ALL,
                pick: true,
            },
        );

        let pixels_layout = pixels_layout(device);
        let [ground_state, front_state, back_state, inside_state] = pixel_states();
        let pixels_module = shaders::module(device, &Shader::VectorPixels);
        let pixels_pipeline_layout = shared.pipeline_layout(
            device,
            "vector fill pixels",
            &[&shared.overlay_layout, &shared.tile_features_layout, &pixels_layout],
        );
        let pixels = [
            screen_pipeline(
                device,
                (&pixels_module, "fragment_mark"),
                &pixels_pipeline_layout,
                (PIXEL_COLORS, false),
                (front_state, Some(wgpu::Face::Back)),
            ),
            screen_pipeline(
                device,
                (&pixels_module, "fragment"),
                &pixels_pipeline_layout,
                (PIXEL_COLORS, true),
                (back_state, Some(wgpu::Face::Front)),
            ),
            screen_pipeline(
                device,
                (&pixels_module, "fragment"),
                &pixels_pipeline_layout,
                (PIXEL_COLORS, true),
                (inside_state, Some(wgpu::Face::Front)),
            ),
        ];
        let points_layout = points_layout(device);
        let points = screen_pipeline(
            device,
            (&shaders::module(device, &Shader::VectorGround), "fragment"),
            &shared.pipeline_layout(device, "vector ground points", &[&points_layout]),
            (GROUND_POINTS, true),
            (ground_state, None),
        );
        // The tiles' draws: materials of the draw lists, binding these groups
        shared.materials.tiles.get_or_init(|| {
            Steps::new(
                device,
                shared,
                pipeline_layout.clone(),
                ("vector tiles", &TILE_MATERIALS),
            )
        });

        Self {
            fill_ids,
            layout,
            pixels,
            pixels_layout,
            no_pixels: PixelColors::new(device, (1, 1), 1).array,
            points,
            points_layout,
            #[cfg(not(feature = "webgl"))]
            parts: crate::render::layers::features::parts::PartsPipeline::new(
                device,
                &shaders::module(device, &Shader::VectorLines),
                &[Some(steps::buffer(
                    &LINES.vertices().buffers[0],
                    &steps::attributes(&LINES.vertices().buffers[0]),
                ))],
                &shared.overlay_layout,
            ),
        }
    }

    /// Its group (3)'s layout and the empty pixels' colors it binds without (`groups::vector_sublayers`)
    pub fn sublayers(&self) -> (&wgpu::BindGroupLayout, &wgpu::TextureView) {
        (&self.layout, &self.no_pixels)
    }

    /// The layout of a tile's group (3) in the pass of the pixels' colors (`groups::vector_pixels`)
    pub fn pixels_layout(&self) -> &wgpu::BindGroupLayout {
        &self.pixels_layout
    }

    /// The pipelines of the engine's vector tile layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .vectors
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A pipeline with no vertex buffer drawing into a target of `format` (`write`: its color written) and the depth and
/// stencil of the pixels' colors (`stencil`), the faces `cull` left out: the ground points' triangle over the screen
/// (`vectors/ground.wgsl`, the ground's depth with them), the two halves of a tile's box (`vectors/pixels.wgsl`)
fn screen_pipeline(
    device: &wgpu::Device,
    (module, fragment): (&wgpu::ShaderModule, &str),
    layout: &wgpu::PipelineLayout,
    (format, write): (wgpu::TextureFormat, bool),
    (stencil, cull): (wgpu::DepthStencilState, Option<wgpu::Face>),
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vector fills over the relief"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: if write {
                    wgpu::ColorWrites::ALL
                } else {
                    wgpu::ColorWrites::empty()
                },
            })],
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: cull,
            ..Default::default()
        },
        depth_stencil: Some(stencil),
        multisample: crate::render::multisample(1),
        multiview_mask: None,
        cache: None,
    })
}

/// The depth and stencil states of the pixels' colors: the ground's depth written over the screen; a tile's box's faces
/// in front of the ground marking the stencil with the tile's number; its faces turned away behind the ground on the
/// pixels it marked, drawn (on all of them for the box holding the eye): only the tile holding a pixel's ground point
/// does its work there
fn pixel_states() -> [wgpu::DepthStencilState; 4] {
    let face = |compare, pass_op| wgpu::StencilFaceState {
        compare,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op,
    };
    let state = |depth_compare, write: bool, (compare, pass_op)| {
        let face = face(compare, pass_op);

        wgpu::DepthStencilState {
            format: crate::gpu::DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(depth_compare),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask: 0xff,
                write_mask: 0xff,
            },
            bias: wgpu::DepthBiasState::default(),
        }
    };
    let keep = wgpu::StencilOperation::Keep;

    [
        state(
            wgpu::CompareFunction::Always,
            true,
            (wgpu::CompareFunction::Always, keep),
        ),
        state(
            wgpu::CompareFunction::Less,
            false,
            (wgpu::CompareFunction::Always, wgpu::StencilOperation::Replace),
        ),
        state(
            wgpu::CompareFunction::Greater,
            false,
            (wgpu::CompareFunction::Equal, keep),
        ),
        // The box holding the eye: its faces in front are behind the eye, none marks
        state(
            wgpu::CompareFunction::Greater,
            false,
            (wgpu::CompareFunction::Always, keep),
        ),
    ]
}

/// A layer of vector tiles drawn as geometry/// A layer of vector tiles drawn as geometry: the scene's (its tiles, sublayers and list: read and changed through it,
/// `Deref`), and the passes of its own on wgpu
pub struct VectorLayer {
    /// The scene's layer
    scene: isard_scene::cartography::vectors::VectorLayer,
    /// The engine's shared state: the GPU's memory its tiles are in, the groups made from their description
    shared: Rc<Shared>,
    pipelines: Rc<Pipelines>,
    /// A tile's pieces being sorted by their parts over the relief (`sort`)
    #[cfg(not(feature = "webgl"))]
    sorting: Option<sort::Sorting>,
    /// The pixels' colors of the varied fill sublayers over the relief (`varied`), once the relief's depth is there
    pixel_colors: Option<PixelColors>,
}

impl std::ops::Deref for VectorLayer {
    type Target = isard_scene::cartography::vectors::VectorLayer;

    fn deref(&self) -> &Self::Target {
        &self.scene
    }
}

impl std::ops::DerefMut for VectorLayer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.scene
    }
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until a tile comes
    pub fn new(device: &wgpu::Device, shared: &Rc<Shared>) -> Self {
        Self {
            scene: isard_scene::cartography::vectors::VectorLayer::new(&shared.memory),
            shared: shared.clone(),
            pipelines: Pipelines::of(device, shared),
            #[cfg(not(feature = "webgl"))]
            sorting: None,
            pixel_colors: None,
        }
    }

    /// The wgpu group of `group` (`sublayer_bindings`), made by the memory (its pipelines made: the layer's)
    fn sublayer_group(&self, group: &Group) -> wgpu::BindGroup {
        groups::vector_sublayers(&self.shared, group).unwrap_or_else(|| unreachable!("the layer made its pipelines"))
    }

    /// The pixels' colors of the varied fill sublayers over the relief (`varied`): their targets at the canvas's size
    /// and the ground points' uniforms, once the relief's depth is there. True while they wait for it (a frame asked)
    fn prepare_targets(&mut self, frame: &Frame) -> bool {
        let Some(ground) = frame.ground_depth.filter(|_| !self.scene.varied.is_empty()) else {
            self.pixel_colors = None;

            return !self.scene.varied.is_empty();
        };

        if self
            .pixel_colors
            .as_ref()
            .is_none_or(|p| p.size != frame.canvas || p.layers.len() < self.scene.varied.len())
        {
            let mut pixels = PixelColors::new(frame.device, frame.canvas, self.scene.varied.len() as u32);

            pixels.image = Some(frame.shared.memory.keep_view(pixels.array.clone()));
            pixels.points_image = Some(frame.shared.memory.keep_view(pixels.points.clone()));
            self.pixel_colors = Some(pixels);
        }

        let camera = frame.camera;
        let center = (
            isard_core::view::anchor::split(camera.center.x),
            isard_core::view::anchor::split(camera.center.y),
        );

        if let Some(target) = &mut self.pixel_colors {
            target.prepare_points(frame, ground, &self.pipelines.points_layout, center);
        }

        false
    }

    #[cfg(not(feature = "webgl"))]
    /// Over the relief, sorts a tile's pieces by their parts (`sort`): the sorting under way taken in once read back,
    /// else one started for a tile whose lines show and whose relief changed since it was sorted; whether one is under
    /// way (a frame asked for)
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        let Some((source, _)) = frame.relief else {
            self.sorting = None;

            return false;
        };
        let generation = source.generation();

        if let Some(sorting) = &self.sorting {
            // The WebGL2 fallback maps its buffers when polled
            let _ = frame.device.poll(wgpu::PollType::Poll);
            if !sorting.finish(&self.shared.memory, self.scene.tiles.get_mut(sorting.key())) {
                return true;
            }
            self.sorting = None;
        }

        let next = self.scene.tiles.iter().find(|(_, _, t)| {
            t.shown.1 && t.pieces.size() > 0 && t.sorted.as_ref().is_none_or(|(at, _)| *at != generation)
        });

        self.sorting = next.and_then(|(key, _, tile)| {
            sort::Sorting::start(
                ((frame.device, frame.queue), &self.shared.memory),
                &self.pipelines.parts,
                (key, tile, &tile.overlay.group(&self.shared)),
                generation,
            )
        });

        self.sorting.is_some()
    }

    /// Draws the tiles of this frame with something of sublayer `s` to draw (`wants`), each with its groups bound for
    /// sublayer `s`'s slot (`outline`: its fills' outlines' slot), the view's too (the pass may have just begun)
    fn each_tile(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        (s, outline, view): (usize, bool, &wgpu::BindGroup),
        wants: impl Fn(&Tile) -> bool,
        mut draw: impl FnMut(&mut wgpu::RenderPass<'_>, &Tile),
    ) {
        let own = self.sublayer_bindings(2 * s + usize::from(outline));
        let feature_offset = s as u32 * SLOT as u32;

        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(3, &self.sublayer_group(&own), &[own.offset.unwrap_or(0)]);
        for tile in self.scene.tiles.values().filter(|t| wants(t)) {
            pass.set_bind_group(1, &tile.overlay.group(&self.shared), &[]);
            pass.set_bind_group(2, &self.features_group(tile, s), &[feature_offset]);
            draw(pass, tile);
        }
    }

    /// Records the fills of sublayer `s` on flat ground into the features' ids the effects read (`encode_ids`)
    fn record_fill_ids(&self, pass: &mut wgpu::RenderPass<'_>, s: usize, view: &wgpu::BindGroup) {
        let objects = self.shared.memory.objects();

        pass.set_pipeline(&self.pipelines.fill_ids);
        pass.set_stencil_reference(0);
        self.each_tile(
            pass,
            (s, false, view),
            |t| t.shown.0 && t.fill_ranges(s, false)[0].1 > t.fill_ranges(s, false)[0].0,
            |pass, tile| {
                let [(first, end), _] = tile.fill_ranges(s, false);

                pass.set_vertex_buffer(0, objects.buffer(&tile.fill_vertices).slice(..));
                pass.set_index_buffer(objects.buffer(&tile.fill_indices).slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(first..end, 0, 0..1);
            },
        );
    }

    /// The wgpu group (2) of `tile`'s features, at sublayer `s`'s slot, made from its description
    fn features_group(&self, tile: &Tile, s: usize) -> wgpu::BindGroup {
        groups::tile_features(&self.shared, &self.scene.features_group(tile, s))
    }

    /// Encodes part `part` (0: its own draws, 1: its outlines' or glow's) of sublayer `s` into the frame's pass, the
    /// stencil prepared for its material (`Stencil::Count`: cleared first; `Stencil::Once`: a reference of its own)
    fn encode_part(&self, frame: &mut FramePass<'_>, (s, part): (usize, usize), encode: &Encode) {
        let Some(range) = self
            .parts
            .get(s)
            .map(|parts| parts[part].clone())
            .filter(|r| !r.is_empty())
        else {
            return;
        };
        let reference = match self.scene.list.draws()[range.start].material {
            Material::TileFills { volume: true } => {
                frame.clear_stencil();
                0
            }
            // Each pixel blended once, across the tiles (the joins overlap, and the lines cut at a tile's edge meet
            // there)
            Material::TileLines { translucent: true } => frame.stencil_reference(),
            _ => 0,
        };
        let pass = frame.render();

        pass.set_stencil_reference(reference);
        draw::encode_part(pass, (&self.scene.list, &self.scene), range, Pass::Color, encode);
    }

    /// Encodes sublayer `s`'s draws into `pass`, one of the frame's passes taking part in `at` other than its colors
    /// (the lights, the picking): no stencil
    fn encode_in(&self, pass: &mut wgpu::RenderPass<'_>, s: usize, at: Pass, encode: &Encode) {
        if let Some([own, second]) = self.scene.parts.get(s) {
            draw::encode_part(pass, (&self.scene.list, &self.scene), own.start..second.end, at, encode);
        }
    }
}

/// A vector style's lines, as their parts are sorted by over the relief (`sort`: through WebGPU only)
#[cfg(not(feature = "webgl"))]
const LINES: Material = Material::TileLines { translucent: false };

/// The vector tiles' materials (`Materials::tiles`), their groups the tiles' (anchor, features, sublayer)
const TILE_MATERIALS: [Material; 8] = [
    TILE_BLOCKS,
    Material::Blocks {
        translucent: true,
        source: Blocks::Tiles,
    },
    Material::TileFills { volume: false },
    Material::TileFills { volume: true },
    Material::TileLines { translucent: false },
    Material::TileLines { translucent: true },
    Material::TileGlow,
    Material::TileCircles,
];

impl isard_engine::layer::LayerState for VectorLayer {
    fn drape(&self) -> Option<u32> {
        self.scene.drape.map(|d| d.raster)
    }

    fn held(&self) -> usize {
        self.scene.bytes()
    }

    fn unloadable(&self, _frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        out.extend(
            self.scene
                .parked
                .iter()
                .map(|(&key, (tile, left))| (*left, tile.bytes(), (layer, key as usize))),
        );
    }

    fn unload(&mut self, tile: usize) {
        self.scene.parked.remove(&(tile as u32));
    }

    fn pickable(&self) -> bool {
        self.scene.draw
    }

    fn solid(&self) -> bool {
        self.scene.solid()
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        self.scene.wants_ground_depth(zoom)
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        self.scene.pick_ground(m, zoom)
    }
}

impl Layer for VectorLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let scene = frame.scene();

        if !self.scene.prepare(&scene) {
            return false;
        }

        let waits = self.prepare_targets(frame);
        // Through WebGPU, its lines over the relief sorted by their parts
        #[cfg(not(feature = "webgl"))]
        let sorting = self.sort_pieces(frame);
        #[cfg(feature = "webgl")]
        let sorting = false;
        let pixels = self
            .pixel_colors
            .as_ref()
            .and_then(|p| p.image.as_ref())
            .map(Image::object);

        self.scene.finish(&scene, pixels);

        waits || sorting
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        let Some(target) = &self.pixel_colors else {
            return;
        };
        let (Some((_, point_group)), Some(points)) = (&target.point_group, &target.points_image) else {
            return;
        };

        // The ground point under each pixel, once for all the tiles and sublayers
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vector ground points"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.points,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: times.render(),
                ..Default::default()
            });

            pass.set_pipeline(&self.pipelines.points);
            pass.set_bind_group(0, encode.view_group, &[]);
            pass.set_bind_group(1, point_group, &[]);
            pass.draw(0..3, 0..1);
        }
        for (&s, view) in self.scene.varied.iter().zip(&target.layers) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vector fill pixels"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: times.render(),
                ..Default::default()
            });
            let feature_offset = s as u32 * SLOT as u32;
            let [mark, color, inside] = &self.pipelines.pixels;

            pass.set_bind_group(0, encode.view_group, &[]);
            for (n, (key, _, tile)) in self.scene.tiles.iter().filter(|(_, _, t)| t.shown.0).enumerate() {
                let Some(Some(relief)) = tile.relief_fills.get(s) else {
                    continue;
                };
                let Some(group) = groups::vector_pixels(&self.shared, &relief.pixels_group(points.object())) else {
                    continue;
                };

                pass.set_bind_group(1, &tile.overlay.group(&self.shared), &[]);
                pass.set_bind_group(2, &self.features_group(tile, s), &[feature_offset]);
                pass.set_bind_group(3, &group, &[]);
                // Its box's faces in front of the ground mark its pixels, its faces behind them draw there
                if self.scene.eye_tiles.contains(&key) {
                    pass.set_pipeline(inside);
                } else {
                    pass.set_stencil_reference((n % 255 + 1) as u32);
                    pass.set_pipeline(mark);
                    pass.draw(0..36, 0..1);
                    pass.set_pipeline(color);
                }
                pass.draw(0..36, 0..1);
            }
        }
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if !self.scene.draw {
            return;
        }

        for s in 0..self.scene.parts.len() {
            self.encode_part(frame, (s, 0), encode);
            self.encode_part(frame, (s, 1), encode);
        }
    }

    fn encode_lights(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, _night: f32) {
        if !self.scene.draw {
            return;
        }

        // Its blocks' windows, its lit lines' glow
        for s in 0..self.scene.parts.len() {
            self.encode_in(pass, s, Pass::Lights, encode);
        }
    }

    /// Its blocks: their depth drawn from the list as is (`Layer::encode_depth`), their colors, lights and ids between
    /// its other sublayers
    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }

    /// Its fills too on flat ground, under their outlines: the picking tests them on the CPU (`pick_ground`), the
    /// effects read them. Over the relief, the shadow volume colors a pixel from whichever prism's face it meets first,
    /// a neighbour's at times: their ids would be as wrong, their outlines alone are drawn
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.scene.draw && !self.scene.relief {
            for (s, sublayer) in self.scene.sublayers.iter().enumerate() {
                if sublayer.kind == Kind::Fill
                    && self.scene.shows.get(s).is_some_and(|&(shows, _)| shows)
                    && self.has_fills(s)
                {
                    self.record_fill_ids(pass, s, encode.view_group);
                }
            }
        }
        self.encode_pick(pass, encode);
    }

    /// Its lines (a fill sublayer's outlines), circles and blocks; its fills are picked on the CPU (`pick_ground`)
    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if !self.scene.draw {
            return;
        }

        for s in 0..self.scene.parts.len() {
            self.encode_in(pass, s, Pass::Pick, encode);
        }
    }
}
