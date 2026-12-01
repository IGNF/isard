//! A decoded glTF mesh in the GPU's memory, without a GPU: its primitives' buffers (vertices x, y, z, u, v, or
//! quantized in a 3D tile's box; indices of 16 bits where they fit; the feature or the skin of each vertex), their
//! images (each a texture of the memory, shared by the primitives using it), their base colors and morph targets; a 3D
//! tile's points. A model's file once loaded (`models`), a 3D tile's content (`tiles3d`); made from a mesh decoded on
//! this thread (`Mesh::of_decoded`), or from the arrays a decoding worker delivers (`Mesh::add`).

use glam::DVec3;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Image};
use tiles3d::vertices::Quantization;

/// A primitive's bytes as decoded: what `Mesh::add` puts in the GPU's memory
pub struct PrimitiveBytes<'a> {
    /// Interleaved x, y, z, u, v (f32)
    pub vertices: &'a [u8],
    /// Its indices, 16 bits each if `short`, else 32
    pub indices: &'a [u8],
    /// Its indices are 16 bits
    pub short: bool,
    /// The feature of each vertex (f32), when the mesh has features
    pub features: Option<&'a [u8]>,
    /// The skin of its vertices (`tiles3d::vertices::skin`), in a model with animations
    pub skin: Option<&'a [u8]>,
    /// The mesh's texture it reads (`Mesh::add_texture`)
    pub texture: Option<usize>,
    /// Its material's base color factor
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
    /// From the offsets of all the targets, one after the other (`tiles3d::vertices::morph_offsets`), of a primitive of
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

/// A primitive in the GPU's memory
pub struct Primitive {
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
    /// Base color factor of its material
    pub color: [f32; 4],
    /// Its morph targets
    pub morph: Option<Morph>,
}

/// Points in the GPU's memory (`lidar::points::STRIDE` bytes each, a quad each: `Material::TilePoints`)
pub struct Points {
    /// Their vertices
    pub buffer: Buffer,
    /// How many
    pub count: u32,
}

/// A decoded mesh in the GPU's memory: its primitives about `anchor` (ECEF), their textures, its features' count; a
/// 3D tile's points, and the box its vertices are quantized in
pub struct Mesh {
    /// Where its vertices are about (ECEF)
    pub anchor: DVec3,
    /// Its primitives
    pub primitives: Vec<Primitive>,
    /// Their textures
    pub textures: Vec<Image>,
    /// One past the highest feature of its vertices
    pub feature_count: u32,
    /// Its bytes in the GPU's memory
    pub bytes: usize,
    /// Its points (a 3D tile's `.pnts`, glTF points)
    pub points: Vec<Points>,
    /// The box and range its primitives' vertices are quantized in (a 3D tile's), None in f32 (a model's)
    pub quantization: Option<Quantization>,
}

impl Mesh {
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

    /// Points put in `gpu`'s memory (`lidar::points::STRIDE` bytes each); none of an empty array (a buffer of no bytes
    /// cannot be bound)
    pub fn add_points(&mut self, gpu: &dyn Gpu, bytes: &[u8]) {
        let stride = isard_graphic_engine::renderer::draw::Material::TilePoints
            .vertices()
            .buffers[0]
            .stride as usize;
        let count = bytes.len() / stride;

        if count == 0 {
            return;
        }
        self.bytes += bytes.len();
        self.points.push(Points {
            buffer: gpu.buffer(BufferUse::Vertices, &bytes[..count * stride]),
            count: count as u32,
        });
    }

    /// A texture its primitives may read: its number
    pub fn add_texture(&mut self, image: Image, bytes: usize) -> usize {
        self.textures.push(image);
        self.bytes += bytes;

        self.textures.len() - 1
    }

    /// A primitive put in `gpu`'s memory (its vertices writable where morph targets move them)
    pub fn add(&mut self, gpu: &dyn Gpu, bytes: PrimitiveBytes) {
        let count = bytes.indices.len() / if bytes.short { 2 } else { 4 };
        let usage = if bytes.morph.is_some() {
            BufferUse::Instances
        } else {
            BufferUse::Vertices
        };

        // Read without their alignment: bytes copied from a worker's arrays are aligned to one
        if let Some(features) = bytes.features {
            let floats = features.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b));

            self.feature_count = self.feature_count.max(feature_bound(floats));
        }
        self.bytes += bytes.vertices.len()
            + bytes.indices.len()
            + bytes.features.map_or(0, <[u8]>::len)
            + bytes.skin.map_or(0, <[u8]>::len);
        self.primitives.push(Primitive {
            vertices: gpu.buffer(usage, bytes.vertices),
            indices: gpu.buffer(BufferUse::Indices, bytes.indices),
            short: bytes.short,
            count: count as u32,
            features: bytes.features.map(|f| gpu.buffer(BufferUse::Vertices, f)),
            skin: bytes.skin.map(|s| gpu.buffer(BufferUse::Vertices, s)),
            texture: bytes.texture,
            color: bytes.color,
            morph: bytes.morph,
        });
    }

    /// A mesh decoded on this thread in `gpu`'s memory, its vertices in f32 (a model's), with its images made (one per
    /// `tiles3d::decode::Mesh::images`, none where it could not be read, and their bytes in the GPU's memory)
    #[must_use]
    pub fn of_decoded(gpu: &dyn Gpu, mesh: &tiles3d::decode::Mesh, images: Vec<Option<(Image, usize)>>) -> Self {
        let mut made = Self::new(mesh.anchor);
        let textures: Vec<Option<usize>> = images
            .into_iter()
            .map(|image| image.map(|(image, bytes)| made.add_texture(image, bytes)))
            .collect();

        for primitive in &mesh.primitives {
            let vertices = tiles3d::vertices::interleaved(primitive);
            let short = tiles3d::vertices::short_indices(&primitive.indices, primitive.positions.len() / 3);
            let indices: &[u8] = match &short {
                Some(short) => bytemuck::cast_slice(short),
                None => bytemuck::cast_slice(&primitive.indices),
            };
            let skin = tiles3d::vertices::skin(primitive);
            let morph = primitive.morph.as_ref().and_then(|m| {
                let offsets = tiles3d::vertices::morph_offsets(primitive.positions.len(), m);

                Morph::new(vertices.clone(), &offsets, m.set as usize)
            });

            made.add(
                gpu,
                PrimitiveBytes {
                    vertices: bytemuck::cast_slice(&vertices),
                    indices,
                    short: short.is_some(),
                    features: primitive.features.as_deref().map(bytemuck::cast_slice),
                    skin: skin.as_deref(),
                    texture: primitive.image.and_then(|i| textures.get(i).copied().flatten()),
                    color: primitive.color,
                    morph,
                },
            );
        }
        if let Some(properties) = &mesh.properties {
            made.feature_count = made.feature_count.max(properties.features.len() as u32);
        }

        made
    }

    /// A 3D tile decoded on this thread in `gpu`'s memory: its vertices quantized in 12 bytes each in the tile's box
    /// (`Quantization`), its points, with its images made (one per `tiles3d::decode::Mesh::images`, none where it could
    /// not be read, and their bytes in the GPU's memory); drawn at rest
    #[must_use]
    pub fn of_tile(gpu: &dyn Gpu, mesh: &tiles3d::decode::Mesh, images: Vec<Option<(Image, usize)>>) -> Self {
        let mut made = Self::new(mesh.anchor);
        let quantization = Quantization::of(&mesh.primitives);
        let textures: Vec<Option<usize>> = images
            .into_iter()
            .map(|image| image.map(|(image, bytes)| made.add_texture(image, bytes)))
            .collect();

        for primitive in &mesh.primitives {
            let vertices = quantization.quantized(primitive);
            let short = tiles3d::vertices::short_indices(&primitive.indices, primitive.positions.len() / 3);
            let indices: &[u8] = match &short {
                Some(short) => bytemuck::cast_slice(short),
                None => bytemuck::cast_slice(&primitive.indices),
            };

            made.add(
                gpu,
                PrimitiveBytes {
                    vertices: bytemuck::cast_slice(&vertices),
                    indices,
                    short: short.is_some(),
                    features: primitive.features.as_deref().map(bytemuck::cast_slice),
                    skin: None,
                    texture: primitive.image.and_then(|i| textures.get(i).copied().flatten()),
                    color: [1.0; 4],
                    morph: None,
                },
            );
        }
        if let Some(properties) = &mesh.properties {
            made.feature_count = made.feature_count.max(properties.features.len() as u32);
        }
        for points in &mesh.points {
            made.add_points(gpu, &tiles3d::vertices::points(points));
        }
        made.quantization = Some(quantization);

        made
    }

    /// The farthest its vertices reach from its foot, metres at scale 1 (positions about `anchor`)
    #[must_use]
    pub fn reach(anchor: DVec3, positions: impl Iterator<Item = [f32; 3]>) -> f64 {
        positions
            .map(|[x, y, z]| (anchor + DVec3::new(f64::from(x), f64::from(y), f64::from(z))).length())
            .filter(|d| d.is_finite())
            .fold(0.0, f64::max)
    }
}

/// One past the highest feature of a primitive's vertices
fn feature_bound(features: impl IntoIterator<Item = f32>) -> u32 {
    features
        .into_iter()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .fold(0.0f32, f32::max)
        .min(16_000_000.0) as u32
        + 1
}
