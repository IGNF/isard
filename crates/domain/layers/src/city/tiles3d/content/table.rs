//! The feature table of a 3D Tiles 1.0 tile (`.pnts`, `.i3dm`): its JSON and binary body after the tile's header, its
//! per-element semantics (a point's, an instance's) and its global values.

use glam::DVec3;
use isard_graphic_engine::formats::bytes::index;
use isard_graphic_engine::formats::bytes::{slice, trim_padding, u32_at};
use serde_json::Value;

/// A kind of tile: its magic, its header's length, the semantic of its elements' count and their most
#[derive(Clone, Copy)]
pub struct Kind {
    pub magic: &'static [u8; 4],
    pub header: usize,
    pub length: &'static str,
    pub max: usize,
}

/// A feature table: its JSON, its binary body, its elements' count
pub struct FeatureTable<'a> {
    pub json: Value,
    pub binary: &'a [u8],
    /// The elements' count (`POINTS_LENGTH`, `INSTANCES_LENGTH`), at most the kind's `max`
    pub count: usize,
}

impl<'a> FeatureTable<'a> {
    /// The feature table after a tile's header: an error if truncated or past its kind's `max`
    pub fn parse(bytes: &'a [u8], kind: Kind) -> Result<Self, String> {
        if bytes.get(..4) != Some(kind.magic.as_slice()) {
            return Err("not the tile's kind".into());
        }

        let json_length = u32_at(bytes, 12)?;
        let binary_length = u32_at(bytes, 16)?;
        let text = slice(bytes, kind.header, json_length).ok_or("truncated feature table")?;
        let json: Value = serde_json::from_slice(trim_padding(text)).map_err(|e| e.to_string())?;
        let binary = slice(bytes, kind.header + json_length, binary_length).ok_or("truncated feature table")?;
        let count = index(&json[kind.length]).ok_or("feature table without its length")?;

        if count > kind.max {
            return Err("too many elements in the tile".into());
        }

        Ok(Self { json, binary, count })
    }

    /// The bytes of a per-element semantic: `count` elements of `element` bytes from its byte offset, None when absent
    pub fn semantic(&self, name: &str, element: usize) -> Result<Option<&'a [u8]>, String> {
        let value = &self.json[name];

        if value.is_null() {
            return Ok(None);
        }

        let offset = index(&value["byteOffset"]).ok_or("a semantic without byteOffset")?;
        let length = self.count.checked_mul(element).ok_or("a tile too large")?;

        slice(self.binary, offset, length)
            .map(Some)
            .ok_or_else(|| "a semantic out of the feature table".into())
    }

    /// The elements' positions: `POSITION`, else `POSITION_QUANTIZED` in its quantized volume
    pub fn positions(&self) -> Result<Vec<DVec3>, String> {
        if let Some(b) = self.semantic("POSITION", 12)? {
            return Ok(b.as_chunks::<12>().0.iter().map(|e| vec3_at(e, 0)).collect());
        }

        let b = self
            .semantic("POSITION_QUANTIZED", 6)?
            .ok_or("a feature table without positions")?;
        let volume = |name: &str| {
            self.global::<3>(name)?
                .map(DVec3::from)
                .ok_or_else(|| format!("a feature table without {name}"))
        };
        let (offset, scale) = (volume("QUANTIZED_VOLUME_OFFSET")?, volume("QUANTIZED_VOLUME_SCALE")?);

        Ok(b.as_chunks::<6>()
            .0
            .iter()
            .map(|e| {
                let q = [0, 2, 4].map(|i| f64::from(u16::from_le_bytes([e[i], e[i + 1]])) / 65535.0);

                offset + DVec3::from(q) * scale
            })
            .collect())
    }

    /// A global value of N numbers: a JSON array, or N floats in the binary body (`{"byteOffset"}`); None when absent
    pub fn global<const N: usize>(&self, name: &str) -> Result<Option<[f64; N]>, String> {
        let value = &self.json[name];
        let bad = || "a bad global of the feature table".to_owned();

        match value {
            Value::Null => Ok(None),
            Value::Array(a) if a.len() == N => {
                let mut out = [0.0; N];

                for (o, v) in out.iter_mut().zip(a) {
                    *o = v.as_f64().filter(|v| v.is_finite()).ok_or_else(bad)?;
                }

                Ok(Some(out))
            }
            Value::Object(_) => {
                let offset = index(&value["byteOffset"]).ok_or_else(bad)?;
                let b = slice(self.binary, offset, N * 4).ok_or_else(bad)?;
                let mut out = [0.0; N];

                for (i, o) in out.iter_mut().enumerate() {
                    *o = f64::from(f32_at(b, i * 4));
                }

                if out.iter().all(|v| v.is_finite()) {
                    Ok(Some(out))
                } else {
                    Err(bad())
                }
            }
            _ => Err(bad()),
        }
    }
}

/// The little-endian f32 at byte `i` (in bounds: checked by the caller)
pub fn f32_at(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Three little-endian f32 at byte `i` (in bounds: checked by the caller)
pub(super) fn vec3_at(b: &[u8], i: usize) -> DVec3 {
    DVec3::new(
        f64::from(f32_at(b, i)),
        f64::from(f32_at(b, i + 4)),
        f64::from(f32_at(b, i + 8)),
    )
}

/// A unit vector from its two oct-encoded coordinates, each a share (0 to 1) of what its bits hold: the octahedron's
/// lower half folded over its upper one
pub(super) fn oct_decode(x: f64, y: f64) -> DVec3 {
    let (mut u, mut v) = (x * 2.0 - 1.0, y * 2.0 - 1.0);
    let w = 1.0 - u.abs() - v.abs();

    if w < 0.0 {
        (u, v) = ((1.0 - v.abs()) * u.signum(), (1.0 - u.abs()) * v.signum());
    }

    DVec3::new(u, v, w).normalize_or_zero()
}
