//! Instanced 3D Model tiles (`.i3dm`, 3D Tiles 1.0): a glTF repeated at its instances' positions (`POSITION`, or
//! `POSITION_QUANTIZED` in its quantized volume, around `RTC_CENTER`), turned by their up and right normals
//! (`NORMAL_UP` / `NORMAL_RIGHT`, or oct-encoded on 16 bits each) or to east-north-up at their place
//! (`EAST_NORTH_UP`), scaled (`SCALE`, `SCALE_NON_UNIFORM`), each a feature of the batch table by its `BATCH_ID`
//! (else its index). The glTF embedded only: one by URL is an error.

use super::container::BatchTable;
use super::table::{FeatureTable, Kind, f32_at};
use glam::{DMat3, DMat4, DVec3};
use isard_graphic_engine::formats::bytes::{slice, trim_padding, u32_at};
use serde_json::Value;

/// Instances a tile may hold: past it, refused before anything is allocated
pub const MAX_INSTANCES: usize = 1 << 20;

const I3DM: Kind = Kind {
    magic: b"i3dm",
    header: 32,
    length: "INSTANCES_LENGTH",
    max: MAX_INSTANCES,
};

/// An i3dm's model and its instances
pub struct Instances<'a> {
    /// The glTF binary
    pub glb: &'a [u8],
    /// Each instance's transform in the tile's frame: its position (`RTC_CENTER` included), rotation and scale
    pub transforms: Vec<DMat4>,
    /// Each instance's feature
    pub features: Vec<u32>,
    /// The batch table's JSON and its length (the features' count)
    pub batch: Option<BatchTable>,
}

/// A unit vector from its oct-encoded u16 pair (`NORMAL_UP_OCT32P`)
fn oct_decode_16(x: u16, y: u16) -> DVec3 {
    let (mut u, mut v) = (f64::from(x) / 65535.0 * 2.0 - 1.0, f64::from(y) / 65535.0 * 2.0 - 1.0);
    let w = 1.0 - u.abs() - v.abs();

    if w < 0.0 {
        (u, v) = ((1.0 - v.abs()) * u.signum(), (1.0 - u.abs()) * v.signum());
    }

    DVec3::new(u, v, w).normalize_or_zero()
}

/// Three f32 at byte `i`
fn vec3_at(b: &[u8], i: usize) -> DVec3 {
    DVec3::new(
        f64::from(f32_at(b, i)),
        f64::from(f32_at(b, i + 4)),
        f64::from(f32_at(b, i + 8)),
    )
}

/// The rotation of east-north-up at an ECEF position (WGS84's ellipsoid normal up)
fn east_north_up(p: DVec3) -> DMat3 {
    // The geodetic normal: the position's direction scaled by the ellipsoid's axes
    const A2: f64 = 6_378_137.0 * 6_378_137.0;
    const B2: f64 = 6_356_752.314_245_179 * 6_356_752.314_245_179;
    let up = DVec3::new(p.x / A2, p.y / A2, p.z / B2).normalize_or_zero();
    let east = DVec3::new(-p.y, p.x, 0.0).normalize_or(DVec3::X);
    let north = up.cross(east);

    DMat3::from_cols(east, north, up)
}

/// The model and instances of an `.i3dm`
pub fn parse(bytes: &[u8]) -> Result<Instances<'_>, String> {
    let table = FeatureTable::parse(bytes, I3DM)?;
    let n = table.count;
    let (feature_json, feature_binary) = (u32_at(bytes, 12)?, u32_at(bytes, 16)?);
    let (batch_json, batch_binary) = (u32_at(bytes, 20)?, u32_at(bytes, 24)?);

    if u32_at(bytes, 28)? != 1 {
        return Err("i3dm with its glTF by URL: not read (an embedded glTF only)".into());
    }

    let start = [feature_json, feature_binary, batch_json, batch_binary]
        .into_iter()
        .try_fold(32usize, usize::checked_add)
        .ok_or("bad i3dm header")?;
    let end = u32_at(bytes, 8)?.min(bytes.len());
    let glb = bytes.get(start..end).ok_or("truncated i3dm")?;
    let rtc = table.global::<3>("RTC_CENTER")?.map_or(DVec3::ZERO, DVec3::from);
    let positions: Vec<DVec3> = if let Some(b) = table.semantic("POSITION", 12)? {
        (0..n).map(|i| vec3_at(b, i * 12)).collect()
    } else if let Some(b) = table.semantic("POSITION_QUANTIZED", 6)? {
        let offset = DVec3::from(
            table
                .global::<3>("QUANTIZED_VOLUME_OFFSET")?
                .ok_or("i3dm without QUANTIZED_VOLUME_OFFSET")?,
        );
        let scale = DVec3::from(
            table
                .global::<3>("QUANTIZED_VOLUME_SCALE")?
                .ok_or("i3dm without QUANTIZED_VOLUME_SCALE")?,
        );

        b.as_chunks::<6>()
            .0
            .iter()
            .map(|e| {
                offset
                    + DVec3::from([0, 2, 4].map(|i| f64::from(u16::from_le_bytes([e[i], e[i + 1]])) / 65535.0)) * scale
            })
            .collect()
    } else {
        return Err("i3dm without positions".into());
    };
    let oct = |name: &str| -> Result<Option<Vec<DVec3>>, String> {
        Ok(table.semantic(name, 4)?.map(|b| {
            b.as_chunks::<4>()
                .0
                .iter()
                .map(|e| oct_decode_16(u16::from_le_bytes([e[0], e[1]]), u16::from_le_bytes([e[2], e[3]])))
                .collect()
        }))
    };
    let floats = |name: &str| -> Result<Option<Vec<DVec3>>, String> {
        Ok(table
            .semantic(name, 12)?
            .map(|b| (0..n).map(|i| vec3_at(b, i * 12)).collect()))
    };
    let up = floats("NORMAL_UP")?.or(oct("NORMAL_UP_OCT32P")?);
    let right = floats("NORMAL_RIGHT")?.or(oct("NORMAL_RIGHT_OCT32P")?);
    let east_north = table.json["EAST_NORTH_UP"].as_bool() == Some(true);
    let scale = table.semantic("SCALE", 4)?;
    let scale_non_uniform = floats("SCALE_NON_UNIFORM")?;
    let transforms = positions
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            // As CesiumJS: the right, up and forward (right × up) normals the columns of the rotation
            let rotation = match (&up, &right) {
                (Some(up), Some(right)) => {
                    let (u, r) = (up[i], right[i]);

                    DMat3::from_cols(r, u, r.cross(u))
                }
                _ if east_north => east_north_up(rtc + p),
                _ => DMat3::IDENTITY,
            };
            let s = scale_non_uniform
                .as_ref()
                .map(|s| s[i])
                .or_else(|| scale.map(|b| DVec3::splat(f64::from(f32_at(b, i * 4)))))
                .unwrap_or(DVec3::ONE);

            DMat4::from_translation(rtc + p) * DMat4::from_mat3(rotation) * DMat4::from_scale(s)
        })
        .collect();
    let features = batch_ids(&table)?.unwrap_or_else(|| (0..n).map(|i| i as u32).collect());
    let batch_length =
        index_u(&table.json["BATCH_LENGTH"]).unwrap_or_else(|| features.iter().max().map_or(0, |&m| m as usize + 1));
    // The batch table's JSON, if it reads (a broken one only loses the properties)
    let batch = (batch_json > 0)
        .then(|| slice(bytes, 32 + feature_json + feature_binary, batch_json))
        .flatten()
        .and_then(|text| serde_json::from_slice::<Value>(trim_padding(text)).ok())
        .map(|json| (json, batch_length));

    Ok(Instances {
        glb,
        transforms,
        features,
        batch,
    })
}

fn index_u(value: &Value) -> Option<usize> {
    value.as_u64().and_then(|v| usize::try_from(v).ok())
}

/// The instances' `BATCH_ID`s (unsigned byte, short or int; short by default), None without
fn batch_ids(table: &FeatureTable) -> Result<Option<Vec<u32>>, String> {
    let kind = table.json["BATCH_ID"]["componentType"]
        .as_str()
        .unwrap_or("UNSIGNED_SHORT");
    let size = match kind {
        "UNSIGNED_BYTE" => 1,
        "UNSIGNED_INT" => 4,
        _ => 2,
    };

    Ok(table.semantic("BATCH_ID", size)?.map(|b| {
        b.chunks_exact(size)
            .map(|e| match size {
                1 => u32::from(e[0]),
                2 => u32::from(u16::from_le_bytes([e[0], e[1]])),
                _ => u32::from_le_bytes([e[0], e[1], e[2], e[3]]),
            })
            .collect()
    }))
}
