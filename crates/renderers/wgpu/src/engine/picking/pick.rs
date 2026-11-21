//! Picking: what is under a screen point. The pickable layers are drawn once more into a target of their own, clipped
//! to the pixels around the point (a scissor), each feature in the color of its number and each layer's ordinal in
//! alpha (`Layer::encode_pick`); those pixels are copied into a buffer and read back once the GPU is done, a frame or
//! two later: WebGPU reads nothing back at once. Within the radius, the feature nearest to the point wins
//! (`isard_core::pick`). Fills are picked on the CPU instead: the ground position under the point tested against their
//! polygons (`Layer::pick_ground`).
//!
//! `requestPick` draws the pass and hands out the request's number, `pollPick` its answer once there; several may be
//! in flight (the hover's and a click's). A feature whose data lies on the GPU alone (a point cloud's point:
//! `Layer::pick_bytes`) is read back too before the answer, which `pointCloudPoint` then gives at once.

use crate::engine::{Engine, Slot, map_to_read};
use crate::layer::{Encode, PickDetail};
use crate::render::{PICK_FORMAT, shared::view};
use isard_core::pick::Block;
use isard_core::view::camera;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** A feature picked: its layer and its index there (the edge of a network, the feature of a layer) */
export interface PickHit {
  layer: number;
  index: number;
}

/** The answer to `requestPick`, from `pollPick` */
export interface PickResult {
  /** The screen point asked about (CSS pixels) */
  x: number;
  y: number;
  /** The feature there, if any */
  hit?: PickHit;
  /** The position there, on the relief; undefined above the horizon */
  lonLat?: [lon: number, lat: number];
}
"#;

/// Requests in flight at most: an older one is given up past them
const IN_FLIGHT: usize = 8;

/// A picking pass drawn: the ids of the layers drawn, by ordinal - 1, and the block of pixels read back with its buffer
/// and padded row (bytes)
struct Drawn {
    layers: Vec<u32>,
    block: Block,
    buffer: wgpu::Buffer,
    row: u32,
}

/// A picking request: its pixels on the way back, what it needs to answer
struct Pending {
    id: u32,
    /// The screen point (CSS pixels)
    at: (f64, f64),
    /// Layers looked in (all if None)
    only: Option<Vec<u32>>,
    /// The pass drawn; None without a layer to draw
    drawn: Option<Drawn>,
    /// Set once the buffer is mapped (whether it could be)
    mapped: crate::engine::Mapped,
    /// The ground position under the point when asked (Mercator)
    ground: Option<glam::DVec2>,
    /// Once its pixels are read (`read`): the feature hit, and the data of that feature on its way back
    /// (`Layer::pick_bytes`)
    read: bool,
    hit: Option<(u32, u32)>,
    detail: Option<(wgpu::Buffer, crate::engine::Mapped)>,
}

/// Details of the features picked kept at most (`pointCloudPoint`)
const DETAILS: usize = 64;

/// The picking pass's target (color and depth, the canvas's size), the view's groups for the ordinals, the requests
#[derive(Default)]
pub(in crate::engine) struct Picking {
    target: Option<(wgpu::TextureView, wgpu::TextureView, wgpu::Texture)>,
    views: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    pending: Vec<Pending>,
    next: u32,
    /// What the data read back says of the features picked, by layer and feature (`Layer::describe_pick`)
    details: Vec<((u32, u32), PickDetail)>,
}

/// The answer to a picking request (`requestPick`)
pub struct PickAnswer {
    /// The screen point asked about (CSS pixels)
    pub at: (f64, f64),
    /// The feature there, if any: its layer and its index there
    pub hit: Option<(u32, u32)>,
    /// The position there (longitude, latitude), on the relief; None above the horizon
    pub lon_lat: Option<[f64; 2]>,
}

#[wasm_bindgen]
impl Engine {
    /// Asks what is under a screen point (CSS pixels), or nearest to it within `radius` CSS pixels, without waiting
    /// for the GPU: the picking pass is drawn now, its pixels read back later; `pollPick` gives the answer. `only`: the
    /// ids of the layers to look in (all if undefined): the others are not drawn and hide nothing. The request's
    /// number, never 0
    #[wasm_bindgen(js_name = requestPick)]
    pub fn request_pick(&mut self, x: f64, y: f64, radius: Option<f64>, only: Option<Box<[u32]>>) -> u32 {
        let only = only.map(Vec::from);
        let drawn = self.draw_pick(x, y, radius.unwrap_or(0.0), only.as_deref());
        let ground = self.ground_mercator(x, y);

        self.pend_pick(drawn, (x, y), only, ground)
    }
}

/// The web adapter's exports: the immersive sessions' picking, the answers as JavaScript values
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Asks what an immersive session's controller points at: `ray` its origin and direction (metres of the session's
    /// room, `engine::xr`), the map placed by `placement` (as `renderXr` takes it). The picking pass is drawn along the
    /// ray (a narrow view from its origin, its middle pixel), its answer from `pollPick` as `requestPick`'s; the fills
    /// tested at `ground` (longitude, latitude: where the ray meets the map's ground; empty if it does not), the answer's
    /// position. 0 if it
    /// cannot be drawn
    #[wasm_bindgen(js_name = requestPickXr)]
    pub fn request_pick_xr(&mut self, ray: &[f64], placement: &[f64], ground: &[f64]) -> u32 {
        let (Ok(ray), Ok(placement)) = (<[f64; 6]>::try_from(ray), <[f64; 6]>::try_from(placement)) else {
            return 0;
        };
        let size = self.gpu.size();
        let (width, height) = (
            f64::from(size.0) / self.pixel_ratio,
            f64::from(size.1) / self.pixel_ratio,
        );
        let Some(view) = crate::engine::xr::ray_view(&self.camera.view(), ray, placement, (width, height)) else {
            return 0;
        };
        let middle = (width / 2.0, height / 2.0);
        let drawn = self.draw_pick_in(&[view], middle, 0.0, None);
        let ground = <[f64; 2]>::try_from(ground)
            .ok()
            .map(|[lon, lat]| camera::mercator(lon, lat));

        self.pend_pick(drawn, middle, None, ground)
    }

    /// The answer to request `id` once the GPU has delivered it (then forgotten), undefined while it is not there yet
    /// (or for a request given up)
    #[wasm_bindgen(js_name = pollPick, unchecked_return_type = "PickResult | undefined")]
    pub fn poll_pick(&mut self, id: u32) -> JsValue {
        self.take_pick(id).map_or(JsValue::UNDEFINED, |answer| {
            let (x, y) = answer.at;

            crate::js::object(&[
                ("x", x.into()),
                ("y", y.into()),
                (
                    "hit",
                    answer.hit.map_or(JsValue::UNDEFINED, |(layer, index)| {
                        crate::js::object(&[("layer", layer.into()), ("index", index.into())])
                    }),
                ),
                (
                    "lonLat",
                    answer
                        .lon_lat
                        .map_or(JsValue::UNDEFINED, |[lon, lat]| crate::js::pair(lon, lat)),
                ),
            ])
        })
    }

    /// The point of a point cloud picked by `pollPick` (its index there): read back with the answer; undefined for
    /// another
    #[wasm_bindgen(js_name = pointCloudPoint, unchecked_return_type = "PointCloudPoint | undefined")]
    #[must_use]
    pub fn point_cloud_point(&self, id: u32, index: u32) -> JsValue {
        self.picking
            .details
            .iter()
            .rev()
            .find(|(key, _)| *key == (id, index))
            .map_or(JsValue::UNDEFINED, |(_, value)| value.clone())
    }
}

impl Engine {
    /// The point of a point cloud picked (its index there, `take_pick`'s answer): read back with the answer; none for
    /// another (`pointCloudPoint`)
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn point_cloud_point(
        &self,
        id: u32,
        index: u32,
    ) -> Option<crate::render::layers::points::copc::PointCloudPoint> {
        self.picking
            .details
            .iter()
            .rev()
            .find(|(key, _)| *key == (id, index))
            .map(|(_, crate::layer::PickDetail::Point(point))| point.clone())
    }

    /// The answer to request `id` once the GPU has delivered it (then forgotten), None while it is not there yet (or
    /// for a request given up)
    pub fn take_pick(&mut self, id: u32) -> Option<PickAnswer> {
        // The WebGL2 fallback maps its buffers when polled
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);

        let index = self
            .picking
            .pending
            .iter()
            .position(|p| p.id == id && p.mapped.get().is_some())?;
        let mut pending = self.picking.pending.remove(index);

        if !pending.read {
            pending.hit = self.hit_of(&pending);
            pending.read = true;
        }

        let hit = pending.hit;

        if !self.detail_read(&mut pending, hit) {
            self.picking.pending.push(pending);

            return None;
        }

        Some(PickAnswer {
            at: pending.at,
            hit,
            lon_lat: pending.ground.map(camera::lon_lat).map(|p| [p.x, p.y]),
        })
    }

    /// The feature a request's pixels hit (else the fill under its ground position)
    fn hit_of(&self, pending: &Pending) -> Option<(u32, u32)> {
        pending
            .drawn
            .as_ref()
            .filter(|_| pending.mapped.get() == Some(true))
            .and_then(|drawn| {
                let pixels = drawn
                    .buffer
                    .slice(..)
                    .get_mapped_range()
                    .ok()
                    .map(|range| unpad(&range, drawn.row, &drawn.block));

                drawn.buffer.unmap();
                drawn.block.hit(&pixels?, &drawn.layers)
            })
            // A layer removed meanwhile is no hit
            .filter(|(layer, _)| self.layers.iter().any(|(id, _)| id == layer))
            .or_else(|| self.fill_at(pending.ground?, pending.only.as_deref()))
    }

    /// Reads back the data of the feature hit when its layer keeps it on the GPU (`Layer::pick_bytes`), its details
    /// kept once there (`Layer::describe_pick`); whether the request can be answered now
    fn detail_read(&mut self, pending: &mut Pending, hit: Option<(u32, u32)>) -> bool {
        let Some((id, index)) = hit else {
            return true;
        };
        let Some(layer) = self.layers.iter().find_map(|(i, slot)| match slot {
            Slot::Layer(layer) if *i == id => Some(layer),
            _ => None,
        }) else {
            return true;
        };

        match &pending.detail {
            None => {
                let Some((source, offset, size)) = layer.pick_bytes(index, &self.shared) else {
                    return true;
                };
                let device = &self.gpu.device;
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("pick detail"),
                    size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("pick detail"),
                });

                encoder.copy_buffer_to_buffer(&source, offset, &buffer, 0, size);
                self.gpu.queue.submit([encoder.finish()]);

                let mapped = crate::engine::Mapped::default();

                map_to_read(&buffer, &mapped);
                pending.detail = Some((buffer, mapped));

                false
            }
            Some((_, mapped)) if mapped.get().is_none() => false,
            Some((buffer, mapped)) => {
                let described = (mapped.get() == Some(true))
                    .then(|| buffer.slice(..).get_mapped_range().ok().map(|range| range.to_vec()))
                    .flatten()
                    .and_then(|bytes| layer.describe_pick(index, &bytes));
                let details = &mut self.picking.details;

                if let Some(value) = described {
                    if details.len() >= DETAILS {
                        details.remove(0);
                    }
                    details.push(((id, index), value));
                }

                true
            }
        }
    }

    /// The topmost layer picked on the ground holding a Mercator position, and its feature there
    fn fill_at(&self, m: glam::DVec2, only: Option<&[u32]>) -> Option<(u32, u32)> {
        let zoom = self.camera.zoom;

        self.layers.iter().rev().find_map(|(id, slot)| match slot {
            Slot::Layer(layer) if only.is_none_or(|o| o.contains(id)) => {
                layer.pick_ground(m, zoom).map(|index| (*id, index))
            }
            Slot::Layer(_) | Slot::Raster(_) => None,
        })
    }

    /// The picking pass's target at `size`, and the groups of `views`: `layers` a view, each with its layer's ordinal
    pub(in crate::engine) fn write_pick_views(&mut self, views: &[camera::View], layers: usize, size: (u32, u32)) {
        let device = &self.gpu.device;

        self.picking.target_of(device, size);
        while self.picking.views.len() < layers * views.len() {
            self.picking.views.push(self.view_binding.separate_group(device));
        }
        for (v, view) in views.iter().enumerate() {
            let clip = self.clip_in(view);

            for (k, (buffer, _)) in self.picking.views[v * layers..(v + 1) * layers].iter().enumerate() {
                view::write_as(&self.gpu.queue, buffer, view, ((k + 1) as u8, false), &clip);
            }
        }
    }

    /// A picking request drawn (`drawn`, None without a layer to draw), its pixels read back later: its number
    fn pend_pick(
        &mut self,
        drawn: Option<Drawn>,
        at: (f64, f64),
        only: Option<Vec<u32>>,
        ground: Option<glam::DVec2>,
    ) -> u32 {
        let mapped = crate::engine::Mapped::default();

        match &drawn {
            Some(drawn) => map_to_read(&drawn.buffer, &mapped),
            None => mapped.set(Some(true)),
        }

        self.picking.next = self.picking.next.wrapping_add(1).max(1);

        let id = self.picking.next;

        if self.picking.pending.len() >= IN_FLIGHT {
            self.picking.pending.remove(0);
        }
        self.picking.pending.push(Pending {
            id,
            at,
            only,
            drawn,
            mapped,
            ground,
            read: false,
            hit: None,
            detail: None,
        });

        id
    }

    /// Draws the picking pass around a screen point and copies its pixels into a buffer; None with no layer to draw,
    /// or off the canvas
    fn draw_pick(&mut self, x: f64, y: f64, radius: f64, only: Option<&[u32]>) -> Option<Drawn> {
        // The layers' buffers are the last frame's: drawn with its view, and again on the copies of the world it draws
        // (`View::copies`), as the frame is
        let drawn = self.drawn.clone().unwrap_or_else(|| self.camera.view());
        let views: Vec<camera::View> = std::iter::once(drawn.clone())
            .chain(drawn.copies().into_iter().map(|copy| drawn.copy(copy)))
            .collect();

        self.draw_pick_in(&views, (x, y), radius, only)
    }

    /// Draws the picking pass through `views` around a screen point (CSS pixels) within `radius`
    fn draw_pick_in(
        &mut self,
        views: &[camera::View],
        (x, y): (f64, f64),
        radius: f64,
        only: Option<&[u32]>,
    ) -> Option<Drawn> {
        let slots = self.pick_slots(only, false)?;

        if !x.is_finite() || !y.is_finite() {
            return None;
        }

        let size = self.gpu.size();
        let cursor = ((x * self.pixel_ratio) as i32, (y * self.pixel_ratio) as i32);

        if cursor.0 < 0 || cursor.1 < 0 || cursor.0 >= size.0 as i32 || cursor.1 >= size.1 as i32 {
            return None;
        }

        let block = Block::around(cursor, radius * self.pixel_ratio, (size.0 as i32, size.1 as i32));

        self.write_pick_views(views, slots.len(), size);

        let device = &self.gpu.device;
        let (color, depth, texture) = self.picking.target.as_ref()?;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pick") });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pick"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    // The blocks of extrusion layers hide one another, the hills what lies behind them
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                ..Default::default()
            });

            pass.set_scissor_rect(
                block.x0 as u32,
                block.y0 as u32,
                block.width as u32,
                block.height as u32,
            );
            self.encode_pick_layers(&mut pass, views, (&slots, false));
        }

        let (buffer, row) = read_block(device, &mut encoder, texture, &block);

        self.gpu.queue.submit([encoder.finish()]);

        Some(Drawn {
            layers: slots.into_iter().map(|(id, _)| id).collect(),
            block,
            buffer,
            row,
        })
    }
}

impl Engine {
    /// The pickable layers (those of `only`, if given; with `ids`, those drawing the effects' features' ids): their
    /// ids and slots in the frame's order; None without one or past 255 (their ordinal goes in the alpha channel)
    pub(in crate::engine) fn pick_slots(&self, only: Option<&[u32]>, ids: bool) -> Option<Vec<(u32, usize)>> {
        let slots: Vec<(u32, usize)> = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, (id, slot))| {
                only.is_none_or(|o| o.contains(id))
                    && matches!(slot, Slot::Layer(layer) if if ids { layer.has_ids() } else { layer.pickable() })
            })
            .map(|(i, (id, _))| (*id, i))
            .collect();

        (!slots.is_empty() && slots.len() <= 255).then_some(slots)
    }

    /// The pickable layers `slots` drawn into a picking pass on `views`, each feature in the color of its number and
    /// its layer's ordinal in alpha (their groups written by `write_pick_views`): the relief's depth first, the hills
    /// hiding what lies behind them; with `ids`, as the effects read the features' ids (`Layer::encode_ids`)
    pub(in crate::engine) fn encode_pick_layers(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        views: &[camera::View],
        (slots, ids): (&[(u32, usize)], bool),
    ) {
        for (v, view) in views.iter().enumerate() {
            let Some(groups) = self.picking.views.get(v * slots.len()..(v + 1) * slots.len()) else {
                continue;
            };

            if self.terrain.is_some()
                && let Some((_, group)) = groups.first()
            {
                self.raster_pass.encode_pick_depth(pass, view, group, &self.grid);
            }
            for ((_, slot), (_, group)) in slots.iter().zip(groups) {
                if let Some((_, Slot::Layer(layer))) = self.layers.get(*slot)
                    && (v == 0 || layer.repeats())
                {
                    let encode = Encode {
                        view,
                        view_group: group,
                        ground: &self.raster_pass,
                        grid: &self.grid,
                        clipped: self.clip_volume.is_some(),
                        shared: &self.shared,
                    };

                    if ids {
                        layer.encode_ids(pass, &encode);
                    } else {
                        layer.encode_pick(pass, &encode);
                    }
                }
            }
        }
    }
}

/// The block's pixels from the rows of the buffer (each `row` bytes, WebGPU's alignment)
fn unpad(bytes: &[u8], row: u32, block: &Block) -> Vec<u8> {
    let width = block.width as usize * 4;

    bytes
        .chunks(row as usize)
        .take(block.height as usize)
        .flat_map(|r| &r[..width.min(r.len())])
        .copied()
        .collect()
}

impl Picking {
    /// The target made again at the canvas's `size` when it changed
    fn target_of(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self
            .target
            .as_ref()
            .is_none_or(|(_, _, t)| (t.width(), t.height()) != size)
        {
            let texture = |label, format| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            };
            let color = texture("pick", PICK_FORMAT);
            let depth = texture("pick depth", crate::gpu::DEPTH);

            self.target = Some((
                color.create_view(&wgpu::TextureViewDescriptor::default()),
                depth.create_view(&wgpu::TextureViewDescriptor::default()),
                color,
            ));
        }
    }
}

/// Copies the block of the picking target's pixels into a buffer to read back: the buffer and its rows' bytes
fn read_block(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    block: &Block,
) -> (wgpu::Buffer, u32) {
    let row = (block.width as u32 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pick"),
        size: u64::from(row) * block.height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: block.x0 as u32,
                y: block.y0 as u32,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: block.width as u32,
            height: block.height as u32,
            depth_or_array_layers: 1,
        },
    );

    (buffer, row)
}
