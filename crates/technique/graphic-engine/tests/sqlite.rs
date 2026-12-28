//! `SQLite` read in place against `SQLite` itself: the databases of `tests/fixtures/sqlite.json` (pages of 512 to 65,536
//! bytes, rows past a page, an index), their schema, every row in rowid order and rows found through an index, as `SQLite`
//! answered (`scripts/test/archives-fixture.ts`).

use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::sqlite::{SqlRow, SqlValue, SqliteFile, Table};
use serde_json::{Value as Json, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// A file's bytes in memory, and how many of them were read
struct Bytes(Vec<u8>, Cell<usize>);

impl ReadBytes for Bytes {
    #[expect(clippy::unused_async_trait_impl, reason = "read at once")]
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = (start + length as usize).min(self.0.len());

        self.1.set(self.1.get() + end - start);

        Ok(self.0[start..end].to_vec())
    }
}

/// The result of a future that waits on nothing
fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("reading memory waits on nothing"),
    }
}

/// Base64 (RFC 4648, with padding) decoded
fn base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let sextets: Vec<u32> = text
        .bytes()
        .filter(|&b| b != b'=')
        .map(|b| ALPHABET.iter().position(|&a| a == b).expect("base64") as u32)
        .collect();

    sextets
        .chunks(4)
        .flat_map(|chunk| {
            let word = chunk.iter().enumerate().fold(0u32, |w, (i, s)| w | (s << (18 - 6 * i)));

            word.to_be_bytes()[1..chunk.len()].to_vec()
        })
        .collect()
}

/// A value as the fixture writes it: bytes as `{ "blob": base64 }`
fn written(value: &SqlValue) -> Json {
    match value {
        SqlValue::Null => Json::Null,
        SqlValue::Integer(n) => json!(n),
        SqlValue::Real(x) => json!(x),
        SqlValue::Text(text) => json!(text),
        SqlValue::Blob(bytes) => json!({ "blob": base64_of(bytes) }),
    }
}

/// Bytes in base64, to compare with the fixture
fn base64_of(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();

    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .enumerate()
            .fold(0u32, |w, (i, &b)| w | (u32::from(b) << (16 - 8 * i)));

        for i in 0..4 {
            out.push(if i <= chunk.len() {
                ALPHABET[(word >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }

    out
}

/// A value of the fixture as a SQL value
fn value(json: &Json) -> SqlValue {
    match json {
        Json::Null => SqlValue::Null,
        Json::String(text) => SqlValue::Text(text.clone()),
        Json::Number(n) => n
            .as_i64()
            .map_or_else(|| SqlValue::Real(n.as_f64().unwrap_or(0.0)), SqlValue::Integer),
        other => SqlValue::Blob(base64(other["blob"].as_str().unwrap_or_default())),
    }
}

/// A row by its columns' names as the file writes them, `rowid` added where the table has one
fn row_json(table: &Table, row: &SqlRow) -> Json {
    let mut record: serde_json::Map<String, Json> = table
        .names
        .iter()
        .cloned()
        .zip(row.values.iter().map(written))
        .collect();

    if let Some(rowid) = row.rowid {
        record.insert("rowid".to_owned(), json!(rowid));
    }
    if let (Some(alias), Some(rowid)) = (table.rowid_alias, row.rowid) {
        record.insert(table.names[alias].clone(), json!(rowid));
    }

    Json::Object(record)
}

fn record_json(record: &HashMap<String, SqlValue>) -> Json {
    Json::Object(record.iter().map(|(k, v)| (k.clone(), written(v))).collect())
}

#[test]
fn sqlite_files_read_as_sqlite_answered() {
    let fixtures = format!("{}/../../../tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let fixture: Json =
        serde_json::from_str(&std::fs::read_to_string(format!("{fixtures}/sqlite.json")).expect("fixture"))
            .expect("JSON");

    assert_eq!(base64(&base64_of(b"tiles!?")), b"tiles!?");
    for database in fixture["databases"].as_array().expect("databases") {
        let name = database["file"].as_str().expect("file");
        let bytes = Bytes(
            std::fs::read(format!("{fixtures}/{name}")).expect("the database"),
            Cell::new(0),
        );
        let file = SqliteFile::new();
        let schema: Vec<Json> = now(file.schema(&bytes))
            .expect("schema")
            .iter()
            .map(|e| json!({ "type": e.kind, "name": e.name, "tableName": e.table, "sql": (!e.sql.is_empty()).then_some(&e.sql) }))
            .collect();

        assert_eq!(Json::from(schema), database["schema"], "{name}: schema");

        for (table, rows) in database["tables"].as_object().expect("tables") {
            let found = now(file.table(&bytes, table)).expect("schema").expect("the table");
            let read: Vec<Json> = now(file.rows(&bytes, &found))
                .expect("rows")
                .into_iter()
                .map(|row| row_json(&found, &row))
                .collect();

            assert_eq!(&Json::from(read), rows, "{name}: {table}");
        }

        for lookup in database["lookups"].as_array().expect("lookups") {
            let columns: Vec<&str> = lookup["columns"]
                .as_array()
                .expect("columns")
                .iter()
                .filter_map(Json::as_str)
                .collect();
            let values: Vec<SqlValue> = lookup["values"].as_array().expect("values").iter().map(value).collect();
            let found =
                now(file.first(&bytes, lookup["table"].as_str().expect("table"), &columns, &values)).expect("read");
            // A record found is by its columns' names in lower case
            let expected = lookup["row"].as_object().map_or(Json::Null, |row| {
                row.iter()
                    .filter(|(name, _)| *name != "rowid")
                    .map(|(name, value)| (name.to_lowercase(), value.clone()))
                    .collect()
            });
            assert_eq!(
                found.as_ref().map_or(Json::Null, record_json),
                expected,
                "{name}: {lookup}"
            );
        }
    }
}

#[test]
fn the_first_columns_of_rows_are_theirs_without_their_overflow_pages() {
    let path = format!(
        "{}/../../../tests/fixtures/archives/pages-512.sqlite",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = Bytes(std::fs::read(path).expect("the database"), Cell::new(0));
    let tables = ["things", "notes"].map(|name| {
        now(SqliteFile::new().table(&bytes, name))
            .expect("schema")
            .expect("the table")
    });
    // The values and the bytes read of the first `count` columns, by a file nothing of which is read yet
    let read = |table: &Table, count: usize| {
        bytes.1.set(0);

        let rows = now(SqliteFile::new().first_columns(&bytes, table, count)).expect("rows");

        (rows, bytes.1.get())
    };
    let mut spared = 0;

    for table in &tables {
        let (whole, whole_bytes) = read(table, usize::MAX);
        let columns = whole.first().map_or(0, |row| row.values.len());

        for count in 0..=columns {
            let (rows, rows_bytes) = read(table, count);

            assert_eq!(rows.len(), whole.len());
            for (row, whole) in rows.iter().zip(&whole) {
                assert_eq!((row.rowid, &row.values[..]), (whole.rowid, &whole.values[..count]));
            }
            assert!(
                rows_bytes <= whole_bytes,
                "{count} columns: {rows_bytes} of {whole_bytes}"
            );
            spared += whole_bytes - rows_bytes;
        }
    }
    assert!(spared > 0, "no overflow page spared");
}
