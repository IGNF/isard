//! Picking: what is under a screen point. The pickable layers are drawn once more into a target of their own, clipped
//! to the pixels around the point (a scissor), each feature in the color of its number and each layer's ordinal in
//! alpha (`Renderer::pick_with`); those pixels are copied into a buffer and read back once the GPU is done, a frame or
//! two later: WebGPU reads nothing back at once. Within the radius, the feature nearest to the point wins, numbered as
//! the frame the pass was drawn with numbered it (`isard_graphic_engine::renderer::picking`: the requests in flight,
//! the block of pixels, the numbering of a layer of tiles kept until the answer). Fills are picked on the CPU instead:
//! the ground position under the point tested against their polygons (`Layer::pick_ground`).
//!
//! `requestPick` draws the pass and hands out the request's number, `pollPick` its answer once there; several may be
//! in flight (the hover's and a click's). A feature whose data lies on the GPU alone (a point cloud's point:
//! `PointCloudLayer::picked_vertex`) is read back too before the answer, which `pointCloudFeature` then gives at once.

use crate::engine::Engine;
use crate::layer::PickDetail;
use crate::lidar::{Cloud, point_detail};
use isard_graphic_engine::renderer::picking::{self, Drawn, Hit, Requests};
use isard_layers::layered_map::view::Swipe;
use isard_map::camera;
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
    /// (`PointCloudLayer::picked_vertex`)
    read: bool,
    hit: Option<Hit>,
    detail: Option<(wgpu::Buffer, isard_rhi::wgpu::memory::Mapped)>,
}

/// Details of the features picked kept at most (`pointCloudFeature`): the page asks for a hit's just after its pick, so
/// that a few would do; 64, some kilobytes, leave room for picks made together (a selection by a box). Not measured
const DETAILS: usize = 64;

/// The picking requests in flight and what was read back of the features picked (the pass's target and views are the
/// renderer's)
#[derive(Default)]
pub(crate) struct Picking {
    requests: Requests<Pending>,
    /// What the data read back says of the features picked, by hit (`lidar::point_detail`)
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
        let drawn = self.draw_pick(x, y, radius.unwrap_or(0.0), only.as_deref());
        let ground = self.ground_mercator(x, y);
        // The fills tested on the ground: those shown at the point
        let only = self.map_view.shown_at(x, only.map(Vec::from));

        self.pend_pick(drawn, (x, y), only, ground)
    }
}

/// The web adapter's exports: the immersive sessions' picking, the answers as JavaScript values
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Asks what an immersive session's controller points at: `ray` its origin and direction (metres of the session's
    /// room, `engine::xr`), the map placed by `placement` (as `renderXrTexture` takes it). The picking pass is drawn along the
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
            f64::from(size.0) / self.map_view.pixel_ratio,
            f64::from(size.1) / self.map_view.pixel_ratio,
        );
        let Some(view) = isard_map::camera::eyes::ray_view(
            &self.map_view.layered.map.nav.camera.view(),
            ray,
            placement,
            (width, height),
        ) else {
            return 0;
        };
        let middle = (width / 2.0, height / 2.0);
        let drawn = self.draw_pick_in((&view, &[]), (middle, 0.0, None), None);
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
    /// The answer to request `id` once the GPU has delivered it (then forgotten), None while it is not there yet (or
    /// for a request given up)
    pub fn take_pick(&mut self, id: u32) -> Option<PickAnswer> {
        // A native device maps its buffers when polled (the browser's WebGPU by itself)
        let _ = self.wgpu.device.device.poll(wgpu::PollType::Poll);

        let mut pending = self.picking.requests.take(id)?;

        // Its pixels once the GPU's memory has them (none drawn: answered from the ground alone)
        if pending.pixels.is_none() {
            let Some(read) = picking::pixels(&*self.shared.memory, pending.drawn.as_ref()) else {
                self.picking.requests.put_back(id, pending);

                return None;
            };

            pending.pixels = Some(read.unwrap_or_else(|error| {
                isard_system::platform::warn(&format!("isard: a pick not read back: {error}"));

                Vec::new()
            }));
        }
        if !pending.read {
            pending.hit = self.map_view.layered.map.picked(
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

    /// Reads back the data of the feature hit when its layer keeps it on the GPU (a point cloud's point), its details
    /// kept once there (`point_detail`); whether the request can be answered now
    fn detail_read(&mut self, pending: &mut Pending, hit: Option<Hit>) -> bool {
        let Some(hit) = hit else {
            return true;
        };
        // A point cloud alone keeps what it says of its point on the GPU: the point's vertex in its node's buffer
        let Some(cloud) = self.map_view.layered.map.layers.layer_of::<Cloud>(hit.layer) else {
            return true;
        };

        match &pending.detail {
            None => {
                let Some((vertices, offset, size)) = cloud.picked_vertex(&hit) else {
                    return true;
                };
                let source = self.shared.memory.objects().buffer(vertices).clone();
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
                    .and_then(|bytes| cloud.point(&hit, &bytes))
                    .map(|point| point_detail(&point));

                buffer.destroy();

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
            .map_view
            .layered
            .map
            .nav
            .drawn
            .clone()
            .unwrap_or_else(|| self.map_view.layered.map.nav.camera.view());
        let copies: Vec<camera::View> = drawn.copies().into_iter().map(|copy| drawn.copy(copy)).collect();

        self.draw_pick_in((&drawn, &copies), ((x, y), radius, only), self.map_view.swipe.as_ref())
    }

    /// Draws the picking pass from `view` and on the `copies` of the world it reaches, around a screen point (CSS
    /// pixels) within a radius (`at`: the point, the radius, the layers looked in), each layer of the `swipe` on its
    /// side, with the renderer (`Renderer::pick_with`): the relief's depth first, the hills hiding
    /// what lies behind them, then each pickable layer from its list, or by itself when the page draws it
    /// (`OwnDraws`)
    fn draw_pick_in(
        &self,
        (view, copies): (&camera::View, &[camera::View]),
        at: ((f64, f64), f64, Option<&[u32]>),
        swipe: Option<&Swipe>,
    ) -> Option<Drawn> {
        let host = crate::engine::frame::OwnDraws { engine: self };

        // A pass not drawn is told, the request then answered from the ground alone
        self.map_view
            .draw_pick(
                &self.wgpu,
                (view, copies),
                at,
                (self.wgpu.device.size(), self.map_view.pixel_ratio),
                swipe,
                &host,
            )
            .inspect_err(|e| isard_system::platform::warn(&format!("isard: the picking pass: {e}")))
            .ok()
            .flatten()
    }
}
