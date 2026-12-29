//! What a 3D Tiles layer draws in a frame: its tiles' places and drapes, their uniforms and list written by the graphic
//! engine (`renderer::tiles3d`), its Gaussian splats put in order and sorted by the scene's kernels

use super::Tiles3dLayer;
use crate::Frame;
use isard_geodesy::body as geodesy;
use isard_graphic_engine::renderer::compute::{Dispatch, Dispatched, KERNEL_GROUPS};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Mesh, Resources};
use isard_graphic_engine::renderer::graph::Target;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, Drape, DrapeStyle};
use isard_graphic_engine::renderer::pages::{SourcePages, drape_rows};
use isard_graphic_engine::renderer::splats::splat_order;
use isard_graphic_engine::renderer::tiles3d::{
    BACKFILL_MAX, DrapeLook, FINEST, Look, Ordered, SplatsInto, TileDrape, TileDraws, TilePlace, TilesFrame,
};
use isard_map::camera::View;
use isard_rhi::memory::{Gpu, Group, Table};
use std::collections::HashSet;

/// The layer's draws: the scene's list of its meshes and points, the tiles with splats
#[derive(Default)]
pub(super) struct Draws {
    /// The tiles of the frame, their uniforms and the list of their meshes and points
    pub(super) scene: TileDraws,
    /// The draws (their place in the frame's tiles) of the tiles with splats, the farthest first
    pub(super) splatted: Vec<usize>,
}

impl Tiles3dLayer {
    /// The drape's page table of each tile drawn (and of its stand-ins) over its bounding sphere's square, updated as
    /// the raster's tiles come (`Drape::update`); the tables of the tiles no longer drawn dropped, all of them without
    /// a drape. A table a tile: one over the layer's view would take a coarser level past its cells, the finest tiles
    /// of an ortho left out
    pub(super) fn update_drapes(&mut self, gpu: &dyn Gpu, source: Option<SourcePages>) {
        let drawn: HashSet<usize> = source
            .map(|_| {
                self.draw
                    .iter()
                    .chain(&self.backfill)
                    .copied()
                    .chain(self.fades.leaving())
                    .collect()
            })
            .unwrap_or_default();

        for (tile, slot) in self.tables.iter_mut().enumerate() {
            if !drawn.contains(&tile) {
                *slot = None;
            }
        }

        let Some(source) = source else {
            return;
        };

        for &tile in &drawn {
            let volume = self.source.volume(self.streaming.tree().key(tile as u32));
            let center = isard_geodesy::crs::mercator(volume.center.x, volume.center.y);
            // The sphere's radius in Mercator units at its latitude
            let radius = volume.radius
                / (std::f64::consts::TAU * geodesy::Body::EARTH.radius * volume.center.y.to_radians().cos().max(1e-6))
                + DRAPE_MARGIN;

            if self.tables.len() <= tile {
                self.tables.resize_with(tile + 1, || None);
            }
            self.tables[tile].get_or_insert_with(Drape::default).update(
                gpu,
                (center - radius, center + radius),
                source,
            );
        }
    }

    /// The tiles of the frame to draw (the selected ones, then their stand-ins), their uniforms written and their
    /// draws listed by the scene, their splats sorted; `drape`: the raster draped on the layer
    pub(super) fn prepare_draws(&mut self, frame: &Frame<'_>, drape: Option<(SourcePages, DrapeStyle)>) {
        let mut draws = std::mem::take(&mut self.draws);
        let level = |i: usize| {
            let depth = self.source.depth(self.streaming.tree().key(i as u32));
            let depth = (depth + 1).min(u32::from(BACKFILL_MAX));

            (i, u8::try_from(depth).unwrap_or(BACKFILL_MAX))
        };
        let view = frame.view;
        // The stand-ins, then the tiles fading out, drawn as stand-ins too: only where the tiles replacing them (drawn
        // before) are not drawn yet
        let levels = self.backfill.iter().map(|&i| level(i));
        let order = self
            .draw
            .iter()
            .map(|&i| (i, FINEST))
            .chain(levels)
            .chain(self.fades.leaving().map(level))
            .filter_map(|(tile, reference)| {
                let mesh = self.content(tile)?;

                let table = drape.and_then(|_| self.tables.get(tile)?.as_ref());
                let anchor = mesh.tile.mesh.anchor;

                Some(Ordered {
                    tile,
                    reference,
                    content: &mesh.tile,
                    fade: self.fades.weight(tile),
                    place: tile_place(view, anchor),
                    drape: table.and_then(|table| tile_drape(table, anchor)),
                    page: table.and_then(Drape::texture).map(Table::object),
                })
            });
        let look = Look {
            color: self.color,
            opacity: self.opacity,
            facades: self.facades,
            point_size: self.point_size,
            colored: self.feature_colors.is_some() || self.feature_time.is_some(),
            drape: drape.map(|(source, style)| DrapeLook {
                strength: style.strength(source, self.opacity),
                all_faces: style.all_faces,
                pool: source.pool.image().object(),
            }),
        };
        let tiles_frame = TilesFrame {
            size: frame.camera.size,
            pixel_ratio: frame.pixel_ratio,
            night: frame.night,
        };

        draws.scene.prepare((frame.gpu, &tiles_frame), order, &look);
        self.sort_splats(frame, &mut draws);

        // The scene's splats sorted and projected by the kernels, drawn off the frame's pass, single-sampled, hidden by
        // the scene's depth, then laid over the frame (`SplatsInto::Alone`); in the frame without the scene's depth
        let tiles: Vec<usize> = draws.scene.drawn().map(|(tile, _)| tile).collect();
        let camera = frame.camera;
        let size = (
            (camera.size.0 * frame.pixel_ratio).round() as u32,
            (camera.size.1 * frame.pixel_ratio).round() as u32,
        );
        let into = frame
            .images
            .scene_depth
            .map_or(SplatsInto::Frame, |depth| SplatsInto::Alone { size, depth });

        draws.scene.list_splats(frame.gpu, (&draws.splatted, into), |k| {
            self.content(*tiles.get(k)?).map(|mesh| &mesh.tile)
        });
        if let Some(error) = draws.scene.refusal() {
            self.app.host.warn(&format!(
                "isard: 3D Tiles' splats drawn in the frame's own pass: {error}"
            ));
        }
        self.draws = draws;
    }

    /// The tiles with splats, the farthest first; those the view turned from sorted again on the GPU (as many as there
    /// are)
    fn sort_splats(&mut self, frame: &Frame<'_>, draws: &mut Draws) {
        let tiles: Vec<usize> = draws.scene.drawn().map(|(tile, _)| tile).collect();
        // The tiles with splats, the farthest first, each with the view's direction in its frame (the scene's order)
        let view = frame.view;
        let by_depth = splat_order(tiles.iter().enumerate().filter_map(|(k, &tile)| {
            let mesh = self.content(tile)?;

            mesh.has_splats()
                .then(|| (k, view.view_proj * view.ecef_matrix(mesh.tile.mesh.anchor)))
        }));

        for &(k, direction) in &by_depth {
            let Some(mesh) = tiles.get(k).and_then(|&tile| self.streaming.content_mut(tile as u32)) else {
                continue;
            };

            mesh.prepare_splats(frame.gpu, direction);
        }

        draws.splatted.clear();
        draws.splatted.extend(by_depth.into_iter().map(|(k, _)| k));
    }
}

/// Its draws as the scene lists them, its tiles' content by their index in the tree
impl Resources for Tiles3dLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        self.draws
            .scene
            .mesh(draw, |tile| self.content(tile).map(|content| &content.tile))
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        self.draws
            .scene
            .bindings(draw, |tile| self.content(tile).map(|content| &content.tile))
    }

    fn offscreen(&self, _: &DrawList) -> Option<Target<'_>> {
        self.draws.scene.target()
    }
}

/// The groups of the scene's dispatches: its splats' sort and projection
impl Dispatched for Tiles3dLayer {
    fn groups(&self, dispatch: &Dispatch) -> Option<[Group<'_>; KERNEL_GROUPS]> {
        let scene = &self.draws.scene;

        scene.dispatch_groups(dispatch, &self.content(scene.dispatch_tile(dispatch)?)?.tile)
    }
}

/// Where a tile about `anchor` (ECEF) is drawn from in `view`: its matrices worked out in f64, its anchor's up and
/// height over the ellipsoid
#[must_use]
pub fn tile_place(view: &View, anchor: glam::DVec3) -> TilePlace {
    let local = view.ecef_matrix(anchor);
    let geodetic = geodesy::from_ecef(anchor);
    let [_, _, up] = geodesy::enu(geodetic.x, geodetic.y);

    TilePlace {
        to_clip: view.view_proj * local,
        local,
        up,
        height: geodetic.z,
    }
}

/// The drape of a tile about `anchor` from its page table, once built
#[must_use]
pub fn tile_drape(table: &Drape, anchor: glam::DVec3) -> Option<TileDrape> {
    let (first, level) = table.table()?;

    Some(TileDrape {
        first,
        level,
        rows: drape_rows(
            |p| {
                let g = geodesy::from_ecef(p);

                table.cells(isard_geodesy::crs::mercator(g.x, g.y))
            },
            anchor,
        ),
    })
}
