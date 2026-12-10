//! What the uploads of a decoded mesh make in the GPU's memory (`isard_graphic_engine::renderer::{meshes, images}`),
//! against their characterization (`tests/fixtures/mesh-uploads.json`, recorded once on the uploads
//! `isard_scene::city::{meshes, images}` made before they moved to the graphic engine): each buffer's use, bytes and checksum, each
//! image's format and mip levels, for real content — the Lille photomesh's tiles (b3dm, quantized glb, Draco, KTX2), a
//! point cloud, models with morph targets, a skin and a texture — and for decoded images compressed or not. Here
//! because 3D Tiles' decoding (legacy until slice 20) makes the meshes; the fixture stays at the root of
//! `tests/fixtures` so that it outlives this crate and moves with the test.

#![cfg(feature = "native")]

use glam::DMat4;
use isard_graphic_engine::renderer::images;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_rhi::memory::{
    ArrayFormat, BlockFormat, BlockFormats, Buffer, BufferUse, Gpu, Image, ImageLevel, Numbers, Read, Table,
    TableFormat, TargetFormat,
};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashMap;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// A memory without a GPU that writes down what is made in it: each buffer's use, bytes and checksum, each image's
/// format and levels
struct Recording {
    numbers: Numbers,
    formats: BlockFormats,
    buffers: RefCell<HashMap<u32, Json>>,
    images: RefCell<HashMap<u32, Json>>,
}

impl Recording {
    fn new(formats: BlockFormats) -> Self {
        Self {
            numbers: Numbers::default(),
            formats,
            buffers: RefCell::default(),
            images: RefCell::default(),
        }
    }

    fn buffer_of(&self, buffer: &Buffer) -> Json {
        self.buffers.borrow()[&buffer.id()].clone()
    }

    fn image_of(&self, image: &Image) -> Json {
        self.images.borrow()[&image.id()].clone()
    }
}

/// FNV-1a of `bytes`: the content of a buffer, in a few digits
fn checksum(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });

    format!("{hash:016x}")
}

impl Gpu for Recording {
    fn buffer(&self, usage: BufferUse, bytes: &[u8]) -> Buffer {
        let buffer = self.numbers.buffer(usage, bytes);

        self.buffers.borrow_mut().insert(
            buffer.id(),
            json!({ "use": format!("{usage:?}"), "bytes": bytes.len(), "checksum": checksum(bytes) }),
        );

        buffer
    }

    fn uniforms(&self, size: u64) -> Buffer {
        self.numbers.uniforms(size)
    }

    fn write(&self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        self.numbers.write(buffer, offset, bytes);
    }

    fn table(&self, format: TableFormat, entries: usize) -> Result<Table, String> {
        self.numbers.table(format, entries)
    }

    fn grid(&self, format: TableFormat, size: (u32, u32)) -> Result<Table, String> {
        self.numbers.grid(format, size)
    }

    fn write_rows(&self, table: &Table, row: u32, bytes: &[u8]) {
        self.numbers.write_rows(table, row, bytes);
    }

    fn atlas(&self, format: ArrayFormat, size: (u32, u32), layers: Option<u32>) -> Result<Image, String> {
        self.numbers.atlas(format, size, layers)
    }

    fn write_region(&self, atlas: &Image, layer: u32, origin: (u32, u32), size: (u32, u32), bytes: &[u8]) {
        self.numbers.write_region(atlas, layer, origin, size, bytes);
    }

    fn image(&self, rgba: &[u8], size: (u32, u32), mipmapped: bool) -> Result<Image, String> {
        let image = self.numbers.image(rgba, size, mipmapped)?;

        self.images.borrow_mut().insert(
            image.id(),
            json!({ "format": "Rgba8", "size": [size.0, size.1], "mipmapped": mipmapped, "checksum": checksum(rgba) }),
        );

        Ok(image)
    }

    fn compressed(&self, format: BlockFormat, levels: &[ImageLevel<'_>]) -> Result<Image, String> {
        let image = self.numbers.compressed(format, levels)?;
        let levels: Vec<Json> = levels
            .iter()
            .map(|level| json!([level.size.0, level.size.1, level.data.len(), checksum(level.data)]))
            .collect();

        self.images
            .borrow_mut()
            .insert(image.id(), json!({ "format": format!("{format:?}"), "levels": levels }));

        Ok(image)
    }

    fn block_formats(&self) -> BlockFormats {
        self.formats
    }

    fn write_array(&self, array: &Image, layer: u32, bytes: &[u8]) {
        self.numbers.write_array(array, layer, bytes);
    }

    fn target(&self, format: TargetFormat, size: (u32, u32)) -> Result<Image, String> {
        self.numbers.target(format, size)
    }

    fn target_layers(&self, format: TargetFormat, size: (u32, u32), layers: u32) -> Result<Image, String> {
        self.numbers.target_layers(format, size, layers)
    }

    fn read(&self, image: &Image, region: (u32, u32, u32, u32)) -> Read {
        self.numbers.read(image, region)
    }

    fn read_buffer(&self, buffer: &Buffer) -> Read {
        self.numbers.read_buffer(buffer)
    }

    fn take(&self, read: &Read) -> Option<Result<Vec<u8>, String>> {
        self.numbers.take(read)
    }

    fn release(&self) {
        self.numbers.release();
    }
}

/// The GPUs the cases upload for: a desktop's (BC), a phone's (ETC2, ASTC), one of no compressed format
const DESKTOP: BlockFormats = BlockFormats {
    astc: false,
    bptc: true,
    etc: false,
    s3tc: true,
};
const PHONE: BlockFormats = BlockFormats {
    astc: true,
    bptc: false,
    etc: true,
    s3tc: false,
};
const NONE: BlockFormats = BlockFormats {
    astc: false,
    bptc: false,
    etc: false,
    s3tc: false,
};

/// A tile or a model's file of `data/` (this crate's, or the graphic engine's: `ge/…`), decoded as the native engine
/// decodes it (its Draco geometry here)
fn decoded(file: &str) -> isard_layers::city::tiles3d::content::Mesh {
    let path = match file.strip_prefix("ge/") {
        Some(file) => format!("{}/crates/technique/graphic-engine/data/{file}", root()),
        None if std::path::Path::new(file).extension().is_some_and(|e| e == "glb") => {
            format!("{}/crates/technique/graphic-engine/data/{file}", root())
        }
        None => format!("{}/crates/domain/layers/data/tiles3d/{file}", root()),
    };

    isard_layers::city::tiles3d::content::decode_here(&std::fs::read(path).expect("a file"), &DMat4::IDENTITY, true)
        .expect("decoded")
}

/// An opaque image of `size` texels, or a translucent one, its texels varied
fn rgba((width, height): (u32, u32), opaque: bool) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            [
                (i * 7) as u8,
                (i * 13) as u8,
                (i * 29) as u8,
                if opaque { 255 } else { (i % 200) as u8 },
            ]
        })
        .collect()
}

/// Each image of a decoded mesh, as the native engine makes it: a KTX2 one transcoded, another decoded (here a stand-in
/// of 64 texels a side, as the image's bytes are not decoded without a host), compressed when `compress`
fn mesh_images(
    gpu: &Recording,
    mesh: &isard_layers::city::tiles3d::content::Mesh,
    compress: bool,
) -> Vec<Option<(Image, usize)>> {
    mesh.images
        .iter()
        .map(|(bytes, mime)| {
            if mime == "image/ktx2" {
                images::ktx2(gpu, bytes).ok()
            } else {
                images::decoded(gpu, &rgba((64, 64), true), (64, 64), compress).ok()
            }
        })
        .collect()
}

/// A float written exactly (JSON's numbers read back are not always the same f64)
fn exact(value: f32) -> String {
    format!("{value}")
}

/// What an uploaded mesh holds, its buffers and images as `gpu` recorded them
fn summary(gpu: &Recording, mesh: &UploadedMesh) -> Json {
    let primitives: Vec<Json> = mesh
        .primitives
        .iter()
        .map(|p| {
            json!({
                "vertices": gpu.buffer_of(&p.vertices),
                "indices": gpu.buffer_of(&p.indices),
                "short": p.short,
                "count": p.count,
                "features": p.features.as_ref().map(|b| gpu.buffer_of(b)),
                "skin": p.skin.as_ref().map(|b| gpu.buffer_of(b)),
                "texture": p.texture,
                "color": p.color.map(exact),
                "morph": p.morph.as_ref().map(|m| json!({
                    "rest": m.rest.len(),
                    "targets": m.offsets.iter().map(Vec::len).collect::<Vec<_>>(),
                    "set": m.set,
                })),
            })
        })
        .collect();
    let points: Vec<Json> = mesh
        .points
        .iter()
        .map(|p| json!({ "count": p.count, "buffer": gpu.buffer_of(&p.buffer) }))
        .collect();

    json!({
        "anchor": mesh.anchor.to_array().map(|c| format!("{c:.3}")),
        "primitives": primitives,
        "textures": mesh.textures.iter().map(|t| gpu.image_of(t)).collect::<Vec<_>>(),
        "featureCount": mesh.feature_count,
        "bytes": mesh.bytes,
        "points": points,
        "quantization": mesh.quantization.map(|q| q.to_array().map(exact)),
    })
}

/// A 3D tile uploaded for `formats`, its images compressed or not
fn tile(file: &str, formats: BlockFormats, compress: bool) -> Json {
    let gpu = Recording::new(formats);
    let mesh = decoded(file);
    let images = mesh_images(&gpu, &mesh, compress);
    let features = mesh.properties.as_ref().map_or(0, |p| p.features.len());
    let mut uploaded = UploadedMesh::of_quantized(&gpu, (mesh.anchor, &mesh.primitives), images, features);

    // As the engine adds them (`isard_engine::tiles3d::tile_mesh`)
    for points in &mesh.points {
        uploaded.add_points(
            &gpu,
            &isard_graphic_engine::renderer::meshes::vertices::points::of_points(points),
        );
    }

    summary(&gpu, &uploaded)
}

/// A model uploaded, its images as decoded (RGBA8 mipmapped)
fn model(file: &str) -> Json {
    let gpu = Recording::new(DESKTOP);
    let mesh = decoded(file);
    let images = mesh_images(&gpu, &mesh, false);
    let features = mesh.properties.as_ref().map_or(0, |p| p.features.len());
    let uploaded = UploadedMesh::of_primitives(&gpu, (mesh.anchor, &mesh.primitives), images, features);

    summary(&gpu, &uploaded)
}

/// A decoded image of `size` uploaded for `formats`
fn image(size: (u32, u32), opaque: bool, compress: bool, formats: BlockFormats) -> Json {
    let gpu = Recording::new(formats);

    match images::decoded(&gpu, &rgba(size, opaque), size, compress) {
        Ok((image, bytes)) => json!({ "image": gpu.image_of(&image), "bytes": bytes }),
        Err(e) => json!({ "error": e }),
    }
}

fn cases() -> Json {
    json!({
        "tile: Lille b3dm, images compressed on a desktop": tile("lille_L11_00.b3dm", DESKTOP, true),
        "tile: Lille b3dm, images compressed on a phone": tile("lille_L11_00.b3dm", PHONE, true),
        "tile: Lille b3dm, images not compressed": tile("lille_L11_00.b3dm", DESKTOP, false),
        "tile: Lille glb, quantized": tile("lille_q.glb", DESKTOP, true),
        "tile: Lille glb, Draco": tile("lille_draco.glb", DESKTOP, true),
        "tile: Lille glb, KTX2 on a desktop": tile("lille_ktx2.glb", DESKTOP, true),
        "tile: Lille glb, KTX2 on a phone": tile("lille_ktx2.glb", PHONE, true),
        "tile: Lille glb, KTX2 without compressed formats": tile("lille_ktx2.glb", NONE, true),
        "tile: instanced boxes, a feature each": tile("instancedWithBatchTable.i3dm", DESKTOP, true),
        "tile: composite": tile("composite.cmpt", DESKTOP, true),
        "tile: point cloud, RGB": tile("pointCloudRGB.pnts", DESKTOP, true),
        "tile: point cloud, normals": tile("pointCloudNormals.pnts", DESKTOP, true),
        "model: a cube of morph targets": model("ge/AnimatedMorphCube.glb"),
        "model: a skin": model("ge/RiggedSimple.glb"),
        "model: a textured box": model("ge/BoxTextured.glb"),
        "model: primitive modes": model("ge/MeshPrimitiveModes.glb"),
        "image: opaque, compressed on a desktop": image((64, 32), true, true, DESKTOP),
        "image: opaque, compressed on a phone": image((64, 32), true, true, PHONE),
        "image: opaque, no compressed format": image((64, 32), true, true, NONE),
        "image: translucent, compression asked": image((64, 32), false, true, DESKTOP),
        "image: opaque, sides not multiples of 4": image((30, 18), true, true, DESKTOP),
        "image: opaque, not compressed": image((64, 32), true, false, DESKTOP),
    })
}

#[test]
fn the_uploads_are_the_ones_recorded() {
    let path = format!("{}/tests/fixtures/mesh-uploads.json", root());
    let cases = cases();

    if std::env::var_os("ISARD_RECORD_UPLOADS").is_some() {
        let text = serde_json::to_string_pretty(&json!({ "cases": cases })).expect("JSON");

        std::fs::write(&path, text + "\n").expect("fixture written");
    }

    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let recorded = fixture["cases"].as_object().expect("cases");

    assert_eq!(recorded.len(), cases.as_object().map_or(0, serde_json::Map::len));
    for (name, recorded) in recorded {
        assert!(
            &cases[name] == recorded,
            "{name}: the uploads differ from the ones recorded"
        );
    }
}
