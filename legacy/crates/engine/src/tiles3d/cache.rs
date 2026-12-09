//! The tiles of a 3D Tiles layer kept on the CPU as the workers decoded them (#448): a tile unloaded from the GPU (past
//! the map's budget) and seen again is uploaded from here, neither downloaded nor decoded again. Within the map's own
//! budget for them (`setTilesCacheBudget`), shared by its layers: the least recently drawn given back first, as on the
//! GPU (`Engine::keep_cache_to_budget`).
//!
//! A tile is kept as its worker delivered it, its typed arrays shared with the upload (nothing copied): those of
//! bitmaps (to be closed once copied to the GPU) or of splats (sorted by the worker that decoded them) are not kept.
//! Natively, as it was decoded here, its mesh and images shared with the upload; one of splats is not kept either.

#[cfg(target_arch = "wasm32")]
use super::fetch::{get_array, js_get};
use crate::loading::Unloadable;
use std::collections::HashMap;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// A tile as kept: as a worker delivered it
#[cfg(target_arch = "wasm32")]
pub type Decoded = JsValue;
/// A tile as kept natively: its mesh and its images as decoded here
#[cfg(not(target_arch = "wasm32"))]
pub type Decoded = (std::rc::Rc<isard_layers::city::tiles3d::content::Mesh>, super::Images);

/// A tile kept: as decoded, its bytes, the last frame it was drawn
struct Kept {
    decoded: Decoded,
    bytes: usize,
    used: u64,
}

/// The decoded tiles of a layer kept on the CPU, by tile
#[derive(Default)]
pub struct Cache {
    tiles: HashMap<usize, Kept>,
    bytes: usize,
}

impl Cache {
    /// What it holds (bytes)
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Keeps `tile` as decoded (`decoded`, just uploaded in `frame`), if it can be kept and is not already
    pub fn keep(&mut self, tile: usize, decoded: &Decoded, frame: u64) {
        if let Some(kept) = self.tiles.get_mut(&tile) {
            kept.used = kept.used.max(frame);

            return;
        }

        let Some(bytes) = decoded_bytes(decoded) else {
            return;
        };

        self.bytes += bytes;
        self.tiles.insert(
            tile,
            Kept {
                decoded: decoded.clone(),
                bytes,
                used: frame,
            },
        );
    }

    /// `tile` as decoded, if kept
    pub fn get(&self, tile: usize) -> Option<Decoded> {
        self.tiles.get(&tile).map(|kept| kept.decoded.clone())
    }

    /// Marks `tile` drawn last in `frame` (unloaded from the GPU: its last frame there)
    pub fn touch(&mut self, tile: usize, frame: u64) {
        if let Some(kept) = self.tiles.get_mut(&tile) {
            kept.used = kept.used.max(frame);
        }
    }

    /// Gives `tile` back
    pub fn remove(&mut self, tile: usize) {
        if let Some(kept) = self.tiles.remove(&tile) {
            self.bytes -= kept.bytes;
        }
    }

    /// Its tiles, into `out` with the layer's index (`layer`): the last frame each was drawn (`drawn`: a tile still on
    /// the GPU, else as kept), its bytes
    pub fn candidates(
        &self,
        layer: usize,
        drawn: impl Fn(usize) -> Option<u64>,
        out: &mut Vec<Unloadable<(usize, usize)>>,
    ) {
        out.extend(
            self.tiles
                .iter()
                .map(|(&tile, kept)| (drawn(tile).unwrap_or(kept.used), kept.bytes, (layer, tile))),
        );
    }
}

/// The arrays a worker's decoded tile holds (bytes); None for one that is not kept: with bitmaps or splats
#[cfg(target_arch = "wasm32")]
fn decoded_bytes(tile: &JsValue) -> Option<usize> {
    let mut bytes = ["anchor", "quantization", "rig"]
        .iter()
        .map(|key| byte_length(&js_get(tile, key)))
        .sum::<usize>();

    if get_array(tile, "splats").length() > 0 {
        return None;
    }
    for primitive in get_array(tile, "primitives").iter() {
        if js_get(&primitive, "bitmap").is_object() {
            return None;
        }

        bytes += ["vertices", "indices", "color", "features", "skin", "morph"]
            .iter()
            .map(|key| byte_length(&js_get(&primitive, key)))
            .sum::<usize>();
        bytes += get_array(&js_get(&primitive, "texture"), "levels")
            .iter()
            .map(|level| byte_length(&js_get(&level, "data")))
            .sum::<usize>();
    }
    bytes += get_array(tile, "points")
        .iter()
        .map(|array| byte_length(&array))
        .sum::<usize>();

    Some(bytes)
}

/// What a tile decoded here holds (bytes): its primitives' arrays, its points, its images; None for one that is not
/// kept: with splats
#[cfg(not(target_arch = "wasm32"))]
fn decoded_bytes((mesh, images): &Decoded) -> Option<usize> {
    if !mesh.splats.is_empty() {
        return None;
    }

    let primitives: usize = mesh
        .primitives
        .iter()
        .map(|p| (p.positions.len() + p.uvs.len() + p.indices.len() + p.features.as_ref().map_or(0, |f| f.len())) * 4)
        .sum();
    let points: usize = mesh
        .points
        .iter()
        .map(|p| p.positions.len() * 4 + p.colors.len() * 4)
        .sum();
    let images: usize = images
        .iter()
        .flatten()
        .map(|image| match image.as_ref() {
            super::TileImage::Decoded(image) => image.pixels().len(),
            super::TileImage::Ktx2(bytes) => bytes.len(),
        })
        .sum();

    Some(primitives + points + images)
}

/// A typed array's bytes, 0 for anything else
#[cfg(target_arch = "wasm32")]
fn byte_length(value: &JsValue) -> usize {
    js_get(value, "byteLength").as_f64().unwrap_or(0.0) as usize
}
