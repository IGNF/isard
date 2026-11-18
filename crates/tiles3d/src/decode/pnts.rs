//! Point Cloud tiles (`.pnts`, 3D Tiles 1.0): the feature table's positions (`POSITION`, or `POSITION_QUANTIZED` in
//! its quantized volume), colors (`RGBA`, `RGB`, `RGB565`, `CONSTANT_RGBA`) and normals (`NORMAL`, oct-encoded
//! `NORMAL_OCT16P`), around `RTC_CENTER`; or the same compressed by Draco (`3DTILES_draco_point_compression`), decoded
//! by the caller. The batch table (per-point properties, `BATCH_ID`) is not read.

use super::gltf::index;
use super::table::{FeatureTable, f32_at};
use super::{DracoGeometry, DracoRequest, Points};
use crate::bytes::slice;
use glam::{DMat4, DVec3};

/// Points a tile may hold: past it, refused before anything is allocated
pub const MAX_POINTS: usize = 1 << 24;

/// A `.pnts`'s feature table: after a 28-byte header, its length `POINTS_LENGTH`
const PNTS: super::table::Kind = super::table::Kind {
    magic: b"pnts",
    header: 28,
    length: "POINTS_LENGTH",
    max: MAX_POINTS,
};

/// A unit normal from its two oct-encoded bytes (`NORMAL_OCT16P`)
#[must_use]
pub fn oct_decode(x: u8, y: u8) -> [f32; 3] {
    let (mut u, mut v) = (f32::from(x) / 255.0 * 2.0 - 1.0, f32::from(y) / 255.0 * 2.0 - 1.0);
    let w = 1.0 - u.abs() - v.abs();

    if w < 0.0 {
        (u, v) = ((1.0 - v.abs()) * u.signum(), (1.0 - u.abs()) * v.signum());
    }

    let n = glam::Vec3::new(u, v, w).normalize_or_zero();

    n.to_array()
}

/// The Draco-compressed points of a `.pnts` (`3DTILES_draco_point_compression`), for the external Draco decoder
pub fn draco_request(bytes: &[u8]) -> Result<Option<DracoRequest>, String> {
    let table = FeatureTable::parse(bytes, PNTS)?;
    let ext = &table.json["extensions"]["3DTILES_draco_point_compression"];

    if !ext.is_object() {
        return Ok(None);
    }

    let offset = index(&ext["byteOffset"]).ok_or("pnts Draco without byteOffset")?;
    let length = index(&ext["byteLength"]).ok_or("pnts Draco without byteLength")?;
    let data = slice(table.binary, offset, length).ok_or("pnts Draco out of the feature table")?;
    let property = |name: &str| ext["properties"][name].as_u64().and_then(|v| u32::try_from(v).ok());

    Ok(Some(DracoRequest {
        mesh: 0,
        primitive: 0,
        data: data.to_vec(),
        position: property("POSITION").ok_or("pnts Draco without POSITION")?,
        uv: None,
        color: property("RGBA").or(property("RGB")),
        normal: property("NORMAL"),
        points: true,
    }))
}

/// The points of a `.pnts` in world coordinates (`transform`), with their colors (white without) and normals (none
/// without); Draco points from `draco`
pub fn decode(bytes: &[u8], transform: &DMat4, draco: &[DracoGeometry]) -> Result<(Vec<DVec3>, Points), String> {
    let table = FeatureTable::parse(bytes, PNTS)?;
    let count = table.count;
    let rtc = table.global::<3>("RTC_CENTER")?.map_or(DVec3::ZERO, DVec3::from);
    let to_world = *transform * DMat4::from_translation(rtc);
    let compressed = table.json["extensions"]["3DTILES_draco_point_compression"].is_object();
    let geometry = if compressed {
        let g = draco
            .iter()
            .find(|g| g.mesh == 0 && g.primitive == 0)
            .ok_or("Draco points not decoded (Draco needs the decoding workers)")?;

        if g.positions.len() != count * 3 {
            return Err("Draco points of a wrong count".into());
        }

        Some(g)
    } else {
        None
    };
    // Positions in the tile's frame
    let local: Vec<DVec3> = if let Some(g) = geometry {
        g.positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| p.map(f64::from).into())
            .collect()
    } else if let Some(b) = table.semantic("POSITION", 12)? {
        b.as_chunks::<12>()
            .0
            .iter()
            .map(|e| {
                DVec3::new(
                    f64::from(f32_at(e, 0)),
                    f64::from(f32_at(e, 4)),
                    f64::from(f32_at(e, 8)),
                )
            })
            .collect()
    } else if let Some(b) = table.semantic("POSITION_QUANTIZED", 6)? {
        let offset = table
            .global::<3>("QUANTIZED_VOLUME_OFFSET")?
            .ok_or("pnts without QUANTIZED_VOLUME_OFFSET")?;
        let scale = table
            .global::<3>("QUANTIZED_VOLUME_SCALE")?
            .ok_or("pnts without QUANTIZED_VOLUME_SCALE")?;
        let (offset, scale) = (DVec3::from(offset), DVec3::from(scale));

        b.as_chunks::<6>()
            .0
            .iter()
            .map(|e| {
                let q = [0, 2, 4].map(|i| f64::from(u16::from_le_bytes([e[i], e[i + 1]])) / 65535.0);

                offset + DVec3::from(q) * scale
            })
            .collect()
    } else {
        return Err("pnts without positions".into());
    };
    let world: Vec<DVec3> = local.iter().map(|&p| to_world.transform_point3(p)).collect();
    let colors = colors(&table, geometry)?;
    let normals = normals(&table, geometry, transform)?;

    Ok((
        world,
        Points {
            positions: Vec::new(),
            colors,
            normals,
        },
    ))
}

/// The colors of the points: per point, else the constant one, else white
fn colors(table: &FeatureTable, geometry: Option<&DracoGeometry>) -> Result<Vec<[u8; 4]>, String> {
    let count = table.count;

    if let Some(g) = geometry.filter(|g| !g.colors.is_empty()) {
        // RGB or RGBA a point, as the glTF points are checked: another count made colors of more or fewer points
        if g.colors.len() != count * 3 && g.colors.len() != count * 4 {
            return Err("Draco colors of a wrong count".into());
        }

        return Ok(float_colors(&g.colors, count));
    }
    if let Some(b) = table.semantic("RGBA", 4)? {
        return Ok(b.as_chunks::<4>().0.to_vec());
    }
    if let Some(b) = table.semantic("RGB", 3)? {
        return Ok(b.as_chunks::<3>().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect());
    }
    if let Some(b) = table.semantic("RGB565", 2)? {
        return Ok(b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&e| {
                let v = u16::from_le_bytes(e);
                let scale = |value: u16, max: u16| (u32::from(value) * 255 / u32::from(max)) as u8;

                [scale(v >> 11, 31), scale((v >> 5) & 63, 63), scale(v & 31, 31), 255]
            })
            .collect());
    }

    let constant = &table.json["CONSTANT_RGBA"];

    if let Some(c) = constant.as_array().filter(|c| c.len() == 4) {
        let c: [u8; 4] = std::array::from_fn(|i| c[i].as_u64().unwrap_or(255).min(255) as u8);

        return Ok(vec![c; count]);
    }

    Ok(vec![[255; 4]; count])
}

/// Colors as floats (a Draco decoder's, a glTF accessor's): three or four per point, 0 to 1 (or 0 to 255 when not
/// normalized)
pub(super) fn float_colors(colors: &[f32], count: usize) -> Vec<[u8; 4]> {
    let components = colors.len().checked_div(count).unwrap_or(3);
    let scale = if colors.iter().any(|&c| c > 1.0) { 1.0 } else { 255.0 };
    let byte = |c: f32| (c * scale).round().clamp(0.0, 255.0) as u8;

    if !(3..=4).contains(&components) {
        return vec![[255; 4]; count];
    }

    colors
        .chunks_exact(components)
        .map(|c| [byte(c[0]), byte(c[1]), byte(c[2]), c.get(3).map_or(255, |&a| byte(a))])
        .collect()
}

/// The unit normals of the points in world axes (the transform's rotation), empty without
fn normals(table: &FeatureTable, geometry: Option<&DracoGeometry>, transform: &DMat4) -> Result<Vec<[f32; 3]>, String> {
    let local: Vec<[f32; 3]> = if let Some(g) = geometry.filter(|g| !g.normals.is_empty()) {
        if g.normals.len() != table.count * 3 {
            return Err("Draco normals of a wrong count".into());
        }

        g.normals.as_chunks::<3>().0.to_vec()
    } else if let Some(b) = table.semantic("NORMAL", 12)? {
        b.as_chunks::<12>()
            .0
            .iter()
            .map(|e| [f32_at(e, 0), f32_at(e, 4), f32_at(e, 8)])
            .collect()
    } else if let Some(b) = table.semantic("NORMAL_OCT16P", 2)? {
        b.as_chunks::<2>().0.iter().map(|&[x, y]| oct_decode(x, y)).collect()
    } else {
        return Ok(Vec::new());
    };

    Ok(local
        .iter()
        .map(|n| {
            transform
                .transform_vector3(DVec3::from(n.map(f64::from)))
                .normalize_or_zero()
                .as_vec3()
                .to_array()
        })
        .collect())
}

#[cfg(test)]
mod tests;
