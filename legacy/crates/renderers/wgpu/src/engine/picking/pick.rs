//! Picking: what is under a screen point. The pickable layers are drawn once more into a target of their own, clipped
//! to the pixels around the point (a scissor), each feature in the color of its number and each layer's ordinal in
//! alpha (`Layer::encode_pick`); those pixels are copied into a buffer and read back once the GPU is done, a frame or
//! two later: WebGPU reads nothing back at once. Within the radius, the feature nearest to the point wins, numbered as
//! the frame the pass was drawn with numbered it (`isard_graphic_engine::renderer::picking`: the requests in flight,
//! the block of pixels, the numbering of a layer of tiles kept until the answer). Fills are picked on the CPU instead:
//! the ground position under the point tested against their polygons (`Layer::pick_ground`).
//!
//! `requestPick` draws the pass and hands out the request's number, `pollPick` its answer once there; several may be
//! in flight (the hover's and a click's). A feature whose data lies on the GPU alone (a point cloud's point:
//! `Layer::pick_bytes`) is read back too before the answer, which `pointCloudFeature` then gives at once.

use crate::engine::Engine;
use crate::layer::{Encode, PickDetail};
use crate::render::shared::view;
use isard_graphic_engine::renderer::picking::{self, Block, Drawn, Hit, Requests};
use isard_map::camera;
use isard_rhi::wgpu::encode::WgpuCommands;
use isard_rhi::wgpu::memory::map_to_read;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** A feature picked: its layer, the tile holding it in a layer of tiles (vector tiles), its index there (the edge
 * of a network, the feature of a layer, the feature of the tile) */
export interface PickHit {
  layer: number;
  node?: number;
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

/// A picking request: its pixels on the way back, what it needs to answer
struct Pending {
    /// The screen point (CSS pixels)
    at: (f64, f64),
    /// Layers looked in (all if None)
    only: Option<Vec<u32>>,
    /// The pass drawn; None without a layer to draw
    drawn: Option<Drawn>,
    /// Its pixels once read back (None: on their way; empty: none could be)
    pixels: Option<Vec<u8>>,
    /// The ground position under the point when asked (Mercator)
    ground: Option<glam::DVec2>,
    /// Once its pixels are read (`read`): the feature hit, and the data of that feature on its way back
    /// (`Layer::pick_bytes`)
    read: bool,
    hit: Option<Hit>,
    detail: Option<(wgpu::Buffer, isard_rhi::wgpu::memory::Mapped)>,
}

/// Details of the features picked kept at most (`pointCloudFeature`)
const DETAILS: usize = 64;

/// The picking pass's target (color and depth, the canvas's size), the view's groups for the ordinals, the requests
#[derive(Default)]
pub(in crate::engine) struct Picking {
    target: Option<picking::Target>,
    views: Vec<crate::render::shared::view::ViewGroup>,
    requests: Requests<Pending>,
    /// What the data read back says of the features picked, by hit (`Layer::describe_pick`)
    details: Vec<(Hit, PickDetail)>,
}

/// The answer to a picking request (`requestPick`)
pub struct PickAnswer {
    /// The screen point asked about (CSS pixels)
    pub at: (f64, f64),
    /// The feature there, if any
    pub hit: Option<Hit>,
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
        let size = self.wgpu.device.size();
        let (width, height) = (
            f64::from(size.0) / self.pixel_ratio,
            f64::from(size.1) / self.pixel_ratio,
        );
        let Some(view) =
            isard_map::camera::eyes::ray_view(&self.map.map.nav.camera.view(), ray, placement, (width, height))
        else {
            return 0;
        };
        let middle = (width / 2.0, height / 2.0);
        let drawn = self.draw_pick_in(&[view], middle, 0.0, None);
        let ground = <[f64; 2]>::try_from(ground)
            .ok()
            .map(|[lon, lat]| isard_geodesy::crs::mercator(lon, lat));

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
                    answer.hit.map_or(JsValue::UNDEFINED, |hit| {
                        crate::js::object(&[
                            ("layer", hit.layer.into()),
                            ("node", hit.node.map_or(JsValue::UNDEFINED, JsValue::from)),
                            ("index", hit.index.into()),
                        ])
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

    /// The point of point cloud `id` picked by `pollPick` (its index in its node, and its node), a GeoJSON feature: read
    /// back with the answer; undefined for another
    #[wasm_bindgen(js_name = pointCloudFeature, unchecked_return_type = "PointCloudFeature | undefined")]
    #[must_use]
    pub fn point_cloud_feature(&self, id: u32, index: u32, node: Option<u32>) -> JsValue {
        let hit = Hit { layer: id, node, index };

        self.picking
            .details
            .iter()
            .rev()
            .find(|(key, _)| *key == hit)
            .map_or(JsValue::UNDEFINED, |(_, value)| value.clone())
    }
}

impl Engine {
    /// The point of a point cloud picked (`hit`, `take_pick`'s answer): read back with the answer; none for another
    /// (`pointCloudFeature`)
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn point_cloud_point(&self, hit: &Hit) -> Option<isard_layers::lidar::pick::PointCloudPoint> {
        self.picking
            .details
            .iter()
            .rev()
            .find(|(key, _)| key == hit)
            .map(|(_, crate::layer::PickDetail::Point(point))| point.clone())
    }

    /// The answer to request `id` once the GPU has delivered it (then forgotten), None while it is not there yet (or
    /// for a request given up)
    pub fn take_pick(&mut self, id: u32) -> Option<PickAnswer> {
        // A native device maps its buffers when polled (the browser's WebGPU by itself)
        let _ = self.wgpu.device.device.poll(wgpu::PollType::Poll);

        let mut pending = self.picking.requests.take(id)?;

        // Its pixels once the GPU's memory has them (none drawn: answered from the ground alone)
        if pending.pixels.is_none() {
            pending.pixels = picking::pixels(&*self.shared.memory, pending.drawn.as_ref());
            if pending.pixels.is_none() {
                self.picking.requests.put_back(id, pending);

                return None;
            }
        }
        if !pending.read {
            pending.hit = self.map.map.picked(
                pending.drawn.as_ref().zip(pending.pixels.as_deref()),
                pending.ground,
                pending.only.as_deref(),
            );
            pending.read = true;
        }

        let hit = pending.hit;

        if !self.detail_read(&mut pending, hit) {
            self.picking.requests.put_back(id, pending);

            return None;
        }

        Some(PickAnswer {
            at: pending.at,
            hit,
            lon_lat: pending.ground.map(isard_geodesy::crs::lon_lat).map(|p| [p.x, p.y]),
        })
    }

    /// Reads back the data of the feature hit when its layer keeps it on the GPU (`Layer::pick_bytes`), its details
    /// kept once there (`Layer::describe_pick`); whether the request can be answered now
    fn detail_read(&mut self, pending: &mut Pending, hit: Option<Hit>) -> bool {
        let Some(hit) = hit else {
            return true;
        };
        let Some((_, layer)) = self.map.map.layers.iter().find(|(i, _)| *i == hit.layer) else {
            return true;
        };

        match &pending.detail {
            None => {
                let Some((source, offset, size)) = layer.pick_bytes(&hit, &self.shared) else {
                    return true;
                };
                let device = &self.wgpu.device.device;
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
                self.wgpu.device.queue.submit([encoder.finish()]);

                let mapped = isard_rhi::wgpu::memory::Mapped::default();

                map_to_read(&buffer, &mapped);
                pending.detail = Some((buffer, mapped));

                false
            }
            Some((_, mapped)) if mapped.get().is_none() => false,
            Some((buffer, mapped)) => {
                let described = (mapped.get() == Some(true))
                    .then(|| buffer.slice(..).get_mapped_range().ok().map(|range| range.to_vec()))
                    .flatten()
                    .and_then(|bytes| layer.describe_pick(&hit, &bytes));
                let details = &mut self.picking.details;

                if let Some(value) = described {
                    if details.len() >= DETAILS {
                        details.remove(0);
                    }
                    details.push((hit, value));
                }

                true
            }
        }
    }

    /// The groups of `views`: `layers` a view, each with its layer's ordinal
    pub(in crate::engine) fn write_pick_views(&mut self, views: &[camera::View], layers: usize) {
        while self.picking.views.len() < layers * views.len() {
            self.picking
                .views
                .push(self.view_binding.separate_group(&self.shared.memory));
        }
        for (v, view) in views.iter().enumerate() {
            let clip = self.map.clip_in(view);

            for (k, group) in self.picking.views[v * layers..(v + 1) * layers].iter().enumerate() {
                view::write_as(
                    &self.wgpu.device.queue,
                    &group.buffer,
                    view,
                    ((k + 1) as u8, false),
                    &clip,
                );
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
        self.picking.requests.push(Pending {
            at,
            only,
            drawn,
            pixels: None,
            ground,
            read: false,
            hit: None,
            detail: None,
        })
    }

    /// Draws the picking pass around a screen point and copies its pixels into a buffer; None with no layer to draw,
    /// or off the canvas
    fn draw_pick(&mut self, x: f64, y: f64, radius: f64, only: Option<&[u32]>) -> Option<Drawn> {
        // The layers' buffers are the last frame's: drawn with its view, and again on the copies of the world it draws
        // (`View::copies`), as the frame is
        let drawn = self
            .map
            .map
            .nav
            .drawn
            .clone()
            .unwrap_or_else(|| self.map.map.nav.camera.view());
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
        let slots = self.map.map.pick_slots(only, false)?;

        if !x.is_finite() || !y.is_finite() {
            return None;
        }

        let size = self.wgpu.device.size();
        let cursor = ((x * self.pixel_ratio) as i32, (y * self.pixel_ratio) as i32);

        if cursor.0 < 0 || cursor.1 < 0 || cursor.0 >= size.0 as i32 || cursor.1 >= size.1 as i32 {
            return None;
        }

        let block = Block::around(cursor, radius * self.pixel_ratio, (size.0 as i32, size.1 as i32));

        self.write_pick_views(views, slots.len());

        let memory: &dyn isard_rhi::memory::Gpu = &*self.shared.memory;
        // Out of the engine while the pass is drawn, which reads the engine's layers
        let mut target = self.picking.target.take();
        let mut encoder = self
            .wgpu
            .device
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pick") });
        let read = picking::Target::at(&mut target, memory, size).and_then(|target| {
            let mut commands = WgpuCommands::new(&mut encoder, (&*self.shared.memory, &*self.shared.backend));

            // The engine's layers still draw their picking on wgpu's own pass (#501): through the pass's `raw`
            picking::draw_pass(&mut commands, target, &block, |pass| {
                self.encode_pick_layers(pass.raw(), views, (&slots, false));

                Ok(())
            })?;

            Ok(target.read(memory, &block))
        });

        self.picking.target = target;

        // A pass not drawn is told, the request then answered from the ground alone
        let read = read
            .inspect_err(|e| isard_system::platform::warn(&format!("isard: the picking pass: {e}")))
            .ok()?;

        self.shared.memory.encode_reads(&mut encoder);
        self.wgpu.device.queue.submit([encoder.finish()]);
        self.shared.memory.map_reads();

        // Each layer's numbering of the frame whose buffers the pass drew: a tile loaded or dropped before the answer
        // shifts nothing
        let layers = self.map.map.pick_numbering(&slots);

        Some(Drawn { layers, block, read })
    }
}

impl Engine {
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

            // The layer `g`'s view in the pass (its ordinal in its group)
            let encode_with = |g: usize| Encode {
                view,
                view_group: &groups[g].group,
                view_uniforms: &groups[g].uniforms,
                size: self.wgpu.device.size(),
                ground: &self.raster_pass,
                ground_drawn: &self.map.map.ground,
                grid: &self.grid,
                clipped: self.map.clip_volume.is_some(),
                shared: &self.shared,
            };

            if self.map.map.terrain.is_some() && !groups.is_empty() {
                // Uncut, as the ground is drawn (`encode_solid_depth`)
                let relief = self.map.map.ground.relief_list(false);
                let into = crate::render::draw::Encoder {
                    pass: &mut *pass,
                    stencil: &mut isard_graphic_engine::renderer::encode::StencilUse::default(),
                    clear: None,
                    size: self.wgpu.device.size(),
                };

                crate::render::draw::encode(
                    into,
                    (&relief, &self.map.map.ground),
                    isard_graphic_engine::renderer::draw::Pass::Pick,
                    &Encode {
                        clipped: false,
                        ..encode_with(0)
                    },
                );
            }
            for (g, (_, slot)) in slots.iter().enumerate() {
                if let Some((_, layer)) = self.map.map.layers.get(*slot)
                    && (v == 0 || layer.repeats())
                {
                    let encode = encode_with(g);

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
