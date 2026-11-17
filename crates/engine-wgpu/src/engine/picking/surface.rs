//! What is drawn under a screen point: the relief, or a surface standing on it (extrusions, 3D Tiles, models). WebGPU
//! reads nothing back without waiting for the GPU, so the camera's depth of the solid scene (`scene::SceneDepth`) is
//! copied, one pixel in `STEP` CSS pixels each way, into a buffer read a frame or two later: the last copy, with the
//! view it was drawn with, answers at once (`surface`, the camera's pivot and grab). Not at every frame: none while the
//! camera moves (a drag's grab and pivot are taken where it starts, the camera still), one when it stops (a frame asked
//! for then), then every `COPY_MS` at most while the scene still changes under it (tiles arriving). Each copy read back
//! costs: on the WebGL2 fallback, a fence and a read of the buffer, which the browser warns about
//!
//! What stands at a position (`surfaceAt`), and the ground a camera without relief settles on (the streets of a mesh
//! under the center) are measured looking straight down at it: a probe drawn after the frame, one at a time, read back
//! a frame or two later, its last answer kept and measured again every `PROBE_MS` at most. Whether a point sees
//! another (`lineOfSight`) is measured so too, the probe looking from the one at the other (`isard_core::analysis::sight`)

use crate::engine::analysis::viewshed::{texture_entry, uniform_entry};
use crate::engine::{Engine, Slot, map_to_read, scene};
use crate::layer::Encode;
use glam::{DVec2, DVec3, DVec4};
use isard_core::view::camera::{self, Camera, View};
use isard_core::view::cube::{DOWN, face_view};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// CSS pixels between the pixels copied, each way
const STEP: f64 = 4.0;
/// Copies on their way back at most: past them, a frame copies nothing
const BUFFERS: usize = 3;
/// A copy at most this often while the camera is still and the scene changes (ms)
const COPY_MS: f64 = 500.0;
/// A frame asked for this long after a frame of a move (ms), past the camera's `MOVING_MS`: the copy of the view it
/// stopped on, soon enough for a drag starting there (its grab and pivot read it)
const STOPPED_MS: i32 = 150;

/// A probe looks down from this high over the ground (metres)
const ABOVE: f64 = 2000.0;
/// Pixels across a probe's face (90°): some 30 m each at a city's height; an odd number, a middle pixel
const SIDE: u32 = 125;
/// The pixels read each side of the middle one: the lowest of them is the floor (the street between roofs, not the
/// spire that happens to stand under the center)
const AROUND: u32 = 2;
/// Pixels of a side of the block a probe reads
const BLOCK: u32 = 2 * AROUND + 1;
/// A probe's answer measured again after this long (ms)
const PROBE_MS: f64 = 250.0;
/// Positions of `surfaceAt` kept at most
const KEPT: usize = 256;
/// Metres under the relief's copy a top measured is taken for the plane drawn before the relief arrived there
const UNDER_RELIEF: f64 = 50.0;
/// The camera's arm, and the top round its eye, measured again after this long at most (ms, `arm_hit`, `top_round_eye`)
const ARM_MS: f64 = 100.0;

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
struct CopySlot {
    buffer: wgpu::Buffer,
    copy: Option<(View, (u32, u32), u32, u32)>,
    mapped: Rc<Cell<Option<bool>>>,
}

/// The copies of the camera's depth: the pass making them, the buffers on their way back, the last one read
pub(in crate::engine) struct DepthCopy {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    step: wgpu::Buffer,
    /// The small target, and the group binding the camera's depth it reads
    target: Option<(wgpu::Texture, (u32, u32))>,
    group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    slots: Vec<CopySlot>,
    last: Option<Copy>,
    /// When the last copy was made (ms), and whether the camera has moved since: one more is made when it stops
    copied: (f64, bool),
    /// A frame is asked for once the camera may have stopped, for the copy of the view it stopped on
    waking: Rc<Cell<bool>>,
}

impl DepthCopy {
    pub(in crate::engine) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("depth copy"),
            entries: &[
                texture_entry(
                    0,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                ),
                uniform_entry(1, wgpu::ShaderStages::FRAGMENT, false),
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
            copied: (f64::NEG_INFINITY, false),
            waking: Rc::default(),
        }
    }

    /// Reads the copies whose buffers are mapped: the latest becomes the last copy
    pub(in crate::engine) fn poll(&mut self) {
        for slot in &mut self.slots {
            let Some(mapped) = slot.mapped.take() else {
                continue;
            };
            let copy = slot.copy.take();

            if !mapped {
                continue;
            }
            if let Some((view, size, step, row)) = copy
                // Its rows alone: a buffer made for a larger copy holds more
                && let Ok(range) = slot.buffer.slice(..u64::from(row * size.1)).get_mapped_range()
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
    pub(in crate::engine) fn encode(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        (depth, size): (&wgpu::TextureView, (u32, u32)),
        (view, pixel_ratio): (&View, f64),
        (now, moving, redraw): (f64, bool, &Rc<dyn Fn()>),
    ) -> Option<usize> {
        if !self.due(now, moving, redraw) {
            return None;
        }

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

    /// Whether this frame copies the depth: none while the camera moves, the first frame it is still, then every
    /// `COPY_MS` at most. A frame left out while moving asks for one `STOPPED_MS` later, which copies the view the
    /// camera stopped on (a still map draws no frame of its own)
    fn due(&mut self, now: f64, moving: bool, redraw: &Rc<dyn Fn()>) -> bool {
        let (at, moved) = self.copied;

        if !moving && (moved || now - at >= COPY_MS) {
            self.copied = (now, false);

            return true;
        }
        if moving {
            self.copied.1 = true;
        }
        if moving && !self.waking.replace(true) {
            let (waking, redraw) = (self.waking.clone(), redraw.clone());

            wasm_bindgen_futures::spawn_local(async move {
                crate::js::sleep(STOPPED_MS).await;
                waking.set(false);
                redraw();
            });
        }

        false
    }

    /// A buffer free for a copy of `bytes`: one made again if too small, a new one up to `BUFFERS`; None while
    /// `BUFFERS` copies are on their way back
    fn free_slot(&mut self, device: &wgpu::Device, bytes: u64) -> Option<usize> {
        if let Some(index) = self
            .slots
            .iter()
            .position(|s| s.copy.is_none() && s.buffer.size() >= bytes)
        {
            return Some(index);
        }

        let free = self.slots.iter().position(|s| s.copy.is_none());

        if free.is_none() && self.slots.len() >= BUFFERS {
            return None;
        }

        let slot = CopySlot {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("depth copy"),
                size: bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            copy: None,
            mapped: Rc::default(),
        };

        if let Some(index) = free {
            self.slots[index] = slot;

            return Some(index);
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

    /// Maps the buffer of the copy just submitted (`encode`'s)
    pub(in crate::engine) fn map(&self, index: usize) {
        if let Some(slot) = self.slots.get(index) {
            map_to_read(&slot.buffer, &slot.mapped);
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

        let pixel = *copy.pixels.get(j as usize * copy.size.0 as usize + i as usize)?;

        unpack_depth(pixel).map(|depth| (depth, &copy.view))
    }

    /// Forgets the last copy (nothing drawn into the scene's depth any more)
    pub(in crate::engine) fn forget(&mut self) {
        self.last = None;
    }
}

/// The depth (0 to 1) a pixel of a scene's depth holds (`render::SCENE_DEPTH_FORMAT`: its 24 bits in red, green and
/// blue), None where nothing was drawn (alpha 0)
fn unpack_depth([r, g, b, a]: [u8; 4]) -> Option<f64> {
    (a > 127).then(|| f64::from(u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)) / 16_777_215.0)
}

impl Engine {
    /// What the last copy of the scene's depth holds under a screen point (CSS pixels): its Mercator position, its
    /// altitude and the relief's there (metres, exaggeration included); None where nothing was drawn
    pub(in crate::engine) fn surface_point(&self, x: f64, y: f64) -> Option<(DVec2, f64, f64)> {
        // The copies mapped since the last frame read first (the frame that stopped the camera)
        if let Some(copy) = self.depth_copy.borrow_mut().as_mut() {
            copy.poll();
        }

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

/// What a probe measures: the floor of the meshes carrying their own ground round the camera's center, the top of
/// what stands at a position (its longitude's and latitude's bits), or the first surface on a line of sight (its ends'
/// longitudes, latitudes and heights above the ground)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Ask {
    Floor,
    At([u64; 2]),
    Sight([u64; 6]),
    /// The relief as drawn at a position (its longitude's and latitude's bits), the layers left out: where an
    /// observer stands (`relief_drawn`)
    Relief([u64; 2]),
    /// The first layer's surface on the camera's arm, from the point it orbits to its eye (its ends' longitudes',
    /// latitudes' and altitudes' bits, metres): what the eye must stay before (`arm_hit`)
    Arm([u64; 6]),
    /// The highest layer's surface within a reach of the camera's eye (its longitude's, latitude's and reach's bits,
    /// metres): whether the eye stands among the buildings (`top_round_eye`)
    Eye([u64; 3]),
}

/// A probe on its way back: what it measures, the view it looked with and the camera's, a line of sight's ends (the
/// camera's local frame), its buffer, mapped or not yet
struct Pending {
    ask: Ask,
    views: (View, View),
    line: Option<(DVec3, DVec3)>,
    buffer: wgpu::Buffer,
    mapped: Rc<Cell<Option<bool>>>,
}

/// The top measured at `at` (degrees), unless far under the relief's copy `relief` there (the plane z = 0 drawn
/// before the relief's tiles arrived there)
fn drawn_top(tops: Option<&Tops>, [lon, lat]: [f64; 2], relief: Option<f64>) -> Option<f64> {
    tops.and_then(|t| t.get(&[lon.to_bits(), lat.to_bits()]))
        .and_then(|(_, top)| *top)
        .filter(|top| above_relief(*top, relief))
}

/// Whether an altitude measured is the surface drawn, not the plane drawn before the relief arrived: that plane at 0,
/// far under the relief's copy (`UNDER_RELIEF`). A coarse tile of the relief drawn under a sharp summit stands far
/// under its copy too (the Aiguille du Midi's, 90 m in a view of the massif), but well above 0
fn above_relief(measured: f64, relief: Option<f64>) -> bool {
    relief.is_none_or(|r| measured >= r - UNDER_RELIEF || measured.abs() > UNDER_RELIEF)
}

/// What a line of sight measured: the fraction of it before its first surface (Infinity for none), its length
/// (metres), whether its second point is seen, its ends' altitudes (metres)
pub(in crate::engine) struct SightMeasure {
    pub(in crate::engine) fraction: f64,
    pub(in crate::engine) metres: f64,
    pub(in crate::engine) seen: bool,
    pub(in crate::engine) altitudes: [f64; 2],
}

/// The tops measured (`surfaceAt`), per position's bits: when, the altitude of the top (None: nothing there)
type Tops = HashMap<[u64; 2], (f64, Option<f64>)>;

/// The relief as drawn at a position (`relief_drawn`): when it was asked for or measured, the altitude measured, the
/// relief's copy there when asked (measured again once the copy changes, finer tiles arrived)
#[derive(Clone, Copy)]
struct Ground {
    when: f64,
    drawn: Option<f64>,
    relief: Option<f64>,
}

/// The probes: their target and view, those asked for, the one on its way back, the answers kept
pub(in crate::engine) struct Probe {
    target: scene::SceneDepth,
    view: (wgpu::Buffer, wgpu::BindGroup),
    asked: Vec<Ask>,
    pending: Option<Pending>,
    spare: Option<wgpu::Buffer>,
    /// The floor under the center: where and when it was asked, whether tiles were loading then, the last altitude
    /// measured
    floor: Option<(DVec2, f64, bool)>,
    floor_altitude: Option<f64>,
    /// Per position of `surfaceAt`: when it was measured, the altitude of its top (None: nothing there)
    tops: Tops,
    /// Per position of `relief_drawn`: when it was measured, the altitude of the relief as drawn there
    grounds: HashMap<[u64; 2], Ground>,
    /// Per line of `lineOfSight`: when it was measured, the fraction of it before its first surface (None: none); a
    /// few lines, searched in turn
    sights: Vec<([u64; 6], f64, Option<f64>)>,
    /// The camera's arm last asked for, and when (ms)
    arm_asked: Option<([u64; 6], f64)>,
    /// The camera's arm last measured
    arm: Option<Arm>,
    /// The top round the eye last asked for, and when (ms); the last one measured
    eye_asked: Option<([u64; 3], f64)>,
    eye_top: Option<EyeTop>,
}

/// The top round the camera's eye measured (`Ask::Eye`): the altitude of the highest layer's surface within its reach
/// (metres, exaggeration included; None: nothing stands there)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::engine) struct EyeTop {
    pub(in crate::engine) top: Option<f64>,
}

/// The camera's arm measured (`Ask::Arm`): its ends (longitudes, latitudes, altitudes in metres), its length (metres)
/// and the fraction of it before the first layer's surface (None: none)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::engine) struct Arm {
    pub(in crate::engine) ends: [f64; 6],
    pub(in crate::engine) metres: f64,
    pub(in crate::engine) before: Option<f64>,
}

/// Row length (bytes) of a probe's block in its buffer
const BLOCK_ROW: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;

impl Probe {
    /// The floor under the center was last asked while tiles loaded: maybe on coarser tiles than those drawn now
    pub(in crate::engine) fn floor_measured_loading(&self) -> bool {
        self.floor.is_some_and(|(_, _, loading)| loading)
    }

    fn new(device: &wgpu::Device, views: &crate::render::shared::view::ViewBinding) -> Self {
        Self {
            target: scene::SceneDepth::probe(device, SIDE),
            view: views.separate_group(device),
            asked: Vec::new(),
            pending: None,
            spare: None,
            floor: None,
            floor_altitude: None,
            tops: HashMap::new(),
            grounds: HashMap::new(),
            sights: Vec::new(),
            arm_asked: None,
            arm: None,
            eye_asked: None,
            eye_top: None,
        }
    }

    /// A line of sight's answer kept: the fraction of it before its first surface (None: none)
    fn answer_sight(&mut self, key: [u64; 6], before: Option<f64>) {
        self.sights.retain(|(line, ..)| *line != key);
        if self.sights.len() >= KEPT {
            self.sights.remove(0);
        }
        self.sights.push((key, crate::js::now(), before));
    }

    /// The top round the eye's answer kept, from its block's altitudes; whether it changed
    fn answer_eye(&mut self, altitudes: &[Option<f64>]) -> bool {
        let answer = EyeTop {
            top: altitudes.iter().flatten().copied().reduce(f64::max),
        };
        let changed = self.eye_top.is_none_or(|was| was.top != answer.top);

        self.eye_top = Some(answer);

        changed
    }

    /// Asks for a probe, unless it is asked for already; false while the same is on its way back (drawn before now)
    fn ask(&mut self, ask: Ask) -> bool {
        if self.pending.as_ref().is_some_and(|p| p.ask == ask) {
            return false;
        }
        // The camera's latest arm and eye only: those asked for before it moved are of no use any more
        if matches!(ask, Ask::Arm(_)) {
            self.asked.retain(|asked| !matches!(asked, Ask::Arm(_)));
        }
        if matches!(ask, Ask::Eye(_)) {
            self.asked.retain(|asked| !matches!(asked, Ask::Eye(_)));
        }
        if !self.asked.contains(&ask) {
            self.asked.push(ask);
        }

        true
    }

    /// Reads the probe back once mapped: its answer kept; whether it changed
    fn poll(&mut self) -> bool {
        let Some(pending) = self.pending.take_if(|p| p.mapped.get().is_some()) else {
            return false;
        };
        let (look, view) = &pending.views;
        // The block's depths (0 to 1), rows from the top; None where nothing was drawn
        let depths: Vec<Option<f64>> = if pending.mapped.get() == Some(true)
            && let Ok(range) = pending.buffer.slice(..).get_mapped_range()
        {
            (0..(BLOCK * BLOCK) as usize)
                .map(|k| {
                    let at = (k / BLOCK as usize) * BLOCK_ROW as usize + 4 * (k % BLOCK as usize);

                    unpack_depth([range[at], range[at + 1], range[at + 2], range[at + 3]])
                })
                .collect()
        } else {
            Vec::new()
        };
        let middle = (BLOCK * BLOCK / 2) as usize;
        let altitudes: Vec<Option<f64>> = depths
            .iter()
            .enumerate()
            .map(|(k, depth)| {
                let (i, j) = (k as u32 % BLOCK, k as u32 / BLOCK);
                // The block's pixel in the face (rows from the top)
                let (x, y) = (SIDE / 2 - AROUND + i, SIDE / 2 - AROUND + j);
                let ndc = |p: u32| 2.0 * (f64::from(p) + 0.5) / f64::from(SIDE) - 1.0;

                depth.map(|depth| {
                    let p = look.inverse * DVec4::new(ndc(x), -ndc(y), 2.0 * depth - 1.0, 1.0);

                    Camera::altitude_of(view, p.truncate() / p.w)
                })
            })
            .collect();

        if pending.mapped.get() == Some(true) {
            pending.buffer.unmap();
        }
        self.spare = Some(pending.buffer);

        match pending.ask {
            Ask::Floor => {
                let floor = altitudes.into_iter().flatten().reduce(f64::min);
                // Over nothing, the last floor is kept
                let changed = floor.is_some() && floor != self.floor_altitude;

                self.floor_altitude = floor.or(self.floor_altitude);

                changed
            }
            Ask::At(key) => {
                let top = altitudes.get(middle).copied().flatten();
                // A frame asked for only when the answer changed: measured again with nothing new, the map rests
                let changed = self.tops.get(&key).is_none_or(|(_, was)| *was != top);

                if self.tops.len() >= KEPT {
                    self.tops.clear();
                }
                self.tops.insert(key, (crate::js::now(), top));

                changed
            }
            Ask::Relief(key) => {
                let drawn = altitudes.get(middle).copied().flatten();
                let Some(ground) = self.grounds.get_mut(&key) else {
                    return false;
                };
                let changed = ground.drawn != drawn;

                ground.when = crate::js::now();
                ground.drawn = drawn;

                changed
            }
            Ask::Eye(_) => self.answer_eye(&altitudes),
            Ask::Arm(key) => {
                let before = pending
                    .line
                    .zip(depths.get(middle).copied().flatten())
                    .map(|(line, depth)| isard_core::analysis::sight::fraction(look, line, depth))
                    .filter(|&f| f < 1.0);
                let metres = pending.line.map_or(0.0, |(a, b)| {
                    (b - a).length() / view.pixels_per_metre(f64::from_bits(key[1]))
                });
                let changed = self.arm.is_none_or(|was| was.before != before);

                self.arm = Some(Arm {
                    ends: key.map(f64::from_bits),
                    metres,
                    before,
                });

                changed
            }
            Ask::Sight(key) => {
                let before = pending
                    .line
                    .zip(depths.get(middle).copied().flatten())
                    .map(|(line, depth)| isard_core::analysis::sight::fraction(look, line, depth));

                let changed = self
                    .sights
                    .iter()
                    .find(|(line, ..)| *line == key)
                    .is_none_or(|(_, _, was)| *was != before);

                self.answer_sight(key, before);

                changed
            }
        }
    }
}

impl Engine {
    /// Reads the probe back once mapped, a frame asked for if its answer changed, or while it is on its way back
    /// (the next frame reads it)
    pub(in crate::engine) fn poll_probe(&mut self) {
        let Some(probe) = &mut self.probe else {
            return;
        };

        if probe.poll() || probe.pending.is_some() {
            (self.redraw)();
        }
    }

    /// Draws the next probe asked for, after the frame (none while one is on its way back): the solid scene seen
    /// straight down at its position, the 3D Tiles' matrices aimed at it, a block round the middle copied out
    pub(in crate::engine) fn run_probe(&mut self) {
        let Some(mut probe) = self.probe.take() else {
            return;
        };

        if probe.pending.is_none()
            && !probe.asked.is_empty()
            && let Some(view) = self.drawn.clone()
        {
            let ask = probe.asked.remove(0);
            let looked = match ask {
                Ask::Floor => Some((self.looking_down(camera::lon_lat(self.camera.center), &view), None)),
                Ask::At([lon, lat]) | Ask::Relief([lon, lat]) => {
                    let at = DVec2::new(f64::from_bits(lon), f64::from_bits(lat));

                    Some((self.looking_down(at, &view), None))
                }
                Ask::Eye([lon, lat, reach]) => {
                    let at = DVec2::new(f64::from_bits(lon), f64::from_bits(lat));

                    Some((self.looking_down_within(at, f64::from_bits(reach), &view), None))
                }
                Ask::Arm(bits) => {
                    let [lon, lat, altitude, to_lon, to_lat, to_altitude] = bits.map(f64::from_bits);
                    let line = (
                        view.geodetic(DVec3::new(lon, lat, altitude)),
                        view.geodetic(DVec3::new(to_lon, to_lat, to_altitude)),
                    );
                    let sight = isard_core::analysis::sight::view(&view, line, view.pixels_per_metre(lat));

                    // Too short to look along: nothing on it
                    if sight.is_none() {
                        probe.arm = None;
                    }

                    sight.map(|s| (s, Some(line)))
                }
                Ask::Sight(bits) => {
                    let (line, _) = self.sight_line(bits.map(f64::from_bits), &view, Some(&probe.tops));
                    let sight =
                        isard_core::analysis::sight::view(&view, line, view.pixels_per_metre(f64::from_bits(bits[1])));

                    // A line too short to look along (under a centimetre): nothing in the way, answered at once
                    if sight.is_none() {
                        probe.answer_sight(bits, None);
                    }

                    sight.map(|s| (s, Some(line)))
                }
            };

            probe.pending = looked.map(|(look, line)| self.probe_with(&mut probe, ask, (look, view), line));
        }
        self.probe = Some(probe);
    }

    /// The view looking straight down at `at` (degrees) from `ABOVE`, in the camera's `view`
    fn looking_down(&self, at: DVec2, view: &View) -> View {
        let ground = self.relief_at(camera::mercator(at.x, at.y)).unwrap_or(0.0);
        let per_metre = view.pixels_per_metre(at.y);
        let top = view.geodetic(DVec3::new(at.x, at.y, ground + ABOVE));

        face_view(view, top, DOWN, per_metre, (ABOVE + 1000.0) * per_metre)
    }

    /// The view looking straight down at `at` (degrees) from `ABOVE`, narrowed so that the block read covers `reach`
    /// metres each side of it at the ground
    fn looking_down_within(&self, at: DVec2, reach: f64, view: &View) -> View {
        let ground = self.relief_at(camera::mercator(at.x, at.y)).unwrap_or(0.0);
        let per_metre = view.pixels_per_metre(at.y);
        let top = view.geodetic(DVec3::new(at.x, at.y, ground + ABOVE));
        // The face's half width at the ground: the block's `AROUND` pixels and a half cover `reach`
        let half = reach * f64::from(SIDE) / f64::from(BLOCK);

        view.looking(
            (top, DVec3::NEG_Z, DVec3::NEG_Y),
            (2.0 * (half / ABOVE).atan(), 1.0),
            (per_metre, (ABOVE + 1000.0) * per_metre),
        )
    }

    /// A line of sight's ends in the camera's `view` (as `sight_line`, on the surfaces measured so far)
    pub(in crate::engine) fn sight_ends(&self, ends: [f64; 6], view: &View) -> (DVec3, DVec3) {
        self.sight_line(ends, view, self.probe.as_ref().map(|p| &p.tops)).0
    }

    /// A line of sight's ends in the camera's `view`, and their altitudes (metres): each its height above the surface
    /// drawn under it (`tops`: the probes' tops, the relief as drawn, a roof, a mesh), the relief's copy until measured.
    /// On the relief's copy alone, an end on a sharp summit would stand inside the finer relief drawn
    fn sight_line(
        &self,
        [lon, lat, height, to_lon, to_lat, to_height]: [f64; 6],
        view: &View,
        tops: Option<&Tops>,
    ) -> ((DVec3, DVec3), [f64; 2]) {
        let altitude = |lon: f64, lat: f64, height: f64| {
            let relief = self.relief_at(camera::mercator(lon, lat));

            drawn_top(tops, [lon, lat], relief).or(relief).unwrap_or(0.0) + height
        };
        let (a, b) = (altitude(lon, lat, height), altitude(to_lon, to_lat, to_height));

        (
            (
                view.geodetic(DVec3::new(lon, lat, a)),
                view.geodetic(DVec3::new(to_lon, to_lat, b)),
            ),
            [a, b],
        )
    }

    /// Draws and copies out the probe of `ask` looking with `look` (down, or along a line of sight: `line`, its ends),
    /// seen from the camera's `view`
    fn probe_with(
        &self,
        probe: &mut Probe,
        ask: Ask,
        (look, view): (View, View),
        line: Option<(DVec3, DVec3)>,
    ) -> Pending {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let solid = match ask {
            Ask::Floor => crate::engine::frame::Solid::Floor,
            Ask::Relief(_) => crate::engine::frame::Solid::Relief,
            Ask::At(_) | Ask::Sight(_) => crate::engine::frame::Solid::All,
            Ask::Arm(_) | Ask::Eye(_) => crate::engine::frame::Solid::Layers,
        };
        let buffer = probe.spare.take().unwrap_or_else(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("surface probe"),
                size: u64::from(BLOCK_ROW * BLOCK),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });

        crate::render::shared::view::write_as(
            queue,
            &probe.view.0,
            &look,
            (0, true),
            &crate::render::shared::view::NO_CLIP,
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("surface probe"),
        });
        let encode = Encode {
            view: &look,
            view_group: &probe.view.1,
            ground: &self.raster_pass,
            grid: &self.grid,
            // The scene as it stands (`NO_CLIP`)
            clipped: false,
        };

        {
            let mut pass = probe.target.pass(&mut encoder, true, None);

            // The floor: the meshes carrying their own ground alone, the relief left out; a ground: the relief alone
            self.encode_solid_depth(&mut pass, &encode, solid);
        }

        let corner = SIDE / 2 - AROUND;

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: probe.target.color.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: corner,
                    y: corner,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(BLOCK_ROW),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: BLOCK,
                height: BLOCK,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);

        let mapped = Rc::default();

        map_to_read(&buffer, &mapped);

        Pending {
            ask,
            views: (look, view),
            line,
            buffer,
            mapped,
        }
    }

    /// Without relief, the altitude of the meshes' floor under the camera's center (the street between their
    /// roofs), the ground the camera settles on: asked again when the center moved, while none was found, and while
    /// tiles load (once more after: the finest tiles under it, not whichever came first), every `PROBE_MS` at most
    /// (the probe drawn after this frame), the last one kept over nothing; None without a layer carrying its own
    /// ground (3D Tiles) or before a first answer
    pub(in crate::engine) fn surface_under_center(&mut self) -> Option<f64> {
        if !self
            .layers
            .iter()
            .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.carries_ground()))
        {
            return None;
        }

        let now = crate::js::now();
        let center = self.camera.center;
        let probe = self
            .probe
            .get_or_insert_with(|| Probe::new(&self.gpu.device, &self.view_binding));

        // Again once the center moved, while nothing was found, or after an answer measured while tiles loaded: at
        // once when they are all there (the frame `render` asked for)
        let loaded = !self.tiles_loading;
        let due = probe.floor.is_none_or(|(at, when, loading)| {
            (loading && loaded)
                || now - when >= PROBE_MS
                    && (probe.floor_altitude.is_none() || loading || (at - center).length() >= 1e-10)
        });

        if due {
            probe.floor = Some((center, now, self.tiles_loading));
            probe.ask(Ask::Floor);
        }

        probe.floor_altitude
    }

    /// The first layer's surface on the camera's arm from `ends` (longitudes, latitudes, altitudes in metres: the
    /// point it orbits, its eye), as last measured, maybe for the arm of a frame or two before; None before a first
    /// answer. A new arm is measured at once, a frame asked for; the same again after `ARM_MS` with the frames drawn
    /// anyway (tiles arriving): a still map rests
    pub(in crate::engine) fn arm_hit(&mut self, ends: [f64; 6]) -> Option<Arm> {
        let key = ends.map(f64::to_bits);
        let asked = self.probe_mut().arm_asked;

        if self.measure(Ask::Arm(key), asked.map(|(was, when)| (was == key, when))) {
            self.probe_mut().arm_asked = Some((key, crate::js::now()));
        }

        self.probe_mut().arm
    }

    /// The highest layer's surface within `reach` metres of the camera's eye at `at` (degrees), as last measured,
    /// maybe a frame or two before, asked for as `arm_hit`; None before a first answer
    pub(in crate::engine) fn top_round_eye(&mut self, at: DVec2, reach: f64) -> Option<EyeTop> {
        let key = [at.x.to_bits(), at.y.to_bits(), reach.to_bits()];
        let asked = self.probe_mut().eye_asked;

        if self.measure(Ask::Eye(key), asked.map(|(was, when)| (was == key, when))) {
            self.probe_mut().eye_asked = Some((key, crate::js::now()));
        }

        self.probe_mut().eye_top
    }

    /// Asks for the probe `ask` of the camera (its arm, its eye) given the last one asked: whether it was the same and
    /// when. A new one at once, a frame asked for; the same after `ARM_MS`, once the last answer is back. Whether it
    /// was asked for
    fn measure(&mut self, ask: Ask, last: Option<(bool, f64)>) -> bool {
        let now = crate::js::now();
        let probe = self.probe_mut();
        let new = last.is_none_or(|(same, _)| !same);
        let again = last.is_some_and(|(_, when)| now - when >= ARM_MS) && probe.pending.is_none();

        if !(new || again) || !probe.ask(ask) {
            return false;
        }
        if new {
            (self.redraw)();
        }

        true
    }

    /// The probes, made on first use
    fn probe_mut(&mut self) -> &mut Probe {
        self.probe
            .get_or_insert_with(|| Probe::new(&self.gpu.device, &self.view_binding))
    }
}

#[wasm_bindgen]
impl Engine {
    /// The height above the relief (metres) of the top of what stands at a position (degrees): a roof, a mesh, 0 on
    /// the bare ground; undefined where nothing of the last frame is there, or until measured: the scene is drawn
    /// looking down at it after a frame and read back a frame or two later (a frame is asked for), the answer kept and
    /// measured again every 250 ms at most
    #[wasm_bindgen(js_name = surfaceAt)]
    pub fn surface_at(&mut self, lon: f64, lat: f64) -> JsValue {
        if !lon.is_finite() || !lat.is_finite() {
            return JsValue::UNDEFINED;
        }

        let key = [lon.to_bits(), lat.to_bits()];
        let now = crate::js::now();

        self.poll_probe();

        let ground = self.relief_at(camera::mercator(lon, lat)).unwrap_or(0.0);
        let probe = self
            .probe
            .get_or_insert_with(|| Probe::new(&self.gpu.device, &self.view_binding));
        let known = probe.tops.get(&key).copied();

        if known.is_none_or(|(when, _)| now - when >= PROBE_MS) {
            probe.ask(Ask::At(key));
            (self.redraw)();
        }

        known
            .and_then(|(_, top)| top)
            .map_or(JsValue::UNDEFINED, |top| JsValue::from_f64(top - ground))
    }

    // Whether a point sees another: the ends' longitudes, latitudes and heights above the ground, `[fraction, metres,
    // seen, altitude, altitude]` (the fraction of the line before its first surface, Infinity for none; its length; 1
    // if the second point is seen, `isard_core::analysis::sight::sees`; the ends' altitudes, metres), undefined until measured as
    // `surfaceAt` (a frame asked for meanwhile). Only what the last frame loaded stands in the way. (A `//` comment:
    // the `///` ones are copied into the JavaScript bindings)
    /// A line of sight measured: `[fraction, metres, seen, altitude, altitude]`
    #[wasm_bindgen(js_name = lineOfSight)]
    pub fn line_of_sight(&mut self, line: &[f64]) -> Option<Vec<f64>> {
        let measure = self.measure_sight(<[f64; 6]>::try_from(line).ok()?, true)?;
        let [a, b] = measure.altitudes;

        Some(vec![
            measure.fraction,
            measure.metres,
            f64::from(u8::from(measure.seen)),
            a,
            b,
        ])
    }
}

impl Engine {
    /// A line of sight measured (as `lineOfSight`), the probes asked for what is due; `wake`: a frame asked for meanwhile
    /// (the page waits for it), else measured with the frames drawn anyway (the lines drawn: none drawn for them alone,
    /// the map left to rest once their answers stop changing)
    pub(in crate::engine) fn measure_sight(&mut self, ends: [f64; 6], wake: bool) -> Option<SightMeasure> {
        if !ends.iter().all(|v| v.is_finite()) {
            return None;
        }

        let key = ends.map(f64::to_bits);
        let now = crate::js::now();

        self.poll_probe();

        let view = self.drawn.clone()?;

        if !self.sight_ends_measured(ends, now) {
            if wake {
                (self.redraw)();
            }
            return None;
        }

        let ((from, to), altitudes) = self.sight_line(ends, &view, self.probe.as_ref().map(|p| &p.tops));
        let metres = (to - from).length() / view.pixels_per_metre(ends[1]);
        let probe = self
            .probe
            .get_or_insert_with(|| Probe::new(&self.gpu.device, &self.view_binding));
        let known = probe
            .sights
            .iter()
            .find(|(line, ..)| *line == key)
            .map(|&(_, when, before)| (when, before));

        if known.is_none_or(|(when, _)| now - when >= PROBE_MS) {
            probe.ask(Ask::Sight(key));
            if wake {
                (self.redraw)();
            }
        }

        known.map(|(_, before)| {
            let fraction = before.unwrap_or(f64::INFINITY);

            SightMeasure {
                fraction,
                metres,
                seen: isard_core::analysis::sight::sees(fraction, metres),
                altitudes,
            }
        })
    }

    /// Whether the surfaces under a line's ends are measured (as `surfaceAt`: nothing there, or a top not under the
    /// relief, `drawn_top`), and with relief whether it is there under both; the probes asked for those due
    fn sight_ends_measured(&mut self, ends: [f64; 6], now: f64) -> bool {
        let points = [[ends[0], ends[1]], [ends[3], ends[4]]];
        let reliefs = points.map(|[lon, lat]| self.relief_at(camera::mercator(lon, lat)));
        let probe = self
            .probe
            .get_or_insert_with(|| Probe::new(&self.gpu.device, &self.view_binding));
        let measured = points.iter().zip(reliefs).all(|(&[lon, lat], relief)| {
            let end = [lon.to_bits(), lat.to_bits()];
            let known = probe.tops.get(&end).copied();

            if known.is_none_or(|(when, _)| now - when >= PROBE_MS) {
                probe.ask(Ask::At(end));
            }

            known.is_some_and(|(_, top)| top.is_none() || drawn_top(Some(&probe.tops), [lon, lat], relief).is_some())
        });

        measured && (self.terrain.is_none() || reliefs.iter().all(Option::is_some))
    }

    /// The relief's altitude at a position (degrees) as drawn there, the finer tiles the GPU draws (the relief's copy
    /// averages its cells: a summit's top under it by tens of metres, an observer set on it inside the rock); its copy
    /// until measured (`Ask::Relief`, asked for when due), and without relief 0
    pub(in crate::engine) fn relief_drawn(&mut self, lon: f64, lat: f64) -> f64 {
        let relief = self.relief_at(camera::mercator(lon, lat));

        if self.terrain.is_none() || !lon.is_finite() || !lat.is_finite() {
            return relief.unwrap_or(0.0);
        }

        let key = [lon.to_bits(), lat.to_bits()];
        let now = crate::js::now();
        let probe = self
            .probe
            .get_or_insert_with(|| Probe::new(&self.gpu.device, &self.view_binding));

        if probe.grounds.len() >= KEPT && !probe.grounds.contains_key(&key) {
            probe.grounds.clear();
        }

        let ground = probe.grounds.entry(key).or_insert(Ground {
            when: f64::NEG_INFINITY,
            drawn: None,
            relief,
        });

        let due = now - ground.when >= PROBE_MS || ground.relief != relief;
        let drawn = ground.drawn;

        // Asked in a frame, the next reads it back (none asked for otherwise, the map at rest); the same on its way
        // back, drawn on older tiles, asked again once it is back
        if due {
            let ground = *ground;

            if probe.ask(Ask::Relief(key)) {
                probe.grounds.insert(
                    key,
                    Ground {
                        when: now,
                        relief,
                        ..ground
                    },
                );
            }
            (self.redraw)();
        }

        drawn.filter(|d| above_relief(*d, relief)).or(relief).unwrap_or(0.0)
    }
}
