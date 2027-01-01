//! `MBTiles` 1.3 files (<https://github.com/mapbox/mbtiles-spec>): tiles in a `SQLite` file, read in place
//! (`graphic_engine::formats::sqlite`). Its `metadata` table (name, format, bounds, levels, the vector tiles' layers),
//! and its tiles by level and position: the `tiles` table, or the two tables a file that writes each image once keeps
//! them in, behind a `tiles` view (`SHARED_IMAGES`), found through their indexes. Rows counted from the south, as the specification says; gzipped tiles (vector
//! tiles) ungzipped.

use super::gunzip;
use crate::xyz::kept::Once;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::sqlite::{SqlValue, SqliteFile};

/// The deepest level a tile's position is written at (`tile_column` within 30 bits)
const DEEPEST_LEVEL: u8 = 30;
/// The columns of a tile's position, in both layouts
const POSITION: [&str; 3] = ["zoom_level", "tile_column", "tile_row"];

/// The two tables behind the `tiles` view of a file that writes once an image several tiles show
#[derive(Debug, PartialEq, Eq)]
struct SharedImages {
    /// A row a tile: its position and its image's id
    positions: &'static str,
    /// A row an image: its id and its bytes (`tile_data`)
    images: &'static str,
    /// The column of the image's id, in both tables
    id: &'static str,
}

/// The layouts known by their tables' names, a view's query not being read: `MBUtil`'s and Mapbox's, then Planetiler's
/// (its default, its first table `WITHOUT ROWID`)
const SHARED_IMAGES: [SharedImages; 2] = [
    SharedImages {
        positions: "map",
        images: "images",
        id: "tile_id",
    },
    SharedImages {
        positions: "tiles_shallow",
        images: "tiles_data",
        id: "tile_data_id",
    },
];

/// An `MBTiles` file: what was read of it
#[derive(Default)]
pub(super) struct Mbtiles {
    file: SqliteFile,
    /// The tables its tiles are in, once its schema is read; None for the one table `tiles`
    shared_images: Once<Option<&'static SharedImages>, String>,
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
            .rows(bytes, &table)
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
        let name = self
            .shared_images(bytes)
            .await?
            .map_or("tiles", |shared| shared.positions);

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
        let Some(column) = table.column("zoom_level") else {
            return Ok(None);
        };
        let rows = self.file.first_columns(bytes, &table, column + 1).await?;

        Ok(rows
            .into_iter()
            .filter_map(|row| match row.values.get(column) {
                Some(SqlValue::Integer(level)) => u8::try_from(*level).ok(),
                _ => None,
            })
            .max())
    }

    /// The tables its tiles are in; None for the one table `tiles`. An error if it has neither: its tiles would all be
    /// missing without a word
    async fn shared_images(&self, bytes: &impl ReadBytes) -> Result<Option<&'static SharedImages>, String> {
        self.shared_images
            .get_or_load(async {
                let schema = self.file.schema(bytes).await?;
                let has = |kind: &str, name: &str| {
                    schema
                        .iter()
                        .any(|e| e.kind == kind && e.name.eq_ignore_ascii_case(name))
                };
                let shared = SHARED_IMAGES
                    .iter()
                    .find(|shared| has("table", shared.positions) && has("table", shared.images));

                if shared.is_some() || has("table", "tiles") {
                    Ok(shared)
                } else if has("view", "tiles") {
                    Err("an MBTiles file whose `tiles` is a view over tables not known is not read".to_owned())
                } else {
                    Err("an MBTiles file without its `tiles` table".to_owned())
                }
            })
            .await
    }

    /// The bytes of tile z/x/y (rows from the north, as the map counts them), ungzipped; None where the file has none
    ///
    /// # Errors
    ///
    /// The file could not be read
    pub async fn tile(&self, bytes: &impl ReadBytes, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>, String> {
        // A damaged `maxzoom` may ask for any level
        if z > DEEPEST_LEVEL {
            return Ok(None);
        }

        let shared = self.shared_images(bytes).await?;
        // Rows from the south in the file
        let row = (1i64 << z) - 1 - i64::from(y);
        let position = [i64::from(z), i64::from(x), row].map(SqlValue::Integer);
        let data = match shared {
            None => self.file.first(bytes, "tiles", &POSITION, &position).await?,
            Some(shared) => {
                let entry = self.file.first(bytes, shared.positions, &POSITION, &position).await?;

                match entry.and_then(|mut entry| entry.remove(shared.id)) {
                    Some(id) => self.file.first(bytes, shared.images, &[shared.id], &[id]).await?,
                    None => None,
                }
            }
        };

        match data.and_then(|mut record| record.remove("tile_data")) {
            Some(SqlValue::Blob(tile)) if tile.starts_with(&[0x1f, 0x8b]) => gunzip(&tile).map(Some),
            Some(SqlValue::Blob(tile)) => Ok(Some(tile)),
            _ => Ok(None),
        }
    }
}
