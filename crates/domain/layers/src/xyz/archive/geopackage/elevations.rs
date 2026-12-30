//! A `GeoPackage`'s elevations (its tiled gridded coverage extension, OGC 17-066r1,
//! <https://docs.ogc.org/is/17-066r1/17-066r1.html>): a table of tiles whose pixels are values, PNGs of 16-bit integers
//! or TIFFs of 32-bit floats. An integer becomes an altitude by its tile's scale and offset
//! (`gpkg_2d_gridded_tile_ancillary`), then the table's (`gpkg_2d_gridded_coverage_ancillary`), which gives the value of
//! a pixel without data too. A relief reads the first such table of the file, its altitudes in metres. A tile is named
//! `gpkg-elevations://<file>/{z}/{x}/{y}`.

use super::{Geopackage, Record, TileTable, number, text};
use crate::xyz::archive::slice;
use crate::xyz::cog::TileValues;
use isard_data::bounds;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::sqlite::SqlValue;
use isard_graphic_engine::formats::tiff;
use std::io::Cursor;
use std::rc::Rc;

/// Before the file's URL in the URL of a tile of elevations
const SCHEME: &str = "gpkg-elevations://";

/// The template of the tiles of elevations of the `GeoPackage` at `file`, for its grid's plans
/// (`template::grid_tile_url`)
#[must_use]
pub fn template(file: &str) -> String {
    format!("{SCHEME}{file}/{{z}}/{{x}}/{{y}}")
}

/// Whether a URL is a `GeoPackage`'s (`.gpkg`, before its query)
#[must_use]
pub fn is_geopackage(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);

    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("gpkg"))
}

/// A tile of a `GeoPackage`'s elevations named by its URL
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElevationTile<'a> {
    /// The file's URL
    pub file: &'a str,
    /// Its level (`zoom_level`), column and row from the north
    pub position: (u8, u32, u32),
}

impl<'a> ElevationTile<'a> {
    /// The tile a URL `gpkg-elevations://<file>/<level>/<column>/<row>` names; None for another URL
    #[must_use]
    pub fn of_url(url: &'a str) -> Option<Self> {
        let mut parts = url.strip_prefix(SCHEME)?.rsplitn(4, '/');
        let row = parts.next()?.parse().ok()?;
        let column = parts.next()?.parse().ok()?;
        let level = parts.next()?.parse().ok()?;
        let file = parts.next().filter(|file| !file.is_empty())?;

        Some(Self {
            file,
            position: (level, column, row),
        })
    }
}

/// The elevations of a `GeoPackage`: its first table of them
#[derive(Clone, Debug, PartialEq)]
pub struct Elevations {
    /// Its table, its CRS and its levels that have tiles
    pub tiles: TileTable,
    /// The box of its grid in its CRS: minimum x, minimum y, maximum x, maximum y
    pub extent: [f64; 4],
    /// Its values are integers to scale, rather than altitudes
    integers: bool,
    /// The scale and the offset of all its tiles
    scaling: Scaling,
    /// The value stored where there is no data, as a pixel holds it (a float of 32 bits: -9999.9 there is not that of the
    /// table, of 64)
    no_data: Option<f32>,
}

/// How a stored integer becomes a value: multiplied by `scale`, then `offset` added
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scaling {
    scale: f64,
    offset: f64,
}

impl Scaling {
    /// The scaling a row gives (`scale` and `offset`; 1 and 0 for one it has not)
    fn of(row: &Record) -> Self {
        let value = |column: &str, default: f64| Some(number(row, column)).filter(|n| n.is_finite()).unwrap_or(default);

        Self {
            scale: value("scale", 1.0),
            offset: value("offset", 0.0),
        }
    }

    fn apply(self, value: f64) -> f64 {
        value * self.scale + self.offset
    }
}

/// The values a tile stores, and its width and height
struct Stored {
    values: Vec<f64>,
    size: (u32, u32),
}

impl Geopackage {
    /// Its elevations; an error if it has none
    pub(in crate::xyz::archive) async fn read_elevations(&self, bytes: &impl ReadBytes) -> Result<Elevations, String> {
        let tables = self.tables_in_grids(bytes, "2d-gridded-coverage").await?;
        let (mut tiles, extent) = tables.into_iter().next().ok_or("a GeoPackage without elevations")?;
        let coverage = self
            .file
            .first(
                bytes,
                "gpkg_2d_gridded_coverage_ancillary",
                &["tile_matrix_set_name"],
                &[SqlValue::Text(tiles.table.clone())],
            )
            .await?
            .ok_or_else(|| format!("table {}: how its values are stored is not in the file", tiles.table))?;
        // A level may be described without a tile (GDAL writes one coarser than the last it fills)
        let index = self.file.index(bytes, &tiles.table, &["zoom_level"]).await?;
        let mut filled = Vec::new();

        for level in tiles.matrices {
            let zoom: i64 = level.id.parse().map_err(|_| format!("a level named {}", level.id))?;
            let zoom = [SqlValue::Integer(zoom)];
            // By the index alone where there is one (GeoPackage asks for it): the row holds the tile's image
            let has_tile = match index {
                Some(index) => self.file.find(bytes, index, &zoom).await?.is_some(),
                None => self
                    .file
                    .first(bytes, &tiles.table, &["zoom_level"], &zoom)
                    .await?
                    .is_some(),
            };

            if has_tile {
                filled.push(level);
            }
        }
        tiles.matrices = filled;

        Ok(Elevations {
            tiles,
            extent,
            integers: text(&coverage, "datatype") == "integer",
            scaling: Scaling::of(&coverage),
            no_data: Some(number(&coverage, "data_null") as f32).filter(|value| !value.is_nan()),
        })
    }

    /// The altitudes of the tile at `position` (level, column, row) of `elevations`, NaN where there is no data, and
    /// its width and height; None where the file has no such tile
    pub(in crate::xyz::archive) async fn elevation_tile(
        &self,
        bytes: &impl ReadBytes,
        elevations: &Elevations,
        (level, column, row): (u8, u32, u32),
    ) -> Result<Option<TileValues>, String> {
        let table = &elevations.tiles.table;
        let position = [i64::from(level), i64::from(column), i64::from(row)].map(SqlValue::Integer);
        let Some(tile) = self
            .file
            .first(bytes, table, &["zoom_level", "tile_column", "tile_row"], &position)
            .await?
        else {
            return Ok(None);
        };
        let Some(SqlValue::Blob(data)) = tile.get("tile_data") else {
            return Ok(None);
        };

        if !elevations.integers {
            let stored = floats(data).await?;

            return Ok(Some(elevations.altitudes(&stored, |value| value)));
        }

        let stored = integers(data)?;
        let id = tile.get("id").cloned().unwrap_or(SqlValue::Null);
        let of_tile = self
            .file
            .first(
                bytes,
                "gpkg_2d_gridded_tile_ancillary",
                &["tpudt_name", "tpudt_id"],
                &[SqlValue::Text(table.clone()), id],
            )
            .await?;
        let of_tile = Scaling::of(&of_tile.unwrap_or_default());

        Ok(Some(elevations.altitudes(&stored, |value| {
            elevations.scaling.apply(of_tile.apply(value))
        })))
    }
}

impl Elevations {
    /// The altitudes of a tile's stored values, each made by `altitude`: the value without data is compared as stored
    fn altitudes(&self, stored: &Stored, altitude: impl Fn(f64) -> f64) -> TileValues {
        let values: Rc<[f32]> = stored
            .values
            .iter()
            .map(|&value| {
                if self.no_data == Some(value as f32) {
                    f32::NAN
                } else {
                    altitude(value) as f32
                }
            })
            .collect();

        (values, stored.size)
    }
}

/// The integers of a PNG tile: one channel of 16 bits
fn integers(png: &[u8]) -> Result<Stored, String> {
    let failed = |error: png::DecodingError| format!("a PNG tile of elevations: {error}");
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info().map_err(failed)?;
    let info = reader.info();
    let size = (info.width, info.height);

    if (info.color_type, info.bit_depth) != (png::ColorType::Grayscale, png::BitDepth::Sixteen) {
        return Err("a PNG tile of elevations is not one channel of 16 bits".to_owned());
    }

    let length = bounds::decoded_size(&[size.0 as usize, size.1 as usize, 2])
        .map_err(|error| format!("a PNG tile of elevations: {error}"))?;
    let mut bytes = vec![0; length];

    reader.next_frame(&mut bytes).map_err(failed)?;

    let values = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&sample| f64::from(u16::from_be_bytes(sample)))
        .collect();

    Ok(Stored { values, size })
}

/// The bytes of a tile, already read from the file, as a TIFF's reader asks for them
struct TileBytes<'a>(&'a [u8]);

impl ReadBytes for TileBytes<'_> {
    #[expect(clippy::unused_async_trait_impl, reason = "in memory already")]
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        Ok(slice(self.0, offset, length))
    }
}

/// The floats of a TIFF tile, an image of its own in strips or in one tile
async fn floats(bytes: &[u8]) -> Result<Stored, String> {
    let file = tiff::read(&TileBytes(bytes)).await?;
    let image = file
        .directories
        .first()
        .ok_or("a TIFF tile of elevations without an image")?;
    let decoding = image.decoding(file.little)?;
    let tiles = image
        .tiles_or_strips()
        .ok_or("a TIFF tile of elevations without its pixels")?;
    let (width, height) = tiles.size;

    if decoding.samples != 1 || decoding.is_encoded_image() {
        return Err("a TIFF tile of elevations is not one channel of numbers".to_owned());
    }

    let length = bounds::decoded_size(&[width as usize, height as usize, 8])
        .map_err(|error| format!("a TIFF tile of elevations: {error}"))?
        / 8;
    let mut values = vec![f64::NAN; length];
    let (across, down) = tiles.across();

    for (part_row, part_column) in (0..down).flat_map(|row| (0..across).map(move |column| (row, column))) {
        let Some(((offset, count), within)) = tiles.tile(part_column, part_row) else {
            continue;
        };
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        let end = start.saturating_add(usize::try_from(count).unwrap_or(usize::MAX));
        let part = bytes.get(start..end).ok_or("a TIFF tile of elevations cut short")?;
        let samples = decoding.samples(part, tiles.tile.0 as usize, tiles.tile.1 as usize)?;

        for row in 0..within.1 as usize {
            let from = row * tiles.tile.0 as usize;
            let to = (part_row as usize * tiles.tile.1 as usize + row) * width as usize
                + part_column as usize * tiles.tile.0 as usize;

            for column in 0..within.0 as usize {
                values[to + column] = samples.get(from + column);
            }
        }
    }

    Ok(Stored {
        values,
        size: (width, height),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt as _;

    #[test]
    fn a_tile_of_elevations_is_named_by_its_file_and_its_position() {
        let url = template("https://a/mnt.gpkg")
            .replace("{z}", "3")
            .replace("{x}", "4")
            .replace("{y}", "5");
        let tile = ElevationTile::of_url(&url).expect("a tile");

        assert_eq!((tile.file, tile.position), ("https://a/mnt.gpkg", (3, 4, 5)));
        assert_eq!(ElevationTile::of_url("gpkg://https://a/mnt.gpkg/t/3/4/5"), None);
        assert_eq!(ElevationTile::of_url("gpkg-elevations://3/4/5"), None);
    }

    /// A PNG of 2 × 1 pixels, grey, of `depth` bits
    fn grey(depth: png::BitDepth, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 2, 1);

        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(depth);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(pixels))
            .expect("a PNG");

        out
    }

    #[test]
    fn a_tile_that_is_not_what_the_standard_says_is_refused() {
        let sixteen = grey(png::BitDepth::Sixteen, &[0, 1, 1, 0]);

        assert_eq!(
            integers(&sixteen).map(|stored| stored.values).ok(),
            Some(vec![1.0, 256.0])
        );
        assert!(integers(&grey(png::BitDepth::Eight, &[1, 2])).is_err());
        assert!(integers(&sixteen[..sixteen.len() / 2]).is_err());
        assert!(integers(b"not a PNG").is_err());

        for tiff in [&b""[..], b"II*\0", b"II*\0\xff\xff\xff\x7f", b"not a TIFF"] {
            assert!(floats(tiff).now_or_never().expect("in memory").is_err());
        }
    }

    #[test]
    fn a_geopackage_is_known_by_its_extension() {
        assert!(is_geopackage("https://a/mnt.GPKG?v=2") && is_geopackage("mnt.gpkg"));
        assert!(!is_geopackage("https://a/mnt.gpkg.zip") && !is_geopackage("gpkg"));
    }

    #[test]
    fn an_integer_is_scaled_by_its_tile_then_by_its_table_but_not_the_value_without_data() {
        let elevations = Elevations {
            tiles: TileTable {
                table: "mnt".to_owned(),
                srs: super::super::srs_of(&Record::default()),
                matrices: Vec::new(),
            },
            extent: [0.0, 0.0, 1.0, 1.0],
            integers: true,
            scaling: Scaling {
                scale: 0.5,
                offset: -100.0,
            },
            no_data: Some(65_535.0),
        };
        let of_tile = Scaling {
            scale: 2.0,
            offset: 10.0,
        };
        let stored = Stored {
            values: vec![0.0, 300.0, 65_535.0],
            size: (3, 1),
        };
        let (altitudes, size) = elevations.altitudes(&stored, |value| elevations.scaling.apply(of_tile.apply(value)));

        // (0 × 2 + 10) × 0.5 - 100, (300 × 2 + 10) × 0.5 - 100
        assert_eq!(altitudes[..2], [-95.0, 205.0]);
        assert!(altitudes[2].is_nan());
        assert_eq!(size, (3, 1));

        // Floats, whose value without data is written with more digits in the table than a pixel holds
        let floats = Elevations {
            integers: false,
            no_data: Some(-9999.9_f64 as f32),
            ..elevations
        };
        let stored = Stored {
            values: vec![12.5, f64::from(-9999.9_f32)],
            size: (2, 1),
        };
        let (altitudes, _) = floats.altitudes(&stored, |value| value);

        assert_eq!(altitudes[..1], [12.5]);
        assert!(altitudes[1].is_nan());
    }
}
