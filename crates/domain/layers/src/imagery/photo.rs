//! A photo standing where it was taken (a street-level photo: Panoramax's, a phone's), facing the way it looked, over
//! the 3D map: a flat photo on a frame across its field of view, a 360° photo (equirectangular) on a band curved round
//! its camera, each pixel where the camera saw it. Made into a glTF binary the model layer draws (`city::models`).

use isard_graphic_engine::formats::gltf::write_glb;
use serde::{Deserialize, Serialize};

/// Degrees between the rows and the columns of a 360° photo's band
const STEP: f64 = 5.0;
/// Degrees of a 360° photo shown above and below the horizon
const TILT: f64 = 40.0;
/// Width over height of an image whose size its header does not give
const UNKNOWN_ASPECT: f64 = 4.0 / 3.0;

/// How a photo was taken: a flat photo or a 360° one (equirectangular), its middle at its heading
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Projection {
    /// A flat photo
    #[default]
    Flat,
    /// A 360° photo
    Equirectangular,
}

/// The surface a photo is drawn on: how it was taken, how wide it is shown, where its camera stands
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "imagery", json, input))]
pub struct PhotoShape {
    /// `'flat'` (the default) or `'equirectangular'`: a 360° photo, its middle at its heading
    #[cfg_attr(isard_api, api(ts = "'flat' | 'equirectangular'"))]
    pub projection: Projection,
    /// A flat photo's field of view across, degrees (70 by default)
    pub fov: f64,
    /// Degrees of a 360° photo shown round its heading (120 by default)
    pub span: f64,
    /// Metres of its camera above the ground (2 by default)
    pub height: f64,
    /// Metres from its camera to the photo drawn (15 by default)
    pub distance: f64,
}

impl Default for PhotoShape {
    fn default() -> Self {
        Self {
            projection: Projection::Flat,
            fov: 70.0,
            span: 120.0,
            height: 2.0,
            distance: 15.0,
        }
    }
}

/// A photo's surface: positions (glTF: x left, y up, z ahead, metres from its foot), image coordinates, triangles
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhotoMesh {
    /// x, y, z of each point
    pub positions: Vec<f32>,
    /// u, v of each point
    pub uvs: Vec<f32>,
    /// Three points a triangle
    pub indices: Vec<u32>,
}

impl PhotoMesh {
    /// A grid of `columns` (left to right) and `rows` (top to bottom), each point and its image coordinates at
    /// `at(column, row)`: x, y, z, u, v
    fn grid(columns: &[f64], rows: &[f64], at: impl Fn(f64, f64) -> [f64; 5]) -> Self {
        let mut mesh = Self::default();

        for &row in rows {
            for &column in columns {
                let [x, y, z, u, v] = at(column, row);

                mesh.positions.extend([x, y, z].map(|n| n as f32));
                mesh.uvs.extend([u, v].map(|n| n as f32));
            }
        }
        let width = columns.len() as u32;

        for r in 0..rows.len().saturating_sub(1) as u32 {
            for c in 0..width.saturating_sub(1) {
                let (a, b) = (r * width + c, r * width + c + 1);
                let (d, e) = (a + width, b + width);

                // Facing the camera
                mesh.indices.extend([a, d, b, b, d, e]);
            }
        }

        mesh
    }
}

/// The surface a photo is drawn on, `aspect` its width over its height: a flat photo on a frame `distance` ahead
/// spanning its field of view; a 360° photo on a band `distance` round its camera, its columns at their bearings and its
/// rows at their heights over the horizon, as the camera saw them
#[must_use]
pub fn mesh(shape: &PhotoShape, aspect: f64) -> PhotoMesh {
    let PhotoShape {
        projection,
        fov,
        span,
        height,
        distance,
    } = *shape;

    if projection == Projection::Flat {
        let half = distance * (fov.min(170.0) / 2.0).to_radians().tan();

        // Its left (u 0) at +x, glTF's left; its top (v 0) up
        return PhotoMesh::grid(&[0.0, 1.0], &[0.0, 1.0], |u, v| {
            [
                half * (1.0 - 2.0 * u),
                height + half / aspect * (1.0 - 2.0 * v),
                distance,
                u,
                v,
            ]
        });
    }
    let range = |from: f64, to: f64| -> Vec<f64> {
        let count = ((to - from) / STEP).round() as usize + 1;

        (0..count).map(|i| from + i as f64 * STEP).collect()
    };
    let half = span.min(360.0) / 2.0;
    let mut rows = range(-TILT, TILT);

    rows.reverse();

    // Bearing `theta` right of the heading, `phi` above the horizon: in the image at u 0.5 + theta / 360, v 0.5 - phi / 180
    PhotoMesh::grid(&range(-half, half), &rows, |theta, phi| {
        let (sin, cos) = theta.to_radians().sin_cos();

        [
            -distance * sin,
            height + distance * phi.to_radians().tan(),
            distance * cos,
            0.5 + theta / 360.0,
            0.5 - phi / 180.0,
        ]
    })
}

/// The width and height of a JPEG or a PNG from its header, none for another image
#[must_use]
pub fn image_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let u16_at = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));

    // PNG: its IHDR chunk first
    if bytes.len() >= 24 && u32_at(0)? == 0x8950_4e47 {
        return Some([u32_at(16)?, u32_at(20)?]);
    }
    if u16_at(0)? != 0xffd8 {
        return None;
    }
    // JPEG: the segments up to a start of frame (C0 to CF, but C4, C8 and CC)
    let mut at = 2;

    while at + 9 < bytes.len() {
        let marker = u16_at(at)?;

        if marker & 0xff00 != 0xff00 {
            return None;
        }
        if (0xffc0..=0xffcf).contains(&marker) && ![0xffc4, 0xffc8, 0xffcc].contains(&marker) {
            return Some([u32::from(u16_at(at + 7)?), u32::from(u16_at(at + 5)?)]);
        }
        at += 2 + usize::from(u16_at(at + 2)?);
    }

    None
}

/// A photo as a glTF binary: its surface (`mesh`) textured by its image (JPEG or PNG), unlit, both sides drawn
#[must_use]
pub fn model(image: &[u8], shape: &PhotoShape) -> Vec<u8> {
    let aspect = image_size(image).map_or(UNKNOWN_ASPECT, |[width, height]| f64::from(width) / f64::from(height));
    let mesh = mesh(shape, aspect);
    let count = mesh.positions.len() / 3;
    let (min, max) = bounds(&mesh.positions);
    let mut bin: Vec<u8> = mesh
        .positions
        .iter()
        .chain(&mesh.uvs)
        .flat_map(|n| n.to_le_bytes())
        .collect();
    let indices_at = bin.len();

    bin.extend(mesh.indices.iter().flat_map(|i| i.to_le_bytes()));
    let image_at = bin.len();

    bin.extend_from_slice(image);
    let mime = if image.first() == Some(&0x89) {
        "image/png"
    } else {
        "image/jpeg"
    };
    let floats = |offset: usize, length: usize| View {
        buffer: 0,
        offset,
        length,
        target: Some(ARRAY_BUFFER),
    };
    let gltf = Gltf {
        images: [Image {
            buffer_view: 3,
            mime_type: mime,
        }],
        accessors: [
            Accessor {
                buffer_view: 0,
                component_type: FLOAT,
                count,
                kind: "VEC3",
                min: Some(min),
                max: Some(max),
            },
            Accessor {
                buffer_view: 1,
                component_type: FLOAT,
                count,
                kind: "VEC2",
                min: None,
                max: None,
            },
            Accessor {
                buffer_view: 2,
                component_type: UNSIGNED_INT,
                count: mesh.indices.len(),
                kind: "SCALAR",
                min: None,
                max: None,
            },
        ],
        buffer_views: [
            floats(0, mesh.positions.len() * 4),
            floats(mesh.positions.len() * 4, mesh.uvs.len() * 4),
            View {
                buffer: 0,
                offset: indices_at,
                length: mesh.indices.len() * 4,
                target: Some(ELEMENT_ARRAY_BUFFER),
            },
            View {
                buffer: 0,
                offset: image_at,
                length: image.len(),
                target: None,
            },
        ],
        buffers: [Buffer { byte_length: bin.len() }],
    };

    write_glb(&gltf.json(), &bin)
}

/// glTF's component type of 32-bit floats
const FLOAT: u32 = 5126;
/// glTF's component type of 32-bit unsigned integers
const UNSIGNED_INT: u32 = 5125;
/// glTF's target of a buffer view of vertices
const ARRAY_BUFFER: u32 = 34962;
/// glTF's target of a buffer view of indices
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// The part of a photo's glTF JSON that differs from photo to photo: its image, its accessors and where they lie
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Gltf {
    images: [Image; 1],
    accessors: [Accessor; 3],
    buffer_views: [View; 4],
    buffers: [Buffer; 1],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    buffer_view: u32,
    mime_type: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: u32,
    component_type: u32,
    count: usize,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<[f32; 3]>,
}

/// A part of the binary chunk
#[derive(Serialize)]
struct View {
    buffer: u32,
    #[serde(rename = "byteOffset")]
    offset: usize,
    #[serde(rename = "byteLength")]
    length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Buffer {
    byte_length: usize,
}

/// The part of a photo's glTF JSON that every photo shares: one node, one mesh, one unlit double-sided material
/// textured by its image
const SHARED: &str = r#""asset":{"version":"2.0","generator":"isard"},"extensionsUsed":["KHR_materials_unlit"],"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":1},"indices":2,"material":0}]}],"materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0,"roughnessFactor":1},"extensions":{"KHR_materials_unlit":{}},"doubleSided":true}],"textures":[{"source":0,"sampler":0}],"samplers":[{"magFilter":9729,"minFilter":9987,"wrapS":33071,"wrapT":33071}]"#;

impl Gltf {
    /// Its JSON text, the shared part first
    fn json(&self) -> String {
        // Serializing fixed-size arrays of plain fields does not fail
        let own = serde_json::to_string(self).unwrap_or_default();

        format!("{{{SHARED},{}", &own[1..])
    }
}

/// The smallest and the largest x, y, z of `positions`, as a glTF accessor's `min` and `max` give them
fn bounds(positions: &[f32]) -> ([f32; 3], [f32; 3]) {
    positions
        .as_chunks::<3>()
        .0
        .iter()
        .fold(([f32::MAX; 3], [f32::MIN; 3]), |(min, max), p| {
            ([0, 1, 2].map(|k| min[k].min(p[k])), [0, 1, 2].map(|k| max[k].max(p[k])))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::formats::gltf::parse_glb;

    #[test]
    fn an_images_size_from_its_png_or_jpeg_header() {
        let mut png = vec![
            0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R',
        ];

        png.extend(640u32.to_be_bytes());
        png.extend(480u32.to_be_bytes());
        // SOI, an APP0 of 4 bytes, then SOF0: precision, height 300, width 400
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 17, 8, 1, 44, 1, 144, 3,
        ];

        assert_eq!(image_size(&png), Some([640, 480]));
        assert_eq!(image_size(&jpeg), Some([400, 300]));
        assert_eq!(image_size(b"GIF89a"), None);
    }

    #[test]
    fn a_flat_photo_on_a_frame_across_its_field_of_view_its_left_at_plus_x() {
        let shape = PhotoShape {
            fov: 90.0,
            ..PhotoShape::default()
        };
        let mesh = mesh(&shape, 2.0);

        // Its top left: half its width (15 · tan 45°) to the left, a quarter above the camera
        assert_eq!(mesh.positions[..3], [15.0, 2.0 + 7.5, 15.0]);
        assert_eq!(mesh.uvs, [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(mesh.indices, [0, 2, 1, 1, 2, 3]);
    }

    #[test]
    fn a_360_photo_on_a_band_each_pixel_at_its_bearing_and_height() {
        let shape = PhotoShape {
            projection: Projection::Equirectangular,
            span: 90.0,
            ..PhotoShape::default()
        };
        let mesh = mesh(&shape, 2.0);
        // 19 columns from -45° to 45°, 17 rows from 40° down to -40°
        let (columns, rows) = (19, 17);

        assert_eq!(mesh.positions.len(), columns * rows * 3);
        assert_eq!(mesh.indices.len(), (columns - 1) * (rows - 1) * 6);
        // The middle of the band: straight ahead at the camera's height, the image's middle
        let middle = (rows / 2) * columns + columns / 2;

        assert_eq!(mesh.positions[middle * 3..middle * 3 + 3], [0.0, 2.0, 15.0]);
        assert_eq!(mesh.uvs[middle * 2..middle * 2 + 2], [0.5, 0.5]);
    }

    #[test]
    fn a_glb_of_the_photo_textured_by_its_image() {
        let image = [0xff, 0xd8, 0xff, 0xd9, 1];
        let glb = model(&image, &PhotoShape::default());
        let (json, bin) = parse_glb(&glb).unwrap();
        let view = &json["bufferViews"][3];
        let at = view["byteOffset"].as_u64().unwrap() as usize;

        assert_eq!(json["images"][0]["mimeType"], "image/jpeg");
        assert_eq!(json["accessors"][0]["count"], 4);
        assert_eq!(bin[at..at + image.len()], image);
    }
}
