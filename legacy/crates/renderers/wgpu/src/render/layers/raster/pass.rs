//! The ground on wgpu: the scene's draws of a frame (`isard_scene::ground`), their instances and uniforms uploaded
//! together into the GPU's memory (`upload`), their groups made from their description. The frame draws their lists
//! (`Ground::list`) through the renderer's `encode`; here the relief's depth round a viewshed's observers and into the picking pass (`encode_depth`, `encode_pick_depth`), and the ground
//! drawn again under the ground layers (`encode_ground`)

use crate::render::Shared;
use crate::render::shared::grid::Grid;
use isard_core::view::camera::View;
use isard_graphic_engine::renderer::draw::{Material, Pass};
use isard_graphic_engine::renderer::material::INSTANCE;
use isard_rhi::encode::{Attachments, ColorFormat, Pipelines};
use isard_rhi::memory::{Group, TargetFormat};
use isard_rhi::wgpu::memory::GroupKey;
use isard_scene::ground::{GROUND_UNIFORMS, Ground, indices};
use std::ops::Range;

/// Bytes of an instance
const INSTANCE_STRIDE: u64 = (INSTANCE * 4) as u64;

/// Draws the map's ground (`Ground`, the map's: `isard_engine::map::Map::ground`) where the frame's lists do not: its
/// groups made from its draws, the relief's depth, the ground under the ground layers
pub struct RasterPass {
    /// The layout of a draw's group (1)
    layout: wgpu::BindGroupLayout,
    /// The relief's pipelines (`Material::Ground`, lifted): its depth alone into a scene's depth, and into the picking
    /// pass
    depth: wgpu::RenderPipeline,
    pick: wgpu::RenderPipeline,
    /// The scene's instances (`Ground::upload`) as the passes bind them
    instance_buffer: Option<wgpu::Buffer>,
    /// The groups of the frame's draws, by index, and the offsets of their uniforms' slots (`upload`)
    groups: Vec<(wgpu::BindGroup, u32)>,
}

impl RasterPass {
    /// The ground's relief pipelines, drawing its tiles as instances of the frame's grid
    pub fn new(shared: &Shared) -> Self {
        Self {
            layout: bind_group_layout(shared.memory.device()),
            depth: relief_pipeline(shared, Pass::Depth),
            pick: relief_pipeline(shared, Pass::Pick),
            instance_buffer: None,
            groups: Vec::new(),
        }
    }

    /// The layout of a draw's group (1), which the ground layers' pipelines take too
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Uploads the instances and the uniforms of the frame's draws into the GPU's memory, and makes their groups from
    /// their description (`Ground::group`, made by `ground_group`: kept by the memory while what they bind lives)
    pub fn upload(&mut self, ground: &mut Ground, shared: &Shared) {
        self.groups.clear();
        if ground.draws().is_empty() {
            return;
        }

        ground.upload(&shared.memory);

        let Some((instances, uniforms)) = ground.buffers() else {
            return;
        };

        self.instance_buffer = Some(shared.memory.objects().buffer(instances).clone());
        self.groups = (0..ground.draws().len())
            .map(|k| {
                let group = ground.group(k, uniforms);

                (
                    ground_group(shared, &self.layout, &group),
                    group.offset.unwrap_or(0),
                )
            })
            .collect();
    }

    /// Draws again `runs` of the frame's ground (`Ground::ground_runs`) with the pipeline set: a ground layer's, which
    /// takes the ground's group (1) and sets its own
    pub fn encode_ground(
        &self,
        ground: &Ground,
        pass: &mut wgpu::RenderPass<'_>,
        (view, grid): (&View, &Grid),
        runs: &[Range<u32>],
    ) {
        let (Some(ground), Some((group, offset))) = (ground.draws().first(), self.groups.first()) else {
            return;
        };

        pass.set_bind_group(1, group, &[*offset]);
        grid.bind(pass);

        for run in runs {
            pass.set_vertex_buffer(1, self.instances_of(ground.first + run.start, ground.first + run.end));
            pass.draw_indexed(indices(ground.lifted, view), 0, 0..run.end - run.start);
        }
    }

    /// The relief of the frame's draws, its depth alone, seen with the view of `view_group`; `around`: the relief
    /// round a viewshed's observers too, where the frame's leaves it out (`Ground::draw_around`)
    pub fn encode_depth(
        &self,
        ground: &Ground,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
        around: bool,
    ) {
        pass.set_pipeline(&self.depth);
        self.record_relief(ground, pass, view, view_group, grid, around);
    }

    /// Records the relief's depth into the picking pass, its color left: the hills hide what lies behind them
    pub fn encode_pick_depth(
        &self,
        ground: &Ground,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
    ) {
        pass.set_pipeline(&self.pick);
        self.record_relief(ground, pass, view, view_group, grid, false);
    }

    /// Records the relief's tiles, the pipeline set: the frame's, and those round a viewshed's observers (`around`)
    fn record_relief(
        &self,
        ground: &Ground,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
        around: bool,
    ) {
        pass.set_bind_group(0, view_group, &[]);
        grid.bind(pass);

        for (draw, (group, offset)) in ground.draws().iter().zip(&self.groups) {
            if !draw.lifted || (draw.around && !around) {
                continue;
            }

            let all = 0..draw.count;
            let drawn = match &draw.kept {
                Some(kept) if around => kept.as_slice(),
                _ => std::slice::from_ref(&all),
            };

            pass.set_bind_group(1, group, &[*offset]);
            for run in drawn {
                pass.set_vertex_buffer(1, self.instances_of(draw.first + run.start, draw.first + run.end));
                pass.draw_indexed(indices(true, view), 0, 0..run.end - run.start);
            }
        }
    }

    /// The frame's instances from `first` to `end` (excluded); uploaded before any draw is encoded (`upload`)
    fn instances_of(&self, first: u32, end: u32) -> wgpu::BufferSlice<'_> {
        self.instance_buffer
            .as_ref()
            .unwrap_or_else(|| unreachable!("a draw encoded after its upload"))
            .slice(u64::from(first) * INSTANCE_STRIDE..u64::from(end) * INSTANCE_STRIDE)
    }
}

/// The pipeline of the relief's depth in `pass` (`Pass::Depth` or `Pass::Pick`), its one step, uncut by the clipping
/// volume
fn relief_pipeline(shared: &Shared, pass: Pass) -> wgpu::RenderPipeline {
    let material = Material::Ground { lifted: true };
    let constants: Vec<(&str, f64)> = material
        .constants()
        .iter()
        .copied()
        .chain(material.clipped().then_some(("CLIPPED", 0.0)))
        .collect();
    let backend = &shared.backend;
    let module = backend
        .module(&material.shader().source(), &constants)
        .unwrap_or_else(|e| panic!("the ground's module refused: {e}"));
    let colors = [match pass {
        Pass::Pick => ColorFormat::Pick,
        _ => ColorFormat::Target(TargetFormat::Packed),
    }];
    let attachments = Attachments {
        colors: &colors,
        depth: Some(TargetFormat::Depth),
        samples: 1,
    };
    let step = material
        .steps(pass)
        .first()
        .unwrap_or_else(|| unreachable!("the ground draws in its depth and picking passes"));

    backend
        .pipeline(&module, material.vertices(), attachments, step)
        .unwrap_or_else(|e| panic!("the ground's pipeline refused: {e}"))
        .render()
        .clone()
}

/// The ground's group (1) of a draw of the raster pass: its slot of the pass's uniforms (`GROUND_UNIFORMS` bytes, read
/// at the group's offset), the sampler, the pools of its stack's sources (the engine's empty one where it has none), the
/// relief's pool of altitudes (the empty one on flat ground); `layout` the pass's
fn ground_group(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> wgpu::BindGroup {
    let uniforms = group
        .uniforms
        .unwrap_or_else(|| unreachable!("a ground's group is described with its uniforms"));
    let key = GroupKey {
        kind: "ground",
        layout: 0,
        own: uniforms.id(),
        owner: uniforms.object(),
        binds: group.objects,
    };

    shared.memory.group(key, |objects| {
        let view = |slot: usize, empty| {
            group.objects[slot]
                .and_then(|object| objects.view(object))
                .unwrap_or(empty)
        };
        let texture = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let buffer = objects.buffer(uniforms);
        let entries = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: match group.offset {
                    Some(_) => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer,
                        offset: 0,
                        size: wgpu::BufferSize::new(GROUND_UNIFORMS),
                    }),
                    None => buffer.as_entire_binding(),
                },
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
            texture(2, view(1, &shared.empty_pool)),
            texture(3, view(2, &shared.empty_pool)),
            texture(4, view(3, &shared.empty_pool)),
            texture(5, view(4, &shared.empty_pool)),
            texture(6, view(5, &shared.empty_heights)),
        ];

        shared.memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground"),
            layout,
            entries: &entries,
        })
    })
}

/// The layout of a draw's group (1): its uniforms, the sampler, the four pools, the relief's
fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2Array,
        multisampled: false,
    };
    let filterable = texture(wgpu::TextureSampleType::Float { filterable: true });
    let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("raster"),
        entries: &[
            entry(
                0,
                wgpu::ShaderStages::VERTEX_FRAGMENT,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
            ),
            entry(
                1,
                wgpu::ShaderStages::FRAGMENT,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
            entry(2, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(3, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(4, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(5, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(
                6,
                wgpu::ShaderStages::VERTEX,
                texture(wgpu::TextureSampleType::Float { filterable: false }),
            ),
        ],
    })
}

/// An empty texture array of one texel, bound where there is nothing to read
pub(crate) fn empty(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("empty"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: isard_rhi::wgpu::memory::array_layers(1),
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
}
