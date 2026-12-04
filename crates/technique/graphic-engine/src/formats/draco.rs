//! Draco-compressed geometry (`KHR_draco_mesh_compression`, and the 3D Tiles point clouds'
//! `3DTILES_draco_point_compression`): what a glTF or a point cloud asks a Draco decoder (`Request`), what the decoder
//! gives back (`Geometry`), and the decoder itself in Rust (feature `draco`, `draco-core`), one for the native engine and
//! the decoding workers' Draco module alike. A request's attributes read as f32 for every point, as
//! `GetAttributeDataArrayForAllPoints` gives them; a mesh's triangles as `GetTrianglesUInt32Array`.

#[cfg(feature = "draco")]
use draco_core::{DecoderBuffer, Mesh, MeshDecoder, PointCloud, PointCloudDecoder};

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
    /// Three or four per point
    pub colors: Vec<f32>,
    /// x, y, z per point, empty without
    pub normals: Vec<f32>,
}

/// The geometry of a Draco request (`gltf::Gltf::draco_requests`)
///
/// # Errors
///
/// The stream cannot be decoded, or an attribute it names is not in it
#[cfg(feature = "draco")]
pub fn decode(request: &Request) -> Result<Geometry, String> {
    let draco = |e: draco_core::DracoError| format!("Draco: {e}");

    if request.points {
        let mut cloud = PointCloud::new();

        PointCloudDecoder::new()
            .decode(&mut DecoderBuffer::new(&request.data), &mut cloud)
            .map_err(draco)?;

        return Ok(Geometry {
            mesh: request.mesh,
            primitive: request.primitive,
            positions: floats(&cloud, request.position)?,
            colors: request
                .color
                .map(|id| floats(&cloud, id))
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

    MeshDecoder::new()
        .decode(&mut DecoderBuffer::new(&request.data), &mut mesh)
        .map_err(draco)?;

    Ok(Geometry {
        mesh: request.mesh,
        primitive: request.primitive,
        positions: floats(&mesh, request.position)?,
        uvs: request.uv.map(|id| floats(&mesh, id)).transpose()?.unwrap_or_default(),
        indices: mesh.faces().iter().flatten().map(|point| point.0).collect(),
        ..Geometry::default()
    })
}

/// The attribute of unique id `id`, as f32 for every point
#[cfg(feature = "draco")]
fn floats(cloud: &PointCloud, id: u32) -> Result<Vec<f32>, String> {
    let attribute = cloud
        .attribute_by_unique_id(id)
        .ok_or_else(|| format!("Draco: no attribute {id}"))?;

    Ok(attribute.read_f32s(cloud.num_points(), usize::from(attribute.num_components())))
}
