//! A LAS, LAZ or COPC file as `isard-layers` (`lidar`) reads it: its header (`las::Header::parse`), its variable length records
//! (`las::Header::vlrs`), its CRS from its WKT (`isard_geodesy::file_crs::read`); a COPC file's info and the octree of its
//! hierarchy pages (`copc::Copc::parse`, `copc::parse_page`); and points decoded to the GPU's vertices as the map's
//! decoding workers decode them (`points::copc_vertices` for a COPC chunk, `points::laz_file_vertices` for a whole
//! file).
//!
//! The vertices are placed here on a grid of the file's own CRS (`frame::PositionGrid`, the header's minimum its origin, z up),
//! where the map places them in ECEF: their bounds and classes read back from them are the file's.

use super::{read, size};
use crate::{Args, Lines};
use glam::DVec3;
use isard_geodesy::file_crs;
use isard_graphic_engine::renderer::meshes::vertices::points::{COLOR, STRIDE};
use isard_layers::lidar::copc::{Copc, Entry, Head, Key, parse_page};
use isard_layers::lidar::frame::PositionGrid;
use isard_layers::lidar::las::Header;
use isard_layers::lidar::points::{self, Layout};
use std::collections::BTreeMap;
use std::path::Path;

/// The names of the usual classes: ASPRS LAS 1.4's, then IGN's `LiDAR HD`
const CLASSES: [(u8, &str); 15] = [
    (0, "never classified"),
    (1, "unclassified"),
    (2, "ground"),
    (3, "low vegetation"),
    (4, "medium vegetation"),
    (5, "high vegetation"),
    (6, "building"),
    (7, "low noise"),
    (9, "water"),
    (17, "bridge deck"),
    (18, "high noise"),
    (64, "permanent structure"),
    (65, "artefact"),
    (66, "virtual point"),
    (67, "miscellaneous building"),
];

/// The grid placing points in the file's own CRS about `origin`: x, y and z as they are, less the origin
fn own_frame(origin: [f64; 3], min: [f64; 2], max: [f64; 2]) -> PositionGrid {
    let [ox, oy, oz] = origin;
    // A square of some extent, the grid interpolating its two nodes a side linearly
    let max = [max[0].max(min[0] + 1.0), max[1].max(min[1] + 1.0)];
    let nodes = PositionGrid::nodes(min, max, 2);

    PositionGrid {
        min,
        max,
        side: 2,
        cubic: false,
        vertical_scale: 1.0,
        base: nodes.iter().map(|[x, y]| DVec3::new(x - ox, y - oy, -oz)).collect(),
        up: vec![DVec3::Z; nodes.len()],
    }
}

/// What the vertices of a decoding say: their count, their bounds in the file's CRS, their classes
fn vertices(out: &mut Lines, vertices: &[u8], origin: [f64; 3]) {
    let count = vertices.len() / STRIDE;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut classes = BTreeMap::<u8, usize>::new();

    for v in vertices.as_chunks::<STRIDE>().0 {
        for i in 0..3 {
            let at = 4 * i;
            let p = f64::from(f32::from_le_bytes([v[at], v[at + 1], v[at + 2], v[at + 3]])) + origin[i];

            min[i] = min[i].min(p);
            max[i] = max[i].max(p);
        }
        *classes.entry(v[COLOR + 3]).or_default() += 1;
    }

    out.line(&format!(
        "  {count} vertices of {STRIDE} bytes (position, color, class, intensity, returns)"
    ));
    if count > 0 {
        out.line(&format!(
            "  their bounds: x {:.2} to {:.2}, y {:.2} to {:.2}, z {:.2} to {:.2}",
            min[0], max[0], min[1], max[1], min[2], max[2]
        ));
    }

    let named: Vec<String> = classes
        .iter()
        .map(|(class, n)| match CLASSES.iter().find(|(c, _)| c == class) {
            Some((_, name)) => format!("{class} {name} ({n})"),
            None => format!("{class} ({n})"),
        })
        .collect();

    if !named.is_empty() {
        out.line(&format!("  classes: {}", named.join(", ")));
    }
}

/// The CRS of a WKT, as the map reads it: its EPSG code, its name, the metres of a unit of z
fn crs(out: &mut Lines, text: &str) {
    let file = file_crs::read(text);
    // The name: the first quoted string of the WKT (its outermost CRS's)
    let name = text.split('"').nth(1).unwrap_or("unnamed");
    let code = file
        .code
        .map_or("no EPSG code known".to_owned(), |c| format!("EPSG:{c}"));
    let vertical = file
        .vertical_scale
        .map_or(String::new(), |s| format!(", z in units of {s} m"));
    let geoid = if file_crs::geoid_by_default(file.code, Some(text)) {
        ", altitudes on the geoid (raised to the ellipsoid by the map)"
    } else {
        ""
    };

    out.line(&format!(
        "CRS (isard_geodesy::file_crs::read): {code}, \"{name}\"{vertical}{geoid}"
    ));
}

/// The hierarchy page of a COPC file: given apart (`--page`), else in the file when it holds it
fn page<'a>(bytes: &'a [u8], copc: &Copc, given: Option<&'a [u8]>) -> Option<&'a [u8]> {
    let page = copc.info.root_page;

    given.or_else(|| {
        let start = usize::try_from(page.offset).ok()?;

        bytes.get(start..start.checked_add(usize::try_from(page.size).ok()?)?)
    })
}

/// The node of a chunk given apart, found by the chunk's size: an error if none has it, or if several do
fn node_of_size(entries: &[Entry], size: usize) -> Result<&Entry, String> {
    let same_size: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.count > 0 && e.size as usize == size)
        .collect();

    match same_size[..] {
        [entry] => Ok(entry),
        [] => Err("--chunk: no node of the page has a chunk of its size".into()),
        _ => {
            let names: Vec<String> = same_size.iter().map(|e| name(&e.key)).collect();

            Err(format!(
                "--chunk: several nodes have a chunk of its size, which one it is cannot be told ({})",
                names.join(", ")
            ))
        }
    }
}

/// A node's name: its depth, x, y and z
fn name(key: &Key) -> String {
    format!("{}-{}-{}-{}", key.depth, key.x, key.y, key.z)
}

/// A COPC file's info, its octree and a chunk decoded
fn copc(out: &mut Lines, bytes: &[u8], args: &Args) -> Result<(), String> {
    let copc = match Copc::parse(bytes)? {
        Head::Ready(copc) => copc,
        Head::More(needed) => {
            out.line(&format!("COPC: its head cut short, {needed} bytes needed"));

            return Ok(());
        }
    };
    let info = &copc.info;
    let [cx, cy, cz] = info.center;

    out.line(&format!(
        "COPC (isard_layers::lidar::copc::Copc::parse): an octree's cube centered {cx:.2}, {cy:.2}, {cz:.2}, \
         {:.1} a side, root spacing {:.3}, LAZ items {}",
        2.0 * info.halfsize,
        info.spacing,
        size(copc.laz.len())
    ));
    out.line(&format!(
        "  its root hierarchy page at byte {}, {}",
        info.root_page.offset,
        size(usize::try_from(info.root_page.size).unwrap_or(usize::MAX))
    ));

    let given = args.option("--page").map(|p| read(Path::new(p))).transpose()?;
    let Some(page) = page(bytes, &copc, given.as_deref()) else {
        out.line("  the page is past the bytes of this file (its head alone): give it with --page <file>");

        return Ok(());
    };
    let entries = parse_page(page)?;
    let points: i64 = entries.iter().map(|e| i64::from(e.count.max(0))).sum();
    let deepest = entries.iter().map(|e| e.key.depth).max().unwrap_or(0);
    let pages = entries.iter().filter(|e| e.count == -1).count();

    out.line(&format!(
        "hierarchy (isard_layers::lidar::copc::parse_page): {} nodes down to depth {deepest}, {points} points, \
         {pages} pages more",
        entries.len()
    ));

    let chunk = args.option("--chunk").map(|c| read(Path::new(c))).transpose()?;
    // The chunk given, its node found by its size; else the first node with points, in the file
    let found: Option<(&Entry, &[u8])> = match &chunk {
        Some(chunk) => Some((node_of_size(&entries, chunk.len())?, chunk.as_slice())),
        None => entries.iter().filter(|e| e.count > 0).find_map(|e| {
            let start = usize::try_from(e.offset).ok()?;

            Some((e, bytes.get(start..start + e.size as usize)?))
        }),
    };
    let Some((entry, chunk)) = found else {
        out.line("  the chunks are past the bytes of this file: give one with --chunk <file>");

        return Ok(());
    };
    let key = entry.key;
    let (min, side) = key.cube(info);
    let header = &copc.header;
    let layout = Layout {
        format: header.point_format,
        record_length: usize::from(header.record_length),
        scale: header.scale,
        offset: header.offset,
    };
    let grid = own_frame(min, [min[0], min[1]], [min[0] + side, min[1] + side]);
    let decoded = points::copc_vertices(chunk, &copc.laz, &layout, &grid, entry.count as u32)?;

    out.line(&format!(
        "node {} (isard_layers::lidar::points::copc_vertices): {} chunk, {} points",
        name(&key),
        size(chunk.len()),
        entry.count
    ));
    vertices(out, &decoded, min);

    Ok(())
}

/// The report of a LAS, LAZ or COPC file
pub(crate) fn report(bytes: &[u8], args: &Args) -> Result<String, String> {
    let header = Header::parse(bytes)?;
    let vlrs = header.vlrs(bytes)?;
    let compressed = header.compressed;
    let is_copc = vlrs.iter().any(|v| v.user == "copc" && v.record == 1);
    let mut out = Lines::default();

    out.line(&format!(
        "{} {}.{} (isard_layers::lidar::las::Header::parse): point format {}, {} bytes a record, {} points",
        if is_copc {
            "COPC, LAZ of LAS"
        } else if compressed {
            "LAZ of LAS"
        } else {
            "LAS"
        },
        header.version.0,
        header.version.1,
        header.point_format,
        header.record_length,
        header.point_count
    ));
    out.line(&format!(
        "  bounds: x {:.2} to {:.2}, y {:.2} to {:.2}, z {:.2} to {:.2}",
        header.min[0], header.max[0], header.min[1], header.max[1], header.min[2], header.max[2]
    ));
    out.line(&format!("  scale {:?}, offset {:?}", header.scale, header.offset));
    out.line(&format!(
        "VLRs (isard_layers::lidar::las::Header::vlrs): {}",
        vlrs.iter()
            .map(|v| format!("{} {} ({})", v.user, v.record, size(v.data.len())))
            .collect::<Vec<_>>()
            .join(", ")
    ));

    match vlrs.iter().find(|v| v.user == "LASF_Projection" && v.record == 2112) {
        Some(v) => crs(&mut out, &String::from_utf8_lossy(v.data).replace('\0', "")),
        None => {
            out.line("CRS: no WKT VLR (the map takes the page's)");
        }
    }

    if is_copc {
        copc(&mut out, bytes, args)?;
    } else if args.option("--page").is_some() || args.option("--chunk").is_some() {
        return Err("--page and --chunk are a COPC file's".into());
    } else {
        let origin = header.min;
        let grid = own_frame(origin, [header.min[0], header.min[1]], [header.max[0], header.max[1]]);
        let decoded = points::laz_file_vertices(bytes, &grid)?;

        out.line("points (isard_layers::lidar::points::laz_file_vertices):");
        vertices(&mut out, &decoded, origin);
    }

    Ok(out.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_frame_gives_the_coordinates_back() {
        let grid = own_frame(
            [652_000.0, 6_861_000.0, 30.0],
            [652_000.0, 6_861_000.0],
            [653_000.0, 6_862_000.0],
        );
        let p = grid.point(652_250.5, 6_861_750.25, 42.0);

        assert!((p - DVec3::new(250.5, 750.25, 12.0)).length() < 1e-9, "{p}");
    }

    #[test]
    fn a_chunk_two_nodes_could_have_is_an_error() {
        let entry = |x: u32, size: u32| Entry {
            key: Key {
                depth: 1,
                x,
                y: 0,
                z: 0,
            },
            offset: 0,
            size,
            count: 10,
        };
        let entries = [entry(0, 100), entry(1, 200), entry(2, 200)];

        assert_eq!(node_of_size(&entries, 100).map(|e| e.key.x), Ok(0));
        assert!(node_of_size(&entries, 300).unwrap_err().contains("no node"));
        assert!(node_of_size(&entries, 200).unwrap_err().contains("(1-1-0-0, 1-2-0-0)"));
    }

    #[test]
    fn vertices_say_their_bounds_and_classes() {
        let mut bytes = Vec::new();

        for (x, class) in [(1.0f32, 2u8), (3.0, 6), (2.0, 6)] {
            for v in [x, 10.0, 0.5] {
                bytes.extend(v.to_le_bytes());
            }
            bytes.extend([255, 255, 255, class, 0, 0, 1, 1]);
        }

        let mut out = Lines::default();

        vertices(&mut out, &bytes, [100.0, 200.0, 300.0]);

        let out = out.finish();

        assert!(out.contains("3 vertices"), "{out}");
        assert!(out.contains("x 101.00 to 103.00, y 210.00 to 210.00"), "{out}");
        assert!(out.contains("2 ground (1), 6 building (2)"), "{out}");
    }
}
