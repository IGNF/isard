//! The JavaScript API of the vector layers, and the tiles installed: as the page cuts them (made ready for the GPU
//! here) or as the tessellation module made them ready

use super::tile::Tile;
use super::{EMPTY_SIZE, VectorLayer, tile_grid};
use crate::engine::Engine;
use crate::render::Shared;
use crate::render::draw::groups::Described;
use crate::render::layers::features::Features;
use crate::render::layers::features::lines::buffer;
use crate::render::shared::overlay::Overlay;
use crate::render::shared::table;
use glam::DVec2;
use isard_core::cartography::vector_layer::{Sublayer, SublayerArrays, clamp_range, feature_ranges, ranges};
use isard_core::cartography::vector_tiles::{self, Polylines, TileFills, TileLines, TilePiece};
use isard_core::city::extrusion::{self, Roofs};
use isard_core::mesh::points::Point;
use isard_core::mesh::shapes::{self, OwnedPolygons, Polygons};
use wasm_bindgen::prelude::*;

/// A tile ready for the GPU, as `install` takes it: from `vector_tiles::tessellate` (the geometry given alone) or from
/// the basemap workers (the tessellation module), its vertices and pieces as the bytes the buffers take
struct ReadyTile<'a> {
    /// Fill vertices (`shapes::Vertex`), as bytes, and their triangles
    vertices: &'a [u8],
    indices: &'a [u32],
    /// Per sublayer: its top cap, then the rest of its prism (indices: first, end)
    fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether the prisms were built
    prism: bool,
    /// Line pieces with their bends (`vector_tiles::TilePiece`), as bytes; feature and length of each line; per
    /// sublayer its pieces
    pieces: &'a [u8],
    line_table: &'a [f32],
    line_ranges: Vec<(u32, u32)>,
    /// Blocks of the raised sublayers (`extrusion::Block`), as bytes, their triangles, per sublayer its triangles
    blocks: &'a [u8],
    block_indices: &'a [u32],
    block_ranges: Vec<(u32, u32)>,
    /// The extent of its points
    min: DVec2,
    max: DVec2,
}

/// The device, queue and shared state a tile is made with
type Gpu<'a> = (&'a wgpu::Device, &'a wgpu::Queue, &'a Shared);

impl VectorLayer {
    /// Adds or replaces the tile `key` ready for the GPU (`ready`, checked: buffers of whole vertices and pieces,
    /// ranges clamped to them), `fills` its polygons (with their prisms built later if needed)
    fn install(
        &mut self,
        (device, queue, shared): Gpu,
        key: u32,
        ready: &ReadyTile,
        (fills, feature_sublayer): (&TileFills, &[u16]),
    ) -> Result<(), String> {
        if !ready.vertices.len().is_multiple_of(size_of::<shapes::Vertex>())
            || !ready.pieces.len().is_multiple_of(size_of::<TilePiece>())
            || !ready.blocks.len().is_multiple_of(size_of::<extrusion::Block>())
        {
            return Err("vector tiles: vertices, pieces or blocks cut short".into());
        }

        let index_count = ready.indices.len() as u32;
        let piece_count = (ready.pieces.len() / size_of::<TilePiece>()) as u32;
        let block_count = ready.block_indices.len() as u32;
        let features = Features::new(&shared.memory, feature_sublayer.len(), super::LAYOUT)?;
        let line_table = table::filled(
            device,
            queue,
            "lines",
            wgpu::TextureFormat::Rg32Float,
            bytemuck::cast_slice(ready.line_table),
        )?;
        let block_ranges = ready
            .block_ranges
            .iter()
            .map(|&r| clamp_range(r, block_count))
            .collect();
        // A large tile's blocks (a pitched view's far tiles of a city: 10 MB and more) at once, mapped at creation: a
        // copy into memory of their own. Written into the queue (`write_buffer`), even a part a frame, they filled the
        // page's transfer buffer and held it until the GPU process caught up
        let blocks = buffer(device, wgpu::BufferUsages::VERTEX, ready.blocks);
        let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);
        let (min, max) = (ready.min, ready.max);
        let overlay = Overlay::new(&shared.memory);
        let mut tile = Tile {
            features,
            feature_ranges: feature_ranges(feature_sublayer),
            origin: (min + max) / 2.0,
            grid: tile_grid(min, max),
            overlay_group: overlay.group(shared),
            overlay,
            fill_vertices: buffer(device, wgpu::BufferUsages::VERTEX, &[]),
            fill_indices: buffer(device, wgpu::BufferUsages::INDEX, &[]),
            polygons: OwnedPolygons::new(&fills.polygons),
            polygon_feature: fills.feature.to_vec(),
            picks: isard_core::mesh::shapes::picks_of(&fills.polygons, fills.feature),
            fill_parts: vector_tiles::parts(fills.start, polygon_count),
            fill_ranges: ready
                .fill_ranges
                .iter()
                .map(|&[top, rest]| [clamp_range(top, index_count), clamp_range(rest, index_count)])
                .collect(),
            prism: ready.prism,
            // Read back to be sorted by their parts over the relief (`sort`)
            pieces: buffer(
                device,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                ready.pieces,
            ),
            line_table,
            line_ranges: ready.line_ranges.iter().map(|&r| clamp_range(r, piece_count)).collect(),
            blocks,
            block_indices: buffer(
                device,
                wgpu::BufferUsages::INDEX,
                bytemuck::cast_slice(ready.block_indices),
            ),
            block_ranges,
            points: buffer(device, wgpu::BufferUsages::VERTEX, &[]),
            circle_ranges: Vec::new(),
            raised: self.raised(),
            ground: None,
            heights: (0.0, 0.0),
            shown: (false, false, false),
            group: None,
            relief_fills: Vec::new(),
            sorted: None,
            serial: super::tile::next_serial(),
        };

        tile.upload_fills(device, ready.vertices, ready.indices);
        self.parked.remove(&key);
        self.tiles.insert(key, tile);

        Ok(())
    }

    /// The points of tile `key` (Mercator, interleaved), each with its feature, `start` the first of each sublayer
    /// (and the end): the circle sublayers draw theirs. A tile of points alone takes their extent as its own
    fn set_points(&mut self, device: &wgpu::Device, key: u32, (points, feature, start): (&[f64], &[u32], &[u32])) {
        let Some(tile) = self.tiles.get_mut(key) else {
            return;
        };
        let mercator = vector_tiles::points(points);
        let count = mercator.len().min(feature.len());

        // No fill nor line: its extent is nowhere yet
        if tile.grid.size <= EMPTY_SIZE
            && let Some((min, max)) = vector_tiles::bounds(&mercator[..count])
        {
            tile.origin = (min + max) / 2.0;
            tile.grid = tile_grid(min, max);
            tile.overlay.invalidate();
        }

        let origin = tile.origin;
        let data: Vec<Point> = mercator[..count]
            .iter()
            .zip(feature)
            .map(|(p, &feature)| Point::new(*p - origin, feature))
            .collect();

        tile.circle_ranges = start
            .windows(2)
            .map(|w| clamp_range((w[0], w[1]), count as u32))
            .collect();
        tile.points = buffer(device, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&data));
    }
}

#[wasm_bindgen]
impl Engine {
    /// An empty layer of vector tiles drawn as geometry: its style layers come with `setVectorSublayers`, its tiles
    /// with `setVectorTile` or `setVectorTileMesh`
    ///
    /// # Errors
    ///
    /// Never in practice: the layer starts empty
    #[wasm_bindgen(js_name = addVectorTiles)]
    pub fn add_vector_tiles(&mut self) -> Result<u32, crate::host::Error> {
        let layer = VectorLayer::new(&self.gpu.device, &self.shared);

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The style layers of a vector tile layer, in drawing order: per layer, its kind (0 fill, 1 line, 2 extrusion, 3
    /// circle), its zoom range (two numbers: shown from the first, included, to the second, excluded), whether it shows
    /// (0 or 1), its dashes (four numbers: dash, gap, dash, gap, in line widths; 0: solid), its opacity as zoom stops
    /// (four zooms then four values; missing: opaque), the caps of its lines' ends (0 butt, 1 round, 2 square; missing:
    /// round), whether its lines glow at night (streets; 0 or 1), the joins of its lines (two numbers: 0 round, 1
    /// miter, 2 bevel, then the miter limit in line widths; missing: round), the translation of its fills or lines
    /// (three numbers: x and y in CSS pixels, x right and y down, then 0 if it turns with the map, 1 if it stays on the
    /// screen; missing: none), whether its fills have patterns (0 or 1)
    #[wasm_bindgen(js_name = setVectorSublayers)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_sublayers(
        &mut self,
        id: u32,
        kinds: &[u8],
        zooms: &[f64],
        visible: &[u8],
        dashes: &[f32],
        opacities: &[f32],
        caps: &[u8],
        lit: &[u8],
        joins: &[f32],
        translates: &[f32],
        patterned: &[u8],
    ) {
        let sublayers = Sublayer::parse(&SublayerArrays {
            kinds,
            zooms,
            visible,
            dashes,
            opacities,
            caps,
            lit,
            joins,
            translates,
            patterned,
        });

        if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            layer.sublayers = sublayers;
        }
    }

    /// Adds or replaces tile `key` of a vector tile layer: its polygons as for `addFills` (`fill_start`: the first
    /// polygon of each sublayer, and the end; those of an extrusion sublayer raised into blocks), its lines as for
    /// `addLines` (`line_start`: the first line of each sublayer, and the end), its features' sublayers (one each, the
    /// features of a sublayer after those of the one before), styled as an extrusion layer's (`setFeatureStyle` with
    /// the key); `tile`: the corners of the tile they are cut to (west, north, east, south; empty: none), along whose
    /// edges no wall of a block rises; `roofs` and `roof_heights`: per polygon, the shape and height of its block's
    /// roof (`extrusion::Roofs`), the whole outlines of the buildings the tile cuts (`roof_outlines`, interleaved Mercator
    /// points, `roof_outline_start`: where each polygon's starts, and the end), `roof_metres` the metres per Mercator
    /// unit at the tile
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when its features or lines need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = setVectorTile)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_tile(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        line_points: &[f64],
        line_first: &[u32],
        line_feature: &[u32],
        line_start: &[u32],
        feature_sublayer: &[u16],
        tile: &[f64],
        roofs: &[u8],
        roof_heights: &[f32],
        roof_outlines: &[f64],
        roof_outline_start: &[u32],
        roof_metres: f64,
    ) -> Result<(), crate::host::Error> {
        let points = vector_tiles::points(points);
        let outlines = vector_tiles::points(roof_outlines);
        let (device, queue, shared) = (self.gpu.device.clone(), self.gpu.queue.clone(), self.shared.clone());

        if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            let raised = layer.raised();
            let fills = TileFills {
                polygons: Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature: polygon_feature,
                start: fill_start,
                raised: &raised,
                tile: vector_tiles::tile_corners(tile),
                roofs: Roofs {
                    shapes: roofs,
                    heights: roof_heights,
                    outlines: &outlines,
                    outline_start: roof_outline_start,
                    metres: roof_metres,
                },
            };
            let lines = TileLines {
                lines: Polylines {
                    points: line_points,
                    start: line_first,
                    feature: line_feature,
                },
                start: line_start,
            };
            // Flat: the prisms come with the first frame in relief
            let mesh = vector_tiles::tessellate(&fills, &lines, false);
            let ready = ReadyTile {
                vertices: bytemuck::cast_slice(&mesh.vertices),
                indices: &mesh.indices,
                fill_ranges: mesh.fill_ranges,
                prism: mesh.prism,
                pieces: bytemuck::cast_slice(&mesh.pieces),
                line_table: &mesh.line_table,
                line_ranges: mesh.line_ranges,
                blocks: bytemuck::cast_slice(&mesh.blocks),
                block_indices: &mesh.block_indices,
                block_ranges: mesh.block_ranges,
                min: mesh.min,
                max: mesh.max,
            };

            layer.install((&device, &queue, &shared), key, &ready, (&fills, feature_sublayer))?;
        }

        Ok(())
    }

    /// The points of tile `key` of a vector tile layer, after the tile itself (`setVectorTile`, `setVectorTileMesh`):
    /// Mercator, interleaved, each with its feature (styled as a circle's: a color, a radius and a stroke width, then the
    /// stroke's color), `start` the first point of each sublayer and the end; the circle sublayers draw theirs
    #[wasm_bindgen(js_name = setVectorTilePoints)]
    pub fn set_vector_tile_points(&mut self, id: u32, key: u32, points: &[f64], feature: &[u32], start: &[u32]) {
        let device = self.gpu.device.clone();

        if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            layer.set_points(&device, key, (points, feature, start));
        }
    }

    /// Adds or replaces tile `key` of a vector tile layer ready for the GPU, as the basemap workers make it (the
    /// tessellation module): its polygons as for `setVectorTile` (their prisms built here if drawn in relief while
    /// `prism` is false), the vertices of its fills (`shapes::Vertex` as bytes, each with its feature), their
    /// triangles, per sublayer its top cap and the rest of its prism (`fill_ranges`: four numbers, first and end of
    /// each), its line pieces (`vector_tiles::TilePiece` as bytes), the line table (feature and length of each line),
    /// per sublayer its pieces (`line_ranges`: first, end), the blocks of its extrusion sublayers (`extrusion::Block` as
    /// bytes), their triangles, per sublayer its blocks' triangles (`block_ranges`: first, end), the extent of its
    /// points (`bounds`: min x, min y, max x, max y), its features' sublayers (one each, as for `setVectorTile`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the vertices, pieces or blocks are cut short, or when its features or lines need a
    /// table past the GPU's largest texture
    #[wasm_bindgen(js_name = setVectorTileMesh)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_tile_mesh(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        vertices: &[u8],
        indices: &[u32],
        fill_ranges: &[u32],
        prism: bool,
        pieces: &[u8],
        line_table: &[f32],
        line_ranges: &[u32],
        blocks: &[u8],
        block_indices: &[u32],
        block_ranges: &[u32],
        bounds: &[f64],
        feature_sublayer: &[u16],
    ) -> Result<(), crate::host::Error> {
        let points = vector_tiles::points(points);
        let corner = |k: usize| {
            DVec2::new(
                bounds.get(k).copied().unwrap_or(0.0),
                bounds.get(k + 1).copied().unwrap_or(0.0),
            )
        };
        let ready = ReadyTile {
            vertices,
            indices,
            fill_ranges: ranges::<2>(fill_ranges),
            prism,
            pieces,
            line_table,
            line_ranges: ranges::<1>(line_ranges).into_iter().map(|[r]| r).collect(),
            blocks,
            block_indices,
            block_ranges: ranges::<1>(block_ranges).into_iter().map(|[r]| r).collect(),
            min: corner(0),
            max: corner(2),
        };
        let fills = TileFills {
            polygons: Polygons {
                points: &points,
                ring_start,
                polygon_start,
            },
            feature: polygon_feature,
            start: fill_start,
            raised: &[],
            // Its blocks already made
            tile: None,
            roofs: Roofs::default(),
        };
        let (device, queue, shared) = (self.gpu.device.clone(), self.gpu.queue.clone(), self.shared.clone());

        if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            layer.install((&device, &queue, &shared), key, &ready, (&fills, feature_sublayer))?;
        }

        Ok(())
    }

    /// Removes tile `key` of a vector tile layer (nothing if there is none); `keep`: kept on the GPU, not drawn, until
    /// `restoreVectorTile` shows it again or the map's memory budget unloads it (else freed, a kept one too)
    #[wasm_bindgen(js_name = removeVectorTile)]
    pub fn remove_vector_tile(&mut self, id: u32, key: u32, keep: bool) {
        let frame = self.frame;

        if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            let tile = layer.tiles.remove(key);

            layer.parked.remove(&key);
            if let (Some(tile), true) = (tile, keep) {
                layer.parked.insert(key, (tile, frame));
            }
        }
    }

    /// Shows again tile `key` of a vector tile layer, kept by `removeVectorTile`: false if it is not kept (never, or
    /// unloaded since)
    #[wasm_bindgen(js_name = restoreVectorTile)]
    pub fn restore_vector_tile(&mut self, id: u32, key: u32) -> bool {
        let Some(layer) = self.layer_mut::<VectorLayer>(id) else {
            return false;
        };
        let Some((tile, _)) = layer.parked.remove(&key) else {
            return false;
        };

        layer.tiles.insert(key, tile);

        true
    }
}
