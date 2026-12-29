//! `isard splat-tiles`: a file of Gaussian splats (SOG) cut into 3D Tiles 1.1 with levels of detail, so that a scene
//! of millions draws on a modest GPU what the view needs only (`bun run splats:tiles`, `docs/layers/tiles3d.md`).
//!
//! The scene's own box is cut as an octree. A node of more than `--leaf` splats holds a level of detail, which its
//! eight children replace (`REPLACE`): the splats of each cell of a grid are merged into one of the same moments
//! (center, covariance and color, weighed by their opacity × area). A leaf holds all of its own splats, but at the
//! octree's deepest level (`MAX_DEPTH`), where they are merged past `--leaf`. The background (the splats far outside
//! the box: a capture's sky, kilometres away) is a tile of its own over the scene (`ADD`), thinned the same way.
//!
//! Each tile is a glb of `KHR_gaussian_splatting`, its splats an SPZ stream (version 3, gzip), as `decode::splats`
//! reads them. The root's transform places the scene at a position, turned and scaled.
//!
//!   isard splat-tiles scene.sog out/ --position 2.3488,48.8534,35 --heading 20 --scale 20 --up -y [--leaf 65536]

use crate::Args;
use flate2::{Compression, write::GzEncoder};
use glam::{DMat3, DMat4, DQuat, DVec3, Quat, Vec3};
use isard_geodesy::body::{enu, to_ecef};
use isard_graphic_engine::formats::gltf::splats::{EXTENSION, SH_C0, SPZ, Stored};
use isard_graphic_engine::formats::sog;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// SPZ's quantization of the colors (`colorScale` in nianticlabs/spz, `load-spz.cc`)
const SPZ_COLOR_SCALE: f32 = 0.15;
/// "NGSP", SPZ's magic
const SPZ_MAGIC: u32 = 0x5053_474e;
/// The octree's deepest level: a node there is not cut further. Past `--leaf` splats it is thinned, its detail lost
const MAX_DEPTH: u32 = 12;
/// A level of detail's geometric error in cells of its merged splats (`Tiler::node`)
const ERROR_PER_CELL: f64 = 8.0;
/// How far a splat reaches in its tile's box, in standard deviations along each axis: past it, 1 % of its opacity is
/// left (`exp(-3² / 2)`)
const REACH: f64 = 3.0;

/// The scene's own up axis (`--up`)
#[derive(Clone, Copy, Debug, PartialEq)]
enum Up {
    Y,
    MinusY,
    Z,
}

struct Options {
    input: PathBuf,
    output: PathBuf,
    position: [f64; 3],
    heading: f64,
    scale: f32,
    up: Up,
    leaf: usize,
}

/// The options of `isard splat-tiles`
fn options(args: &Args) -> Result<Options, String> {
    let (input, output) = args.paths()?;
    let position: Vec<f64> = args
        .option("--position")
        .ok_or("--position lon,lat,height")?
        .split(',')
        .map(|v| {
            v.parse()
                .ok()
                .filter(|v: &f64| v.is_finite())
                .ok_or_else(|| "--position: numbers".to_string())
        })
        .collect::<Result<_, _>>()?;
    let [lon, lat, ..] = position[..] else {
        return Err("--position lon,lat,height".into());
    };

    Ok(Options {
        input: input.into(),
        output: output.into(),
        position: [lon, lat, position.get(2).copied().unwrap_or(0.0)],
        heading: args
            .option("--heading")
            .map_or(Ok(0.0), str::parse)
            .ok()
            .filter(|heading: &f64| heading.is_finite())
            .ok_or("--heading: a number")?,
        scale: args
            .option("--scale")
            .map_or(Ok(1.0), str::parse)
            .ok()
            .filter(|scale: &f32| scale.is_finite() && *scale > 0.0)
            .ok_or("--scale: a positive number")?,
        up: match args.option("--up") {
            None | Some("y") => Up::Y,
            Some("-y") => Up::MinusY,
            Some("z") => Up::Z,
            Some(other) => return Err(format!("--up {other}: y, -y or z")),
        },
        leaf: args
            .option("--leaf")
            .map_or(Ok(65_536), str::parse)
            .ok()
            .filter(|&leaf: &usize| leaf > 0)
            .ok_or("--leaf: a count of 1 or more")?,
    })
}

/// Splats in the tileset's axes: z up, metres
struct PlacedSplats {
    centers: Vec<[f32; 3]>,
    rotations: Vec<[f32; 4]>,
    scales: Vec<[f32; 3]>,
    colors: Vec<[f32; 3]>,
    opacities: Vec<f32>,
}

/// The scene's splats turned z up (`up`: its own up axis) and scaled to metres
fn place_splats(stored: Stored, up: Up, scale: f32) -> PlacedSplats {
    // A quarter turn about x: y up to z up (+), y down to z up (−)
    let turn = Quat::from_rotation_x(match up {
        Up::Y => std::f32::consts::FRAC_PI_2,
        Up::MinusY => -std::f32::consts::FRAC_PI_2,
        Up::Z => 0.0,
    });

    PlacedSplats {
        centers: stored
            .centers
            .iter()
            .map(|&center| (turn * Vec3::from(center) * scale).to_array())
            .collect(),
        rotations: stored
            .rotations
            .iter()
            .map(|&q| (turn * Quat::from_array(q)).to_array())
            .collect(),
        scales: stored.scales.iter().map(|s| s.map(|v| v * scale)).collect(),
        colors: stored.colors,
        opacities: stored.opacities,
    }
}

/// The box of splats' centers: its middle and half sizes
fn bounds(splats: &PlacedSplats, indices: &[usize]) -> ([f32; 3], [f32; 3]) {
    let (lo, hi) = indices
        .iter()
        .fold(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), |(lo, hi), &i| {
            let center = splats.centers[i];

            (
                std::array::from_fn(|k| lo[k].min(center[k])),
                std::array::from_fn(|k| hi[k].max(center[k])),
            )
        });

    (
        std::array::from_fn(|k| f32::midpoint(lo[k], hi[k])),
        std::array::from_fn(|k| ((hi[k] - lo[k]) / 2.0).max(0.01)),
    )
}

/// The rotation of a splat's axes
fn axes_of(rotation: [f32; 4]) -> DMat3 {
    DMat3::from_quat(DQuat::from_array(rotation.map(f64::from)))
}

/// The box that holds a tile's splats whole, not only their centers: its lowest and highest corners
#[derive(Clone, Copy, Debug)]
struct Extent {
    low: DVec3,
    high: DVec3,
}

impl Extent {
    /// Of a tile's content, each splat reaching `REACH` standard deviations
    fn of(content: &PlacedSplats) -> Self {
        let empty = Self {
            low: DVec3::INFINITY,
            high: DVec3::NEG_INFINITY,
        };

        (0..content.centers.len()).fold(empty, |extent, i| {
            let center = Vec3::from(content.centers[i]).as_dvec3();
            let axes = axes_of(content.rotations[i]) * DMat3::from_diagonal(Vec3::from(content.scales[i]).as_dvec3());
            // The deviation along x, y and z: the square root of the covariance's diagonal
            let reach = REACH
                * (axes.x_axis * axes.x_axis + axes.y_axis * axes.y_axis + axes.z_axis * axes.z_axis).map(f64::sqrt);

            extent.with(Self {
                low: center - reach,
                high: center + reach,
            })
        })
    }

    /// The box that holds both
    fn with(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }

    /// As a tile's `boundingVolume`: its middle and half sizes along the axes
    fn volume(self) -> serde_json::Value {
        let [cx, cy, cz] = self.low.midpoint(self.high).to_array();
        let [hx, hy, hz] = ((self.high - self.low) / 2.0).to_array();

        serde_json::json!({ "box": [cx, cy, cz, hx, 0, 0, 0, hy, 0, 0, 0, hz] })
    }
}

/// The splats of `indices` as they are
fn subset(splats: &PlacedSplats, indices: &[usize]) -> PlacedSplats {
    PlacedSplats {
        centers: indices.iter().map(|&i| splats.centers[i]).collect(),
        rotations: indices.iter().map(|&i| splats.rotations[i]).collect(),
        scales: indices.iter().map(|&i| splats.scales[i]).collect(),
        colors: indices.iter().map(|&i| splats.colors[i]).collect(),
        opacities: indices.iter().map(|&i| splats.opacities[i]).collect(),
    }
}

/// The eigenvalues and eigenvectors (the columns) of a symmetric 3 × 3 matrix, by Jacobi's rotations: each one brings
/// the largest term off the diagonal to zero, until all are
fn eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    // A few rotations are enough; the bound ends the loop on values that are not numbers
    for _ in 0..24 {
        let (p, q) = [(0, 1), (0, 2), (1, 2)]
            .into_iter()
            .max_by(|&(a0, b0), &(a1, b1)| a[a0][b0].abs().total_cmp(&a[a1][b1].abs()))
            .unwrap_or((0, 1));

        if a[p][q].abs() < 1e-30 {
            break;
        }

        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;

        for row in &mut a {
            let (akp, akq) = (row[p], row[q]);

            row[p] = c * akp - s * akq;
            row[q] = s * akp + c * akq;
        }

        let (ap, aq) = (a[p], a[q]);

        a[p] = std::array::from_fn(|k| c * ap[k] - s * aq[k]);
        a[q] = std::array::from_fn(|k| s * ap[k] + c * aq[k]);

        for row in &mut v {
            let (vp, vq) = (row[p], row[q]);

            row[p] = c * vp - s * vq;
            row[q] = s * vp + c * vq;
        }
    }

    ([a[0][0], a[1][1], a[2][2]], v)
}

/// What a cell gathers of its splats, each weighed by its opacity times its area: their weights, centers, second
/// moments (their covariances and the spread of their centers), colors, and the area their opacity covers
struct Cell {
    weight: f64,
    center: DVec3,
    moment: DMat3,
    color: DVec3,
    coverage: f64,
}

/// The area of a splat of these deviations, seen across its thinnest axis: the product of the two largest
fn area(scales: DVec3) -> f64 {
    let mut axes = scales.to_array();

    axes.sort_by(f64::total_cmp);

    axes[1] * axes[2]
}

/// The matrix `a bᵀ`
fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

impl Cell {
    /// Without a splat yet (a matrix's default is the identity, not zero)
    const EMPTY: Self = Self {
        weight: 0.0,
        center: DVec3::ZERO,
        moment: DMat3::ZERO,
        color: DVec3::ZERO,
        coverage: 0.0,
    };

    /// Adds the splat `i` of `splats`
    fn add(&mut self, splats: &PlacedSplats, i: usize) {
        let center = Vec3::from(splats.centers[i]).as_dvec3();
        let scales = Vec3::from(splats.scales[i]).as_dvec3();
        let turn = axes_of(splats.rotations[i]);
        let covered = f64::from(splats.opacities[i]) * area(scales);
        // A transparent splat still has a place
        let weight = covered + 1e-30;
        // R diag(s²) Rᵀ
        let covariance = turn * DMat3::from_diagonal(scales * scales) * turn.transpose();

        self.weight += weight;
        self.coverage += covered;
        self.center += center * weight;
        self.color += Vec3::from(splats.colors[i]).as_dvec3() * weight;
        self.moment += (covariance + outer(center, center)) * weight;
    }

    /// Adds to `out` the splat of the cell's moments: its center their weighed center, its covariance their covariances
    /// and their spread, its color their weighed color, its opacity covering as much as theirs
    fn merge_into(&self, out: &mut PlacedSplats) {
        let mean = self.center / self.weight;
        let covariance = self.moment * (1.0 / self.weight) - outer(mean, mean);
        let (variances, vectors) = eigen(covariance.to_cols_array_2d());
        let mut turn = DMat3::from_cols_array_2d(&vectors).transpose();

        // Right-handed axes: a rotation
        if turn.determinant() < 0.0 {
            turn.z_axis = -turn.z_axis;
        }

        let scales = DVec3::from(variances).max(DVec3::splat(1e-12)).map(f64::sqrt);

        out.centers.push(mean.as_vec3().to_array());
        out.rotations.push(DQuat::from_mat3(&turn).as_quat().to_array());
        out.scales.push(scales.as_vec3().to_array());
        out.colors.push((self.color / self.weight).as_vec3().to_array());
        out.opacities
            .push((self.coverage / area(scales).max(1e-30)).min(1.0) as f32);
    }
}

/// The splats gathered by the cells of a grid from `low`, `cell_size` metres a side
fn gather_cells(splats: &PlacedSplats, indices: &[usize], low: [f32; 3], cell_size: f64) -> BTreeMap<[i32; 3], Cell> {
    // In order: the same file gives the same tiles, byte for byte
    let mut cells = BTreeMap::<[i32; 3], Cell>::new();

    for &i in indices {
        let center = splats.centers[i];
        let key = std::array::from_fn(|k| (f64::from(center[k] - low[k]) / cell_size) as i32);

        cells.entry(key).or_insert(Cell::EMPTY).add(splats, i);
    }

    cells
}

/// About `count` splats standing for those of `indices`, and the size of the cells they were merged by (0 for `count`
/// splats or fewer, kept as they are)
fn merged(splats: &PlacedSplats, indices: &[usize], count: usize) -> (PlacedSplats, f64) {
    if indices.len() <= count {
        return (subset(splats, indices), 0.0);
    }

    let (middle, half) = bounds(splats, indices);
    let low: [f32; 3] = std::array::from_fn(|k| middle[k] - half[k]);
    let mut half_sizes = half;

    half_sizes.sort_by(f32::total_cmp);

    // `count` cells over the box's largest face: a capture's splats lie on surfaces (the ground, the façades)
    let mut cell_size = f64::from((4.0 * half_sizes[1] * half_sizes[2] / count as f32).sqrt());
    let mut cells = gather_cells(splats, indices, low, cell_size);

    // Too many cells, the splats spread through more than a surface: wider ones
    while cells.len() > count * 5 / 4 {
        cell_size *= 1.25;
        cells = gather_cells(splats, indices, low, cell_size);
    }

    let mut out = subset(splats, &[]);

    for cell in cells.values() {
        cell.merge_into(&mut out);
    }

    (out, cell_size)
}

/// A signed fixed point of 24 bits, little endian; what reaches past them (64 with 17 fractional bits is 2²³) held at
/// their end
fn fixed(v: f32, fractional: u8) -> [u8; 3] {
    const END: i32 = 1 << 23;

    let fixed = ((v * (1u32 << fractional) as f32).round() as i32).clamp(-END, END - 1);
    let bytes = fixed.to_le_bytes();

    [bytes[0], bytes[1], bytes[2]]
}

/// A unit quaternion (x, y, z, w) as SPZ 3's smallest three: the largest's index in the top 2 bits, the three others of
/// 10 bits (a sign, 9 bits of magnitude up to 1/√2), the last in the lowest bits
fn smallest_three(q: [f32; 4]) -> [u8; 4] {
    const MASK: f32 = ((1 << 9) - 1) as f32;

    let length = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
    let mut q = q.map(|v| v / length);
    let largest = (0..4).max_by(|&a, &b| q[a].abs().total_cmp(&q[b].abs())).unwrap_or(3);

    if q[largest] < 0.0 {
        q = q.map(|v| -v);
    }

    let mut packed = 0u32;

    for (_, &v) in q.iter().enumerate().filter(|&(i, _)| i != largest) {
        let magnitude = ((v.abs() / std::f32::consts::FRAC_1_SQRT_2).min(1.0) * MASK).round() as u32;

        packed = packed << 10 | u32::from(v < 0.0) << 9 | magnitude;
    }

    ((largest as u32) << 30 | packed).to_le_bytes()
}

/// An SPZ stream (version 3, gzipped) of splats, their centers less `origin`
fn spz(content: &PlacedSplats, origin: [f32; 3]) -> Vec<u8> {
    let count = content.centers.len();
    let local: Vec<[f32; 3]> = content
        .centers
        .iter()
        .map(|c| std::array::from_fn(|k| c[k] - origin[k]))
        .collect();
    let largest = local.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    // As many fractional bits as the largest offset leaves in 24
    let fractional = (23.0 - (largest + 1e-6).log2().ceil()).clamp(0.0, 24.0) as u8;
    let mut out = Vec::with_capacity(16 + count * 20);

    // The header: magic, version, count, then the SH degree (0), the fractional bits, flags and a reserved byte
    out.extend(SPZ_MAGIC.to_le_bytes());
    out.extend(3u32.to_le_bytes());
    out.extend((count as u32).to_le_bytes());
    out.extend([0, fractional, 0, 0]);

    // Then each attribute of every splat in turn: positions, opacities, colors, scales (log), rotations
    for offset in &local {
        for &v in offset {
            out.extend(fixed(v, fractional));
        }
    }

    for i in 0..count {
        out.push((content.opacities[i].clamp(0.0, 1.0) * 255.0).round() as u8);
    }

    for i in 0..count {
        for c in content.colors[i] {
            out.push(
                (((c - 0.5) / SH_C0 * SPZ_COLOR_SCALE + 0.5) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8,
            );
        }
    }

    for i in 0..count {
        for s in content.scales[i] {
            out.push(((s.max(1e-9).ln() + 10.0) * 16.0).round().clamp(0.0, 255.0) as u8);
        }
    }

    for i in 0..count {
        out.extend(smallest_three(content.rotations[i]));
    }

    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());

    gzip.write_all(&out).expect("gzip into memory");
    gzip.finish().expect("gzip into memory")
}

/// The glTF of a tile: one primitive of `KHR_gaussian_splatting`, its SPZ stream (`stream_size` bytes) the binary
/// chunk. Its node turns the tileset's z up back to glTF's y up (the reader turns it again), at `origin`.
///
/// The SPZ extension is the one tilesets carry today: it is not in Khronos's repository, and `CesiumJS` calls it the
/// legacy one (`GltfLoader.js`). The accessors have no buffer view, for the stream holds their values; they are those
/// `CesiumJS` takes from an SPZ stream (`GltfSpzLoader.js`), the opacity being the alpha of `COLOR_0`
fn gltf(stream_size: usize, content: &PlacedSplats, origin: [f32; 3]) -> serde_json::Value {
    const FLOAT: u32 = 5126;
    const UNSIGNED_BYTE: u32 = 5121;

    let [x, y, z] = origin;
    let count = content.centers.len();
    let offsets = || content.centers.iter().map(|&c| Vec3::from(c) - Vec3::from(origin));
    let least = offsets().fold(Vec3::INFINITY, Vec3::min).to_array();
    let largest = offsets().fold(Vec3::NEG_INFINITY, Vec3::max).to_array();

    serde_json::json!({
        "asset": { "version": "2.0", "generator": "isard splat-tiles" },
        "extensionsUsed": [EXTENSION, SPZ],
        "extensionsRequired": [EXTENSION, SPZ],
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "matrix": [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0, x, z, -y, 1] }],
        "meshes": [{ "primitives": [{
            "mode": 0,
            "attributes": {
                "POSITION": 0,
                "COLOR_0": 1,
                "KHR_gaussian_splatting:SCALE": 2,
                "KHR_gaussian_splatting:ROTATION": 3,
            },
            "extensions": { EXTENSION: {
                "kernel": "ellipse",
                "colorSpace": "srgb_rec709_display",
                "extensions": { SPZ: { "bufferView": 0 } },
            } }
        }] }],
        "accessors": [
            { "componentType": FLOAT, "type": "VEC3", "count": count, "min": least, "max": largest },
            { "componentType": UNSIGNED_BYTE, "normalized": true, "type": "VEC4", "count": count },
            { "componentType": FLOAT, "type": "VEC3", "count": count },
            { "componentType": FLOAT, "type": "VEC4", "count": count },
        ],
        "buffers": [{ "byteLength": stream_size }],
        "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": stream_size }],
    })
}

/// A tile's glb: its splats, their centers written less `origin`
fn glb(content: &PlacedSplats, origin: [f32; 3]) -> Vec<u8> {
    let stream = spz(content, origin);
    let json = gltf(stream.len(), content, origin);
    let mut text = serde_json::to_vec(&json).expect("glTF JSON");

    text.resize(text.len().next_multiple_of(4), b' ');

    let mut bin = stream;

    bin.resize(bin.len().next_multiple_of(4), 0);

    let total = 12 + 8 + text.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);

    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);

    out
}

/// What a tile's content is once written
struct Content {
    uri: String,
    /// The box it fills
    extent: Extent,
    splats: usize,
    /// The size of the cells its splats were merged by (`merged`), metres
    cell_size: f64,
}

/// The tiles being written
struct Tiler<'a> {
    splats: &'a PlacedSplats,
    /// Splats at most in a leaf
    leaf: usize,
    /// The tileset's folder
    folder: &'a Path,
    /// Splats merged away at the deepest level, where no child shows them
    lost: usize,
}

impl Tiler<'_> {
    /// Writes a tile's content: the splats of `indices`, thinned to the leaf size
    fn write_content(&self, indices: &[usize], name: &str) -> Result<Content, String> {
        let (content, cell_size) = merged(self.splats, indices, self.leaf);
        let all: Vec<usize> = (0..content.centers.len()).collect();
        let (middle, _) = bounds(&content, &all);
        let uri = format!("tiles/{name}.glb");

        std::fs::write(self.folder.join(&uri), glb(&content, middle)).map_err(|e| e.to_string())?;

        Ok(Content {
            uri,
            extent: Extent::of(&content),
            splats: all.len(),
            cell_size,
        })
    }

    /// The octree under a node: its content, its children cut at the middle of its splats' centers; the tile's JSON,
    /// and its box, which holds its content and its children's
    fn node(&mut self, indices: &[usize], depth: u32, name: &str) -> Result<(serde_json::Value, Extent), String> {
        let content = self.write_content(indices, name)?;

        if indices.len() <= self.leaf || depth >= MAX_DEPTH {
            let tile = serde_json::json!({
                "boundingVolume": content.extent.volume(),
                "geometricError": 0,
                "content": { "uri": content.uri },
            });

            self.lost += indices.len() - content.splats;

            return Ok((tile, content.extent));
        }

        let (middle, _) = bounds(self.splats, indices);
        let mut octants: [Vec<usize>; 8] = Default::default();

        for &i in indices {
            let center = self.splats.centers[i];
            let octant = usize::from(center[0] > middle[0])
                | usize::from(center[1] > middle[1]) << 1
                | usize::from(center[2] > middle[2]) << 2;

            octants[octant].push(i);
        }

        let (children, extents): (Vec<_>, Vec<_>) = octants
            .iter()
            .enumerate()
            .filter(|(_, octant)| !octant.is_empty())
            .map(|(k, octant)| self.node(octant, depth + 1, &format!("{name}-{k}")))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .unzip();
        let extent = extents.into_iter().fold(content.extent, Extent::with);

        // Replaced by its children once a cell is past two pixels at the layer's usual screen-space error (16): a blur
        // no coarser than the splats' own
        let tile = serde_json::json!({
            "boundingVolume": extent.volume(),
            "geometricError": ERROR_PER_CELL * content.cell_size,
            "refine": "REPLACE",
            "content": { "uri": content.uri },
            "children": children,
        });

        Ok((tile, extent))
    }
}

/// The root's transform: east, north, up at the position (WGS 84), the x axis turned clockwise from the east by
/// `heading`
fn placement([lon, lat, height]: [f64; 3], heading: f64) -> [f64; 16] {
    let [east, north, up] = enu(lon, lat);
    let (sin, cos) = heading.to_radians().sin_cos();
    let axes = [east * cos - north * sin, north * cos + east * sin, up];

    DMat4::from_cols(
        axes[0].extend(0.0),
        axes[1].extend(0.0),
        axes[2].extend(0.0),
        to_ecef(lon, lat, height).extend(1.0),
    )
    .to_cols_array()
}

/// Cuts the scene into 3D Tiles: what it wrote
pub(crate) fn run(args: &Args) -> Result<String, String> {
    let options = options(args)?;
    let bytes = std::fs::read(&options.input).map_err(|e| format!("{}: {e}", options.input.display()))?;
    let stored = sog::decode(&bytes)?;
    let core = sog::core(&stored.centers);
    let splats = place_splats(stored, options.up, options.scale);
    let (scene, background): (Vec<usize>, Vec<usize>) = (0..splats.centers.len()).partition(|&i| core[i]);

    std::fs::create_dir_all(options.output.join("tiles")).map_err(|e| e.to_string())?;

    let mut tiler = Tiler {
        splats: &splats,
        leaf: options.leaf,
        folder: &options.output,
        lost: 0,
    };
    let (tree, mut extent) = tiler.node(&scene, 0, "0")?;
    // The root's error past any view's: always refined into the scene under it (its own content, the background, added)
    let (_, whole) = bounds(&splats, &scene);
    let error = 4.0 * f64::from(whole.iter().map(|h| h * h).sum::<f32>().sqrt());
    let mut root = serde_json::json!({
        "geometricError": error,
        "refine": "ADD",
        "children": [tree],
    });

    // The background over the scene, thinned to a leaf's size: kilometres away, never refined
    if !background.is_empty() {
        let far = tiler.write_content(&background, "background")?;

        extent = extent.with(far.extent);
        root["content"] = serde_json::json!({ "uri": far.uri });
    }

    root["boundingVolume"] = extent.volume();
    root["transform"] = serde_json::json!(placement(options.position, options.heading));

    let tileset = serde_json::json!({
        "asset": { "version": "1.1", "generator": "isard splat-tiles" },
        "extensionsUsed": ["3DTILES_content_gltf"],
        "extensions": { "3DTILES_content_gltf": {
            "extensionsUsed": [EXTENSION, SPZ],
            "extensionsRequired": [EXTENSION, SPZ],
        } },
        "geometricError": error,
        "root": root,
    });

    std::fs::write(
        options.output.join("tileset.json"),
        serde_json::to_vec_pretty(&tileset).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let lost = if tiler.lost > 0 {
        format!(
            ", {} merged away in leaves at the octree's deepest level (a larger --leaf keeps them)",
            tiler.lost
        )
    } else {
        String::new()
    };

    Ok(format!(
        "{} splats: {} in the scene, {} in the background{lost}; {}",
        splats.centers.len(),
        scene.len(),
        background.len(),
        options.output.join("tileset.json").display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use isard_graphic_engine::formats::gltf::Inflated;
    use isard_layers::city::tiles3d::content::{decode, spz_requests};
    use std::io::Read;

    /// The SPZ streams of a tile, inflated as the page does
    fn inflated(tile: &[u8]) -> Vec<Inflated> {
        spz_requests(tile)
            .unwrap()
            .into_iter()
            .map(|request| {
                let mut bytes = Vec::new();

                GzDecoder::new(&request.bytes[..]).read_to_end(&mut bytes).unwrap();

                Inflated {
                    view: request.view,
                    bytes,
                }
            })
            .collect()
    }

    fn two_splats() -> PlacedSplats {
        PlacedSplats {
            centers: vec![[1.0, 2.0, 3.0], [-4.0, 0.5, 2.0]],
            rotations: vec![[0.0, 0.0, 0.0, 1.0], [0.5, 0.5, 0.5, 0.5]],
            scales: vec![[0.1, 0.2, 0.3], [0.05, 0.05, 0.5]],
            colors: vec![[0.2, 0.5, 0.8], [0.9, 0.1, 0.4]],
            opacities: vec![0.8, 0.3],
        }
    }

    #[test]
    fn a_tile_reads_back_as_written() {
        let splats = two_splats();
        let origin = [1.0, 1.0, 1.0];
        let tile = glb(&splats, origin);
        let streams = inflated(&tile);
        // The reader turns glTF's y up to z up: back to the tileset's axes
        let mesh = decode(&tile, &DMat4::IDENTITY, true, &[], &streams).unwrap();
        let read = &mesh.splats[0];
        let at =
            |i: usize| -> [f64; 3] { std::array::from_fn(|k| f64::from(read.positions[i * 3 + k]) + mesh.anchor[k]) };

        for (i, c) in splats.centers.iter().enumerate() {
            let p = at(i);

            assert!((0..3).all(|k| (p[k] - f64::from(c[k])).abs() < 1e-3), "{p:?} {c:?}");
        }
        // The first splat's covariance: its axes' squared scales, unturned
        let [xx, xy, xz, yy, yz, zz] = read.covariances[0];

        assert!(
            (xx - 0.01).abs() < 0.002 && (yy - 0.04).abs() < 0.006 && (zz - 0.09).abs() < 0.012,
            "{xx} {yy} {zz}"
        );
        assert!(xy.abs() < 1e-3 && xz.abs() < 1e-3 && yz.abs() < 1e-3);
        assert!(read.colors[0][2] > read.colors[0][0]);
    }

    #[test]
    fn a_turned_splat_reads_back_turned() {
        let splats = two_splats();
        let tile = glb(&splats, [0.0; 3]);
        let streams = inflated(&tile);
        let mesh = decode(&tile, &DMat4::IDENTITY, true, &[], &streams).unwrap();
        // The second splat's covariance as written: R diag(s²) Rᵀ
        let r = axes_of(splats.rotations[1]);
        let s2 = splats.scales[1].map(|v| f64::from(v * v));
        let sigma = |a: usize, b: usize| (0..3).map(|k| r.col(k)[a] * s2[k] * r.col(k)[b]).sum::<f64>();
        let expected = [
            sigma(0, 0),
            sigma(0, 1),
            sigma(0, 2),
            sigma(1, 1),
            sigma(1, 2),
            sigma(2, 2),
        ];
        let got = mesh.splats[0].covariances[1].map(f64::from);

        assert!(
            expected.iter().zip(got).all(|(e, g)| (e - g).abs() < 0.02),
            "{expected:?} {got:?}"
        );
    }

    fn args(words: &[&str]) -> Args {
        Args::parse(words.iter().map(|w| (*w).to_owned())).unwrap()
    }

    #[test]
    fn options_that_would_give_no_tiles_are_refused() {
        let given = |name: &str, value: &str| {
            options(&args(&["scene.sog", "out", "--position", "2.35,48.85", name, value])).map(|o| (o.up, o.leaf))
        };

        assert_eq!(given("--up", "-y"), Ok((Up::MinusY, 65_536)));
        assert_eq!(given("--leaf", "1"), Ok((Up::Y, 1)));
        // A leaf of 0 splats never ends; an unknown axis was taken for z
        for (name, value) in [
            ("--leaf", "0"),
            ("--up", "x"),
            ("--up", "z-"),
            ("--scale", "0"),
            ("--scale", "-2"),
            ("--scale", "NaN"),
            ("--heading", "inf"),
        ] {
            assert!(given(name, value).is_err_and(|e| e.starts_with(name)), "{name} {value}");
        }
    }

    #[test]
    fn the_root_stands_where_proj_puts_its_position() {
        // PROJ: `echo 2.3488 48.8534 35 | cct -d 6 +proj=cart +ellps=WGS84`
        let expected = [4_201_215.794_129, 172_322.415_132, 4_779_873.552_440];
        let transform = placement([2.3488, 48.8534, 35.0], 90.0);

        assert!(
            (0..3).all(|k| (transform[12 + k] - expected[k]).abs() < 1e-5),
            "{transform:?}"
        );
        // Turned 90° clockwise from the east, its x axis points to the south: down along the Earth's axis
        assert!(
            (transform[2] + 48.8534f64.to_radians().cos()).abs() < 1e-12,
            "{transform:?}"
        );
    }

    #[test]
    fn an_offset_of_a_power_of_two_keeps_its_side() {
        // The format's 24-bit integers are signed: 2²³ would be -2²³
        assert_eq!(fixed(64.0, 17), [0xff, 0xff, 0x7f]);
        assert_eq!(fixed(-64.0, 17), [0x00, 0x00, 0x80]);
        assert_eq!(fixed(1.0, 17), [0x00, 0x00, 0x02]);
    }

    #[test]
    fn a_tile_s_box_holds_its_splats_whole() {
        let mut splats = two_splats();

        // Long along x, turned a quarter about z: long along y
        splats.scales[1] = [2.0, 0.1, 0.1];
        splats.rotations[1] = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();

        let extent = Extent::of(&subset(&splats, &[1]));

        assert!((extent.high - DVec3::new(-3.7, 6.5, 2.3)).length() < 1e-5, "{extent:?}");
        assert!((extent.low - DVec3::new(-4.3, -5.5, 1.7)).length() < 1e-5, "{extent:?}");
    }

    #[test]
    fn the_same_splats_merge_into_the_same_tile() {
        let count = 400;
        let at = |i: usize| [(i % 20) as f32, (i / 20) as f32, (i % 7) as f32 * 0.01];
        let grid = PlacedSplats {
            centers: (0..count).map(at).collect(),
            rotations: vec![[0.0, 0.0, 0.0, 1.0]; count],
            scales: vec![[0.5; 3]; count],
            colors: vec![[0.5; 3]; count],
            opacities: vec![0.5; count],
        };
        let all: Vec<usize> = (0..count).collect();
        let tile = || spz(&merged(&grid, &all, 40).0, [0.0; 3]);

        assert_eq!(tile(), tile());
    }

    #[test]
    fn one_splat_merges_into_itself() {
        let splats = two_splats();
        let one = PlacedSplats {
            centers: vec![splats.centers[1]; 8],
            rotations: vec![splats.rotations[1]; 8],
            scales: vec![splats.scales[1]; 8],
            colors: vec![splats.colors[1]; 8],
            opacities: vec![splats.opacities[1]; 8],
        };
        let (merged, _) = merged(&one, &(0..8).collect::<Vec<_>>(), 1);
        let mut scales = merged.scales[0];
        let mut expected = splats.scales[1];

        scales.sort_by(f32::total_cmp);
        expected.sort_by(f32::total_cmp);
        assert_eq!(merged.centers.len(), 1);
        assert!((0..3).all(|k| (scales[k] - expected[k]).abs() < 1e-3), "{scales:?}");
        assert!((merged.colors[0][0] - 0.9).abs() < 1e-5);
        // Eight on one another: their coverage, at most opaque
        assert!((merged.opacities[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_tile_s_gltf_holds_what_the_schemas_require() {
        let splats = two_splats();
        let json = gltf(100, &splats, [1.0, 1.0, 1.0]);
        let primitive = &json["meshes"][0]["primitives"][0];
        let splatting = &primitive["extensions"]["KHR_gaussian_splatting"];
        let accessors = json["accessors"].as_array().unwrap();
        let attributes = primitive["attributes"].as_object().unwrap();

        // `KHR_gaussian_splatting`'s schema: `"required": ["colorSpace", "kernel"]`
        assert_eq!(splatting["kernel"], "ellipse");
        assert_eq!(splatting["colorSpace"], "srgb_rec709_display");
        // glTF 2.0's: at least one attribute, each an accessor; `POSITION` with its bounds
        assert_eq!(attributes.len(), 4);
        for index in attributes.values() {
            assert_eq!(accessors[index.as_u64().unwrap() as usize]["count"], 2);
        }
        assert_eq!(accessors[0]["min"], serde_json::json!([-5.0, -0.5, 1.0]));
        assert_eq!(accessors[0]["max"], serde_json::json!([0.0, 1.0, 2.0]));
    }

    /// 20 × 20 × 20 small splats, a metre apart
    fn cube() -> PlacedSplats {
        let count = 8000;
        let at = |i: usize| [(i % 20) as f32, (i / 20 % 20) as f32, (i / 400) as f32];

        PlacedSplats {
            centers: (0..count).map(at).collect(),
            rotations: vec![[0.0, 0.0, 0.0, 1.0]; count],
            scales: vec![[0.1; 3]; count],
            colors: vec![[0.5; 3]; count],
            opacities: vec![0.5; count],
        }
    }

    /// The tile of all of `splats` at a depth of the octree, its leaves of 500 splats, and how many were lost
    fn tile_at(splats: &PlacedSplats, depth: u32) -> (serde_json::Value, usize) {
        let folder = crate::raster::tests::temporary(&format!("splats-{depth}"));

        std::fs::create_dir_all(folder.join("tiles")).unwrap();

        let mut tiler = Tiler {
            splats,
            leaf: 500,
            folder: &folder,
            lost: 0,
        };
        let all: Vec<usize> = (0..splats.centers.len()).collect();
        let (tile, _) = tiler.node(&all, depth, "0").unwrap();
        let lost = tiler.lost;

        std::fs::remove_dir_all(&folder).unwrap();

        (tile, lost)
    }

    #[test]
    fn a_volume_s_error_is_that_of_the_cells_it_was_merged_by() {
        let splats = cube();
        let (tile, lost) = tile_at(&splats, 0);
        // At most 625 cells over a volume of 19 m a side: they are wider than 2 m, where 500 cells over a face would
        // have been 0.85 m wide
        let cell = tile["geometricError"].as_f64().unwrap() / 8.0;

        assert!((2.0..3.0).contains(&cell), "{cell}");
        assert_eq!(tile["children"].as_array().map(Vec::len), Some(8));
        assert_eq!(lost, 0);
    }

    #[test]
    fn splats_merged_at_the_deepest_level_are_counted() {
        let (tile, lost) = tile_at(&cube(), MAX_DEPTH);

        assert_eq!(tile["geometricError"], 0);
        assert!((8000 - 625..8000).contains(&lost), "{lost}");
    }
}
