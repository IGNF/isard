//! Decoded meshes on the GPU, without knowing what a map is: a primitive as decoded, ready to upload
//! (`ReadyPrimitive`: its vertices x, y, z, u, v in f32 or quantized in a 3D tile's box, its indices in 16 bits where
//! they fit, the feature or the skin of each vertex, its base color, its morph targets), uploaded into the buffers its
//! draws name (`UploadedPrimitive`); a mesh's primitives, its images (each a texture of the memory, shared by the
//! primitives using it, made by `images`), its points (`UploadedPoints`), all about one anchor (`UploadedMesh`).
//!
//! Made from a mesh decoded on this thread, its vertices in f32 with its skins and morph targets
//! (`UploadedMesh::of_primitives`) or quantized in a box, at rest (`UploadedMesh::of_quantized`), or primitive by
//! primitive from the arrays a decoding worker delivers (`UploadedMesh::upload`). The vertices' layouts are
//! `vertices`' (a point's: `vertices::points`).

pub mod vertices;

use super::draw::PICK_ID_MAX;
use crate::formats::gltf::Primitive;
use glam::DVec3;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Image, Wrap};
use vertices::Quantization;

/// A primitive as decoded, ready to upload: its buffers as bytes
pub struct ReadyPrimitive<'a> {
    /// Its vertices: x, y, z, u, v in f32 (`vertices::interleaved`), or quantized (`Quantization::quantized`)
    pub vertices: &'a [u8],
    /// Its indices, 16 bits each if `short`, else 32
    pub indices: &'a [u8],
    /// Its indices are 16 bits
    pub short: bool,
    /// The feature of each vertex (f32), when the mesh has features
    pub features: Option<&'a [u8]>,
    /// The skin of its vertices (`vertices::skin`), in a model with animations
    pub skin: Option<&'a [u8]>,
    /// The mesh's texture it reads (`UploadedMesh::add_texture`)
    pub texture: Option<usize>,
    /// How its texture is read past its edges, along u and v
    pub wrap: [Wrap; 2],
    /// Its material's base color, sRGB-encoded (`gltf::Primitive::color`)
    pub color: [f32; 4],
    /// Its morph targets, in a model whose clips move their weights
    pub morph: Option<Morph>,
}

/// The morph targets of a primitive: its vertices at rest (x, y, z, u, v, as its buffer holds them), its targets'
/// offsets (x, y, z a vertex), its set of weights in the rig, and the weights its vertices were blended at
pub struct Morph {
    /// Its vertices at rest
    pub rest: Vec<f32>,
    /// Each target's offsets
    pub offsets: Vec<Vec<f32>>,
    /// Its set of weights in the rig
    pub set: usize,
    /// The weights its vertices were last blended at
    pub blended: Vec<f32>,
}

impl Morph {
    /// From the offsets of all the targets, one after the other (`vertices::morph_offsets`), of a primitive of
    /// vertices `rest`; None when they are not whole targets
    #[must_use]
    pub fn new(rest: Vec<f32>, offsets: &[f32], set: usize) -> Option<Self> {
        let target = rest.len() / 5 * 3;

        (target > 0 && offsets.len().is_multiple_of(target)).then(|| Self {
            offsets: offsets.chunks(target).map(<[f32]>::to_vec).collect(),
            rest,
            set,
            blended: Vec::new(),
        })
    }
}

/// A primitive's buffers on the GPU
pub struct UploadedPrimitive {
    /// Its vertices (x, y, z, u, v)
    pub vertices: Buffer,
    /// Its indices
    pub indices: Buffer,
    /// Its indices are 16 bits
    pub short: bool,
    /// Index count
    pub count: u32,
    /// The feature of each vertex
    pub features: Option<Buffer>,
    /// The skin of its vertices
    pub skin: Option<Buffer>,
    /// One of the mesh's `textures`
    pub texture: Option<usize>,
    /// How its texture is read past its edges, along u and v
    pub wrap: [Wrap; 2],
    /// Base color of its material, sRGB-encoded (`gltf::Primitive::color`)
    pub color: [f32; 4],
    /// Its morph targets
    pub morph: Option<Morph>,
}

/// Points on the GPU (`Material::TilePoints`' vertices, a quad each)
pub struct UploadedPoints {
    /// Their vertices
    pub buffer: Buffer,
    /// How many
    pub count: u32,
}

/// A decoded mesh on the GPU: its primitives about `anchor` (ECEF), their textures, its features' count; a 3D tile's
/// points, and the box its vertices are quantized in
pub struct UploadedMesh {
    /// Where its vertices are about (ECEF)
    pub anchor: DVec3,
    /// Its primitives
    pub primitives: Vec<UploadedPrimitive>,
    /// Their textures
    pub textures: Vec<Image>,
    /// One past the highest feature of its vertices
    pub feature_count: u32,
    /// Its bytes in the GPU's memory
    pub bytes: usize,
    /// Its points (a 3D tile's `.pnts`, glTF points)
    pub points: Vec<UploadedPoints>,
    /// The box and range its primitives' vertices are quantized in (a 3D tile's), None in f32 (a model's)
    pub quantization: Option<Quantization>,
}

impl UploadedMesh {
    /// An empty mesh about `anchor`
    #[must_use]
    pub const fn new(anchor: DVec3) -> Self {
        Self {
            anchor,
            primitives: Vec::new(),
            textures: Vec::new(),
            feature_count: 0,
            bytes: 0,
            points: Vec::new(),
            quantization: None,
        }
    }

    /// Points written into `gpu`'s memory (`Material::TilePoints`' vertices); none of an empty array (a buffer of no
    /// bytes cannot be bound)
    pub fn add_points(&mut self, gpu: &dyn Gpu, bytes: &[u8]) {
        let stride = super::draw::Material::TilePoints.vertices().buffers[0].stride as usize;
        let count = bytes.len() / stride;

        if count == 0 {
            return;
        }
        self.bytes += bytes.len();
        self.points.push(UploadedPoints {
            buffer: gpu.buffer(BufferUse::Vertices, &bytes[..count * stride]),
            count: count as u32,
        });
    }

    /// A texture its primitives may read (`images`), of `bytes` in the GPU's memory: its number
    pub fn add_texture(&mut self, image: Image, bytes: usize) -> usize {
        self.textures.push(image);
        self.bytes += bytes;

        self.textures.len() - 1
    }

    /// `ready` written into `gpu`'s memory (its vertices writable where morph targets move them)
    pub fn upload(&mut self, gpu: &dyn Gpu, ready: ReadyPrimitive) {
        let count = ready.indices.len() / if ready.short { 2 } else { 4 };
        let usage = if ready.morph.is_some() {
            BufferUse::Instances
        } else {
            BufferUse::Vertices
        };

        // Read without their alignment: bytes copied from a worker's arrays are aligned to one
        if let Some(features) = ready.features {
            let floats = features.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b));

            self.feature_count = self.feature_count.max(feature_bound(floats));
        }
        self.bytes += ready.vertices.len()
            + ready.indices.len()
            + ready.features.map_or(0, <[u8]>::len)
            + ready.skin.map_or(0, <[u8]>::len);
        self.primitives.push(UploadedPrimitive {
            vertices: gpu.buffer(usage, ready.vertices),
            indices: gpu.buffer(BufferUse::Indices, ready.indices),
            short: ready.short,
            count: count as u32,
            features: ready.features.map(|f| gpu.buffer(BufferUse::Vertices, f)),
            skin: ready.skin.map(|s| gpu.buffer(BufferUse::Vertices, s)),
            texture: ready.texture,
            wrap: ready.wrap,
            color: ready.color,
            morph: ready.morph,
        });
    }

    /// A mesh decoded on this thread written into `gpu`'s memory, its vertices in f32, with its skins and morph
    /// targets (what a model needs): its `primitives` about `anchor`, its `textures` (one per image of the decoded
    /// mesh, none where it could not be made, and their bytes in the GPU's memory), the features its properties list
    #[must_use]
    pub fn of_primitives(
        gpu: &dyn Gpu,
        (anchor, primitives): (DVec3, &[Primitive]),
        textures: Vec<Option<(Image, usize)>>,
        listed_features: usize,
    ) -> Self {
        let mut made = Self::new(anchor);
        let textures = made.add_textures(textures);

        for primitive in primitives {
            let interleaved = vertices::interleaved(primitive);
            let short = vertices::short_indices(&primitive.indices, primitive.positions.len() / 3);
            let skin = vertices::skin(primitive);
            let morph = primitive.morph.as_ref().and_then(|m| {
                let offsets = vertices::morph_offsets(primitive.positions.len(), m);

                Morph::new(interleaved.clone(), &offsets, m.set as usize)
            });

            made.upload(
                gpu,
                ReadyPrimitive {
                    vertices: bytemuck::cast_slice(&interleaved),
                    indices: indices_bytes(primitive, short.as_deref()),
                    short: short.is_some(),
                    features: primitive.features.as_deref().map(bytemuck::cast_slice),
                    skin: skin.as_deref(),
                    texture: primitive.image.and_then(|i| textures.get(i).copied().flatten()),
                    wrap: primitive.wrap,
                    color: primitive.color,
                    morph,
                },
            );
        }
        made.count_listed(listed_features);

        made
    }

    /// A mesh decoded on this thread written into `gpu`'s memory, drawn at rest (what a 3D tile needs): its
    /// `primitives` about `anchor`, their vertices quantized in 12 bytes each in their box (`Quantization`), its
    /// `textures` (one per image of the decoded mesh, none where it could not be made, and their bytes in the GPU's
    /// memory), the features its properties list. Its points are added after (`add_points`)
    #[must_use]
    pub fn of_quantized(
        gpu: &dyn Gpu,
        (anchor, primitives): (DVec3, &[Primitive]),
        textures: Vec<Option<(Image, usize)>>,
        listed_features: usize,
    ) -> Self {
        let mut made = Self::new(anchor);
        let quantization = Quantization::of(primitives);
        let textures = made.add_textures(textures);

        for primitive in primitives {
            let quantized = quantization.quantized(primitive);
            let short = vertices::short_indices(&primitive.indices, primitive.positions.len() / 3);

            made.upload(
                gpu,
                ReadyPrimitive {
                    vertices: bytemuck::cast_slice(&quantized),
                    indices: indices_bytes(primitive, short.as_deref()),
                    short: short.is_some(),
                    features: primitive.features.as_deref().map(bytemuck::cast_slice),
                    skin: None,
                    texture: primitive.image.and_then(|i| textures.get(i).copied().flatten()),
                    wrap: primitive.wrap,
                    color: [1.0; 4],
                    morph: None,
                },
            );
        }
        made.count_listed(listed_features);
        made.quantization = Some(quantization);

        made
    }

    /// The features its properties list counted, those no vertex has too, up to the identifiers there are: a file may
    /// say any number, and each takes its place in the features' table
    fn count_listed(&mut self, listed: usize) {
        self.feature_count = self.feature_count.max(listed.min(PICK_ID_MAX as usize) as u32);
    }

    /// The textures of a decoded mesh's images added: each image's texture number, none where it was not made
    fn add_textures(&mut self, textures: Vec<Option<(Image, usize)>>) -> Vec<Option<usize>> {
        textures
            .into_iter()
            .map(|texture| texture.map(|(image, bytes)| self.add_texture(image, bytes)))
            .collect()
    }
}

/// A primitive's indices as bytes: in 16 bits where they fit (`short`), else its own 32
fn indices_bytes<'a>(primitive: &'a Primitive, short: Option<&'a [u16]>) -> &'a [u8] {
    match short {
        Some(short) => bytemuck::cast_slice(short),
        None => bytemuck::cast_slice(&primitive.indices),
    }
}

/// One past the highest feature of a primitive's vertices, within what the picking pass can number
fn feature_bound(features: impl IntoIterator<Item = f32>) -> u32 {
    features
        .into_iter()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .fold(0.0f32, f32::max)
        .min((PICK_ID_MAX - 1) as f32) as u32
        + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    #[test]
    fn morph_targets_are_whole_targets_of_the_vertices() {
        let rest = vec![0.0; 2 * 5];

        assert_eq!(
            Morph::new(rest.clone(), &[0.0; 12], 1).map(|m| m.offsets.len()),
            Some(2)
        );
        assert!(Morph::new(rest, &[0.0; 7], 1).is_none());
        assert!(Morph::new(Vec::new(), &[], 0).is_none());
    }

    #[test]
    fn the_feature_count_is_one_past_the_highest_feature() {
        assert_eq!(feature_bound([0.0, 4.0, f32::NAN, -2.0]), 5);
        assert_eq!(feature_bound([]), 1);
    }

    #[test]
    fn the_features_a_file_lists_are_at_most_the_identifiers() {
        let of = |listed| UploadedMesh::of_quantized(&Numbers::default(), (DVec3::ZERO, &[]), Vec::new(), listed);

        assert_eq!(of(12).feature_count, 12);
        assert_eq!(of((1 << 31) + 1).feature_count, PICK_ID_MAX);
    }

    #[test]
    fn a_primitive_uploaded_counts_its_indices_and_bytes() {
        let gpu = Numbers::default();
        let mut mesh = UploadedMesh::new(DVec3::ZERO);
        let features = 3.0f32.to_le_bytes();

        mesh.upload(
            &gpu,
            ReadyPrimitive {
                vertices: &[0; 20],
                indices: &[0; 12],
                short: true,
                features: Some(&features),
                skin: None,
                texture: None,
                wrap: Default::default(),
                color: [1.0; 4],
                morph: None,
            },
        );
        mesh.add_points(&gpu, &[]);

        assert_eq!(mesh.primitives[0].count, 6);
        assert_eq!(mesh.feature_count, 4);
        assert_eq!(mesh.bytes, 36);
        assert!(mesh.points.is_empty());
    }
}
