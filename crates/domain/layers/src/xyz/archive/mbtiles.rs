//! `MBTiles` 1.3 files (<https://github.com/mapbox/mbtiles-spec>): tiles in a `SQLite` file, read in place
//! (`graphic_engine::formats::sqlite`). Its `metadata` table (name, format, bounds, levels, the vector tiles' layers),
//! and its tiles by level and position: the `tiles` table, or the `map` and `images` tables a deduplicated file keeps
//! them in, found through their indexes. Rows counted from the south, as the specification says; gzipped tiles (vector
//! tiles) ungzipped.

use super::gunzip;
use crate::xyz::kept::Once;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::sqlite::{SqlValue, SqliteFile};

/// The deepest level a tile's position is written at (`tile_column` within 30 bits)
const DEEPEST_LEVEL: u8 = 30;
/// The columns of a tile's position, in both layouts
const POSITION: [&str; 3] = ["zoom_level", "tile_column", "tile_row"];

/// An `MBTiles` file: what was read of it
#[derive(Default)]
pub(super) struct Mbtiles {
    file: SqliteFile,
    /// Whether its tiles are in `map` and `images` (deduplicated) rather than in `tiles`, once its schema is read
    deduplicated: Once<bool, String>,
}

impl Mbtiles {
    /// Its `metadata` table, by name, in the order of its rows
    ///
    /// # Errors
    ///
    /// The file could not be read, or is not `SQLite`'s
    pub async fn metadata(&self, bytes: &impl ReadBytes) -> Result<Vec<(String, String)>, String> {
        let Some(table) = self.file.table(bytes, "metadata").await? else {
            return Ok(Vec::new());
        };
        let text = |value: Option<&SqlValue>| match value {
            Some(SqlValue::Text(text)) => text.clone(),
            Some(SqlValue::Integer(n)) => n.to_string(),
            Some(SqlValue::Real(x)) => x.to_string(),
            _ => String::new(),
        };

        Ok(self
            .file
            .rows(bytes, table.root)
            .await?
            .into_iter()
            .map(|row| {
                let record = table.named(row);

                (text(record.get("name")), text(record.get("value")))
            })
            .collect())
    }

    /// The deepest level the file has tiles of, which its metadata should say (`maxzoom`) and may not: read in the
    /// tiles' own index, or without one in their rows, their images left unread; None for a file without a tile
    ///
    /// # Errors
    ///
    /// The file could not be read, or is not `SQLite`'s
    pub async fn deepest_level(&self, bytes: &impl ReadBytes) -> Result<Option<u8>, String> {
        let name = if self.is_deduplicated(bytes).await? {
            "map"
        } else {
            "tiles"
        };

        if let Some(index) = self.file.index(bytes, name, &["zoom_level"]).await? {
            for level in (0..=DEEPEST_LEVEL).rev() {
                let tiles = self
                    .file
                    .find(bytes, index, &[SqlValue::Integer(i64::from(level))])
                    .await?;

                if tiles.is_some() {
                    return Ok(Some(level));
                }
            }

            return Ok(None);
        }

        let Some(table) = self.file.table(bytes, name).await? else {
            return Ok(None);
        };
        let Some(column) = table.names.iter().position(|name| name == "zoom_level") else {
            return Ok(None);
        };
        let rows = self.file.first_columns(bytes, table.root, column + 1).await?;

        Ok(rows
            .into_iter()
            .filter_map(|row| match row.values.get(column) {
                Some(SqlValue::Integer(level)) => u8::try_from(*level).ok(),
                _ => None,
            })
            .max())
    }

    /// Whether its tiles are in the `map` and `images` tables of a deduplicated file
    async fn is_deduplicated(&self, bytes: &impl ReadBytes) -> Result<bool, String> {
        self.deduplicated
            .get_or_load(async {
                let schema = self.file.schema(bytes).await?;
                let has = |name: &str| {
                    schema
                        .iter()
                        .any(|e| e.kind == "table" && e.name.eq_ignore_ascii_case(name))
                };

                Ok(has("map") && has("images"))
            })
            .await
    }

    /// The bytes of tile z/x/y (rows from the north, as the map counts them), ungzipped; None where the file has none
    ///
    /// # Errors
    ///
    /// The file could not be read
    pub async fn tile(&self, bytes: &impl ReadBytes, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>, String> {
        let deduplicated = self.is_deduplicated(bytes).await?;
        // Rows from the south in the file
        let row = (1i64 << z) - 1 - i64::from(y);
        let position = [i64::from(z), i64::from(x), row].map(SqlValue::Integer);
        let data = if deduplicated {
            match self.file.first(bytes, "map", &POSITION, &position).await? {
                Some(entry) => match entry.get("tile_id") {
                    Some(id) => {
                        self.file
                            .first(bytes, "images", &["tile_id"], std::slice::from_ref(id))
                            .await?
                    }
                    None => None,
                },
                None => None,
            }
        } else {
            self.file.first(bytes, "tiles", &POSITION, &position).await?
        };

        match data.and_then(|mut record| record.remove("tile_data")) {
            Some(SqlValue::Blob(tile)) if tile.starts_with(&[0x1f, 0x8b]) => gunzip(&tile).map(Some),
            Some(SqlValue::Blob(tile)) => Ok(Some(tile)),
            _ => Ok(None),
        }
    }
}
