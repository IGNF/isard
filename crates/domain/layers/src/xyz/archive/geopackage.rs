//! `GeoPackage` files (OGC 12-128, <https://www.geopackage.org/spec/>; the DGIWG profile's files): tiles and
//! features in a `SQLite` file, read in place (`graphic_engine::formats::sqlite`). Each tile table has its own grid in its own CRS
//! (`gpkg_tile_matrix_set`, `gpkg_tile_matrix`, `gpkg_spatial_ref_sys`), which the map reprojects as a WMTS's
//! (`reprojection`); its tiles are found by level and position, rows from the north. A tile is named
//! `gpkg://<file>/<table>/{z}/{x}/{y}`, the table's name percent-encoded. A feature
//! table's rows are read each with its geometry of its own type, in the table's CRS. Its elevations are tiles of values
//! (`elevations`).

pub mod elevations;

use crate::xyz::kept::Once;
use crate::xyz::tile_matrix_set::TileMatrix;
use elevations::Elevations;
use isard_data::features::formats::wkb;
use isard_data::features::mixed_geometries::MixedGeometries;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::sqlite::{SqlRow, SqlValue, SqliteFile, Table};
use isard_system::FetchError;
use serde::ser::{Serialize, Serializer};
use std::collections::HashMap;
use std::rc::Rc;

/// A `GeoPackage`: what was read of it
#[derive(Default)]
pub(super) struct Geopackage {
    file: SqliteFile,
    /// Its elevations, read once
    pub(super) elevations: Once<Rc<Elevations>, FetchError>,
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

/// A table of the file, as `gpkg_contents` lists it
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Content {
    /// The table's name
    pub table: String,
    /// `tiles`, `features`, `2d-gridded-coverage` (elevations) or another extension's
    pub data_type: String,
    /// Its title
    pub identifier: String,
    /// What it holds, in a sentence
    pub description: String,
    /// The id of its CRS; None for a table without one
    pub srs_id: Option<i64>,
}

/// The features of a table, in the order of their rows
#[derive(Clone, Debug, PartialEq)]
pub struct FeatureTable {
    /// The CRS of their positions; None for a table without one
    pub srs: Option<Srs>,
    /// Each one's geometry
    pub geometries: MixedGeometries,
    /// Their properties as JSON, an object each: their row's columns, named as the file writes them, but the geometry and
    /// the other blobs
    pub properties: String,
}

/// A feature's properties: its row's columns in their order, but its geometry and the other blobs
struct Properties<'a> {
    table: &'a Table,
    row: &'a SqlRow,
    geometry: Option<usize>,
}

impl Serialize for Properties<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let columns = self.table.names.iter().enumerate();

        serializer.collect_map(
            columns
                .filter(|&(i, _)| {
                    Some(i) != self.geometry && !matches!(self.row.values.get(i), Some(SqlValue::Blob(_)))
                })
                .map(|(i, name)| (name, self.value(i))),
        )
    }
}

impl Properties<'_> {
    /// The value of column `i`: the row's id in the column that holds it, null for one the row has not
    fn value(&self, i: usize) -> serde_json::Value {
        if Some(i) == self.table.rowid_alias {
            return self.row.rowid.into();
        }

        match self.row.values.get(i) {
            Some(SqlValue::Integer(n)) => (*n).into(),
            Some(SqlValue::Real(x)) => (*x).into(),
            Some(SqlValue::Text(text)) => text.as_str().into(),
            _ => serde_json::Value::Null,
        }
    }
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

/// The CRS a row of `gpkg_spatial_ref_sys` describes
fn srs_of(record: &Record) -> Srs {
    Srs {
        id: number(record, "srs_id") as i64,
        organization: text(record, "organization"),
        code: number(record, "organization_coordsys_id") as i64,
        definition: text(record, "definition"),
    }
}

/// The id of a CRS in a row; None for null
fn srs_id(record: &Record) -> Option<i64> {
    match record.get("srs_id") {
        Some(SqlValue::Integer(id)) => Some(*id),
        _ => None,
    }
}

/// Whether a level's sizes can make a grid: a tile of at least a pixel, a tile at least, pixels wider than nothing. One of
/// another size is left out, as a file may say anything
fn has_sizes(level: &Record) -> bool {
    let least = |columns: [&str; 2], least: f64| {
        columns.iter().all(|column| {
            let size = number(level, column);

            size.is_finite() && size >= least
        })
    };

    least(["tile_width", "tile_height"], 1.0)
        && least(["matrix_width", "matrix_height"], 1.0)
        && least(["pixel_x_size", "pixel_y_size"], f64::MIN_POSITIVE)
}

impl Geopackage {
    /// Every row of `table`, by column name; none for a table the file has not
    async fn records(&self, bytes: &impl ReadBytes, table: &str) -> Result<Vec<Record>, String> {
        let Some(found) = self.file.table(bytes, table).await? else {
            return Ok(Vec::new());
        };
        let rows = self.file.rows(bytes, &found).await?;

        Ok(rows.into_iter().map(|row| found.named(row)).collect())
    }

    /// Its tile tables, in the order `gpkg_contents` lists them, each with its grid and its CRS
    ///
    /// # Errors
    ///
    /// The file could not be read, or is not `SQLite`'s
    pub async fn tile_tables(&self, bytes: &impl ReadBytes) -> Result<Vec<TileTable>, String> {
        let tables = self.tables_in_grids(bytes, "tiles").await?;

        Ok(tables.into_iter().map(|(table, _)| table).collect())
    }

    /// Its tables of `data_type` whose rows are tiles, in the order `gpkg_contents` lists them, each with the box of its
    /// grid in its CRS (minimum x, minimum y, maximum x, maximum y)
    async fn tables_in_grids(
        &self,
        bytes: &impl ReadBytes,
        data_type: &str,
    ) -> Result<Vec<(TileTable, [f64; 4])>, String> {
        let contents = self.records(bytes, "gpkg_contents").await?;
        let sets = self.records(bytes, "gpkg_tile_matrix_set").await?;
        let levels = self.records(bytes, "gpkg_tile_matrix").await?;
        let systems = self.records(bytes, "gpkg_spatial_ref_sys").await?;
        let tables = contents
            .iter()
            .filter(|content| text(content, "data_type") == data_type)
            .map(|content| text(content, "table_name"));

        Ok(tables
            .filter_map(|table| {
                let set = sets.iter().find(|set| text(set, "table_name") == table)?;
                let srs_id = number(set, "srs_id") as i64;
                let srs = systems.iter().find(|srs| number(srs, "srs_id") as i64 == srs_id);
                // The top-left corner of every level's tile (0, 0)
                let extent = ["min_x", "min_y", "max_x", "max_y"].map(|column| number(set, column));
                let origin = [extent[0], extent[3]];
                let matrices = levels
                    .iter()
                    .filter(|level| text(level, "table_name") == table && has_sizes(level))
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

                let table = TileTable {
                    table,
                    // One the file does not describe: its id alone
                    srs: srs.map_or_else(
                        || Srs {
                            id: srs_id,
                            organization: String::new(),
                            code: 0,
                            definition: String::new(),
                        },
                        srs_of,
                    ),
                    matrices,
                };

                Some((table, extent))
            })
            .collect())
    }

    /// Its tables, in the order `gpkg_contents` lists them
    ///
    /// # Errors
    ///
    /// The file could not be read, or is not `SQLite`'s
    pub async fn contents(&self, bytes: &impl ReadBytes) -> Result<Vec<Content>, String> {
        let contents = self.records(bytes, "gpkg_contents").await?;

        Ok(contents
            .iter()
            .map(|content| Content {
                table: text(content, "table_name"),
                data_type: text(content, "data_type"),
                identifier: text(content, "identifier"),
                description: text(content, "description"),
                srs_id: srs_id(content),
            })
            .collect())
    }

    /// The CRS of id `id`; None for one the file does not have
    ///
    /// # Errors
    ///
    /// The file could not be read, or is not `SQLite`'s
    pub async fn srs(&self, bytes: &impl ReadBytes, id: i64) -> Result<Option<Srs>, String> {
        let found = self
            .file
            .first(bytes, "gpkg_spatial_ref_sys", &["srs_id"], &[SqlValue::Integer(id)])
            .await?;

        Ok(found.as_ref().map(srs_of))
    }

    /// The features of the table `table`
    ///
    /// # Errors
    ///
    /// The file could not be read, or has no such table
    pub async fn features(&self, bytes: &impl ReadBytes, table: &str) -> Result<FeatureTable, String> {
        let name = [SqlValue::Text(table.to_owned())];
        let column = self
            .file
            .first(bytes, "gpkg_geometry_columns", &["table_name"], &name)
            .await?;
        let content = self.file.first(bytes, "gpkg_contents", &["table_name"], &name).await?;
        let found = self
            .file
            .table(bytes, table)
            .await?
            .ok_or_else(|| format!("no table {table}"))?;
        let srs = match column.as_ref().and_then(srs_id).or(content.as_ref().and_then(srs_id)) {
            Some(id) => Some(
                self.srs(bytes, id)
                    .await?
                    .ok_or_else(|| format!("table {table}: no SRS {id} in the file"))?,
            ),
            None => None,
        };
        let geometry_name = column
            .map(|column| text(&column, "column_name"))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "geom".to_owned());
        let geometry = found.column(&geometry_name);
        let rows = self.file.rows(bytes, &found).await?;
        let mut geometries = MixedGeometries::default();

        for row in &rows {
            match geometry.and_then(|i| row.values.get(i)) {
                Some(SqlValue::Blob(blob)) => wkb::write_geopackage_mixed(blob, &mut geometries),
                _ => geometries.none(),
            }
        }

        let properties: Vec<Properties> = rows
            .iter()
            .map(|row| Properties {
                table: &found,
                row,
                geometry,
            })
            .collect();

        Ok(FeatureTable {
            srs,
            geometries,
            properties: serde_json::to_string(&properties).map_err(|error| error.to_string())?,
        })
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

/// A table's name from a tile URL: its percent-encoded bytes (`%2F`) decoded, or as it is when it is not
/// encoded (`100%`)
pub(super) fn table_name(encoded: &str) -> String {
    isard_system::url::decoded(encoded).unwrap_or_else(|| encoded.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Record, has_sizes, table_name};
    use isard_graphic_engine::formats::sqlite::SqlValue;

    #[test]
    fn a_level_whose_sizes_make_no_grid_is_left_out() {
        let level = |column: &str, value: f64| -> Record {
            [
                "tile_width",
                "tile_height",
                "matrix_width",
                "matrix_height",
                "pixel_x_size",
                "pixel_y_size",
            ]
            .into_iter()
            .map(|name| {
                (
                    name.to_owned(),
                    SqlValue::Real(if name == column { value } else { 2.0 }),
                )
            })
            .collect()
        };

        assert!(has_sizes(&level("tile_width", 256.0)) && has_sizes(&level("pixel_y_size", 0.5)));
        for (column, value) in [
            ("tile_width", 0.0),
            ("matrix_height", 0.0),
            ("pixel_x_size", 0.0),
            ("pixel_y_size", -1.0),
            ("matrix_width", f64::INFINITY),
        ] {
            assert!(!has_sizes(&level(column, value)), "{column} {value}");
        }
    }

    #[test]
    fn a_table_s_name_is_decoded_from_its_url() {
        assert_eq!(table_name("ortho"), "ortho");
        assert_eq!(table_name("plan%20IGN%2F2024%C3%A9"), "plan IGN/2024é");
        assert_eq!(table_name("100%"), "100%");
    }
}
