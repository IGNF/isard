//! What is drawn under a screen point: the relief, or a surface standing on it (extrusions, 3D Tiles, models). WebGPU
//! reads nothing back without waiting for the GPU, so the camera's depth of the solid scene (`scene::SceneDepth`) is
//! copied at every frame that draws it, one pixel in `STEP` CSS pixels each way, into a buffer read a frame or two
//! later: the last copy, with the view it was drawn with, answers at once (`surface`, the camera's pivot and grab)

use super::Engine;
use geo::view::camera::{self, Camera, View};
use glam::{DVec2, DVec4};
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// CSS pixels between the pixels copied, each way
const STEP: f64 = 4.0;
/// Copies on their way back at most: past them, a frame copies nothing
const BUFFERS: usize = 3;

/// One pixel of the camera's depth in `STEP` (`step` device pixels), at its middle
const WGSL: &str = r"
@group(0) @binding(0) var depth: texture_2d<f32>;
@group(0) @binding(1) var<uniform> step: vec4<u32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
  let size = vec2<i32>(textureDimensions(depth)) - 1;
  let at = vec2<i32>(position.xy) * i32(step.x) + i32(step.x / 2u);
  return textureLoad(depth, min(at, size), 0);
}
";

/// A copy read back: the view it was drawn with, its size, `step` device pixels a pixel, its pixels (the depth's 24
/// bits, alpha 0 where nothing was drawn)
struct Copy {
    view: View,
    size: (u32, u32),
    step: u32,
    pixels: Vec<[u8; 4]>,
}

/// A buffer a copy goes into: its copy's view, size, step and row length (bytes), mapped (Some(true)) or not yet
struct Slot {
    buffer: wgpu::Buffer,
    copy: Option<(View, (u32, u32), u32, u32)>,
    mapped: Rc<Cell<Option<bool>>>,
}

/// The copies of the camera's depth: the pass making them, the buffers on their way back, the last one read
pub(super) struct DepthCopy {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    step: wgpu::Buffer,
    /// The small target, and the group binding the camera's depth it reads
    target: Option<(wgpu::Texture, (u32, u32))>,
    group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    slots: Vec<Slot>,
    last: Option<Copy>,
}

impl DepthCopy {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("depth copy"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("depth copy"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("depth copy"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("depth copy"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(crate::render::SCENE_DEPTH_FORMAT.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            layout,
            step: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("depth copy"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            target: None,
            group: None,
            slots: Vec::new(),
            last: None,
        }
    }

    /// Reads the copies whose buffers are mapped: the latest becomes the last copy
    pub(super) fn poll(&mut self) {
        for slot in &mut self.slots {
            let Some(mapped) = slot.mapped.take() else {
                continue;
            };
            let copy = slot.copy.take();

            if !mapped {
                continue;
            }
            if let Some((view, size, step, row)) = copy
                && let Ok(range) = slot.buffer.slice(..).get_mapped_range()
            {
                let pixels = range
                    .chunks(row as usize)
                    .flat_map(|r| r[..size.0 as usize * 4].as_chunks::<4>().0.to_vec())
                    .collect();

                drop(range);
                self.last = Some(Copy {
                    view,
                    size,
                    step,
                    pixels,
                });
            }
            slot.buffer.unmap();
        }
    }

    /// Encodes the copy of the camera's `depth` (the canvas's `size`, drawn with `view`) into a free buffer, if any;
    /// that buffer, to map once submitted (`map`)
    pub(super) fn encode(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        (depth, size): (&wgpu::TextureView, (u32, u32)),
        (view, pixel_ratio): (&View, f64),
    ) -> Option<usize> {
        let step = (STEP * pixel_ratio).round().max(1.0) as u32;
        let small = (size.0.div_ceil(step), size.1.div_ceil(step));
        let row = (small.0 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let free = self.free_slot(device, u64::from(row * small.1))?;

        self.targets(device, depth, small);

        let (Some((texture, _)), Some((_, group))) = (&self.target, &self.group) else {
            return None;
        };

        queue.write_buffer(&self.step, 0, bytemuck::cast_slice(&[step, 0, 0, 0]));
        {
            let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("depth copy"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });

            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }

        let slot = &mut self.slots[free];

        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &slot.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: small.0,
                height: small.1,
                depth_or_array_layers: 1,
            },
        );
        slot.copy = Some((view.clone(), small, step, row));

        Some(free)
    }

    /// A buffer free for a copy of `bytes`: one made again if too small, a new one up to `BUFFERS`; None while
    /// `BUFFERS` copies are on their way back
    fn free_slot(&mut self, device: &wgpu::Device, bytes: u64) -> Option<usize> {
        if let Some(k) = self
            .slots
            .iter()
            .position(|s| s.copy.is_none() && s.buffer.size() >= bytes)
        {
            return Some(k);
        }

        let free = self.slots.iter().position(|s| s.copy.is_none());

        if free.is_none() && self.slots.len() >= BUFFERS {
            return None;
        }

        let slot = Slot {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("depth copy"),
                size: bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            copy: None,
            mapped: Rc::default(),
        };

        if let Some(k) = free {
            self.slots[k] = slot;

            return Some(k);
        }
        self.slots.push(slot);

        Some(self.slots.len() - 1)
    }

    /// The small target at its `size`, and the group binding the camera's `depth`, made again when they change
    fn targets(&mut self, device: &wgpu::Device, depth: &wgpu::TextureView, size: (u32, u32)) {
        if self.target.as_ref().is_none_or(|(_, s)| *s != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth copy"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::render::SCENE_DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });

            self.target = Some((texture, size));
        }
        if self.group.as_ref().is_none_or(|(bound, _)| bound != depth) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("depth copy"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.step.as_entire_binding(),
                    },
                ],
            });

            self.group = Some((depth.clone(), group));
        }
    }

    /// Maps the buffer of the copy just submitted
    pub(super) fn map(&self, k: usize) {
        if let Some(slot) = self.slots.get(k) {
            let mapped = slot.mapped.clone();

            slot.buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| mapped.set(Some(result.is_ok())));
        }
    }

    /// The last copy's depth (0 to 1) under a device pixel, and the view it was drawn with; None where nothing was
    /// drawn
    fn depth_at(&self, (x, y): (f64, f64)) -> Option<(f64, &View)> {
        let copy = self.last.as_ref()?;
        let step = f64::from(copy.step);
        let (i, j) = ((x / step).floor(), (y / step).floor());

        if i < 0.0 || j < 0.0 || i >= f64::from(copy.size.0) || j >= f64::from(copy.size.1) {
            return None;
        }

        let [r, g, b, a] = *copy.pixels.get(j as usize * copy.size.0 as usize + i as usize)?;
        let depth = f64::from(u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)) / 16_777_215.0;

        (a > 127).then_some((depth, &copy.view))
    }

    /// Forgets the last copy (nothing drawn into the scene's depth any more)
    pub(super) fn forget(&mut self) {
        self.last = None;
    }
}

impl Engine {
    /// What the last copy of the scene's depth holds under a screen point (CSS pixels): its Mercator position, its
    /// altitude and the relief's there (metres, exaggeration included); None where nothing was drawn
    pub(super) fn surface_point(&self, x: f64, y: f64) -> Option<(DVec2, f64, f64)> {
        let copy = self.depth_copy.borrow();
        let (depth, view) = copy.as_ref()?.depth_at((x * self.pixel_ratio, y * self.pixel_ratio))?;
        let ndc = DVec4::new(
            2.0 * x / self.camera.width - 1.0,
            1.0 - 2.0 * y / self.camera.height,
            2.0 * depth - 1.0,
            1.0,
        );
        let p = view.inverse * ndc;
        let altitude = Camera::altitude_of(view, p.truncate() / p.w);
        let m = self.camera.ground_at(view, x, y, altitude)?;

        Some((m, altitude, self.relief_at(m).unwrap_or(0.0)))
    }
}

#[wasm_bindgen]
impl Engine {
    /// What is drawn under a screen point (CSS pixels): longitude, latitude and its height above the relief (metres),
    /// on a roof, a wall or a mesh as on the ground; undefined where nothing was drawn. From the last copy of the
    /// scene's depth (a frame or two old, one pixel in 4 CSS pixels): at once, without waiting for the GPU
    #[wasm_bindgen(unchecked_return_type = "[lon: number, lat: number, height: number] | undefined")]
    #[must_use]
    pub fn surface(&self, x: f64, y: f64) -> JsValue {
        let Some((m, altitude, ground)) = self.surface_point(x, y) else {
            return JsValue::UNDEFINED;
        };
        let at = camera::lon_lat(m);

        js_sys::Array::of3(&at.x.into(), &at.y.into(), &(altitude - ground).into()).into()
    }
}
