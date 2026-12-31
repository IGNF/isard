//! Draco-compressed geometry (`KHR_draco_mesh_compression`, and the 3D Tiles point clouds'
//! `3DTILES_draco_point_compression`): what a glTF or a point cloud asks a Draco decoder (`Request`), what the decoder
//! gives back (`Geometry`), and the decoder itself in Rust (feature `draco`, `draco-core`), one for the native engine
//! and the decoding workers' Draco module alike. A request's attributes read as f32 for every point, as
//! `GetAttributeDataArrayForAllPoints` gives them; a mesh's triangles as `GetTrianglesUInt32Array`.

#[cfg(feature = "draco")]
use draco_core::{DataType, DecodeLimits, DecoderBuffer, Mesh, MeshDecoder, PointCloud, PointCloudDecoder};
#[cfg(feature = "draco")]
use isard_data::bounds::{self, MAX_DECODED_BYTES};

/// Bytes of a vertex's position, and of a triangle's indices, as a `Geometry` holds them
#[cfg(feature = "draco")]
const TRIPLE_BYTES: usize = 12;

/// A Draco-compressed primitive of a glTF, or the points of a point cloud (its mesh and primitive 0), for a Draco
/// decoder
pub struct Request {
    /// Index of the glTF mesh (0 for a point cloud)
    pub mesh: usize,
    /// Index of the primitive in that mesh (0 for a point cloud)
    pub primitive: usize,
    /// The compressed geometry
    pub data: Vec<u8>,
    /// Draco attribute id of the positions
    pub position: u32,
    /// Draco attribute id of the texture coordinates (triangles only), None without
    pub uv: Option<u32>,
    /// Draco attribute id of the colors (points only), None without
    pub color: Option<u32>,
    /// Draco attribute id of the normals (points only), None without
    pub normal: Option<u32>,
    /// Points (no triangles)
    pub points: bool,
}

/// What a Draco decoder returns for a request: positions, uv, colors and normals as stored (before the node
/// transforms), triangles (none for points)
#[derive(Default)]
pub struct Geometry {
    /// The `Request::mesh` it answers
    pub mesh: usize,
    /// The `Request::primitive` it answers
    pub primitive: usize,
    /// x, y, z per vertex, in the primitive's own frame
    pub positions: Vec<f32>,
    /// u, v per vertex, empty without
    pub uvs: Vec<f32>,
    /// Triangles, three vertex indices each (empty for points)
    pub indices: Vec<u32>,
    /// Three or four per point, from 0 to 1
    pub colors: Vec<f32>,
    /// x, y, z per point, empty without
    pub normals: Vec<f32>,
}

#[cfg(feature = "draco")]
impl Geometry {
    /// The bytes its lists take
    fn bytes(&self) -> usize {
        let values =
            self.positions.len() + self.uvs.len() + self.indices.len() + self.colors.len() + self.normals.len();

        values * size_of::<f32>()
    }
}

/// The geometry of a Draco request (`gltf::Gltf::draco_requests`)
///
/// # Errors
///
/// The stream cannot be decoded, decodes into more than `MAX_DECODED_BYTES`, or an attribute the request names is not
/// in it
#[cfg(feature = "draco")]
pub fn decode(request: &Request) -> Result<Geometry, String> {
    decode_within(request, MAX_DECODED_BYTES)
}

/// The geometries of all the Draco requests of a file, `MAX_DECODED_BYTES` for them together: a stream can be named by
/// any number of primitives
///
/// # Errors
///
/// `decode`'s, for the first request that has one
#[cfg(feature = "draco")]
pub fn decode_all(requests: &[Request]) -> Result<Vec<Geometry>, String> {
    let mut left = MAX_DECODED_BYTES;

    requests
        .iter()
        .map(|request| {
            let geometry = decode_within(request, left)?;

            left = left.saturating_sub(geometry.bytes());

            Ok(geometry)
        })
        .collect()
}

/// `decode`, into `bytes` at most. The stream's size does not bound it: equal values take next to no bytes, whatever
/// their count, so that a stream of a few hundred bytes can hold millions of points
#[cfg(feature = "draco")]
fn decode_within(request: &Request, bytes: usize) -> Result<Geometry, String> {
    let triples = (bytes / TRIPLE_BYTES) as u64;
    let limits = DecodeLimits::default()
        .with_max_points(triples)
        .with_max_faces(triples)
        .with_max_decoded_bytes(bytes as u64);
    let mut stream = DecoderBuffer::new(&request.data).with_limits(limits);
    let draco = |e: draco_core::DracoError| format!("Draco: {e}");

    if request.points {
        let mut cloud = PointCloud::new();

        PointCloudDecoder::new()
            .decode(&mut stream, &mut cloud)
            .map_err(draco)?;

        return Ok(Geometry {
            mesh: request.mesh,
            primitive: request.primitive,
            positions: floats(&cloud, request.position)?,
            colors: request
                .color
                .map(|id| colors(&cloud, id))
                .transpose()?
                .unwrap_or_default(),
            normals: request
                .normal
                .map(|id| floats(&cloud, id))
                .transpose()?
                .unwrap_or_default(),
            ..Geometry::default()
        });
    }

    let mut mesh = Mesh::new();

    MeshDecoder::new().decode(&mut stream, &mut mesh).map_err(draco)?;

    Ok(Geometry {
        mesh: request.mesh,
        primitive: request.primitive,
        positions: floats(&mesh, request.position)?,
        uvs: request.uv.map(|id| floats(&mesh, id)).transpose()?.unwrap_or_default(),
        indices: mesh.faces().iter().flatten().map(|point| point.0).collect(),
        ..Geometry::default()
    })
}

/// The attribute of unique id `id`, as f32 for every point. The decoder's limits bound the values it stores, which many
/// points may share: those of all the points are bounded here
#[cfg(feature = "draco")]
fn floats(cloud: &PointCloud, id: u32) -> Result<Vec<f32>, String> {
    let attribute = cloud
        .attribute_by_unique_id(id)
        .ok_or_else(|| format!("Draco: no attribute {id}"))?;

    let (points, components) = (cloud.num_points(), usize::from(attribute.num_components()));

    bounds::decoded_size(&[points, components, size_of::<f32>()]).map_err(|e| format!("Draco: {e}"))?;

    Ok(attribute.read_f32s(points, components))
}

/// The colors of unique id `id`, from 0 to 1 for every point: integers divided by their type's largest
#[cfg(feature = "draco")]
fn colors(cloud: &PointCloud, id: u32) -> Result<Vec<f32>, String> {
    let mut values = floats(cloud, id)?;
    let largest = match cloud
        .attribute_by_unique_id(id)
        .map(draco_core::PointAttribute::data_type)
    {
        Some(DataType::Uint8) => f32::from(u8::MAX),
        Some(DataType::Uint16) => f32::from(u16::MAX),
        _ => return Ok(values),
    };

    for value in &mut values {
        *value /= largest;
    }

    Ok(values)
}

#[cfg(all(test, feature = "draco"))]
mod tests {
    use super::*;
    use crate::formats::gltf::{Gltf, parse_glb};

    #[test]
    fn a_stream_decodes_into_the_bytes_it_is_allowed_and_no_more() {
        let (json, bin) = parse_glb(include_bytes!("../../data/lille_draco.glb")).expect("the test tile");
        let requests = Gltf::new(&json, bin, &[], &[]).draco_requests().expect("its streams");
        let positions = decode(&requests[0]).expect("its geometry").positions.len() * size_of::<f32>();

        assert!(decode_within(&requests[0], 1 << 20).is_ok());
        // Fewer than its positions alone take
        assert!(decode_within(&requests[0], positions / 2).is_err());
    }
}
