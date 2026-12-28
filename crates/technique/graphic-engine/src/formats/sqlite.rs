//! `SQLite` files read in place, a page at a time, through whatever reads a range of their bytes (an HTTP range
//! request, a file): the schema, a table's rows in rowid order, a row by its id, the first entry of an index starting
//! with given values. Enough to read the tiles of an `MBTiles` file or a `GeoPackage` without the whole file; nothing
//! is written.
//!
//! The file format is `SQLite`'s own (<https://www.sqlite.org/fileformat2.html>): pages of 512 to 65,536 bytes, B-trees
//! of tables (rows by id) and of indexes (keys, the row's id last), records of serial types, payloads longer than a
//! page continued on overflow pages. The pages read are kept (`CACHED_PAGES`), the root pages of a lookup being read
//! again for every tile.

use super::bytes::ReadBytes;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// Pages kept, the least recently used let go first: 512 pages of 4 KB are 2 MB, the B-tree pages of every lookup of
/// a session over a large file
const CACHED_PAGES: usize = 512;

/// A table read whole asks for its next pages together: at most this many in a request (1 MB of 4 KB pages, half of the
/// pages kept)
const READ_AHEAD_PAGES: u32 = 256;

/// Pages of something else between two pages of a table (its rows' overflow pages, an index written with it) read
/// with them rather than by a request each side
const READ_THROUGH_PAGES: u32 = 8;

/// B-tree page types
const INTERIOR_INDEX: u8 = 2;
const INTERIOR_TABLE: u8 = 5;
const LEAF_INDEX: u8 = 10;
const LEAF_TABLE: u8 = 13;

/// A value of a row
#[derive(Clone, Debug, PartialEq)]
pub enum SqlValue {
    /// NULL
    Null,
    /// An integer
    Integer(i64),
    /// A floating-point number
    Real(f64),
    /// Text
    Text(String),
    /// Bytes
    Blob(Vec<u8>),
}

impl SqlValue {
    /// `SQLite`'s order of two values: NULL, then numbers (integers and reals together), then text (binary), then blobs
    #[must_use]
    pub fn compare(&self, other: &Self) -> Ordering {
        match (self.number(), other.number()) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            _ => match (self, other) {
                (Self::Text(a), Self::Text(b)) => a.cmp(b),
                (Self::Blob(a), Self::Blob(b)) => a.cmp(b),
                _ => self.rank().cmp(&other.rank()),
            },
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Integer(value) => Some(*value as f64),
            Self::Real(value) => Some(*value),
            _ => None,
        }
    }

    const fn rank(&self) -> u8 {
        match self {
            Self::Null => 0,
            Self::Integer(_) | Self::Real(_) => 1,
            Self::Text(_) => 2,
            Self::Blob(_) => 3,
        }
    }
}

/// A row of a table: its id and its columns' values in order (an `INTEGER PRIMARY KEY` column holds NULL, the id
/// being `rowid`)
#[derive(Clone, Debug, PartialEq)]
pub struct SqlRow {
    /// The row's id
    pub rowid: i64,
    /// Its values, by column
    pub values: Vec<SqlValue>,
}

/// What the schema says of a table, an index, a view or a trigger (a row of `sqlite_master`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaEntry {
    /// `table`, `index`, `view` or `trigger`
    pub kind: String,
    /// Its name
    pub name: String,
    /// The table it belongs to
    pub table: String,
    /// The root page of its B-tree (0 for a view or a trigger)
    pub root_page: u32,
    /// The statement that made it (empty for an index `SQLite` made itself)
    pub sql: String,
}

/// A table's root page and columns
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// The root page of its B-tree
    pub root: u32,
    /// Its columns' names, lower case
    pub names: Vec<String>,
    /// The column that holds the row's id (`INTEGER PRIMARY KEY`), if any
    pub rowid_alias: Option<usize>,
}

impl Table {
    /// A row's values by column name, the id in its alias column
    #[must_use]
    pub fn named(&self, row: SqlRow) -> HashMap<String, SqlValue> {
        let SqlRow { rowid, values } = row;

        self.names
            .iter()
            .cloned()
            .zip(values.into_iter().chain(std::iter::repeat(SqlValue::Null)))
            .enumerate()
            .map(|(i, (name, value))| {
                let value = if Some(i) == self.rowid_alias {
                    SqlValue::Integer(rowid)
                } else {
                    value
                };

                (name, value)
            })
            .collect()
    }
}

/// A B-tree page's type, its cells' offsets and its right-most child
struct Cells {
    kind: u8,
    offsets: Vec<usize>,
    right: u32,
}

/// The pages read, least recently used first
#[derive(Default)]
struct Pages {
    pages: HashMap<u32, Rc<[u8]>>,
    order: VecDeque<u32>,
}

impl Pages {
    fn get(&mut self, n: u32) -> Option<Rc<[u8]>> {
        let page = self.pages.get(&n)?.clone();

        if let Some(at) = self.order.iter().position(|&m| m == n) {
            self.order.remove(at);
        }
        self.order.push_back(n);

        Some(page)
    }

    fn keep(&mut self, n: u32, page: Rc<[u8]>) {
        if self.pages.insert(n, page).is_none() {
            self.order.push_back(n);
        }
        while self.order.len() > CACHED_PAGES {
            if let Some(old) = self.order.pop_front() {
                self.pages.remove(&old);
            }
        }
    }
}

/// A `SQLite` file read in place (see the module): what was read of it kept, its bytes read through the reader each
/// call is given (the reader of a request: its priority, its cancellation)
#[derive(Default)]
pub struct SqliteFile {
    /// The page size and the bytes of a page in use (its reserved end left out), once read
    head: RefCell<Option<(u64, usize)>>,
    pages: RefCell<Pages>,
    schema: RefCell<Option<Rc<[SchemaEntry]>>>,
}

impl SqliteFile {
    /// A file nothing of which is read yet
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The page size and the usable bytes of a page
    async fn header<R: ReadBytes>(&self, read: &R) -> Result<(u64, usize), String> {
        if let Some(head) = *self.head.borrow() {
            return Ok(head);
        }

        let bytes = read.read_bytes(0, 100).await?;

        if bytes.len() < 100 || &bytes[..15] != b"SQLite format 3" {
            return Err("not a SQLite file".to_owned());
        }

        let size = u16::from_be_bytes([bytes[16], bytes[17]]);
        let page_size = if size == 1 { 65_536 } else { usize::from(size) };
        let head = (page_size as u64, page_size - usize::from(bytes[20]));

        *self.head.borrow_mut() = Some(head);

        Ok(head)
    }

    /// Page `n` (from 1)
    async fn page<R: ReadBytes>(&self, read: &R, n: u32) -> Result<Rc<[u8]>, String> {
        if let Some(page) = self.pages.borrow_mut().get(n) {
            return Ok(page);
        }

        let (page_size, _) = self.header(read).await?;
        let page: Rc<[u8]> = read.read_bytes(u64::from(n - 1) * page_size, page_size).await?.into();

        if page.len() as u64 != page_size {
            return Err(format!("page {n} cut short"));
        }
        self.pages.borrow_mut().keep(n, page.clone());

        Ok(page)
    }

    /// Pages `first` to `first + count - 1` read in one request and kept: the overflow pages of a long payload, which
    /// `SQLite` writes one after the other (the chain is still followed page by page), or a table's next pages
    async fn prefetch<R: ReadBytes>(&self, read: &R, first: u32, count: u32) -> Result<(), String> {
        if count < 2 || self.pages.borrow().pages.contains_key(&first) {
            return Ok(());
        }

        let (page_size, _) = self.header(read).await?;
        let bytes = read
            .read_bytes(u64::from(first - 1) * page_size, u64::from(count) * page_size)
            .await?;
        let mut pages = self.pages.borrow_mut();

        for (n, page) in (first..).zip(bytes.chunks_exact(page_size as usize)) {
            pages.keep(n, page.into());
        }

        Ok(())
    }

    /// The payload of a cell of `size` bytes from `at` on `page`, its overflow pages followed
    async fn payload<R: ReadBytes>(
        &self,
        read: &R,
        page: &[u8],
        at: usize,
        size: usize,
        index: bool,
    ) -> Result<Vec<u8>, String> {
        let (_, usable) = self.header(read).await?;
        let local = local_size(usable, size, index);
        let local_end = |local: usize| {
            page.get(at..at + local)
                .ok_or_else(|| "a cell past its page".to_owned())
        };

        if local == size {
            return Ok(local_end(size)?.to_vec());
        }

        let mut out = Vec::with_capacity(size);

        out.extend_from_slice(local_end(local)?);

        let mut next = be_u32(page, at + local);
        let overflow_pages = (size - local).div_ceil(usable - 4);

        self.prefetch(read, next, u32::try_from(overflow_pages).unwrap_or(u32::MAX))
            .await?;
        while out.len() < size && next > 0 {
            let overflow = self.page(read, next).await?;
            let take = (usable - 4).min(size - out.len());

            out.extend_from_slice(&overflow[4..4 + take]);
            next = be_u32(&overflow, 0);
        }

        Ok(out)
    }

    /// The rows of the table B-tree at `root`, in the order of their ids
    ///
    /// # Errors
    ///
    /// A page that could not be read, or a file that is not `SQLite`'s
    pub async fn rows<R: ReadBytes>(&self, read: &R, root: u32) -> Result<Vec<SqlRow>, String> {
        self.first_columns(read, root, usize::MAX).await
    }

    /// The first `count` values of each row of the table B-tree at `root`, in the order of their ids: a row's overflow
    /// pages (the image of a tile, after its position) are read only when one of these values goes on there
    ///
    /// # Errors
    ///
    /// A page that could not be read, or a file that is not `SQLite`'s
    pub async fn first_columns<R: ReadBytes>(&self, read: &R, root: u32, count: usize) -> Result<Vec<SqlRow>, String> {
        let mut out = Vec::new();
        // Pages still to read, the next on top
        let mut stack = vec![root];

        while let Some(n) = stack.pop() {
            self.prefetch(read, n, pages_ahead(n, &stack)).await?;

            let page = self.page(read, n).await?;
            let cells = cells(&page, n);

            if cells.kind == INTERIOR_TABLE {
                stack.push(cells.right);
                stack.extend(cells.offsets.iter().rev().map(|&at| be_u32(&page, at)));
            } else if cells.kind == LEAF_TABLE {
                for at in cells.offsets {
                    out.push(self.leaf_row(read, &page, at, count).await?);
                }
            }
        }

        Ok(out)
    }

    /// The row of a leaf table cell at `at`, its first `count` values
    async fn leaf_row<R: ReadBytes>(&self, read: &R, page: &[u8], at: usize, count: usize) -> Result<SqlRow, String> {
        let (size, a) = varint(page, at);
        let (rowid, b) = varint(page, at + a);
        let start = at + a + b;
        let (_, usable) = self.header(read).await?;
        let local = local_size(usable, size as usize, false);

        if local < size as usize
            && let Some(held) = page.get(start..start + local)
            && record_length(held, count).is_some_and(|length| length <= local)
        {
            return Ok(SqlRow {
                rowid: rowid as i64,
                values: record(held, count),
            });
        }

        let payload = self.payload(read, page, start, size as usize, false).await?;

        Ok(SqlRow {
            rowid: rowid as i64,
            values: record(&payload, count),
        })
    }

    /// The row of id `rowid` in the table B-tree at `root`, None if there is none
    ///
    /// # Errors
    ///
    /// A page that could not be read
    pub async fn row<R: ReadBytes>(&self, read: &R, root: u32, rowid: i64) -> Result<Option<SqlRow>, String> {
        let mut n = root;

        loop {
            let page = self.page(read, n).await?;
            let cells = cells(&page, n);

            if cells.kind == INTERIOR_TABLE {
                // The first cell whose key (the greatest id on its left) is at least the id
                let cell = cells
                    .offsets
                    .iter()
                    .find(|&&at| varint(&page, at + 4).0 as i64 >= rowid);

                n = cell.map_or(cells.right, |&at| be_u32(&page, at));
                continue;
            }
            if cells.kind != LEAF_TABLE {
                return Ok(None);
            }
            for at in cells.offsets {
                let (_, a) = varint(&page, at);

                if varint(&page, at + a).0 as i64 == rowid {
                    return self.leaf_row(read, &page, at, usize::MAX).await.map(Some);
                }
            }

            return Ok(None);
        }
    }

    /// The first entry of the index B-tree at `root` whose key starts with `prefix`: its values, the row's id last;
    /// None if none does
    ///
    /// # Errors
    ///
    /// A page that could not be read
    pub async fn find<R: ReadBytes>(
        &self,
        read: &R,
        root: u32,
        prefix: &[SqlValue],
    ) -> Result<Option<Vec<SqlValue>>, String> {
        // The entries of the interior cells passed on the way down that start with `prefix`, the deepest last: the
        // first entry is in the left child of such a cell if there is one there, else it is that cell's own
        let mut equal_above: Vec<Vec<SqlValue>> = Vec::new();
        let mut n = root;

        'pages: loop {
            let page = self.page(read, n).await?;
            let cells = cells(&page, n);
            let interior = cells.kind == INTERIOR_INDEX;

            if !interior && cells.kind != LEAF_INDEX {
                break;
            }

            let skip = if interior { 4 } else { 0 };

            for &at in &cells.offsets {
                let (size, length) = varint(&page, at + skip);
                let key = record(
                    &self
                        .payload(read, &page, at + skip + length, size as usize, true)
                        .await?,
                    usize::MAX,
                );
                let order = compare_prefix(&key, prefix);

                if order == Ordering::Equal && !interior {
                    return Ok(Some(key));
                }
                if order != Ordering::Less {
                    if !interior {
                        break 'pages;
                    }
                    if order == Ordering::Equal {
                        equal_above.push(key);
                    }
                    n = be_u32(&page, at);
                    continue 'pages;
                }
            }
            if !interior {
                break;
            }
            n = cells.right;
        }

        Ok(equal_above.pop())
    }

    /// The schema: its tables, indexes, views and triggers
    ///
    /// # Errors
    ///
    /// A page that could not be read, or a file that is not `SQLite`'s
    pub async fn schema<R: ReadBytes>(&self, read: &R) -> Result<Rc<[SchemaEntry]>, String> {
        if let Some(schema) = self.schema.borrow().clone() {
            return Ok(schema);
        }

        let text = |value: Option<&SqlValue>| match value {
            Some(SqlValue::Text(text)) => text.clone(),
            _ => String::new(),
        };
        let schema: Rc<[SchemaEntry]> = self
            .rows(read, 1)
            .await?
            .into_iter()
            .map(|row| SchemaEntry {
                kind: text(row.values.first()),
                name: text(row.values.get(1)),
                table: text(row.values.get(2)),
                root_page: match row.values.get(3) {
                    Some(&SqlValue::Integer(page)) => u32::try_from(page).unwrap_or(0),
                    _ => 0,
                },
                sql: text(row.values.get(4)),
            })
            .collect();

        *self.schema.borrow_mut() = Some(schema.clone());

        Ok(schema)
    }

    /// The table `name` (case aside), None if the file has none
    ///
    /// # Errors
    ///
    /// The schema could not be read
    pub async fn table<R: ReadBytes>(&self, read: &R, name: &str) -> Result<Option<Table>, String> {
        let schema = self.schema(read).await?;
        let entry = schema
            .iter()
            .find(|e| e.kind == "table" && e.name.eq_ignore_ascii_case(name));

        Ok(entry.map(|entry| {
            let (names, rowid_alias) = columns_of(&entry.sql);

            Table {
                root: entry.root_page,
                names,
                rowid_alias,
            }
        }))
    }

    /// The root page of an index of `table` whose first columns are `columns`, in that order (case aside)
    ///
    /// # Errors
    ///
    /// The schema could not be read
    pub async fn index<R: ReadBytes>(&self, read: &R, table: &str, columns: &[&str]) -> Result<Option<u32>, String> {
        let schema = self.schema(read).await?;
        let table_sql = schema
            .iter()
            .find(|e| e.kind == "table" && e.name.eq_ignore_ascii_case(table))
            .map_or("", |e| e.sql.as_str());
        let uniques = uniques_of(table_sql);
        let found = schema.iter().find(|e| {
            if e.kind != "index" || !e.table.eq_ignore_ascii_case(table) {
                return false;
            }

            // One `SQLite` made for a constraint (`sqlite_autoindex_<table>_<n>`): the constraint's columns
            let auto = e
                .name
                .strip_prefix("sqlite_autoindex_")
                .and_then(|rest| rest.rsplit('_').next())
                .and_then(|n| n.parse::<usize>().ok());
            let names = match auto {
                Some(n) => uniques.get(n - 1).cloned().unwrap_or_default(),
                None => columns_of(&e.sql).0,
            };

            columns.len() <= names.len() && columns.iter().zip(&names).all(|(c, name)| c.eq_ignore_ascii_case(name))
        });

        Ok(found.map(|e| e.root_page))
    }

    /// The first row of `table` whose `columns` hold `values`, by column name: by its id when the column holds it,
    /// through an index starting with them, else by reading the table; None if none does
    ///
    /// # Errors
    ///
    /// A page that could not be read
    pub async fn first<R: ReadBytes>(
        &self,
        read: &R,
        table: &str,
        columns: &[&str],
        values: &[SqlValue],
    ) -> Result<Option<HashMap<String, SqlValue>>, String> {
        let Some(found) = self.table(read, table).await? else {
            return Ok(None);
        };

        // The row's id itself: its row straight away
        if let ([column], [SqlValue::Integer(rowid)], Some(alias)) = (columns, values, found.rowid_alias)
            && found.names[alias].eq_ignore_ascii_case(column)
        {
            return Ok(self.row(read, found.root, *rowid).await?.map(|row| found.named(row)));
        }

        if let Some(index) = self.index(read, table, columns).await? {
            let Some(SqlValue::Integer(rowid)) = self
                .find(read, index, values)
                .await?
                .and_then(|key| key.last().cloned())
            else {
                return Ok(None);
            };

            return Ok(self.row(read, found.root, rowid).await?.map(|row| found.named(row)));
        }

        let rows = self.rows(read, found.root).await?;

        Ok(rows.into_iter().map(|row| found.named(row)).find(|record| {
            columns.iter().zip(values).all(|(column, value)| {
                record
                    .get(&column.to_ascii_lowercase())
                    .is_some_and(|held| held.compare(value) == Ordering::Equal)
            })
        }))
    }
}

/// How many pages from page `n` on to read in one request, for the pages of `stack` read after it (the next on top):
/// as far as they follow it closely in the file
fn pages_ahead(n: u32, stack: &[u32]) -> u32 {
    let last = stack
        .iter()
        .rev()
        .scan(n, |last, &next| {
            let close = next > *last && next - *last <= READ_THROUGH_PAGES && next - n < READ_AHEAD_PAGES;

            close.then(|| {
                *last = next;
                next
            })
        })
        .last();

    last.map_or(1, |last| last - n + 1)
}

/// A big-endian `u32` at `at`, 0 past the bytes
fn be_u32(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..at + 4)
        .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// A varint at `at`: its value and its length (1 to 9 bytes, the ninth all 8 bits)
fn varint(bytes: &[u8], at: usize) -> (u64, usize) {
    let byte = |i: usize| bytes.get(at + i).copied().unwrap_or(0);
    let mut value = 0u64;

    for i in 0..8 {
        let b = byte(i);

        value = (value << 7) | u64::from(b & 0x7f);
        if b < 0x80 {
            return (value, i + 1);
        }
    }

    ((value << 8) | u64::from(byte(8)), 9)
}

/// A B-tree page's type, its cells' offsets and its right-most child; page 1 starts with the file's header
fn cells(page: &[u8], n: u32) -> Cells {
    let start = if n == 1 { 100 } else { 0 };
    let byte = |i: usize| page.get(start + i).copied().unwrap_or(0);
    let kind = byte(0);
    let count = usize::from(u16::from_be_bytes([byte(3), byte(4)]));
    let interior = kind == INTERIOR_INDEX || kind == INTERIOR_TABLE;
    let pointers = start + if interior { 12 } else { 8 };
    let offsets = (0..count)
        .map(|i| {
            let at = pointers + 2 * i;

            usize::from(u16::from_be_bytes([
                page.get(at).copied().unwrap_or(0),
                page.get(at + 1).copied().unwrap_or(0),
            ]))
        })
        .collect();
    let right = if interior { be_u32(page, start + 8) } else { 0 };

    Cells { kind, offsets, right }
}

/// How many bytes of a cell's payload of `size` bytes its page holds, the rest on overflow pages; `usable`, the bytes
/// of a page in use
const fn local_size(usable: usize, size: usize, index: bool) -> usize {
    let max = if index {
        (usable - 12) * 64 / 255 - 23
    } else {
        usable - 35
    };

    if size <= max {
        return size;
    }

    let min = (usable - 12) * 32 / 255 - 23;
    let k = min + (size - min) % (usable - 4);

    if k <= max { k } else { min }
}

/// The size of a record's header, and the serial types of its first `count` values
fn record_header(bytes: &[u8], count: usize) -> (usize, Vec<u64>) {
    let (header_size, first) = varint(bytes, 0);
    let header_size = header_size as usize;
    let mut types = Vec::new();
    let mut at = first;

    while at < header_size && types.len() < count {
        let (kind, length) = varint(bytes, at);

        types.push(kind);
        at += length;
    }

    (header_size, types)
}

/// The size of a value in a record's body, by its serial type
const fn value_size(kind: u64) -> usize {
    match kind {
        1..=4 => kind as usize,
        5 => 6,
        6 | 7 => 8,
        12.. => ((kind - 12) / 2) as usize,
        _ => 0,
    }
}

/// The bytes a record takes up to the end of its first `count` values; None when `bytes`, its start, cut its header
fn record_length(bytes: &[u8], count: usize) -> Option<usize> {
    let (header_size, types) = record_header(bytes, count);

    (header_size <= bytes.len()).then(|| header_size + types.into_iter().map(value_size).sum::<usize>())
}

/// The first `count` values of a record: its header of serial types, then its body
fn record(bytes: &[u8], count: usize) -> Vec<SqlValue> {
    let (header_size, types) = record_header(bytes, count);
    let mut at = header_size;

    types
        .into_iter()
        .map(|kind| {
            let size = value_size(kind);
            let field = bytes.get(at..at + size).unwrap_or_default();

            at += size;
            match kind {
                0 => SqlValue::Null,
                1..=6 => SqlValue::Integer(signed(field)),
                7 => SqlValue::Real(f64::from_bits(signed(field) as u64)),
                8 => SqlValue::Integer(0),
                9 => SqlValue::Integer(1),
                _ if kind >= 12 && kind % 2 == 0 => SqlValue::Blob(field.to_vec()),
                _ if kind >= 13 => SqlValue::Text(String::from_utf8_lossy(field).into_owned()),
                _ => SqlValue::Null,
            }
        })
        .collect()
}

/// A big-endian signed integer of 1 to 8 bytes
fn signed(bytes: &[u8]) -> i64 {
    let negative = bytes.first().is_some_and(|b| b & 0x80 != 0);
    let start = if negative { -1i64 } else { 0 };

    bytes.iter().fold(start, |value, &b| (value << 8) | i64::from(b))
}

/// Whether a key starts with `prefix` (equal), else which way it is from it
fn compare_prefix(key: &[SqlValue], prefix: &[SqlValue]) -> Ordering {
    prefix
        .iter()
        .enumerate()
        .map(|(i, p)| key.get(i).unwrap_or(&SqlValue::Null).compare(p))
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// The parts of a `CREATE` statement's parentheses, split at their top-level commas
fn parts_of(sql: &str) -> Vec<String> {
    let (Some(open), Some(close)) = (sql.find('('), sql.rfind(')')) else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    let mut depth = 0;
    let mut current = String::new();

    for c in sql[open + 1..close].chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            parts.push(current.trim().to_owned());
            current.clear();
        } else {
            current.push(c);
        }
    }
    parts.push(current.trim().to_owned());

    parts
}

/// A column's name, its quotes taken off, lower case
fn name_of(part: &str) -> String {
    let unquoted = part.trim_start_matches(['"', '`', '[']);
    let end = unquoted
        .find(|c: char| c == '"' || c == '`' || c == ']' || c.is_whitespace())
        .unwrap_or(unquoted.len());

    unquoted[..end].to_ascii_lowercase()
}

/// The words of a part, lower case
fn words(part: &str) -> Vec<String> {
    part.split(|c: char| c.is_whitespace() || c == '(')
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether the words hold `first` followed by `second`
fn has_pair(words: &[String], first: &str, second: &str) -> bool {
    words.windows(2).any(|pair| pair[0] == first && pair[1] == second)
}

/// A column holding the row's id: of type `INTEGER` and its `PRIMARY KEY`
fn is_rowid_alias(part: &str) -> bool {
    let words = words(part);

    words.get(1).is_some_and(|kind| kind == "integer") && has_pair(&words, "primary", "key")
}

/// Whether a part is a table constraint rather than a column
fn is_constraint(part: &str) -> bool {
    words(part)
        .first()
        .is_some_and(|w| ["constraint", "primary", "unique", "check", "foreign"].contains(&w.as_str()))
}

/// The columns of a `CREATE TABLE` (their names, the one holding the row's id) or of a `CREATE INDEX`
fn columns_of(sql: &str) -> (Vec<String>, Option<usize>) {
    let columns: Vec<String> = parts_of(sql)
        .into_iter()
        .filter(|part| !part.is_empty() && !is_constraint(part))
        .collect();

    (
        columns.iter().map(|c| name_of(c)).collect(),
        columns.iter().position(|c| is_rowid_alias(c)),
    )
}

/// The columns of a table's `UNIQUE` and `PRIMARY KEY` constraints (an `INTEGER PRIMARY KEY` aside), in their order:
/// those of the indexes `SQLite` made itself
fn uniques_of(sql: &str) -> Vec<Vec<String>> {
    parts_of(sql)
        .into_iter()
        .filter_map(|part| {
            let words = words(&part);
            let constraint = words
                .iter()
                .position(|w| w == "unique" || w == "primary")
                .filter(|&i| i == 0 || (words.first().is_some_and(|w| w == "constraint") && i == 2));

            if constraint.is_some() {
                let open = part.find('(')?;
                let close = part[open..].find(')')? + open;

                return Some(part[open + 1..close].split(',').map(|c| name_of(c.trim())).collect());
            }
            if is_constraint(&part) || is_rowid_alias(&part) {
                return None;
            }

            (words.iter().any(|w| w == "unique") || has_pair(&words, "primary", "key")).then(|| vec![name_of(&part)])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_varint_is_seven_bits_a_byte_and_the_ninth_byte_whole() {
        assert_eq!(varint(&[0x05], 0), (5, 1));
        assert_eq!(varint(&[0x81, 0x00], 0), (128, 2));
        assert_eq!(varint(&[0xff; 9], 0), (u64::MAX, 9));
    }

    #[test]
    fn a_record_holds_every_serial_type() {
        // Header of 7 bytes: NULL, 1-byte -2, 8-byte real 1.5, 0, 1, text "hé", blob [9]
        let mut bytes = vec![7, 0, 1, 7, 8, 9, 12 + 2 * 3 + 1, 12 + 2];

        bytes[0] = 8;
        bytes.extend_from_slice(&[0xfe]);
        bytes.extend_from_slice(&1.5f64.to_be_bytes());
        bytes.extend_from_slice("hé".as_bytes());
        bytes.push(9);

        assert_eq!(
            record(&bytes, usize::MAX),
            [
                SqlValue::Null,
                SqlValue::Integer(-2),
                SqlValue::Real(1.5),
                SqlValue::Integer(0),
                SqlValue::Integer(1),
                SqlValue::Text("hé".into()),
                SqlValue::Blob(vec![9]),
            ]
        );
    }

    #[test]
    fn pages_that_follow_closely_are_read_together() {
        // The next page on top: 11, 12, then 15 (13 and 14 read through), then one far away
        assert_eq!(pages_ahead(10, &[400, 15, 12, 11]), 6);
        assert_eq!(pages_ahead(10, &[9]), 1);
        assert_eq!(pages_ahead(10, &[]), 1);
        // No further than a request holds
        let long: Vec<u32> = (11..2000).rev().collect();

        assert_eq!(pages_ahead(10, &long), READ_AHEAD_PAGES);
    }

    #[test]
    fn columns_their_row_id_and_the_unique_constraints() {
        let sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, \"Name\" TEXT UNIQUE, n INT, CONSTRAINT c UNIQUE (n, name))";

        assert_eq!(columns_of(sql), (vec!["id".into(), "name".into(), "n".into()], Some(0)));
        assert_eq!(
            uniques_of(sql),
            [vec!["name".to_owned()], vec!["n".to_owned(), "name".to_owned()]]
        );
    }
}
