//! Draco geometry decoded in Rust (feature `draco`, `draco-core`): by the native engine and by the decoding workers'
//! Draco module alike, a single decoder. A tile decoded entirely here (feature `native`): its Draco geometry, its SPZ
//! streams inflated as the browser inflates them. A request's attributes read as f32 for every point, as
//! `GetAttributeDataArrayForAllPoints` gives them; a mesh's triangles as `GetTrianglesUInt32Array`.

use super::{DracoGeometry, DracoRequest};
use draco_core::{DecoderBuffer, Mesh, MeshDecoder, PointCloud, PointCloudDecoder};

/// The geometry of a Draco request (`draco_requests`)
///
/// # Errors
///
/// The stream cannot be decoded, or an attribute it names is not in it
pub fn decode_draco(request: &DracoRequest) -> Result<DracoGeometry, String> {
    let draco = |e: draco_core::DracoError| format!("Draco: {e}");

    if request.points {
        let mut cloud = PointCloud::new();

        PointCloudDecoder::new()
            .decode(&mut DecoderBuffer::new(&request.data), &mut cloud)
            .map_err(draco)?;

        return Ok(DracoGeometry {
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
            ..DracoGeometry::default()
        });
    }

    let mut mesh = Mesh::new();

    MeshDecoder::new()
        .decode(&mut DecoderBuffer::new(&request.data), &mut mesh)
        .map_err(draco)?;

    Ok(DracoGeometry {
        mesh: request.mesh,
        primitive: request.primitive,
        positions: floats(&mesh, request.position)?,
        uvs: request.uv.map(|id| floats(&mesh, id)).transpose()?.unwrap_or_default(),
        indices: mesh.faces().iter().flatten().map(|point| point.0).collect(),
        ..DracoGeometry::default()
    })
}

/// The attribute of unique id `id`, as f32 for every point
fn floats(cloud: &PointCloud, id: u32) -> Result<Vec<f32>, String> {
    let attribute = cloud
        .attribute_by_unique_id(id)
        .ok_or_else(|| format!("Draco: no attribute {id}"))?;

    Ok(attribute.read_f32s(cloud.num_points(), usize::from(attribute.num_components())))
}

#[cfg(feature = "native")]
/// A tile decoded entirely here, as the page's decoding workers decode it: its Draco geometry by `decode_draco`, its
/// SPZ streams inflated (gzip), then `decode::decode`
///
/// # Errors
///
/// As `decode`, and a Draco or SPZ stream that cannot be decoded
pub fn decode_here(bytes: &[u8], transform: &glam::DMat4, y_up: bool) -> Result<super::Mesh, String> {
    let geometry = super::draco_requests(bytes)?
        .iter()
        .map(decode_draco)
        .collect::<Result<Vec<_>, _>>()?;
    let spz = super::spz_requests(bytes)?
        .into_iter()
        .map(|stream| {
            let mut bytes = Vec::new();

            std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(stream.bytes.as_slice()), &mut bytes)
                .map_err(|e| format!("SPZ: {e}"))?;

            Ok(super::Inflated {
                view: stream.view,
                bytes,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    super::decode(bytes, transform, y_up, &geometry, &spz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DMat4, DVec3};

    /// The Lille tile compressed by gltf-pipeline, its Draco decoded here: as many triangles as the original, its
    /// texture coordinates kept, its extent within Draco's quantization of the original's
    #[test]
    #[cfg(feature = "native")]
    fn a_draco_tile_decodes_like_the_original() {
        let original = super::super::decode(
            include_bytes!("../../data/lille_L11_00.b3dm"),
            &DMat4::IDENTITY,
            true,
            &[],
            &[],
        )
        .unwrap();
        // The glb was extracted from the b3dm without its RTC_CENTER: given back as the tile transform
        let rtc = DMat4::from_translation(DVec3::new(
            4_056_896.270_481_2,
            202_047.449_822_138,
            4_900_910.163_547_64,
        ));
        let mesh = decode_here(include_bytes!("../../../../../crates/technique/graphic-engine/data/lille_draco.glb"), &rtc, true).unwrap();
        let (p, o) = (&mesh.primitives[0], &original.primitives[0]);

        assert_eq!(p.indices.len(), o.indices.len());
        assert!(p.image.is_some());

        let bounds = |positions: &[f32], shift: DVec3| {
            positions
                .as_chunks::<3>()
                .0
                .iter()
                .fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(lo, hi), p| {
                    let v = DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])) + shift;

                    (lo.min(v), hi.max(v))
                })
        };
        let (a, b) = (
            bounds(&p.positions, mesh.anchor - original.anchor),
            bounds(&o.positions, DVec3::ZERO),
        );

        // gltf-pipeline's 14-bit quantization of a tile 8 km across: a step of about half a metre
        let step = (b.1 - b.0).max_element() / f64::from(1 << 14);

        assert!(
            (a.0 - b.0).abs().max_element() < 2.5 * step && (a.1 - b.1).abs().max_element() < 2.5 * step,
            "{a:?} vs {b:?}"
        );
    }

    /// The Draco point cloud of the 3D Tiles samples, decoded here: its 1000 points, their colors and normals
    #[test]
    fn a_draco_point_cloud_decodes() {
        let bytes = include_bytes!("../../data/pointCloudDraco.pnts");
        let geometry = decode_draco(&super::super::draco_requests(bytes).unwrap()[0]).unwrap();

        assert_eq!(geometry.positions.len(), 3000);
        assert_eq!(geometry.colors.len(), 3000);
        assert_eq!(geometry.normals.len(), 3000);

        let mesh = super::super::decode(bytes, &DMat4::IDENTITY, true, &[geometry], &[]).unwrap();

        assert_eq!(mesh.points[0].normals.len(), 1000);
    }
}
