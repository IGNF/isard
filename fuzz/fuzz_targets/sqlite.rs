//! A SQLite file as downloaded (an MBTiles archive, a GeoPackage): its schema, then the rows of its tables, a row by its
//! id and the first entries of its indexes. Any input must give rows or an error, never a panic, a hang or a huge
//! allocation.
#![no_main]

use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::sqlite::{SqlValue, SqliteFile};
use libfuzzer_sys::fuzz_target;
use std::pin::pin;
use std::task::{Context, Waker};

/// The file in memory
struct Bytes<'a>(&'a [u8]);

impl ReadBytes for Bytes<'_> {
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = start.saturating_add(length as usize).min(self.0.len());

        Ok(self.0[start..end].to_vec())
    }
}

fuzz_target!(|data: &[u8]| {
    let read = async {
        let (bytes, file) = (Bytes(data), SqliteFile::new());

        for entry in file.schema(&bytes).await?.iter().take(8) {
            if let Some(table) = file.table(&bytes, &entry.name).await? {
                let _ = file.rows(&bytes, &table).await;
                let _ = file.first_columns(&bytes, &table, 1).await;
                let _ = file.row(&bytes, table.root, 1).await;
                if let Some(index) = file.index(&bytes, &entry.name, &["zoom_level"]).await? {
                    let _ = file.find(&bytes, index, &[SqlValue::Integer(3)]).await;
                }
            }
        }

        Ok::<(), String>(())
    };

    // In memory, a read waits on nothing
    let _ = pin!(read).poll(&mut Context::from_waker(Waker::noop()));
});
