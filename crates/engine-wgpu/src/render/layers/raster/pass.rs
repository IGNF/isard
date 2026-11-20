//! The ground on wgpu: the scene's draws of a frame (`isard_scene::ground`), their instances and uniforms uploaded
//! together into the GPU's memory (`upload`), their groups made from their description, then encoded in the frame's
//! order with the pipelines of `Material::Ground` (`encode`, `encode_depth`, `encode_pick_depth`) and drawn again under
//! the ground layers (`encode_ground`)

use super::INSTANCE;
use crate::render::Shared;
use crate::render::draw::groups;
use crate::render::draw::steps::Steps;
use crate::render::shared::grid::Grid;
use isard_core::draw::gpu::{Buffer, BufferUse, Gpu};
use isard_core::draw::{Material, Pass};
use isard_core::view::camera::View;
use isard_scene::ground::{Ground, UNIFORM_STRIDE, indices};
use std::ops::Range;

/// Bytes of an instance
const INSTANCE_STRIDE: u64 = (INSTANCE * 4) as u64;

/// The ground's materials, flat and in relief: their pipelines made from their description
const MATERIALS: [Material; 2] = [Material::Ground { lifted: false }, Material::Ground { lifted: true }];

/// Draws the scene's ground (`Ground`, which it derefs to): stacks of raster sources, the relief alone
pub struct RasterPass {
    scene: Ground,
    /// The pipelines of `MATERIALS`: over the plane or the sphere, in relief, its depth into a scene's and the
    /// picking pass's
    steps: Steps,
    layout: wgpu::BindGroupLayout,
    /// The frame's instances and the draws' uniforms (a slot of `UNIFORM_STRIDE` each), in the GPU's memory, and the
    /// instances' buffer as the passes bind it
    instances: Buffer,
    instance_buffer: wgpu::Buffer,
    uniforms: Buffer,
    /// The groups of the frame's draws, by index, and the offsets of their uniforms' slots (`upload`)
    groups: Vec<(wgpu::BindGroup, u32)>,
}

impl std::ops::Deref for RasterPass {
    type Target = Ground;

    fn deref(&self) -> &Ground {
        &self.scene
    }
}

impl std::ops::DerefMut for RasterPass {
    fn deref_mut(&mut self) -> &mut Ground {
        &mut self.scene
    }
}

impl RasterPass {
    /// The ground's pipelines (`MATERIALS`), drawing into the engine's frame
    pub fn new(shared: &Shared) -> Self {
        let memory = &shared.memory;
        let device = memory.device();
        let layout = bind_group_layout(device);
        let pipeline_layout = shared.pipeline_layout(device, "raster", &[&layout]);

        let instances = memory.buffer(BufferUse::Instances, &vec![0; 1 << 16]);
        let instance_buffer = memory.objects().buffer(&instances).clone();

        Self {
            scene: Ground::default(),
            steps: Steps::new(device, shared, pipeline_layout, ("ground", &MATERIALS)),
            layout,
            instance_buffer,
            instances,
            uniforms: memory.uniforms(UNIFORM_STRIDE * 4),
            groups: Vec::new(),
        }
    }

    /// The layout of a draw's group (1), which the ground layers' pipelines take too
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Uploads the instances and the uniforms of the frame's draws into the GPU's memory, and makes their groups from
    /// their description (`Ground::group`, made by `groups::ground`: kept by the memory while what they bind lives)
    pub fn upload(&mut self, shared: &Shared) {
        self.groups.clear();
        if self.draws().is_empty() {
            return;
        }

        let memory = &shared.memory;
        let instances: &[u8] = bytemuck::cast_slice(self.scene.instances());
        let uniforms = self.scene.uniforms();

        // Twice as large as the frame asks when it outgrows them: a frame of more tiles makes them again, seldom
        if self.instances.size() < instances.len() as u64 {
            self.instances = memory.buffer(BufferUse::Instances, &vec![0; 2 * instances.len()]);
            self.instance_buffer = memory.objects().buffer(&self.instances).clone();
        }
        if self.uniforms.size() < uniforms.len() as u64 {
            self.uniforms = memory.uniforms(2 * uniforms.len() as u64);
        }
        memory.write(&self.instances, 0, instances);
        memory.write(&self.uniforms, 0, &uniforms);

        self.groups = (0..self.draws().len())
            .map(|k| {
                let group = self.scene.group(k, &self.uniforms);

                (groups::ground(shared, &self.layout, &group), group.offset.unwrap_or(0))
            })
            .collect();
    }

    /// Draws again `runs` of the frame's ground (`Ground::ground_runs`) with the pipeline set: a ground layer's, which
    /// takes the ground's group (1) and sets its own
    pub fn encode_ground(&self, pass: &mut wgpu::RenderPass<'_>, view: &View, grid: &Grid, runs: &[Range<u32>]) {
        let (Some(ground), Some((group, offset))) = (self.draws().first(), self.groups.first()) else {
            return;
        };

        pass.set_bind_group(1, group, &[*offset]);
        grid.bind(pass);

        for run in runs {
            pass.set_vertex_buffer(1, self.instances_of(ground.first + run.start, ground.first + run.end));
            pass.draw_indexed(indices(ground.lifted, view), 0, 0..run.end - run.start);
        }
    }

    /// Encodes draw `index` (`Ground::draw`, `upload`): in relief the full grid and its skirt, else the full grid on
    /// the globe and two triangles on the plane
    pub fn encode(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        index: usize,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
    ) {
        let (Some(draw), Some((group, offset))) = (self.draws().get(index), self.groups.get(index)) else {
            return;
        };
        let Some(pipeline) = self.pipeline(Material::Ground { lifted: draw.lifted }, Pass::Color) else {
            return;
        };

        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, group, &[*offset]);
        grid.bind(pass);
        pass.set_vertex_buffer(1, self.instances_of(draw.first, draw.first + draw.count));
        pass.draw_indexed(indices(draw.lifted, view), 0, 0..draw.count);
    }

    /// The relief of the frame's draws, its depth alone, seen with the view of `view_group`; `around`: the relief
    /// round a viewshed's observers too, where the frame's leaves it out (`Ground::draw_around`)
    pub fn encode_depth(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
        around: bool,
    ) {
        if let Some(pipeline) = self.pipeline(Material::Ground { lifted: true }, Pass::Depth) {
            pass.set_pipeline(pipeline);
            self.record_relief(pass, view, view_group, grid, around);
        }
    }

    /// Records the relief's depth into the picking pass, its color left: the hills hide what lies behind them
    pub fn encode_pick_depth(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
    ) {
        if let Some(pipeline) = self.pipeline(Material::Ground { lifted: true }, Pass::Pick) {
            pass.set_pipeline(pipeline);
            self.record_relief(pass, view, view_group, grid, false);
        }
    }

    /// The pipeline of `material`'s one step in `pass`
    fn pipeline(&self, material: Material, pass: Pass) -> Option<&wgpu::RenderPipeline> {
        self.steps.get(material, pass, false).first()
    }

    /// Records the relief's tiles, the pipeline set: the frame's, and those round a viewshed's observers (`around`)
    fn record_relief(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
        around: bool,
    ) {
        pass.set_bind_group(0, view_group, &[]);
        grid.bind(pass);

        for (draw, (group, offset)) in self.draws().iter().zip(&self.groups) {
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

    /// The frame's instances from `first` to `end` (excluded)
    fn instances_of(&self, first: u32, end: u32) -> wgpu::BufferSlice<'_> {
        self.instance_buffer
            .slice(u64::from(first) * INSTANCE_STRIDE..u64::from(end) * INSTANCE_STRIDE)
    }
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
                depth_or_array_layers: crate::render::array_layers(1),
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
