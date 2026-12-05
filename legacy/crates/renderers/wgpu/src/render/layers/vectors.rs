//! Vector tiles drawn as geometry on wgpu: the scene's layer (`isard_scene::cartography::vectors`: its tiles, its sublayers, its
//! draw list) with the passes of its own the backend adds: the pixels' colors of its fills over the relief (each
//! pixel's ground point, then each tile's triangles of the varied sublayers, `offscreen`), the sorting of its lines by
//! their parts over the relief (`sort`, through WebGPU only), its fills into the features' ids the effects read.
//!
//! The pipelines are the engine's (`Pipelines`), shared by the layers: the tiles' draws are drawn from the scene's lists
//! by `render::draw` through the renderer's `encode`, these are the passes of their own. The JavaScript API is in
//! `bindings`, the style's loading for the page in `style`.

pub(crate) mod bindings;
mod sort;
#[cfg(target_arch = "wasm32")]
mod style;

use crate::layer::{Encode, Frame, Layer};
use crate::render::shaders;
use crate::render::shared::overlay;
use crate::render::{PipelineParts, Shared};
use isard_data::style::layer::Kind;
use isard_graphic_engine::renderer::draw::{DrawList, Material, Resources};
use isard_graphic_engine::shaders::Shader;
use isard_rhi::memory::Group;
use isard_rhi::wgpu::memory::{GroupKey, Objects};
use isard_scene::cartography::vectors::{SLOT, tile::Tile};
use std::rc::Rc;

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

/// The pipelines of the vector tile layers, made with the first: the passes of their own (the fills' ids, the lines'
/// sorting)
pub struct Pipelines {
    /// Group 3: a sublayer's uniforms (dynamic offset), the icon atlas, the relief's ground depth
    layout: wgpu::BindGroupLayout,
    /// The fills on flat ground into the features' ids the effects read (`Layer::encode_ids`)
    fill_ids: wgpu::RenderPipeline,
    /// The array of the pixels' colors bound while none is drawn
    no_pixels: wgpu::TextureView,
    /// The parts of a tile's pieces over the relief, to sort them by (`sort`)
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
        let fill_attributes =
            isard_rhi::wgpu::pipeline::attributes(&Material::TileFills { volume: false }.vertices().buffers[0]);
        let fill_ids = crate::render::pipeline(
            device,
            &pipeline_layout,
            &shaders::module(device, &Shader::VectorFills),
            shared.target(),
            PipelineParts {
                label: "vector fill ids",
                vertex: "vertex",
                buffers: &[Some(isard_rhi::wgpu::pipeline::buffer(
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

        Self {
            fill_ids,
            layout,
            no_pixels: no_pixels(device),
            parts: crate::render::layers::features::parts::PartsPipeline::new(
                device,
                &shaders::module(device, &Shader::VectorLines),
                &[Some(isard_rhi::wgpu::pipeline::buffer(
                    &LINES.vertices().buffers[0],
                    &isard_rhi::wgpu::pipeline::attributes(&LINES.vertices().buffers[0]),
                ))],
                &shared.overlay_layout,
            ),
        }
    }

    /// The pipelines of the engine's vector tile layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .vectors
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// An empty array of pixels' colors (two layers, `MIN_LAYERS` of the scene's), bound while none is drawn
fn no_pixels(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("vector fill pixels, none"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: isard_rhi::wgpu::memory::array_layers(2),
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
}

/// A layer of vector tiles drawn as geometry: the scene's (its tiles, sublayers and list: read and changed through it,
/// `Deref`), and the passes of its own on wgpu
pub struct VectorLayer {
    /// The scene's layer
    scene: isard_scene::cartography::vectors::VectorLayer,
    /// The engine's shared state: the GPU's memory its tiles are in, the groups made from their description
    shared: Rc<Shared>,
    pipelines: Rc<Pipelines>,
    /// A tile's pieces being sorted by their parts over the relief (`sort`)
    sorting: Option<sort::Sorting>,
    /// Asks the page for a frame: what it waits for (a sorting read back, the relief's ground) comes with no frame
    redraw: Rc<dyn Fn()>,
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
    /// An empty layer: no sublayer until `set_sublayers`, no tile until a tile comes; `redraw` asks the page for a frame
    pub fn new(device: &wgpu::Device, shared: &Rc<Shared>, redraw: Rc<dyn Fn()>) -> Self {
        Self {
            scene: isard_scene::cartography::vectors::VectorLayer::new(&shared.memory),
            shared: shared.clone(),
            pipelines: Pipelines::of(device, shared),
            sorting: None,
            redraw,
        }
    }

    /// The wgpu group (3) of `group` (`sublayer_bindings`), made by the memory: a sublayer's slot of the layer's
    /// uniforms (`SLOT` bytes, read at the group's offset), the icon atlas, the relief's ground depth, the pixels' colors
    /// of its fill sublayers over the relief (an empty array without)
    fn sublayer_group(&self, group: &Group) -> wgpu::BindGroup {
        let shared = &self.shared;

        shared.memory.group(key("vector sublayers", group), |objects| {
            let entries = [
                uniforms(objects, group, SLOT),
                texture(1, view(objects, group, 0, &shared.empty_icons)),
                texture(2, view(objects, group, 1, &shared.empty_icons)),
                texture(3, view(objects, group, 2, &self.pipelines.no_pixels)),
            ];

            create(shared, "vector sublayers", &self.pipelines.layout, &entries)
        })
    }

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
            // A native device maps its buffers when polled (the browser's WebGPU by itself)
            let _ = frame.device.poll(wgpu::PollType::Poll);
            if !sorting.finish(&self.shared.memory, self.scene.streaming.content_mut(sorting.key())) {
                return true;
            }
            self.sorting = None;
        }

        let next = self.scene.tiles().find(|(_, t)| {
            t.shown.1 && t.uploaded.pieces.size() > 0 && t.sorted.as_ref().is_none_or(|(at, _)| *at != generation)
        });

        self.sorting = next.and_then(|(key, tile)| {
            sort::Sorting::start(
                ((frame.device, frame.queue), &self.shared.memory),
                &self.pipelines.parts,
                (key, tile, &overlay::group(&self.shared, &tile.overlay)),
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
        for (_, tile) in self.scene.tiles().filter(|(_, t)| wants(t)) {
            pass.set_bind_group(1, &overlay::group(&self.shared, &tile.overlay), &[]);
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

                pass.set_vertex_buffer(0, objects.buffer(&tile.uploaded.fill_vertices).slice(..));
                pass.set_index_buffer(
                    objects.buffer(&tile.uploaded.fill_indices).slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(first..end, 0, 0..1);
            },
        );
    }

    /// The wgpu group (2) of `tile`'s features, at sublayer `s`'s slot, made from its description: its sublayer's slot
    /// of the layer's feature uniforms, its styles, values, visibility and ramp, the ramp's sampler, its line table
    fn features_group(&self, tile: &Tile, s: usize) -> wgpu::BindGroup {
        let shared = &self.shared;
        let group = self.scene.features_group(tile, s);
        let first = group.objects[0].unwrap_or_else(|| unreachable!("a described group's tables are alive"));
        let key = GroupKey {
            owner: first,
            ..key("tile features", &group)
        };

        shared.memory.group(key, |objects| {
            let slot = size_of::<isard_scene::features::FeatureUniforms>() as u64;
            let entries = [
                uniforms(objects, &group, slot),
                texture(1, table(objects, &group, 0)),
                texture(2, table(objects, &group, 1)),
                texture(3, table(objects, &group, 2)),
                texture(4, table(objects, &group, 3)),
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&shared.linear),
                },
                texture(6, table(objects, &group, 5)),
            ];

            create(shared, "tile features", &shared.tile_features_layout, &entries)
        })
    }
}

/// A slot's texture view, or `empty` when the slot is empty or its object freed
fn view<'a>(objects: &'a Objects, group: &Group, slot: usize, empty: &'a wgpu::TextureView) -> &'a wgpu::TextureView {
    group.objects[slot]
        .and_then(|object| objects.view(object))
        .unwrap_or(empty)
}

/// A slot's texture view, which a described group never leaves empty (it borrows the handles of what it binds: they
/// live)
fn table<'a>(objects: &'a Objects, group: &Group, slot: usize) -> &'a wgpu::TextureView {
    group.objects[slot]
        .and_then(|object| objects.view(object))
        .unwrap_or_else(|| unreachable!("a described group's tables are alive"))
}

/// A texture of a group
fn texture(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

/// The key a group is kept by: its kind, its uniforms, its other objects
fn key(kind: &'static str, group: &Group) -> GroupKey {
    let uniforms = group
        .uniforms
        .unwrap_or_else(|| unreachable!("a vector layer's group is described with its uniforms"));

    GroupKey {
        kind,
        layout: 0,
        own: uniforms.id(),
        owner: uniforms.object(),
        binds: group.objects,
    }
}

/// A group's uniforms (its binding 0): whole, or a window of `slot` bytes when it reads a slot of them (its offset
/// given per draw)
fn uniforms<'a>(objects: &'a Objects, group: &Group, slot: u64) -> wgpu::BindGroupEntry<'a> {
    let buffer = objects.buffer(
        group
            .uniforms
            .unwrap_or_else(|| unreachable!("a group binding uniforms is described with them")),
    );

    wgpu::BindGroupEntry {
        binding: 0,
        resource: match group.offset {
            Some(_) => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: wgpu::BufferSize::new(slot),
            }),
            None => buffer.as_entire_binding(),
        },
    }
}

/// A group of `layout` binding `entries`
fn create(
    shared: &Shared,
    kind: &'static str,
    layout: &wgpu::BindGroupLayout,
    entries: &[wgpu::BindGroupEntry],
) -> wgpu::BindGroup {
    shared.memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(kind),
        layout,
        entries,
    })
}

/// A vector style's lines, as their parts are sorted by over the relief (`sort`: through WebGPU only)
const LINES: Material = Material::TileLines { translucent: false };

isard_engine::delegate_state!(VectorLayer, scene);

impl Layer for VectorLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let scene = frame.scene();

        if !self.scene.prepare(&scene) {
            return false;
        }

        // Its fills of colors of their own over the relief wait for the relief's ground (a frame asked)
        let waits = !self.scene.varied.is_empty() && frame.ground_depth.is_none();
        // Its lines over the relief sorted by their parts
        let sorting = self.sort_pieces(frame);

        self.scene.finish(&scene);
        // Nothing else asks for the next frame (a still map draws none): without it the map would stay loading, never
        // idle, and its sorting never read back
        if waits || sorting {
            (self.redraw)();
        }

        waits || sorting
    }

    /// Its pixels' colors over the relief, off the frame before its own draws
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        self.scene
            .stages()
            .into_iter()
            .map(|list| {
                (
                    list,
                    &self.scene as &dyn isard_graphic_engine::renderer::draw::Resources,
                )
            })
            .collect()
    }

    /// Its list in the frame graph, its stencil prepared per sublayer's part (`DrawList::split`); its pixels' colors
    /// over the relief off the frame before it (`scene_stages`)
    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((&self.scene.list, &self.scene))
    }

    /// Its list, drawn by `render::draw` in the frame's passes (the depth, the colors, the lights, the ids)
    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }

    /// Its fills too on flat ground, under their outlines: the picking tests them on the CPU (`pick_ground`), the
    /// effects read them. Over the relief, the shadow volume colors a pixel from whichever prism's face it meets first,
    /// a neighbour's at times: their ids would be as wrong, their outlines alone are drawn
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.scene.draw && !self.scene.relief {
            for (s, rule) in self.scene.rules.iter().enumerate() {
                if rule.kind == Kind::Fill
                    && self.scene.shows.get(s).is_some_and(|&(shows, _)| shows)
                    && self.has_fills(s)
                {
                    self.record_fill_ids(pass, s, encode.view_group);
                }
            }
        }
        self.encode_pick(pass, encode);
    }
}
