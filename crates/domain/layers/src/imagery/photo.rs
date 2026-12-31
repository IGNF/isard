//! A photo standing where it was taken (a street-level photo: Panoramax's, a phone's), facing the way it looked, over
//! the 3D map: a flat photo on a frame across its field of view, a 360° photo (equirectangular) on a band curved round
//! its camera, each pixel where the camera saw it. Made into a glTF binary the model layer draws (`city::models`).

use isard_graphic_engine::formats::gltf::write_glb;
use serde::{Deserialize, Serialize};

/// Degrees between the rows and the columns of a 360° photo's band
const BAND_STEP_DEGREES: f64 = 5.0;
/// Degrees of a 360° photo shown above and below the horizon
const BAND_HALF_HEIGHT_DEGREES: f64 = 40.0;
/// Width over height of an image whose size its header does not give
pub(super) const UNKNOWN_ASPECT: f64 = 4.0 / 3.0;
/// Degrees across a photo whose camera is not known
pub(super) const UNKNOWN_FOV: f64 = 70.0;

/// How a photo was taken: a flat photo or a 360° one (equirectangular), its middle at its heading
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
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
            fov: UNKNOWN_FOV,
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
        // Steps of about `BAND_STEP_DEGREES`, a whole number of them from one end to the other
        let count = ((to - from) / BAND_STEP_DEGREES).round().max(1.0) as usize;

        (0..=count)
            .map(|i| from + (to - from) * i as f64 / count as f64)
            .collect()
    };
    let half = span.min(360.0) / 2.0;
    let mut rows = range(-BAND_HALF_HEIGHT_DEGREES, BAND_HALF_HEIGHT_DEGREES);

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

/// How a picture is shown from its pixels as stored, a JPEG's EXIF orientation (1 to 8: TIFF 6.0, tag 274): where in
/// the stored picture the point `u`, `v` of the picture shown is
fn stored_at(orientation: u8, [u, v]: [f32; 2]) -> [f32; 2] {
    match orientation {
        2 => [1.0 - u, v],
        3 => [1.0 - u, 1.0 - v],
        4 => [u, 1.0 - v],
        5 => [v, u],
        6 => [v, 1.0 - u],
        7 => [1.0 - v, 1.0 - u],
        8 => [1.0 - v, u],
        _ => [u, v],
    }
}

/// Where a JPEG's EXIF orientation is written, the low byte of its number; none without one (another image, a photo
/// taken upright by a camera that does not say)
fn orientation_at(bytes: &[u8]) -> Option<usize> {
    const ORIENTATION: u16 = 0x0112;

    let (_, exif) =
        segments(bytes).find(|(marker, data)| *marker == 0xffe1 && bytes[data.clone()].starts_with(b"Exif\0\0"))?;
    // A TIFF header, then a directory: the count of its fields, twelve bytes each
    let tiff = exif.start + 6;
    let data = bytes.get(tiff..exif.end)?;
    let little = data.starts_with(b"II");
    let u16_at = |at: usize| {
        let pair = data.get(at..at.checked_add(2)?)?.try_into().ok()?;

        Some(if little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        })
    };
    let half = |at: usize| u16_at(at).map(usize::from);
    let directory = if little {
        half(4)? | half(6)? << 16
    } else {
        half(4)? << 16 | half(6)?
    };
    let field = (0..half(directory)?)
        .map(|i| directory + 2 + 12 * i)
        .find(|&at| u16_at(at) == Some(ORIENTATION))?;
    let low = tiff + field + if little { 8 } else { 9 };

    bytes
        .get(low)
        .is_some_and(|orientation| (1..=8).contains(orientation))
        .then_some(low)
}

/// The segments of a JPEG before its picture's data: the marker of each and where its data is in `bytes`; none for
/// another image
fn segments(bytes: &[u8]) -> impl Iterator<Item = (u16, std::ops::Range<usize>)> {
    let u16_at = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let mut at = if u16_at(0) == Some(0xffd8) { 2 } else { bytes.len() };

    std::iter::from_fn(move || {
        // Any number of `FF` may fill the room before a marker (ITU-T T.81, B.1.1.2)
        while u16_at(at)? == 0xffff {
            at += 1;
        }

        let (marker, length) = (u16_at(at)?, usize::from(u16_at(at + 2)?));
        let end = at + 2 + length;
        // The last may be cut short: a header alone
        let data = at + 4..end.min(bytes.len());

        // A segment's length counts its own two bytes
        if marker & 0xff00 != 0xff00 || length < 2 || data.is_empty() && length > 2 {
            return None;
        }
        at = end;

        Some((marker, data))
    })
}

/// The width and height of a JPEG or a PNG as stored, from its header, none for another image
#[must_use]
pub fn image_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let u32_at = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));

    // PNG: its IHDR chunk first
    if bytes.len() >= 24 && u32_at(0)? == 0x8950_4e47 {
        return Some([u32_at(16)?, u32_at(20)?]);
    }

    // JPEG: its start of frame (C0 to CF, but C4, C8 and CC): a byte, its height, its width
    let (_, frame) = segments(bytes)
        .find(|(marker, _)| (0xffc0..=0xffcf).contains(marker) && ![0xffc4, 0xffc8, 0xffcc].contains(marker))?;
    let &[_, h1, h0, w1, w0, ..] = &bytes[frame] else {
        return None;
    };

    Some([[w1, w0], [h1, h0]].map(|side| u32::from(u16::from_be_bytes(side))))
}

/// A photo as a glTF binary: its surface (`mesh`) textured by its image (JPEG or PNG), unlit, both sides drawn. A
/// phone's photo stored on its side is turned upright by its texture coordinates, and its copy in the model marked
/// upright: a browser turns a picture as its EXIF says, a native decoder does not
#[must_use]
pub fn model(image: &[u8], shape: &PhotoShape) -> Vec<u8> {
    let orientation_at = orientation_at(image);
    let orientation = orientation_at.map_or(1, |at| image[at]);
    let aspect = image_size(image).map_or(UNKNOWN_ASPECT, |[width, height]| f64::from(width) / f64::from(height));
    // 5 to 8: stored on its side
    let mut mesh = mesh(shape, if orientation >= 5 { aspect.recip() } else { aspect });

    for uv in mesh.uvs.as_chunks_mut::<2>().0 {
        *uv = stored_at(orientation, *uv);
    }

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
    if let Some(at) = orientation_at {
        bin[image_at + at] = 1;
    }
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
        // Fill bytes before a marker
        assert_eq!(
            image_size(&[&jpeg[..8], &[0xff, 0xff], &jpeg[8..]].concat()),
            Some([400, 300])
        );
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

    #[test]
    fn a_360_photo_is_as_wide_as_asked_round_its_heading() {
        for span in [12.0, 72.0, 120.0] {
            let shape = PhotoShape {
                projection: Projection::Equirectangular,
                span,
                ..PhotoShape::default()
            };
            let mesh = mesh(&shape, 2.0);
            let across = mesh.uvs.iter().step_by(2).map(|&u| (f64::from(u) - 0.5) * 360.0);
            let (left, right) = (
                across.clone().fold(f64::INFINITY, f64::min),
                across.fold(f64::NEG_INFINITY, f64::max),
            );

            assert!(
                (left + span / 2.0).abs() < 1e-3 && (right - span / 2.0).abs() < 1e-3,
                "{left} {right}"
            );
        }
    }

    /// The head of a JPEG of 400 × 300 pixels as stored, its EXIF giving `orientation`, in either byte order
    fn turned(orientation: u8, little: bool) -> Vec<u8> {
        let tiff: &[u8] = if little {
            &[
                b'I',
                b'I',
                42,
                0,
                8,
                0,
                0,
                0,
                1,
                0,
                0x12,
                0x01,
                3,
                0,
                1,
                0,
                0,
                0,
                orientation,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ]
        } else {
            &[
                b'M',
                b'M',
                0,
                42,
                0,
                0,
                0,
                8,
                0,
                1,
                0x01,
                0x12,
                0,
                3,
                0,
                0,
                0,
                1,
                0,
                orientation,
                0,
                0,
                0,
                0,
                0,
                0,
            ]
        };
        let frame = [0xff, 0xc0, 0, 11, 8, 1, 0x2c, 1, 0x90, 1, 1, 0x11, 0];

        [
            &[0xff, 0xd8, 0xff, 0xe1, 0, 34],
            &b"Exif\0\0"[..],
            tiff,
            &frame,
            &[0xff, 0xd9],
        ]
        .concat()
    }

    #[test]
    fn a_photo_stored_in_any_of_the_eight_orientations_stands_upright() {
        let shape = PhotoShape::default();
        let half = 15.0 * 35f64.to_radians().tan();
        // The positions, then the texture coordinates, of the frame's corners: top left, top right, bottom left…
        let floats = |glb: &[u8]| -> Vec<f32> {
            let json = u32::from_le_bytes(glb[12..16].try_into().expect("a length")) as usize;

            glb[20 + json + 8..][..80]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        };

        // The sides of the photo shown that the first row and the first column stored are (EXIF 2.3, 4.6.4, tag 274)
        let sides = [
            (1, "top", "left"),
            (2, "top", "right"),
            (3, "bottom", "right"),
            (4, "bottom", "left"),
            (5, "left", "top"),
            (6, "right", "top"),
            (7, "right", "bottom"),
            (8, "left", "bottom"),
        ];

        for (orientation, first_row, first_column) in sides {
            // The corners in the mesh's order, each by the two sides it is on
            let corners = [
                ["top", "left"],
                ["top", "right"],
                ["bottom", "left"],
                ["bottom", "right"],
            ];
            // Texture coordinates from the first column and the first row stored: 0 on them, 1 on the opposite sides
            let expected: Vec<f32> = corners
                .iter()
                .flat_map(|corner| [first_column, first_row].map(|side| if corner.contains(&side) { 0.0 } else { 1.0 }))
                .collect();
            // Stored on its side, 300 across and 400 down; else 400 across and 300 down
            let is_on_its_side = ["left", "right"].contains(&first_row);
            let height_over_width = if is_on_its_side { 4.0 / 3.0 } else { 3.0 / 4.0 };

            for little in [true, false] {
                let image = turned(orientation, little);
                let glb = model(&image, &shape);
                let numbers = floats(&glb);
                let top = f64::from(numbers[1]) - shape.height;

                assert!((top - half * height_over_width).abs() < 1e-4, "{orientation}: {top}");
                assert_eq!(numbers[12..], expected, "{orientation}");
                // Its copy says upright, for a decoder that turns it
                assert!(
                    glb.windows(image.len()).any(|copy| *copy == *turned(1, little)),
                    "{orientation}"
                );
            }
        }
    }

    #[test]
    fn a_photo_cut_short_is_read_without_a_panic() {
        let image = turned(6, true);

        for cut in 0..image.len() {
            let _ = model(&image[..cut], &PhotoShape::default());
        }
    }
}
