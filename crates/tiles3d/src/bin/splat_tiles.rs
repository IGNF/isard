//! `splat-tiles`: a file of Gaussian splats (SOG) cut into 3D Tiles 1.1 with levels of detail, so that a scene of
//! millions draws on a modest GPU what the view needs only (`bun run splats:tiles`, `docs/layers/tiles3d.md`).
//!
//! The scene's own box is cut as an octree: a node of more than `--leaf` splats holds a level of detail, the most
//! visible of its splats (opacity × area) grown to cover as much, and its eight children replace it (`REPLACE`); a leaf
//! holds all of its own. Its background (the splats far outside the box: a capture's sky, kilometres away) is a tile of
//! its own over it (`ADD`), thinned the same way. Each tile a glb of `KHR_gaussian_splatting`, its splats an SPZ stream
//! (version 3, gzip), as `decode::splats` reads them; the scene placed by the root's transform, at a position, turned
//! and scaled.
//!
//!   splat-tiles scene.sog out/ --position 2.3488,48.8534,35 --heading 20 --scale 20 --up -y [--leaf 65536]

use flate2::{Compression, write::GzEncoder};
use isard_tiles3d::decode::{StoredSplats, read_sog, splats_core};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The color of the spherical harmonic of degree 0, and SPZ's quantization of the colors
const SH_C0: f32 = 0.282_094_8;
const SPZ_COLOR_SCALE: f32 = 0.15;
/// "NGSP", SPZ's magic
const SPZ_MAGIC: u32 = 0x5053_474e;
/// The deepest octree: a node this deep is a leaf, however many splats
const MAX_DEPTH: u32 = 12;
/// A level of detail's geometric error in cells of its merged splats (`node`)
const ERROR_PER_CELL: f32 = 8.0;

struct Options {
    input: PathBuf,
    output: PathBuf,
    position: [f64; 3],
    heading: f64,
    scale: f32,
    up: String,
    leaf: usize,
}

fn options() -> Result<Options, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let files: Vec<&String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| !a.starts_with("--") && (*i == 0 || !args[i - 1].starts_with("--")))
        .map(|(_, a)| a)
        .collect();
    let [input, output] = files[..] else {
        return Err("splat-tiles <scene.sog> <out/> --position lon,lat,height [--heading deg] [--scale m] [--up y|-y|z] [--leaf n]".into());
    };
    let position: Vec<f64> = value("--position")
        .ok_or("--position lon,lat,height")?
        .split(',')
        .map(|v| v.parse().map_err(|_| "--position: numbers".to_string()))
        .collect::<Result<_, _>>()?;

    Ok(Options {
        input: input.into(),
        output: output.into(),
        position: [position[0], position[1], position.get(2).copied().unwrap_or(0.0)],
        heading: value("--heading")
            .map_or(Ok(0.0), |v| v.parse())
            .map_err(|_| "--heading: a number")?,
        scale: value("--scale")
            .map_or(Ok(1.0), |v| v.parse())
            .map_err(|_| "--scale: a number")?,
        up: value("--up").unwrap_or_else(|| "y".into()),
        leaf: value("--leaf")
            .map_or(Ok(65_536), |v| v.parse())
            .map_err(|_| "--leaf: a count")?,
    })
}

/// The splats in the tileset's frame: z up, metres
struct Frame {
    centers: Vec<[f32; 3]>,
    rotations: Vec<[f32; 4]>,
    scales: Vec<[f32; 3]>,
    colors: Vec<[f32; 3]>,
    opacities: Vec<f32>,
}

/// A quaternion's product (x, y, z, w)
fn multiply(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;

    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// The scene's splats turned z up (`up`: its own up axis) and scaled to metres
fn to_frame(stored: StoredSplats, up: &str, scale: f32) -> Frame {
    // A quarter turn about x: y up to z up (+), y down to z up (−)
    let angle = match up {
        "y" => std::f32::consts::FRAC_PI_2,
        "-y" => -std::f32::consts::FRAC_PI_2,
        _ => 0.0,
    };
    let (half_sin, half_cos) = (angle / 2.0).sin_cos();
    let turn = [half_sin, 0.0, 0.0, half_cos];
    let (sin, cos) = angle.sin_cos();

    Frame {
        centers: stored
            .centers
            .iter()
            .map(|&[x, y, z]| [x * scale, (y * cos - z * sin) * scale, (y * sin + z * cos) * scale])
            .collect(),
        rotations: stored.rotations.iter().map(|&q| multiply(turn, q)).collect(),
        scales: stored.scales.iter().map(|s| s.map(|v| v * scale)).collect(),
        colors: stored.colors,
        opacities: stored.opacities,
    }
}

/// The box of splats' centers: its middle and half sizes
fn bounds(frame: &Frame, splats: &[usize]) -> ([f32; 3], [f32; 3]) {
    let (lo, hi) = splats
        .iter()
        .fold(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), |(lo, hi), &i| {
            let center = frame.centers[i];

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

/// The splats themselves, as a tile's content
fn subset(frame: &Frame, splats: &[usize]) -> Frame {
    Frame {
        centers: splats.iter().map(|&i| frame.centers[i]).collect(),
        rotations: splats.iter().map(|&i| frame.rotations[i]).collect(),
        scales: splats.iter().map(|&i| frame.scales[i]).collect(),
        colors: splats.iter().map(|&i| frame.colors[i]).collect(),
        opacities: splats.iter().map(|&i| frame.opacities[i]).collect(),
    }
}

/// A 3 × 3 rotation (rows) from a unit quaternion (x, y, z, w)
fn rotation([x, y, z, w]: [f32; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = [x, y, z, w].map(f64::from);

    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

/// The eigenvalues and eigenvectors (the columns) of a symmetric 3 × 3 matrix, by Jacobi's rotations
fn eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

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
        let t = if theta == 0.0 { 1.0 } else { t };
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;

        for k in 0..3 {
            let (akp, akq) = (a[k][p], a[k][q]);

            a[k][p] = c * akp - s * akq;
            a[k][q] = s * akp + c * akq;
        }

        for k in 0..3 {
            let (apk, aqk) = (a[p][k], a[q][k]);

            a[p][k] = c * apk - s * aqk;
            a[q][k] = s * apk + c * aqk;
        }

        for row in &mut v {
            let (vp, vq) = (row[p], row[q]);

            row[p] = c * vp - s * vq;
            row[q] = s * vp + c * vq;
        }
    }

    ([a[0][0], a[1][1], a[2][2]], v)
}

/// A unit quaternion (x, y, z, w) from a rotation (rows; its determinant 1)
fn quaternion(m: [[f64; 3]; 3]) -> [f32; 4] {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;

        [
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
            s / 4.0,
        ]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;

        [
            s / 4.0,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[2][1] - m[1][2]) / s,
        ]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;

        [
            (m[0][1] + m[1][0]) / s,
            s / 4.0,
            (m[1][2] + m[2][1]) / s,
            (m[0][2] - m[2][0]) / s,
        ]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;

        [
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            s / 4.0,
            (m[1][0] - m[0][1]) / s,
        ]
    };

    q.map(|v| v as f32)
}

/// What a cell gathers of its splats, each weighed by its opacity times its area: their weights, centers, second
/// moments (their covariances and the spread of their centers), colors, and the area their opacity covers
#[derive(Default)]
struct Cell {
    weight: f64,
    center: [f64; 3],
    moment: [[f64; 3]; 3],
    color: [f64; 3],
    coverage: f64,
}

/// About `count` splats standing for `splats`: those of each cell of a grid over the box merged into one by their
/// moments (its center their weighed center, its covariance their covariances and their spread, its color their
/// weighed color, its opacity covering as much), the cells as wide as the splats' spacing over the box's largest face
/// (a capture's splats lie on surfaces: the ground, the façades)
fn merged(frame: &Frame, splats: &[usize], count: usize) -> Frame {
    if splats.len() <= count {
        return subset(frame, splats);
    }

    let (middle, half) = bounds(frame, splats);
    let lo: [f32; 3] = std::array::from_fn(|k| middle[k] - half[k]);
    let mut sizes = half;

    sizes.sort_by(f32::total_cmp);

    let mut size = f64::from((4.0 * sizes[1] * sizes[2] / count as f32).sqrt());

    loop {
        let mut cells = std::collections::HashMap::<[i32; 3], Cell>::new();

        for &i in splats {
            let center = frame.centers[i];
            let key = std::array::from_fn(|k| (f64::from(center[k] - lo[k]) / size) as i32);
            let [sa, sb, sc] = frame.scales[i].map(f64::from);
            let mut axes = [sa, sb, sc];

            axes.sort_by(f64::total_cmp);

            let area = axes[1] * axes[2];
            let opacity = f64::from(frame.opacities[i]);
            let weight = opacity * area + 1e-30;
            let turn = rotation(frame.rotations[i]);
            let variances = [sa * sa, sb * sb, sc * sc];
            let cell = cells.entry(key).or_default();

            cell.weight += weight;
            cell.coverage += opacity * area;

            for a in 0..3 {
                cell.center[a] += weight * f64::from(center[a]);
                cell.color[a] += weight * f64::from(frame.colors[i][a]);

                for b in 0..3 {
                    // The splat's covariance, R diag(s²) Rᵀ
                    let sigma: f64 = (0..3).map(|k| turn[a][k] * variances[k] * turn[b][k]).sum();

                    cell.moment[a][b] += weight * (sigma + f64::from(center[a]) * f64::from(center[b]));
                }
            }
        }

        // Too many cells (the splats spread through more than a surface): wider ones
        if cells.len() > count * 5 / 4 {
            size *= 1.25;
            continue;
        }

        let mut out = Frame {
            centers: Vec::with_capacity(cells.len()),
            rotations: Vec::with_capacity(cells.len()),
            scales: Vec::with_capacity(cells.len()),
            colors: Vec::with_capacity(cells.len()),
            opacities: Vec::with_capacity(cells.len()),
        };

        for cell in cells.into_values() {
            let mean = cell.center.map(|v| v / cell.weight);
            let covariance: [[f64; 3]; 3] =
                std::array::from_fn(|a| std::array::from_fn(|b| cell.moment[a][b] / cell.weight - mean[a] * mean[b]));
            let (values, mut vectors) = eigen(covariance);
            // Right-handed axes: a rotation
            let det = vectors[0][0] * (vectors[1][1] * vectors[2][2] - vectors[1][2] * vectors[2][1])
                - vectors[0][1] * (vectors[1][0] * vectors[2][2] - vectors[1][2] * vectors[2][0])
                + vectors[0][2] * (vectors[1][0] * vectors[2][1] - vectors[1][1] * vectors[2][0]);

            if det < 0.0 {
                for row in &mut vectors {
                    row[2] = -row[2];
                }
            }

            let scales = values.map(|v| v.max(1e-12).sqrt());
            let mut axes = scales;

            axes.sort_by(f64::total_cmp);

            out.centers.push(mean.map(|v| v as f32));
            out.rotations.push(quaternion(vectors));
            out.scales.push(scales.map(|v| v as f32));
            out.colors.push(cell.color.map(|v| (v / cell.weight) as f32));
            out.opacities
                .push((cell.coverage / (axes[1] * axes[2]).max(1e-30)).min(1.0) as f32);
        }

        return out;
    }
}

/// 24 bits of fixed point, little endian
fn fixed(v: f32, fractional: u8) -> [u8; 3] {
    let fixed = (v * (1u32 << fractional) as f32).round() as i32;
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
fn spz(frame: &Frame, origin: [f32; 3]) -> Vec<u8> {
    let splats: Vec<usize> = (0..frame.centers.len()).collect();
    let local: Vec<[f32; 3]> = frame
        .centers
        .iter()
        .map(|c| std::array::from_fn(|k| c[k] - origin[k]))
        .collect();
    let largest = local.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    // As many fractional bits as the largest offset leaves in 24
    let fractional = (23.0 - (largest + 1e-6).log2().ceil()).clamp(0.0, 24.0) as u8;
    let mut out = Vec::with_capacity(16 + frame.centers.len() * 20);

    // The header: magic, version, count, then the SH degree (0), the fractional bits, flags and a reserved byte
    out.extend(SPZ_MAGIC.to_le_bytes());
    out.extend(3u32.to_le_bytes());
    out.extend((splats.len() as u32).to_le_bytes());
    out.extend([0, fractional, 0, 0]);

    // Then each attribute of every splat in turn: positions, opacities, colors, scales (log), rotations
    for offset in &local {
        for &v in offset {
            out.extend(fixed(v, fractional));
        }
    }

    for &i in &splats {
        out.push((frame.opacities[i].clamp(0.0, 1.0) * 255.0).round() as u8);
    }

    for &i in &splats {
        for c in frame.colors[i] {
            out.push(
                (((c - 0.5) / SH_C0 * SPZ_COLOR_SCALE + 0.5) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8,
            );
        }
    }

    for &i in &splats {
        for s in frame.scales[i] {
            out.push(((s.max(1e-9).ln() + 10.0) * 16.0).round().clamp(0.0, 255.0) as u8);
        }
    }

    for &i in &splats {
        out.extend(smallest_three(frame.rotations[i]));
    }

    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());

    gzip.write_all(&out).expect("gzip into memory");
    gzip.finish().expect("gzip into memory")
}

/// A glb of one primitive of `KHR_gaussian_splatting`, its SPZ stream the binary chunk; its node back from the tileset's
/// z up to glTF's y up (the reader turns it again), at `origin`
fn glb(stream: &[u8], origin: [f32; 3]) -> Vec<u8> {
    let [x, y, z] = origin;
    let json = serde_json::json!({
        "asset": { "version": "2.0", "generator": "isard splat-tiles" },
        "extensionsUsed": ["KHR_gaussian_splatting", "KHR_gaussian_splatting_compression_spz_2"],
        "extensionsRequired": ["KHR_gaussian_splatting", "KHR_gaussian_splatting_compression_spz_2"],
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "matrix": [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0, x, z, -y, 1] }],
        "meshes": [{ "primitives": [{
            "mode": 0,
            "attributes": {},
            "extensions": { "KHR_gaussian_splatting": { "extensions": {
                "KHR_gaussian_splatting_compression_spz_2": { "bufferView": 0 }
            } } }
        }] }],
        "buffers": [{ "byteLength": stream.len() }],
        "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": stream.len() }],
    });
    let mut text = serde_json::to_vec(&json).expect("glTF JSON");

    text.resize(text.len().next_multiple_of(4), b' ');

    let mut bin = stream.to_vec();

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

/// A tile's box: its middle and half sizes along the axes
fn box_volume((middle, half): ([f32; 3], [f32; 3])) -> serde_json::Value {
    let [cx, cy, cz] = middle;
    let [hx, hy, hz] = half;

    serde_json::json!({ "box": [cx, cy, cz, hx, 0, 0, 0, hy, 0, 0, 0, hz] })
}

/// Writes a tile's content (`splats` thinned to the leaf size), the file's URI
fn write_content(frame: &Frame, splats: &[usize], leaf: usize, out: &Path, name: &str) -> Result<String, String> {
    let content = merged(frame, splats, leaf);
    let all: Vec<usize> = (0..content.centers.len()).collect();
    let (middle, _) = bounds(&content, &all);
    let file = format!("tiles/{name}.glb");

    std::fs::write(out.join(&file), glb(&spz(&content, middle), middle)).map_err(|e| e.to_string())?;

    Ok(file)
}

/// The octree under a node: its content, its children cut at its box's middle; the tile's JSON
fn node(
    frame: &Frame,
    splats: &[usize],
    depth: u32,
    name: &str,
    leaf: usize,
    out: &Path,
) -> Result<serde_json::Value, String> {
    let volume = bounds(frame, splats);
    let uri = write_content(frame, splats, leaf, out, name)?;

    if splats.len() <= leaf || depth >= MAX_DEPTH {
        return Ok(serde_json::json!({
            "boundingVolume": box_volume(volume),
            "geometricError": 0,
            "content": { "uri": uri },
        }));
    }

    let (middle, half) = volume;
    let mut octants: [Vec<usize>; 8] = Default::default();

    for &i in splats {
        let center = frame.centers[i];
        let octant = usize::from(center[0] > middle[0])
            | usize::from(center[1] > middle[1]) << 1
            | usize::from(center[2] > middle[2]) << 2;

        octants[octant].push(i);
    }

    let children = octants
        .iter()
        .enumerate()
        .filter(|(_, octant)| !octant.is_empty())
        .map(|(k, octant)| node(frame, octant, depth + 1, &format!("{name}-{k}"), leaf, out))
        .collect::<Result<Vec<_>, _>>()?;
    // Its error: its level of detail's merged splats, as wide as their cells (the splats' spacing over the box's largest
    // face, `merged`), eight times: replaced by its children once a cell is past two pixels at the layer's usual
    // screen-space error (16), a blur no coarser than the splats' own
    let mut sizes = half;

    sizes.sort_by(f32::total_cmp);

    let error = ERROR_PER_CELL * (4.0 * sizes[1] * sizes[2] / leaf as f32).sqrt();

    Ok(serde_json::json!({
        "boundingVolume": box_volume(volume),
        "geometricError": error,
        "refine": "REPLACE",
        "content": { "uri": uri },
        "children": children,
    }))
}

/// The root's transform: east, north, up at the position (WGS 84), the x axis turned clockwise from the east by
/// `heading`
fn placement([lon, lat, height]: [f64; 3], heading: f64) -> [f64; 16] {
    /// WGS 84: the semi-major axis (m) and the flattening
    const SEMI_MAJOR: f64 = 6_378_137.0;
    const FLATTENING: f64 = 1.0 / 298.257_223_563;

    let e2 = FLATTENING * (2.0 - FLATTENING);
    let (lon, lat, heading) = (lon.to_radians(), lat.to_radians(), heading.to_radians());
    // The prime vertical radius of curvature
    let n = SEMI_MAJOR / (1.0 - e2 * lat.sin().powi(2)).sqrt();
    let origin = [
        (n + height) * lat.cos() * lon.cos(),
        (n + height) * lat.cos() * lon.sin(),
        (n * (1.0 - e2) + height) * lat.sin(),
    ];
    let east = [-lon.sin(), lon.cos(), 0.0];
    let north = [-lat.sin() * lon.cos(), -lat.sin() * lon.sin(), lat.cos()];
    let up = [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
    let x: [f64; 3] = std::array::from_fn(|i| east[i] * heading.cos() - north[i] * heading.sin());
    let y: [f64; 3] = std::array::from_fn(|i| north[i] * heading.cos() + east[i] * heading.sin());

    [
        x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, up[0], up[1], up[2], 0.0, origin[0], origin[1], origin[2], 1.0,
    ]
}

fn main() -> Result<(), String> {
    let options = options()?;
    let bytes = std::fs::read(&options.input).map_err(|e| format!("{}: {e}", options.input.display()))?;
    let stored = read_sog(&bytes)?;
    let core = splats_core(&stored.centers);
    let frame = to_frame(stored, &options.up, options.scale);
    let (scene, background): (Vec<usize>, Vec<usize>) = (0..frame.centers.len()).partition(|&i| core[i]);

    std::fs::create_dir_all(options.output.join("tiles")).map_err(|e| e.to_string())?;

    let tree = node(&frame, &scene, 0, "0", options.leaf, &options.output)?;
    let all: Vec<usize> = (0..frame.centers.len()).collect();
    // The root's error past any view's: always refined into the scene under it (its own content, the background, added)
    let (_, whole) = bounds(&frame, &scene);
    let error = 4.0 * f64::from(whole.iter().map(|h| h * h).sum::<f32>().sqrt());
    let mut root = serde_json::json!({
        "boundingVolume": box_volume(bounds(&frame, &all)),
        "geometricError": error,
        "refine": "ADD",
        "children": [tree],
    });

    // The background over the scene, thinned to a leaf's size: kilometres away, never refined
    if !background.is_empty() {
        let uri = write_content(&frame, &background, options.leaf, &options.output, "background")?;

        root["content"] = serde_json::json!({ "uri": uri });
    }

    root["transform"] = serde_json::json!(placement(options.position, options.heading));

    let tileset = serde_json::json!({
        "asset": { "version": "1.1", "generator": "isard splat-tiles" },
        "extensionsUsed": ["3DTILES_content_gltf"],
        "extensions": { "3DTILES_content_gltf": {
            "extensionsUsed": ["KHR_gaussian_splatting", "KHR_gaussian_splatting_compression_spz_2"],
            "extensionsRequired": ["KHR_gaussian_splatting", "KHR_gaussian_splatting_compression_spz_2"],
        } },
        "geometricError": error,
        "root": root,
    });

    std::fs::write(
        options.output.join("tileset.json"),
        serde_json::to_vec_pretty(&tileset).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    println!(
        "{} splats: {} in the scene, {} in the background; {}",
        frame.centers.len(),
        scene.len(),
        background.len(),
        options.output.join("tileset.json").display()
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use glam::DMat4;
    use isard_tiles3d::decode::{Inflated, decode, spz_requests};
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

    fn frame() -> Frame {
        Frame {
            centers: vec![[1.0, 2.0, 3.0], [-4.0, 0.5, 2.0]],
            rotations: vec![[0.0, 0.0, 0.0, 1.0], [0.5, 0.5, 0.5, 0.5]],
            scales: vec![[0.1, 0.2, 0.3], [0.05, 0.05, 0.5]],
            colors: vec![[0.2, 0.5, 0.8], [0.9, 0.1, 0.4]],
            opacities: vec![0.8, 0.3],
        }
    }

    #[test]
    fn a_tile_reads_back_as_written() {
        let frame = frame();
        let origin = [1.0, 1.0, 1.0];
        let tile = glb(&spz(&frame, origin), origin);
        let streams = inflated(&tile);
        // The reader turns glTF's y up to z up: back to the tileset's frame
        let mesh = decode(&tile, &DMat4::IDENTITY, true, &[], &streams).unwrap();
        let splats = &mesh.splats[0];
        let at =
            |i: usize| -> [f64; 3] { std::array::from_fn(|k| f64::from(splats.positions[i * 3 + k]) + mesh.anchor[k]) };

        for (i, c) in frame.centers.iter().enumerate() {
            let p = at(i);

            assert!((0..3).all(|k| (p[k] - f64::from(c[k])).abs() < 1e-3), "{p:?} {c:?}");
        }
        // The first splat's covariance: its axes' squared scales, unturned
        let [xx, xy, xz, yy, yz, zz] = splats.covariances[0];

        assert!(
            (xx - 0.01).abs() < 0.002 && (yy - 0.04).abs() < 0.006 && (zz - 0.09).abs() < 0.012,
            "{xx} {yy} {zz}"
        );
        assert!(xy.abs() < 1e-3 && xz.abs() < 1e-3 && yz.abs() < 1e-3);
        assert!(splats.colors[0][2] > splats.colors[0][0]);
    }

    #[test]
    fn a_turned_splat_reads_back_turned() {
        let frame = frame();
        let tile = glb(&spz(&frame, [0.0; 3]), [0.0; 3]);
        let streams = inflated(&tile);
        let mesh = decode(&tile, &DMat4::IDENTITY, true, &[], &streams).unwrap();
        // The second splat's covariance as written: R diag(s²) Rᵀ
        let r = rotation(frame.rotations[1]);
        let s2 = frame.scales[1].map(|v| f64::from(v * v));
        let sigma = |a: usize, b: usize| (0..3).map(|k| r[a][k] * s2[k] * r[b][k]).sum::<f64>();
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

    #[test]
    fn one_splat_merges_into_itself() {
        let frame = frame();
        let one = Frame {
            centers: vec![frame.centers[1]; 8],
            rotations: vec![frame.rotations[1]; 8],
            scales: vec![frame.scales[1]; 8],
            colors: vec![frame.colors[1]; 8],
            opacities: vec![frame.opacities[1]; 8],
        };
        let merged = merged(&one, &(0..8).collect::<Vec<_>>(), 1);
        let mut scales = merged.scales[0];
        let mut expected = frame.scales[1];

        scales.sort_by(f32::total_cmp);
        expected.sort_by(f32::total_cmp);
        assert_eq!(merged.centers.len(), 1);
        assert!((0..3).all(|k| (scales[k] - expected[k]).abs() < 1e-3), "{scales:?}");
        assert!((merged.colors[0][0] - 0.9).abs() < 1e-5);
        // Eight on one another: their coverage, at most opaque
        assert!((merged.opacities[0] - 1.0).abs() < 1e-5);
    }
}
