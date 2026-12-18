//! Mipmaps made on the GPU (WebGPU has no `generateMipmap`): each level computed from the one above it, the mean of its
//! four texels, for some layers of an array at once (one dispatch a level, whatever the number of layers). The
//! memory's own (`Gpu::image` mipmapped, a composed page: `Memory::make_mips`), its WGSL beside it (`mips.wgsl`)

use wgpu::util::DeviceExt;

/// The pipeline computing the levels, and its group's layout
pub struct Mips {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

/// The side of a workgroup, texels (`mips.wgsl`)
const WORKGROUP: u32 = 8;

impl Mips {
    /// The format of the textures it mipmaps, which are bound as storage (`STORAGE_BINDING`)
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    /// Its pipeline and layout on `device`
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mips"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: Self::FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mips"),
            source: wgpu::ShaderSource::Wgsl(include_str!("mips.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mips"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("mips"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        Self { layout, pipeline }
    }

    /// Computes the levels of `texture`'s `layers` (`FORMAT`, their first level written) from the second down, in one
    /// compute pass of `encoder`
    pub fn generate(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (texture, layers): (&wgpu::Texture, &[u32]),
    ) {
        if layers.is_empty() || texture.mip_level_count() < 2 {
            return;
        }

        let numbers: Vec<u8> = layers.iter().flat_map(|layer| layer.to_le_bytes()).collect();
        let layers_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mips"),
            contents: &numbers,
            usage: wgpu::BufferUsages::STORAGE,
        });
        let level_view = |level: u32| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("mips"),
            timestamp_writes: None,
        });

        pass.set_pipeline(&self.pipeline);
        for level in 1..texture.mip_level_count() {
            let (above, target) = (level_view(level - 1), level_view(level));
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mips"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&above),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&target),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: layers_buffer.as_entire_binding(),
                    },
                ],
            });
            let size = texture.size().mip_level_size(level, wgpu::TextureDimension::D2);

            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(
                size.width.div_ceil(WORKGROUP),
                size.height.div_ceil(WORKGROUP),
                layers.len() as u32,
            );
        }
    }
}
