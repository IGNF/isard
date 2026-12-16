//! `isard inspect`: a file read by the crate that owns its format, as the map reads it, and what that crate understands
//! of it said in a short report, naming the function that read each part. The format is found by the file's first bytes:
//!
//! - `LASF` (LAS, LAZ, the head of a COPC file): `isard-layers`' `lidar` (`inspect::lidar`)
//! - `GRIB`, `CDF` (GRIB2, classic NetCDF): `isard-layers`' `fields` (`inspect::weather`)
//! - `glTF`, `b3dm`, `i3dm`, `pnts`, `cmpt`, a zip (SOG splats): `isard-tiles3d` (`inspect::tiles3d`)
//!
//! ```sh
//! isard inspect crates/domain/layers/data/lidar/paris_header.bin --page crates/domain/layers/data/lidar/paris_page.bin \
//!   --chunk crates/domain/layers/data/lidar/paris_4-4-10-1.laz
//! isard inspect examples/wind/gfs-wind-10m.grib2
//! isard inspect crates/domain/layers/data/tiles3d/lille_L11_00.b3dm
//! ```

mod lidar;
mod tiles3d;
mod weather;

use crate::Args;
use std::path::Path;

/// The formats told apart by their first bytes, and the crate reading each
#[derive(Debug)]
enum Format {
    /// LAS 1.0 to 1.4, LAZ, COPC: `isard-layers`' `lidar`
    Las,
    /// GRIB2, classic NetCDF: `isard-layers`' `fields`
    Grid,
    /// A 3D tile's content (glb, b3dm, i3dm, pnts, cmpt) or SOG splats: `isard-tiles3d`
    Tile,
}

/// The format of a file by its first bytes; an error that says what it may be else
fn format(bytes: &[u8]) -> Result<Format, String> {
    match bytes.get(..4) {
        Some(b"LASF") => Ok(Format::Las),
        Some(b"GRIB" | [b'C', b'D', b'F', _]) => Ok(Format::Grid),
        Some(b"glTF" | b"b3dm" | b"i3dm" | b"pnts" | b"cmpt" | b"PK\x03\x04") => Ok(Format::Tile),
        Some([0x89, b'H', b'D', b'F']) => Err("NetCDF-4 (HDF5): isard reads classic NetCDF only".into()),
        _ => Err(
            "not a format isard reads by its first bytes (LASF, GRIB, CDF, glTF, b3dm, i3dm, pnts, cmpt, a SOG zip); \
             a COPC chunk alone has none: give its file's head, with --page and --chunk"
                .into(),
        ),
    }
}

/// The bytes of a file
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// A byte count, readable
pub(crate) fn size(bytes: usize) -> String {
    match bytes {
        0..1_024 => format!("{bytes} B"),
        1_024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1_024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// The report of `isard inspect`
pub(crate) fn run(args: &Args) -> Result<String, String> {
    let [path] = args.positional.as_slice() else {
        return Err("one file".into());
    };
    let path = Path::new(path);
    let bytes = read(path)?;
    let format = format(&bytes)?;

    if !matches!(format, Format::Las) && (args.option("--page").is_some() || args.option("--chunk").is_some()) {
        return Err("--page and --chunk are a COPC file's".into());
    }

    let report = match format {
        Format::Las => lidar::report(&bytes, args)?,
        Format::Grid => weather::report(&bytes)?,
        Format::Tile => tiles3d::report(&bytes)?,
    };

    Ok(format!("{}: {}\n{report}", path.display(), size(bytes.len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_by_their_first_bytes() {
        assert!(matches!(format(b"LASF\0\0"), Ok(Format::Las)));
        assert!(matches!(format(b"GRIB\0\0\0\x02"), Ok(Format::Grid)));
        assert!(matches!(format(b"CDF\x02"), Ok(Format::Grid)));
        assert!(matches!(format(b"b3dm\x01\0\0\0"), Ok(Format::Tile)));
        assert!(matches!(format(b"PK\x03\x04"), Ok(Format::Tile)));
        assert!(format(b"\x89HDF\r\n").unwrap_err().contains("NetCDF-4"));
        assert!(format(b"\x01\x02").unwrap_err().contains("COPC chunk"));
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(2_048), "2.0 KB");
        assert_eq!(size(3 << 20), "3.0 MB");
    }
}
