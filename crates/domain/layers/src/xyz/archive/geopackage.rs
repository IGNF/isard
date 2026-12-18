//! `GeoPackage` tiles (OGC 12-128, <https://www.geopackage.org/spec/>; the DGIWG profile's files): tiles in a
//! `SQLite` file, read in place (`graphic_engine::formats::sqlite`). Each tile table has its own grid in its own CRS
//! (`gpkg_tile_matrix_set`, `gpkg_tile_matrix`, `gpkg_spatial_ref_sys`), which the map reprojects as a WMTS's
//! (`reprojection`); its tiles are found by level and position, rows from the north. A tile is named
//! `gpkg://<file>/<table>/{z}/{x}/{y}`, the table's name percent-encoded.

use crate::xyz::tile_matrix_set::TileMatrix;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::sqlite::{SqlValue, SqliteFile};
use std::collections::HashMap;

/// A `GeoPackage`: what was read of it
#[derive(Default)]
pub(super) struct Geopackage {
    file: SqliteFile,
}

/// The CRS of a table, as `gpkg_spatial_ref_sys` holds it
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Srs {
    /// Its identifier in the file
    pub id: i64,
    /// Who defines it (`EPSG`, `NONE`…)
    pub organization: String,
    /// Its code for that organization (an EPSG code)
    pub code: i64,
    /// Its definition, a WKT
    pub definition: String,
}

/// A tile table of a `GeoPackage`: its grid and its CRS
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct TileTable {
    /// The table's name
    pub table: String,
    /// Its CRS
    pub srs: Srs,
    /// Its levels, named by their `zoom_level`
    pub matrices: Vec<TileMatrix>,
}

type Record = HashMap<String, SqlValue>;

fn text(record: &Record, column: &str) -> String {
    match record.get(column) {
        Some(SqlValue::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

fn number(record: &Record, column: &str) -> f64 {
    match record.get(column) {
        Some(SqlValue::Integer(n)) => *n as f64,
        Some(SqlValue::Real(x)) => *x,
        _ => f64::NAN,
    }
}

impl Geopackage {
    /// Every row of `table`, by column name; none for a table the file has not
    async fn records(&self, bytes: &impl ReadBytes, table: &str) -> Result<Vec<Record>, String> {
        let Some(found) = self.file.table(bytes, table).await? else {
            return Ok(Vec::new());
        };
        let rows = self.file.rows(bytes, found.root).await?;

        Ok(rows.into_iter().map(|row| found.named(row)).collect())
    }

    /// Its tile tables, in the order `gpkg_contents` lists them, each with its grid and its CRS
    ///
    /// # Errors
    ///
    /// The file could not be read, or is not `SQLite`'s
    pub async fn tile_tables(&self, bytes: &impl ReadBytes) -> Result<Vec<TileTable>, String> {
        let contents = self.records(bytes, "gpkg_contents").await?;
        let sets = self.records(bytes, "gpkg_tile_matrix_set").await?;
        let levels = self.records(bytes, "gpkg_tile_matrix").await?;
        let systems = self.records(bytes, "gpkg_spatial_ref_sys").await?;
        let tables = contents
            .iter()
            .filter(|content| text(content, "data_type") == "tiles")
            .map(|content| text(content, "table_name"));

        Ok(tables
            .filter_map(|table| {
                let set = sets.iter().find(|set| text(set, "table_name") == table)?;
                let srs_id = number(set, "srs_id") as i64;
                let srs = systems.iter().find(|srs| number(srs, "srs_id") as i64 == srs_id);
                // The top-left corner of every level's tile (0, 0)
                let origin = [number(set, "min_x"), number(set, "max_y")];
                let matrices = levels
                    .iter()
                    .filter(|level| text(level, "table_name") == table)
                    .map(|level| TileMatrix {
                        id: (number(level, "zoom_level") as i64).to_string(),
                        resolution: number(level, "pixel_x_size"),
                        resolution_y: Some(number(level, "pixel_y_size")),
                        origin,
                        tile_width: number(level, "tile_width"),
                        tile_height: number(level, "tile_height"),
                        matrix_width: Some(number(level, "matrix_width")),
                        matrix_height: Some(number(level, "matrix_height")),
                        limits: None,
                    })
                    .collect();

                Some(TileTable {
                    table,
                    srs: Srs {
                        id: srs_id,
                        organization: srs.map(|srs| text(srs, "organization")).unwrap_or_default(),
                        code: srs.map_or(0, |srs| number(srs, "organization_coordsys_id") as i64),
                        definition: srs.map(|srs| text(srs, "definition")).unwrap_or_default(),
                    },
                    matrices,
                })
            })
            .collect())
    }

    /// The bytes of tile z/x/y of `table` (rows from the north, as the file counts them); None where it has none
    ///
    /// # Errors
    ///
    /// The file could not be read
    pub async fn tile(
        &self,
        bytes: &impl ReadBytes,
        table: &str,
        (z, x, y): (u8, u32, u32),
    ) -> Result<Option<Vec<u8>>, String> {
        let position = [i64::from(z), i64::from(x), i64::from(y)].map(SqlValue::Integer);
        let found = self
            .file
            .first(bytes, table, &["zoom_level", "tile_column", "tile_row"], &position)
            .await?;

        Ok(match found.and_then(|mut record| record.remove("tile_data")) {
            Some(SqlValue::Blob(tile)) => Some(tile),
            _ => None,
        })
    }
}

/// A table's name from a tile URL: its percent-encoded bytes (`%2F`) decoded
pub(super) fn table_name(encoded: &str) -> String {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;

    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| encoded.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());

        out.push(hex.unwrap_or(bytes[at]));
        at += if hex.is_some() { 3 } else { 1 };
    }

    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::table_name;

    #[test]
    fn a_table_s_name_is_decoded_from_its_url() {
        assert_eq!(table_name("ortho"), "ortho");
        assert_eq!(table_name("plan%20IGN%2F2024%C3%A9"), "plan IGN/2024é");
        assert_eq!(table_name("100%"), "100%");
    }
}
