//! What a 3D Tiles layer draws in a frame, from the tiles selected to the list any backend draws, read in this order:
//!
//! 1. `update_drapes`: the page table of each tile drawn, when a raster is draped on the layer;
//! 2. `prepare_draws`, the frame's step: the tiles in the order they are drawn (the finest ones selected, then the
//!    stand-ins of those still loading, each by its level: `Stencil::Level`), each placed from the view (`tile_place`,
//!    its matrices worked out in f64 about its anchor) with its drape (`tile_drape`);
//! 3. `TileDraws::prepare`: a slot of uniforms a tile (its matrix, its drape, its handles in the picking pass), the
//!    layer's uniforms, then the draw list of the tiles' meshes and of their points;
//! 4. `sort_splats`, then `TileDraws::list_splats`: the tiles with Gaussian splats put in order, the farthest first, the
//!    splats' sort and projection dispatched, their draws listed;
//! 5. `Resources` and `Dispatched`: what each draw and each dispatch binds, once the list is drawn.
//!
//! What a tile holds once loaded is a `Tile`: a `meshes::UploadedMesh` (its vertices quantized in the tile's box), its
//! features' colors and its splats. The materials, the shaders and the splats' kernels are the graphic engine's.

use super::Tiles3dLayer;
use crate::Frame;
use glam::{DMat4, DVec3};
use isard_geodesy::body as geodesy;
use isard_graphic_engine::renderer::compute::{
    Dispatch, DispatchList, Dispatched, KERNEL_GROUPS, Kernel, workgroups_of,
};
use isard_graphic_engine::renderer::draw::{
    Bindings, Draw, DrawList, Material, Mesh, PICK_ID_MAX, Pass, Passes, Resources, Span,
};
use isard_graphic_engine::renderer::graph::Target;
use isard_graphic_engine::renderer::material::ModelPart;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_graphic_engine::renderer::meshes::vertices::Quantization;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, Drape, DrapeStyle};
use isard_graphic_engine::renderer::pages::{SourcePages, drape_rows};
use isard_graphic_engine::renderer::refusal::Refusal;
use isard_graphic_engine::renderer::splats::{BINS, SplatPiece, splat_order};
use isard_graphic_engine::renderer::view::{clip_matrix, matrix};
use isard_map::camera::View;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle, Image, Object, Table, TableFormat, TargetFormat};
use std::collections::HashSet;

/// Bytes between the slots of the tiles' uniforms (WebGPU's offset alignment)
pub const SLOT: usize = isard_rhi::memory::UNIFORM_SLOT as usize;
/// The stencil reference of the finest tiles drawn; a stand-in parent's is its depth + 1, at most `BACKFILL_MAX`
pub const FINEST: u8 = 255;
/// The highest level of a stand-in
pub const BACKFILL_MAX: u8 = 254;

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
            style: self.style,
            facades: self.facades,
            colored: self.feature_colors.is_some() || self.feature_time.is_some(),
            drape: drape.map(|(source, style)| DrapeLook {
                strength: style.strength(source, self.style.opacity),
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
pub fn tile_place(view: &View, anchor: DVec3) -> TilePlace {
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
pub fn tile_drape(table: &Drape, anchor: DVec3) -> Option<TileDrape> {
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

/// A tile's uniforms (`tiles3d.wgsl`'s `Tile`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TileUniforms {
    matrix: [f32; 16],
    local: [f32; 16],
    frame: [[f32; 4]; 4],
    own: [f32; 4],
    /// The box and range its vertices are quantized in (`Quantization`): min x, y, z; the steps;
    /// min u, v and their range
    quantized: [[f32; 4]; 3],
}

const _: () = assert!(size_of::<TileUniforms>() <= SLOT, "a tile's uniforms fit in its slot");

/// The layer's uniforms (`tiles3d.wgsl`'s `Layer`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerUniforms {
    color: [f32; 4],
    style: [f32; 4],
    drape: [f32; 4],
    night: [f32; 4],
}

/// The uniforms of a tile's quantization (`TileUniforms::quantized`); a tile without one is never drawn by these
/// pipelines (a 3D Tiles layer's tiles are all quantized), the steps of 1 metre then
fn quantized(q: Option<&Quantization>) -> [[f32; 4]; 3] {
    q.map_or([[0.0; 4], [1.0, 1.0, 1.0, 0.0], [0.0, 0.0, 1.0, 1.0]], |q| {
        let [x, y, z] = q.min;
        let [sx, sy, sz] = q.step;
        let [u, v] = q.uv_min;
        let [ru, rv] = q.uv_range;

        [[x, y, z, 0.0], [sx, sy, sz, 0.0], [u, v, ru, rv]]
    })
}

/// Where a tile is drawn from, as numbers the layer works out from its view and the tile's anchor
#[derive(Clone, Copy, Debug)]
pub struct TilePlace {
    /// The tile's frame about its anchor to the clip space (the view's projection times `local`)
    pub to_clip: DMat4,
    /// The tile's frame about its anchor to the view's local frame (its ECEF matrix)
    pub local: DMat4,
    /// The ellipsoid's up at the anchor (ECEF, unit)
    pub up: DVec3,
    /// The anchor's height over the ellipsoid (metres)
    pub height: f64,
}

/// A tile's drape once its page table is built: the table's first page (column, row), its level, and the rows that
/// turn a point about the tile's anchor into the table's cells (`renderer::pages::drape_rows`)
#[derive(Clone, Copy, Debug)]
pub struct TileDrape {
    /// The table's first page (column, row)
    pub first: (u32, u32),
    /// The table's level
    pub level: u8,
    /// The rows to the table's cells
    pub rows: [f32; 8],
}

/// A tile's frame (`TileUniforms::frame`): its anchor's up and height over the ellipsoid, a number of the tile's own
/// (`tile`: its index in the tree, the same from frame to frame), its drape (none before its table is built)
fn tile_frame(place: &TilePlace, tile: usize, drape: Option<&TileDrape>) -> [[f32; 4]; 4] {
    let up = place.up;
    // The drape's first page, its level + 1 (0: none) and its rows
    let (first, level, rows) = drape.map_or(((0, 0), 0.0, [0.0; 8]), |drape| {
        (drape.first, f32::from(drape.level) + 1.0, drape.rows)
    });

    [
        [up.x as f32, up.y as f32, up.z as f32, place.height as f32],
        [(tile % 4096) as f32, level, first.0 as f32, first.1 as f32],
        [rows[0], rows[1], rows[2], rows[3]],
        [rows[4], rows[5], rows[6], rows[7]],
    ]
}

/// A dispatch's bindings: a piece of splats (`p`) of the tile drawn `k`-th
const fn piece_handle(k: usize, p: usize) -> Handle {
    debug_assert!(p < 1 << 12, "4,096 pieces of splats a tile at most");

    Handle(((k as u32) << 12) | p as u32)
}

/// The tile's place and the piece of a dispatch's bindings (`piece_handle`)
const fn piece_of(handle: Handle) -> (usize, usize) {
    ((handle.0 >> 12) as usize, (handle.0 & 0xfff) as usize)
}

/// A tile's content once loaded: its mesh and its features' colors
pub struct Tile {
    /// Its primitives (quantized), textures and points, about its anchor
    pub mesh: UploadedMesh,
    /// Its features' colors (`color_features`): a table of `feature_count` RGBA8 texels, and the version of the
    /// layer's colors it holds (0: none)
    pub colors: Option<(Table, u32)>,
    /// Its Gaussian splats, a piece a file (sorted and projected by the backend's compute)
    pub splats: Vec<SplatPiece>,
}

impl Tile {
    /// A tile of `mesh`, its features in the layer's color
    #[must_use]
    pub const fn new(mesh: UploadedMesh) -> Self {
        Self {
            mesh,
            colors: None,
            splats: Vec::new(),
        }
    }

    /// Its features' colors written (`rgba`: four bytes a feature, alpha 0 the layer's color, 1 hidden), of the
    /// layer's colors' `version`; its table made with the first. Whether they were (a table the GPU cannot make: not)
    pub fn color_features(&mut self, gpu: &dyn Gpu, rgba: &[u8], version: u32) -> bool {
        let count = self.mesh.feature_count as usize;

        if count == 0 || rgba.len() < count * 4 {
            return false;
        }
        if self.colors.is_none() {
            match gpu.table(TableFormat::Rgba8, count) {
                Ok(table) => self.colors = Some((table, 0)),
                Err(_) => return false,
            }
        }

        let Some((table, held)) = &mut self.colors else {
            return false;
        };

        gpu.write_table(table, &rgba[..count * 4]);
        *held = version;

        true
    }

    /// Its features in the layer's color again, their table let go
    pub fn clear_feature_colors(&mut self) {
        self.colors = None;
    }

    /// The version of the layer's colors its features hold (0: none)
    #[must_use]
    pub fn colors_version(&self) -> u32 {
        self.colors.as_ref().map_or(0, |(_, version)| *version)
    }

    /// Its features' colors as drawn: once some were written
    fn colored(&self) -> Option<&Table> {
        self.colors
            .as_ref()
            .filter(|(_, version)| *version > 0)
            .map(|(table, _)| table)
    }
}

/// The layer's style, as numbers
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileStyle {
    /// A color tinting the textures, and of the untextured meshes (RGB 0-1)
    pub color: Option<[f32; 3]>,
    /// 0 to 1
    pub opacity: f32,
    /// The size of its points (CSS pixels)
    pub point_size: f64,
}

impl Default for TileStyle {
    fn default() -> Self {
        Self {
            color: None,
            opacity: 1.0,
            point_size: 2.0,
        }
    }
}

/// How the layer looks this frame
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Its style
    pub style: TileStyle,
    /// The walls of its untextured meshes show their windows (glass by day, some lit at night)
    pub facades: bool,
    /// The page gives its features' colors (`Tile::color_features`)
    pub colored: bool,
    /// The raster draped on its meshes, when it has one
    pub drape: Option<DrapeLook>,
}

/// The raster draped on the layer's meshes this frame, as numbers
#[derive(Clone, Copy, Debug)]
pub struct DrapeLook {
    /// Its opacity times the layer's, and its saturation
    pub strength: [f32; 2],
    /// On all the faces, not only those looking up (the roofs)
    pub all_faces: bool,
    /// The pool of the raster's tiles its page tables point into
    pub pool: Object,
}

/// The frame the tiles are drawn in, as numbers
#[derive(Clone, Copy, Debug)]
pub struct TilesFrame {
    /// The canvas's size (CSS pixels)
    pub size: (f64, f64),
    /// Device pixels a CSS pixel
    pub pixel_ratio: f64,
    /// 0 by day, 1 at night
    pub night: f32,
}

/// A tile of the frame: what the order gives of it
pub struct Ordered<'a> {
    /// Its index in the tree
    pub tile: usize,
    /// Its stencil reference: `FINEST`, or a stand-in's level
    pub reference: u8,
    /// Its content
    pub content: &'a Tile,
    /// Its share of the pixels while it fades (`Fades::weight`)
    pub fade: f32,
    /// Where it is drawn from
    pub place: TilePlace,
    /// Its drape once its page table is built, when the layer has a drape
    pub drape: Option<TileDrape>,
    /// Its drape's page table, when the layer has a drape
    pub page: Option<Object>,
}

/// A tile drawn this frame: its index in the tree, its stencil reference, its drape's page table (its object)
struct Drawn {
    tile: usize,
    reference: u8,
    page: Option<Object>,
}

/// The layer's draws of the frame and their uniforms, made again each frame (`prepare`)
#[derive(Default)]
pub struct TileDraws {
    drawn: Vec<Drawn>,
    /// The tiles' first handles in the picking pass, and the tiles
    pub picked: Vec<(u32, usize)>,
    /// The tiles' uniforms, a slot each, and the buffer holding them and how many slots it holds
    bytes: Vec<u8>,
    uniforms: Option<(Buffer, usize)>,
    /// The layer's uniforms
    layer: Option<Buffer>,
    /// The draped raster's pool
    pool: Option<Object>,
    list: DrawList,
    /// The splats' sort and projection of the frame (`list_splats`), and the bins every sort counts in, one tile
    /// after the other
    dispatches: DispatchList,
    bins: Option<Buffer>,
    /// The splats' own target off the frame (`Material::SplatsAlone`): their colors at the canvas's size, kept while
    /// the canvas keeps its size; and the scene's depth that hides them
    alone: Option<(Image, (u32, u32))>,
    refused: Refusal,
    scene_depth: Option<Object>,
}

/// The handle of the splats' target laid over the frame (`Material::SplatsCompose`): no tile's
const LAID: Handle = Handle(u32::MAX);

/// Where a frame's splats are drawn (`TileDraws::list_splats`)
#[derive(Clone, Copy, Debug)]
pub enum SplatsInto {
    /// In the frame's pass (`Material::Splats`)
    Frame,
    /// Off it into the layer's target at the canvas's size, hidden by the scene's depth, then laid over the frame
    /// (`Material::SplatsAlone`, `Material::SplatsCompose`)
    Alone {
        /// The canvas (device pixels)
        size: (u32, u32),
        /// The solid scene's depth from the camera in a color
        depth: Object,
    },
}

impl TileDraws {
    /// The tiles of the frame (`order`: the selected ones, then the stand-ins, each loaded), their uniforms and the
    /// layer's written in `gpu`'s memory, their draws listed: the meshes' primitives tile after tile, then their points
    pub fn prepare<'a>(
        &mut self,
        (gpu, frame): (&dyn Gpu, &TilesFrame),
        order: impl Iterator<Item = Ordered<'a>>,
        look: &Look,
    ) {
        let mut contents = Vec::new();

        self.drawn.clear();
        self.bytes.clear();
        self.picked.clear();

        // The tiles' first handles in the picking pass, 24 bits in all
        let mut base = 0u32;

        for ordered in order {
            let mesh = &ordered.content.mesh;
            let by_feature = look.colored && ordered.content.colored().is_some();
            // Its handles in the picking pass: one a feature, one at least (the tile as a whole)
            let handles = mesh.feature_count.max(1);
            let place = &ordered.place;
            // Past the last number: a tile hiding what is behind it, not picked
            let numbered = base.saturating_add(handles) < PICK_ID_MAX;
            let first = if numbered { base } else { PICK_ID_MAX };
            let uniforms = TileUniforms {
                matrix: clip_matrix(&place.to_clip),
                local: matrix(&place.local),
                frame: tile_frame(place, ordered.tile, ordered.drape.as_ref()),
                own: [
                    if by_feature { 1.0 } else { 0.0 },
                    first as f32,
                    handles as f32,
                    ordered.fade,
                ],
                quantized: quantized(mesh.quantization.as_ref()),
            };

            if numbered {
                self.picked.push((base, ordered.tile));
                base += handles;
            }
            self.bytes.extend_from_slice(bytemuck::bytes_of(&uniforms));
            self.bytes.resize(self.drawn.len() * SLOT + SLOT, 0);
            self.drawn.push(Drawn {
                tile: ordered.tile,
                reference: ordered.reference,
                page: ordered.page,
            });
            contents.push((ordered.content, ordered.reference));
        }

        self.write_uniforms((gpu, frame), look);
        self.list_draws(&contents, look.facades);
    }

    /// The tiles drawn in the frame's order (their indices in the tree) and their stencil references: a draw's mesh
    /// handle is its place in it
    pub fn drawn(&self) -> impl Iterator<Item = (usize, u8)> + '_ {
        self.drawn.iter().map(|d| (d.tile, d.reference))
    }

    /// The tile a draw draws (its index in the tree)
    #[must_use]
    pub fn tile_of(&self, draw: &Draw) -> Option<usize> {
        self.drawn.get(draw.mesh.0 as usize).map(|d| d.tile)
    }

    /// The group of the tile drawn `k`-th, of content `tile`: its features' colors, its drape's page table (what the
    /// splats bind too)
    #[must_use]
    pub fn tile_group<'a>(&self, k: usize, tile: &'a Tile) -> Group<'a> {
        let page = self.drawn.get(k).and_then(|d| d.page);

        Group::tables(&[tile.colored().map(Table::object), page])
    }

    /// The mesh of `draw`, of `tile`'s content
    #[must_use]
    pub fn mesh_of<'a>(&self, draw: &Draw, tile: &'a Tile) -> Option<Mesh<'a>> {
        let part = draw.bindings.0 as usize;

        if matches!(draw.material, Material::Splats | Material::SplatsAlone) {
            let piece = tile.splats.get(part)?;

            return Some(Mesh {
                vertices: Some(piece.projected.as_ref()?),
                indices: None,
                instances: None,
                more: None,
                short: false,
            });
        }
        if draw.material == Material::TilePoints {
            return Some(Mesh {
                vertices: Some(&tile.mesh.points.get(part)?.buffer),
                indices: None,
                instances: None,
                more: None,
                short: false,
            });
        }

        let primitive = tile.mesh.primitives.get(part)?;

        Some(Mesh {
            vertices: Some(&primitive.vertices),
            indices: Some(&primitive.indices),
            instances: None,
            more: primitive.features.as_ref(),
            short: primitive.short,
        })
    }

    /// The bindings of `draw`, of `tile`'s content
    #[must_use]
    pub fn bindings_of<'a>(&'a self, draw: &Draw, tile: &'a Tile) -> Option<Bindings<'a>> {
        let k = draw.mesh.0 as usize;
        let image = match draw.material {
            Material::Tiles3d { textured: true, .. } => {
                let primitive = tile.mesh.primitives.get(draw.bindings.0 as usize)?;
                let texture = primitive.texture.and_then(|t| tile.mesh.textures.get(t));

                Group::tables(&[texture.map(Image::object)]).wrapped(primitive.wrap)
            }
            _ => Group::tables(&[]),
        };

        if draw.material == Material::Splats {
            let piece = tile.splats.get(draw.bindings.0 as usize)?;

            return Some(Bindings::Splats {
                layer: self.layer_group(k)?,
                tile: self.tile_group(k, tile),
                data: Group::tables(&[Some(piece.data.object())]),
            });
        }
        if draw.material == Material::SplatsAlone {
            return Some(Bindings::SplatsAlone {
                layer: self.layer_group(k)?,
                // Binding 2: its second table
                depth: Group::tables(&[None, Some(self.scene_depth?)]),
            });
        }

        Some(Bindings::Tiles3d {
            layer: self.layer_group(k)?,
            tile: self.tile_group(k, tile),
            image,
        })
    }

    /// The splats' own target off the frame, while they are drawn alone (`SplatsInto::Alone`): what the frame graph's
    /// off-frame node draws into (`Resources::offscreen`)
    #[must_use]
    pub fn target(&self) -> Option<Target<'_>> {
        self.alone.as_ref().map(|(color, _)| Target::new(vec![color], None))
    }

    /// The mesh of a draw of the list, `content` giving the tiles by their index in the tree: of its tile's content
    /// (`mesh_of`), none for the splats' target laid over the frame (a triangle over the screen, no tile's)
    #[must_use]
    pub fn mesh<'a>(&self, draw: &Draw, content: impl Fn(usize) -> Option<&'a Tile>) -> Option<Mesh<'a>> {
        if draw.material == Material::SplatsCompose {
            return Some(Mesh::NONE);
        }

        self.mesh_of(draw, content(self.tile_of(draw)?)?)
    }

    /// The bindings of a draw of the list, as `mesh`: its tile's (`bindings_of`), the splats' target for the draw
    /// laying it over the frame
    #[must_use]
    pub fn bindings<'a>(&'a self, draw: &Draw, content: impl Fn(usize) -> Option<&'a Tile>) -> Option<Bindings<'a>> {
        if draw.material == Material::SplatsCompose {
            return self.alone.as_ref().map(|(color, _)| Bindings::SplatsCompose {
                laid: Group::tables(&[Some(color.object())]),
            });
        }

        self.bindings_of(draw, content(self.tile_of(draw)?)?)
    }

    /// The draw list of the frame
    #[must_use]
    pub const fn list(&self) -> &DrawList {
        &self.list
    }

    /// Why the splats' own target could not be made, given once: they are then drawn in the frame's pass
    pub fn refusal(&mut self) -> Option<String> {
        self.refused.take()
    }

    /// The dispatches of the frame: its splats sorted where the view turned, then projected
    #[must_use]
    pub const fn dispatches(&self) -> &DispatchList {
        &self.dispatches
    }

    /// The splats of the tiles `splatted` (`content` each's tile) sorted and projected this frame (`dispatches`: the
    /// tiles turned from cleared, counted, scanned and placed again; every one projected), and listed where `into`
    /// says: in the frame (`Material::Splats`), or off it into the layer's target then laid over the frame
    /// (`Material::SplatsAlone`, one `Material::SplatsCompose`)
    pub fn list_splats<'a>(
        &mut self,
        gpu: &dyn Gpu,
        (splatted, into): (&[usize], SplatsInto),
        content: impl Fn(usize) -> Option<&'a Tile>,
    ) {
        self.dispatches.clear();

        if self.bins.is_none() {
            self.bins = Some(gpu.buffer(BufferUse::Storage, &vec![0; BINS as usize * 4]));
        }

        // Their target kept while they are drawn alone at the same size, let go without them; without it (not
        // made), in the frame's pass
        let material = match into {
            SplatsInto::Alone { size, depth } if !splatted.is_empty() => {
                if self.alone.as_ref().is_none_or(|(_, at)| *at != size) {
                    self.alone = None;
                    self.alone = self
                        .refused
                        .make(size, || Ok((gpu.target(TargetFormat::Packed, size)?, size)));
                }
                self.scene_depth = Some(depth);
                if self.alone.is_some() {
                    Material::SplatsAlone
                } else {
                    Material::Splats
                }
            }
            SplatsInto::Alone { .. } | SplatsInto::Frame => {
                self.alone = None;
                Material::Splats
            }
        };

        for &k in splatted {
            let (Some(tile), Some(drawn)) = (content(k), self.drawn.get(k)) else {
                continue;
            };

            self.list.set_reference(drawn.reference);
            for (p, piece) in tile.splats.iter().enumerate() {
                let handles = (Handle(k as u32), Handle(p as u32));
                let grid = workgroups_of(piece.count);

                if piece.due.replace(false) {
                    self.dispatches
                        .push(Kernel::SplatsClear, piece_handle(k, p), [BINS / 256, 1, 1]);
                    self.dispatches.push(Kernel::SplatsCount, piece_handle(k, p), grid);
                    self.dispatches.push(Kernel::SplatsScan, piece_handle(k, p), [1, 1, 1]);
                    self.dispatches.push(Kernel::SplatsPlace, piece_handle(k, p), grid);
                }
                self.dispatches.push(Kernel::SplatsProject, piece_handle(k, p), grid);
                self.list
                    .push_spans(material, handles, [Span::instances((0, piece.count), (0, 4))]);
            }
        }
        // Their target laid over the frame, once; drawn off it too
        if material == Material::SplatsAlone {
            self.list.passes = self.list.passes.with(Pass::Offscreen);
            self.list
                .push_spans(Material::SplatsCompose, (LAID, LAID), [Span::SCREEN]);
        }
    }

    /// The groups of a dispatch of `tile`'s splats (`list_splats`), from group 1: the tile's slot of uniforms and the
    /// layer's (1), the sort's or the projection's (2), the piece's data (3)
    #[must_use]
    pub fn dispatch_groups<'a>(&'a self, dispatch: &Dispatch, tile: &'a Tile) -> Option<[Group<'a>; KERNEL_GROUPS]> {
        let (k, p) = piece_of(dispatch.bindings);
        let piece = tile.splats.get(p)?;
        let group = if dispatch.kernel == Kernel::SplatsProject {
            Group::tables(&[
                None,
                None,
                None,
                None,
                None,
                None,
                Some(piece.order.object()),
                Some(piece.projected.as_ref()?.object()),
            ])
        } else {
            let (uniforms, keys) = piece.sort.as_ref()?;

            Group::tables(&[
                None,
                None,
                Some(uniforms.object()),
                Some(self.bins.as_ref()?.object()),
                Some(keys.object()),
                Some(piece.order.object()),
            ])
        };

        Some([self.layer_group(k)?, group, Group::tables(&[Some(piece.data.object())])])
    }

    /// The tile a dispatch works on (its index in the tree)
    #[must_use]
    pub fn dispatch_tile(&self, dispatch: &Dispatch) -> Option<usize> {
        self.drawn.get(piece_of(dispatch.bindings).0).map(|d| d.tile)
    }

    /// The layer's group of the tile drawn `k`-th (`drawn`): its slot of uniforms, the layer's, the drape's pool (what
    /// the splats bind too)
    #[must_use]
    pub fn layer_group(&self, k: usize) -> Option<Group<'_>> {
        let (uniforms, _) = self.uniforms.as_ref()?;
        let layer = self.layer.as_ref()?;

        Some(Group::new(uniforms, &[Some(layer.object()), self.pool]).at((k * SLOT) as u32))
    }

    /// Writes the tiles' uniforms (their buffer grown as needed) and the layer's
    fn write_uniforms(&mut self, (gpu, frame): (&dyn Gpu, &TilesFrame), look: &Look) {
        let slots = self.drawn.len().max(1);

        if self.uniforms.as_ref().is_none_or(|(_, held)| *held < slots) {
            let held = slots.next_power_of_two();

            self.uniforms = Some((gpu.uniforms((held * SLOT) as u64), held));
        }
        if let Some((buffer, _)) = &self.uniforms
            && !self.bytes.is_empty()
        {
            gpu.write(buffer, 0, &self.bytes);
        }

        let layer = self
            .layer
            .get_or_insert_with(|| gpu.uniforms(size_of::<LayerUniforms>() as u64));
        let [r, g, b] = look.style.color.unwrap_or([1.0; 3]);
        let [drape_opacity, saturation] = look.drape.map_or([0.0, 1.0], |drape| drape.strength);
        let ratio = frame.pixel_ratio;
        let (width, height) = frame.size;

        gpu.write(
            layer,
            0,
            bytemuck::bytes_of(&LayerUniforms {
                color: [r, g, b, if look.style.color.is_some() { 1.0 } else { 0.0 }],
                style: [
                    look.style.opacity,
                    if look.facades { 1.0 } else { 0.0 },
                    if look.drape.is_some_and(|drape| drape.all_faces) {
                        1.0
                    } else {
                        0.0
                    },
                    (look.style.point_size * ratio) as f32,
                ],
                drape: [
                    drape_opacity,
                    saturation,
                    (width * ratio / 2.0) as f32,
                    (height * ratio / 2.0) as f32,
                ],
                night: [frame.night, 0.0, 0.0, 0.0],
            }),
        );
        self.pool = look.drape.map(|drape| drape.pool);
    }

    /// The frame's draws: each tile's primitives (each with its stencil reference, in the frame, the picking pass, a
    /// scene's depth, and its lit windows with facades), the tiles in order; then their points
    fn list_draws(&mut self, contents: &[(&Tile, u8)], facades: bool) {
        let mut passes = Passes::NONE.with(Pass::Color).with(Pass::Pick).with(Pass::Depth);

        if facades {
            passes = passes.with(Pass::Lights);
        }
        self.list.clear(passes);
        for (k, &(tile, reference)) in contents.iter().enumerate() {
            self.list.set_reference(reference);
            for (p, primitive) in tile.mesh.primitives.iter().enumerate() {
                // An empty primitive (a buffer of no bytes cannot be bound) is left out
                if primitive.count == 0 {
                    continue;
                }

                let handles = (Handle(k as u32), Handle(p as u32));
                let featured = primitive.features.is_some();
                let textured = primitive.texture.is_some_and(|t| t < tile.mesh.textures.len());
                let material = |part, textured| Material::Tiles3d {
                    featured,
                    textured,
                    part,
                };
                let range = [(0, primitive.count)];

                self.list.push(material(ModelPart::Seen, textured), handles, &range);
                self.list.push(material(ModelPart::Picked, false), handles, &range);
                self.list.push(material(ModelPart::Shadow, false), handles, &range);
                // A textured mesh has its lights in its photos
                if facades && !textured {
                    self.list.push(material(ModelPart::Lit, false), handles, &range);
                }
            }
        }
        for (k, &(tile, reference)) in contents.iter().enumerate() {
            self.list.set_reference(reference);
            for (p, points) in tile.mesh.points.iter().enumerate() {
                self.list.push_spans(
                    Material::TilePoints,
                    (Handle(k as u32), Handle(p as u32)),
                    [Span::instances((0, points.count), (0, 4))],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::renderer::meshes::ReadyPrimitive;
    use isard_graphic_engine::renderer::meshes::vertices::{QUANTIZED_STRIDE, points};
    use isard_rhi::memory::{Numbers, Wrap};

    /// A tile of `counts` primitives (indices each, none: an empty one), with features or not, and `points`
    fn tile(gpu: &Numbers, counts: &[u32], featured: bool, points: usize) -> Tile {
        let mut mesh = UploadedMesh::new(DVec3::ZERO);

        for &count in counts {
            let indices = vec![0u8; count as usize * 2];
            let feature = [0u8; 4];

            mesh.upload(
                gpu,
                ReadyPrimitive {
                    vertices: &[0; QUANTIZED_STRIDE],
                    indices: &indices,
                    short: true,
                    features: featured.then_some(feature.as_slice()),
                    skin: None,
                    texture: None,
                    wrap: Default::default(),
                    color: [1.0; 4],
                    morph: None,
                },
            );
        }
        mesh.add_points(gpu, &vec![0; points * points::STRIDE]);

        Tile::new(mesh)
    }

    #[test]
    fn the_materials_read_the_tiles_vertices_as_written() {
        let tile = Material::Tiles3d {
            featured: true,
            textured: false,
            part: ModelPart::Seen,
        };

        assert_eq!(tile.vertices().buffers[0].stride as usize, QUANTIZED_STRIDE);
        assert_eq!(
            Material::TilePoints.vertices().buffers[0].stride as usize,
            points::STRIDE
        );
    }

    #[test]
    fn the_tiles_are_listed_in_order_each_draw_with_its_level() {
        let gpu = Numbers::default();
        let (finest, stand_in) = (tile(&gpu, &[6, 0], false, 5), tile(&gpu, &[3], true, 0));
        let mut draws = TileDraws::default();

        draws.list_draws(&[(&finest, FINEST), (&stand_in, 3)], true);

        let listed: Vec<(Material, u32, u32, u8)> = draws
            .list
            .runs()
            .flat_map(|(material, draws)| {
                draws
                    .iter()
                    .map(move |d| (material, d.mesh.0, d.bindings.0, d.reference))
            })
            .collect();
        let part = |featured, part| Material::Tiles3d {
            featured,
            textured: false,
            part,
        };
        let parts = [ModelPart::Seen, ModelPart::Picked, ModelPart::Shadow, ModelPart::Lit];
        let expected: Vec<(Material, u32, u32, u8)> = parts
            .iter()
            .map(|&p| (part(false, p), 0, 0, FINEST))
            .chain(parts.iter().map(|&p| (part(true, p), 1, 0, 3)))
            .chain([(Material::TilePoints, 0, 0, FINEST)])
            .collect();

        // The empty primitive left out, the points after every tile's primitives
        assert_eq!(listed, expected);
        assert!(draws.list.draws_in(Pass::Lights));
    }

    #[test]
    fn without_facades_no_lights() {
        let gpu = Numbers::default();
        let finest = tile(&gpu, &[6], false, 0);
        let mut draws = TileDraws::default();

        draws.list_draws(&[(&finest, FINEST)], false);

        assert!(!draws.list.draws_in(Pass::Lights));
        assert_eq!(draws.list.runs().map(|(_, d)| d.len()).sum::<usize>(), 3);
    }

    #[test]
    fn a_tile_s_image_wraps_as_its_primitive_says() {
        let gpu = Numbers::default();
        let mut mesh = UploadedMesh::new(DVec3::ZERO);
        let texture = mesh.add_texture(gpu.image(&[255; 4], (1, 1), true).unwrap(), 4);
        let wrap = [Wrap::Repeat, Wrap::Mirror];

        mesh.upload(
            &gpu,
            ReadyPrimitive {
                vertices: &[0; QUANTIZED_STRIDE],
                indices: &[0; 6],
                short: true,
                features: None,
                skin: None,
                texture: Some(texture),
                wrap,
                color: [1.0; 4],
                morph: None,
            },
        );

        let tile = Tile::new(mesh);
        let mut draws = TileDraws {
            uniforms: Some((gpu.uniforms(SLOT as u64), 1)),
            layer: Some(gpu.uniforms(64)),
            ..TileDraws::default()
        };

        draws.list_draws(&[(&tile, FINEST)], false);

        let seen = draws
            .list
            .runs()
            .flat_map(|(_, run)| run)
            .find(|draw| matches!(draw.material, Material::Tiles3d { textured: true, .. }))
            .expect("the primitive drawn with its image");
        let Some(Bindings::Tiles3d { image, .. }) = draws.bindings_of(seen, &tile) else {
            panic!("a mesh's bindings");
        };

        assert_eq!(image.wrap, wrap);
        assert!(image.objects[0].is_some());
    }

    #[test]
    fn a_tiles_group_reads_its_slot() {
        let gpu = Numbers::default();
        let mut draws = TileDraws {
            uniforms: Some((gpu.uniforms(4 * SLOT as u64), 4)),
            layer: Some(gpu.uniforms(64)),
            ..TileDraws::default()
        };

        assert_eq!(draws.layer_group(2).and_then(|g| g.offset), Some(2 * SLOT as u32));

        draws.layer = None;

        assert!(draws.layer_group(0).is_none());
    }
}
