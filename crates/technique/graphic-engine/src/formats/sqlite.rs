//! `SQLite` files read in place, a page at a time, through whatever reads a range of their bytes (an HTTP range
//! request, a file): the schema, a table's rows in rowid order, a row by its id, the first entry of an index starting
//! with given values. Enough to read the tiles of an `MBTiles` file or a `GeoPackage` without the whole file; nothing
//! is written.
//!
//! Only the main file is read: changes still in a write-ahead log beside it (`-wal`) are not seen.
//!
//! The file format is `SQLite`'s own (<https://www.sqlite.org/fileformat2.html>): pages of 512 to 65,536 bytes, B-trees
//! of tables (rows by id) and of indexes (keys, the row's id last), records of serial types, payloads longer than a
//! page continued on overflow pages. The pages read are kept (`CACHED_PAGES`), the root pages of a lookup being read
//! again for every tile.
//!
//! A damaged file is an error: its sizes are checked before they are used, and a reading that would not end is stopped
//! (`Visited`): a page met twice while a table is read, a way to a row deeper than any B-tree.
//!
//! - `create`: what a `CREATE` statement of the schema says

mod create;

use self::create::{Index, KeyColumn, TableStatement};
use super::bytes::ReadBytes;
use isard_data::bounds;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};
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

/// The deepest a B-tree is, `SQLite`'s own limit: a lookup goes down that many pages at most
const MAX_DEPTH: usize = 20;

/// The fewest bytes in use of a page: the format's own minimum
const SMALLEST_USABLE: usize = 480;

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
        // Two integers exactly: past 2^53 an f64 holds not each
        if let (Self::Integer(a), Self::Integer(b)) = (self, other) {
            return a.cmp(b);
        }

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
    /// The row's id; None in a table `WITHOUT ROWID`
    pub rowid: Option<i64>,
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

/// A table's root page and columns. Two limits: a column added by `ALTER TABLE … DEFAULT` is NULL in the rows older
/// than it, and a virtual generated column, which the rows do not hold, shifts those after it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// The root page of its B-tree
    pub root: u32,
    /// Its columns' names, as the file writes them (`SQLite` compares them case aside)
    pub names: Vec<String>,
    /// The column that holds the row's id (`INTEGER PRIMARY KEY`), if any
    pub rowid_alias: Option<usize>,
    /// For a table `WITHOUT ROWID`, whose rows are the entries of an index on its primary key: the column of each value
    /// of an entry (the key's columns, then the others). None for the usual table
    pub entry_columns: Option<Vec<usize>>,
}

impl Table {
    /// The column named `name`, case aside
    #[must_use]
    pub fn column(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|held| held.eq_ignore_ascii_case(name))
    }

    /// The row of a table `WITHOUT ROWID` that an entry of its index is
    fn row_of_entry(&self, entry: Vec<SqlValue>, entry_columns: &[usize]) -> SqlRow {
        let mut values = vec![SqlValue::Null; self.names.len()];

        for (value, &column) in entry.into_iter().zip(entry_columns) {
            values[column] = value;
        }

        SqlRow { rowid: None, values }
    }

    /// A row's values by column name in lower case, the id in its alias column
    #[must_use]
    pub fn named(&self, row: SqlRow) -> HashMap<String, SqlValue> {
        let SqlRow { rowid, values } = row;

        self.names
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .zip(values.into_iter().chain(std::iter::repeat(SqlValue::Null)))
            .enumerate()
            .map(|(i, (name, value))| {
                let id = rowid.filter(|_| Some(i) == self.rowid_alias);

                (name, id.map_or(value, SqlValue::Integer))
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

/// What one reading went through, to end that of a damaged file. Each page belongs to one place of one B-tree, and each
/// byte of a page to one cell: a page met again would be followed for ever, and cells sharing their bytes would give as
/// many rows as a page has pointers, each as long as the page
#[derive(Default)]
struct Visited {
    /// The pages of a table read whole, and the overflow pages of any reading. Those of the way down to a row are
    /// counted only (`descend`): a tile's lookup makes no list
    pages: HashSet<u32>,
    /// Pages gone down through
    depth: usize,
    /// The bytes of the B-tree page being read that no cell has taken yet
    left_in_page: usize,
}

impl Visited {
    /// Page `n` of a B-tree, `usable` bytes of it in use
    fn enter(&mut self, n: u32, usable: usize) -> Result<(), String> {
        self.left_in_page = usable;

        self.enter_overflow(n)
    }

    /// The next page of the way down to a row, `usable` bytes of it in use
    fn descend(&mut self, usable: usize) -> Result<(), String> {
        self.left_in_page = usable;
        self.depth += 1;

        if self.depth > MAX_DEPTH {
            return Err("a damaged SQLite file: a B-tree without end".to_owned());
        }

        Ok(())
    }

    /// Page `n` of the overflow chain of a cell
    fn enter_overflow(&mut self, n: u32) -> Result<(), String> {
        if self.pages.insert(n) {
            Ok(())
        } else {
            Err(format!("a damaged SQLite file: page {n} is linked twice"))
        }
    }

    /// `bytes` of the page being read, a cell's
    fn take(&mut self, bytes: usize) -> Result<(), String> {
        self.left_in_page = self
            .left_in_page
            .checked_sub(bytes)
            .ok_or("a damaged SQLite file: cells that overlap")?;

        Ok(())
    }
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
    /// The tables asked for, by the name they were asked by
    tables: RefCell<HashMap<String, Rc<Described>>>,
}

/// A table as its statements and those of its indexes describe it: read once, a table of tiles being asked for at each
/// tile
struct Described {
    table: Rc<Table>,
    statement: TableStatement,
    /// Its indexes of every row on columns: the root page and the columns of each, in the schema's order
    indexes: Vec<(u32, Vec<KeyColumn>)>,
}

impl Described {
    /// The table of `entry`, with its indexes among those of `schema`
    fn read(entry: &SchemaEntry, schema: &[SchemaEntry]) -> Self {
        let statement = TableStatement::read(&entry.sql);
        let automatic = statement.automatic_indexes();
        let indexes = schema
            .iter()
            .filter(|e| e.kind == "index" && e.table.eq_ignore_ascii_case(&entry.name))
            .filter_map(|e| {
                // One `SQLite` made for a constraint (`sqlite_autoindex_<table>_<n>`, from 1): the constraint's columns
                let number = e
                    .name
                    .strip_prefix("sqlite_autoindex_")
                    .and_then(|rest| rest.rsplit('_').next())
                    .and_then(|n| n.parse::<usize>().ok());
                let columns = match number {
                    Some(number) => automatic.get(number.checked_sub(1)?)?.to_vec(),
                    None => Index::read(&e.sql)?.columns,
                };

                Some((e.root_page, columns))
            })
            .collect();
        let table = Rc::new(Table {
            root: entry.root_page,
            rowid_alias: statement.rowid_alias(),
            entry_columns: statement.entry_columns(),
            names: statement.columns.iter().map(|column| column.name.clone()).collect(),
        });

        Self {
            table,
            statement,
            indexes,
        }
    }

    /// The root page of the index that finds a row by the values of `columns` (`SqliteFile::index`)
    fn index(&self, columns: &[&str]) -> Option<u32> {
        if self.statement.without_rowid {
            let key = self.statement.primary_key()?;

            return self.statement.finds(key, columns).then_some(self.table.root);
        }

        self.indexes
            .iter()
            .find(|(_, key)| self.statement.finds(key, columns))
            .map(|&(root, _)| root)
    }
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
        let usable = page_size - usize::from(bytes[20]).min(page_size);

        if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() || usable < SMALLEST_USABLE {
            return Err(format!(
                "a damaged SQLite file: pages of {page_size} bytes, {usable} in use"
            ));
        }
        // 1: UTF-8, 2 and 3: UTF-16 (0 in a file without a table yet)
        if be_u32(&bytes, 56) > 1 {
            return Err("a SQLite file whose text is in UTF-16 is not read".to_owned());
        }

        let head = (page_size as u64, usable);

        *self.head.borrow_mut() = Some(head);

        Ok(head)
    }

    /// Page `n` (from 1)
    async fn page<R: ReadBytes>(&self, read: &R, n: u32) -> Result<Rc<[u8]>, String> {
        if let Some(page) = self.pages.borrow_mut().get(n) {
            return Ok(page);
        }

        let (page_size, _) = self.header(read).await?;
        let before = n.checked_sub(1).ok_or("a damaged SQLite file: a link to page 0")?;
        let page: Rc<[u8]> = read.read_bytes(u64::from(before) * page_size, page_size).await?.into();

        if page.len() as u64 != page_size {
            return Err(format!("page {n} cut short"));
        }
        self.pages.borrow_mut().keep(n, page.clone());

        Ok(page)
    }

    /// Pages `first` to `first + count - 1` read in one request and kept: a table's next pages
    async fn prefetch<R: ReadBytes>(&self, read: &R, first: u32, count: u32) -> Result<(), String> {
        if count < 2 || first == 0 || self.pages.borrow().pages.contains_key(&first) {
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

    /// The payload of a cell of `size` bytes from `at` on `page`, its overflow pages followed. `SQLite` writes them one
    /// after the other: as many as are left are read in one request from the first one not kept, and those it wrote
    /// elsewhere by a request each
    async fn payload<R: ReadBytes>(
        &self,
        read: &R,
        page: &[u8],
        at: usize,
        (size, index): (usize, bool),
        visited: &mut Visited,
    ) -> Result<Vec<u8>, String> {
        let (page_size, usable) = self.header(read).await?;
        let local = local_size(usable, size, index);
        let held = page
            .get(at..at + local)
            .ok_or("a damaged SQLite file: a cell past its page")?;

        visited.take(local)?;
        if local == size {
            return Ok(held.to_vec());
        }

        let mut out = held.to_vec();
        let mut next = be_u32(page, at + local);
        // The first page of the run read in one request, and its bytes
        let mut run: Option<(u32, Vec<u8>)> = None;

        while out.len() < size {
            if next == 0 {
                return Err("a damaged SQLite file: a value cut short".to_owned());
            }

            visited.enter_overflow(next)?;

            let left = size - out.len();
            let kept = self.pages.borrow_mut().get(next);

            if kept.is_none() && run.is_none() {
                let pages = left.div_ceil(usable - 4) as u64;
                let bytes = read
                    .read_bytes(u64::from(next - 1) * page_size, pages * page_size)
                    .await?;

                run = Some((next, bytes));
            }

            let in_run = run.as_ref().and_then(|(first, bytes)| {
                // In 64 bits: a link anywhere in a file over 4 GB would wrap a 32-bit place back into the run
                let start = u64::from(next.checked_sub(*first)?) * page_size;

                bytes.get(usize::try_from(start).ok()?..)?.get(..page_size as usize)
            });
            let kept = match (kept, in_run) {
                (None, None) => Some(self.page(read, next).await?),
                (kept, _) => kept,
            };
            let overflow = kept.as_deref().or(in_run).unwrap_or_default();

            out.extend_from_slice(&overflow[4..4 + left.min(usable - 4)]);
            next = be_u32(overflow, 0);
        }

        Ok(out)
    }

    /// The rows of `table`, in the order of their ids (of their primary key for a table `WITHOUT ROWID`)
    ///
    /// # Errors
    ///
    /// A page that could not be read, or a damaged file
    pub async fn rows<R: ReadBytes>(&self, read: &R, table: &Table) -> Result<Vec<SqlRow>, String> {
        self.first_columns(read, table, usize::MAX).await
    }

    /// The first `count` values of each row of `table`, in the order of `rows`: a row's overflow pages (the image of a
    /// tile, after its position) are read only when one of these values goes on there. A table `WITHOUT ROWID` gives
    /// its rows whole
    ///
    /// # Errors
    ///
    /// A page that could not be read, or a damaged file
    pub async fn first_columns<R: ReadBytes>(
        &self,
        read: &R,
        table: &Table,
        count: usize,
    ) -> Result<Vec<SqlRow>, String> {
        let Some(entry_columns) = &table.entry_columns else {
            return self.table_rows(read, table.root, count).await;
        };
        let entries = self.entries(read, table.root).await?;

        Ok(entries
            .into_iter()
            .map(|entry| table.row_of_entry(entry, entry_columns))
            .collect())
    }

    /// The first `count` values of each row of the table B-tree at `root`
    async fn table_rows<R: ReadBytes>(&self, read: &R, root: u32, count: usize) -> Result<Vec<SqlRow>, String> {
        let mut out = Vec::new();
        let mut visited = Visited::default();
        let (_, usable) = self.header(read).await?;
        // Pages still to read, the next on top
        let mut stack = vec![root];

        while let Some(n) = stack.pop() {
            visited.enter(n, usable)?;
            self.prefetch(read, n, pages_ahead(n, &stack)).await?;

            let page = self.page(read, n).await?;
            let cells = cells(&page, n)?;

            match cells.kind {
                INTERIOR_TABLE => {
                    stack.push(cells.right);
                    stack.extend(cells.offsets.iter().rev().map(|&at| be_u32(&page, at)));
                }
                LEAF_TABLE => {
                    for at in cells.offsets {
                        out.push(self.leaf_row(read, &page, at, count, &mut visited).await?);
                    }
                }
                _ => return Err(format!("a damaged SQLite file: page {n} is not a table's")),
            }
        }

        Ok(out)
    }

    /// The entries of the index B-tree at `root`, in its order
    async fn entries<R: ReadBytes>(&self, read: &R, root: u32) -> Result<Vec<Vec<SqlValue>>, String> {
        /// What is left to go through: a page and those under it, or the entry of an interior page between two of them
        enum Step {
            Page(u32),
            Entry(Vec<SqlValue>),
        }

        let mut out = Vec::new();
        let mut visited = Visited::default();
        let (_, usable) = self.header(read).await?;
        // The next step on top
        let mut stack = vec![Step::Page(root)];

        while let Some(step) = stack.pop() {
            let n = match step {
                Step::Entry(entry) => {
                    out.push(entry);
                    continue;
                }
                Step::Page(n) => n,
            };

            visited.enter(n, usable)?;

            let page = self.page(read, n).await?;
            let cells = cells(&page, n)?;

            match cells.kind {
                INTERIOR_INDEX => {
                    stack.push(Step::Page(cells.right));
                    for &at in cells.offsets.iter().rev() {
                        let entry = self.index_entry(read, &page, at + 4, &mut visited).await?;

                        stack.push(Step::Entry(entry));
                        stack.push(Step::Page(be_u32(&page, at)));
                    }
                }
                LEAF_INDEX => {
                    for at in cells.offsets {
                        out.push(self.index_entry(read, &page, at, &mut visited).await?);
                    }
                }
                _ => return Err(format!("a damaged SQLite file: page {n} is not an index's")),
            }
        }

        Ok(out)
    }

    /// The values of the index entry whose payload's size is at `at`
    async fn index_entry<R: ReadBytes>(
        &self,
        read: &R,
        page: &[u8],
        at: usize,
        visited: &mut Visited,
    ) -> Result<Vec<SqlValue>, String> {
        let (size, length) = varint(page, at);
        let size = payload_size(size)?;

        record(
            &self.payload(read, page, at + length, (size, true), visited).await?,
            usize::MAX,
        )
    }

    /// The row of a leaf table cell at `at`, its first `count` values
    async fn leaf_row<R: ReadBytes>(
        &self,
        read: &R,
        page: &[u8],
        at: usize,
        count: usize,
        visited: &mut Visited,
    ) -> Result<SqlRow, String> {
        let (size, a) = varint(page, at);
        let (rowid, b) = varint(page, at + a);
        let size = payload_size(size)?;
        let rowid = Some(rowid as i64);
        let start = at + a + b;
        let (_, usable) = self.header(read).await?;
        let local = local_size(usable, size, false);

        if local < size
            && let Some(held) = page.get(start..start + local)
            && record_length(held, count).is_some_and(|length| length <= local)
        {
            visited.take(local)?;

            let values = record(held, count)?;

            return Ok(SqlRow { rowid, values });
        }

        let payload = self.payload(read, page, start, (size, false), visited).await?;
        let values = record(&payload, count)?;

        Ok(SqlRow { rowid, values })
    }

    /// The row of id `rowid` in the table B-tree at `root`, None if there is none
    ///
    /// # Errors
    ///
    /// A page that could not be read, or a damaged file
    pub async fn row<R: ReadBytes>(&self, read: &R, root: u32, rowid: i64) -> Result<Option<SqlRow>, String> {
        let mut visited = Visited::default();
        let (_, usable) = self.header(read).await?;
        let mut n = root;

        loop {
            visited.descend(usable)?;

            let page = self.page(read, n).await?;
            let cells = cells(&page, n)?;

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
                return Err(format!("a damaged SQLite file: page {n} is not a table's"));
            }
            for at in cells.offsets {
                let (_, a) = varint(&page, at);

                if varint(&page, at + a).0 as i64 == rowid {
                    return self.leaf_row(read, &page, at, usize::MAX, &mut visited).await.map(Some);
                }
            }

            return Ok(None);
        }
    }

    /// The first entry of the index B-tree at `root` whose key starts with `prefix`: its values, the row's id last (the
    /// whole row for the index a table `WITHOUT ROWID` is); None if none does
    ///
    /// # Errors
    ///
    /// A page that could not be read, or a damaged file
    pub async fn find<R: ReadBytes>(
        &self,
        read: &R,
        root: u32,
        prefix: &[SqlValue],
    ) -> Result<Option<Vec<SqlValue>>, String> {
        // The entries of the interior cells passed on the way down that start with `prefix`, the deepest last: the
        // first entry is in the left child of such a cell if there is one there, else it is that cell's own
        let mut equal_above: Vec<Vec<SqlValue>> = Vec::new();
        let mut visited = Visited::default();
        let (_, usable) = self.header(read).await?;
        let mut n = root;

        'pages: loop {
            visited.descend(usable)?;

            let page = self.page(read, n).await?;
            let cells = cells(&page, n)?;
            let interior = cells.kind == INTERIOR_INDEX;

            if !interior && cells.kind != LEAF_INDEX {
                return Err(format!("a damaged SQLite file: page {n} is not an index's"));
            }

            let skip = if interior { 4 } else { 0 };

            for &at in &cells.offsets {
                let key = self.index_entry(read, &page, at + skip, &mut visited).await?;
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
            .table_rows(read, 1, usize::MAX)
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

    /// What the schema says of the table `name` (case aside), None if the file has none
    async fn described<R: ReadBytes>(&self, read: &R, name: &str) -> Result<Option<Rc<Described>>, String> {
        if let Some(described) = self.tables.borrow().get(name) {
            return Ok(Some(described.clone()));
        }

        let schema = self.schema(read).await?;
        let described = schema
            .iter()
            .find(|e| e.kind == "table" && e.name.eq_ignore_ascii_case(name))
            .map(|entry| Rc::new(Described::read(entry, &schema)));

        if let Some(described) = &described {
            self.tables.borrow_mut().insert(name.to_owned(), described.clone());
        }

        Ok(described)
    }

    /// The table `name` (case aside), None if the file has none
    ///
    /// # Errors
    ///
    /// The schema could not be read
    pub async fn table<R: ReadBytes>(&self, read: &R, name: &str) -> Result<Option<Rc<Table>>, String> {
        let described = self.described(read, name).await?;

        Ok(described.map(|described| described.table.clone()))
    }

    /// The root page of an index of `table` whose first columns are `columns`, in that order (case aside), and which
    /// holds every row in the order `SqlValue::compare` gives: a partial index, or one that is descending or of another
    /// collation than the binary one, is left aside. For a table `WITHOUT ROWID`, its own root when its primary key
    /// starts with these columns
    ///
    /// # Errors
    ///
    /// The schema could not be read
    pub async fn index<R: ReadBytes>(&self, read: &R, table: &str, columns: &[&str]) -> Result<Option<u32>, String> {
        let described = self.described(read, table).await?;

        Ok(described.and_then(|described| described.index(columns)))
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
        let Some(described) = self.described(read, table).await? else {
            return Ok(None);
        };
        let found = &described.table;

        // The row's id itself: its row straight away
        if let ([column], [SqlValue::Integer(rowid)], Some(alias)) = (columns, values, found.rowid_alias)
            && found.names[alias].eq_ignore_ascii_case(column)
        {
            return Ok(self.row(read, found.root, *rowid).await?.map(|row| found.named(row)));
        }

        if let Some(index) = described.index(columns) {
            if let Some(entry_columns) = &found.entry_columns {
                let entry = self.find(read, index, values).await?;

                return Ok(entry.map(|entry| found.named(found.row_of_entry(entry, entry_columns))));
            }

            let Some(SqlValue::Integer(rowid)) = self
                .find(read, index, values)
                .await?
                .and_then(|key| key.last().cloned())
            else {
                return Ok(None);
            };

            return Ok(self.row(read, found.root, rowid).await?.map(|row| found.named(row)));
        }

        let rows = self.rows(read, found).await?;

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
fn cells(page: &[u8], n: u32) -> Result<Cells, String> {
    let start = if n == 1 { 100 } else { 0 };
    let byte = |i: usize| page.get(start + i).copied().unwrap_or(0);
    let kind = byte(0);
    let count = usize::from(u16::from_be_bytes([byte(3), byte(4)]));
    let interior = kind == INTERIOR_INDEX || kind == INTERIOR_TABLE;
    let pointers = start + if interior { 12 } else { 8 };
    let offsets = page
        .get(pointers..pointers + 2 * count)
        .ok_or_else(|| format!("a damaged SQLite file: page {n} has {count} cells"))?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pointer| usize::from(u16::from_be_bytes(pointer)))
        .collect();
    let right = if interior { be_u32(page, start + 8) } else { 0 };

    Ok(Cells { kind, offsets, right })
}

/// The bytes of a payload, its size read from the file
fn payload_size(size: u64) -> Result<usize, String> {
    let size = usize::try_from(size).unwrap_or(usize::MAX);

    bounds::decoded_size(&[size]).map_err(|error| format!("a SQLite value: {error}"))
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
    let header_size = usize::try_from(header_size).unwrap_or(usize::MAX);
    let mut types = Vec::new();
    let mut at = first;

    // A header longer than the bytes: cut short, or a damaged file's
    while at < header_size.min(bytes.len()) && types.len() < count {
        let (kind, length) = varint(bytes, at);

        types.push(kind);
        at += length;
    }

    (header_size, types)
}

/// The size of a value in a record's body, by its serial type
fn value_size(kind: u64) -> usize {
    match kind {
        1..=4 => kind as usize,
        5 => 6,
        6 | 7 => 8,
        12.. => usize::try_from((kind - 12) / 2).unwrap_or(usize::MAX),
        _ => 0,
    }
}

/// The bytes a record takes up to the end of its first `count` values; None when `bytes`, its start, cut its header
fn record_length(bytes: &[u8], count: usize) -> Option<usize> {
    let (header_size, types) = record_header(bytes, count);

    (header_size <= bytes.len()).then(|| {
        types
            .into_iter()
            .map(value_size)
            .fold(header_size, usize::saturating_add)
    })
}

/// The first `count` values of a record: its header of serial types, then its body; an error past its bytes
fn record(bytes: &[u8], count: usize) -> Result<Vec<SqlValue>, String> {
    let (header_size, types) = record_header(bytes, count);
    let mut at = header_size;

    types
        .into_iter()
        .map(|kind| {
            let end = at.saturating_add(value_size(kind));
            let field = bytes.get(at..end).ok_or("a damaged SQLite file: a row cut short")?;

            at = end;

            Ok(match kind {
                0 => SqlValue::Null,
                1..=6 => SqlValue::Integer(signed(field)),
                7 => SqlValue::Real(f64::from_bits(signed(field) as u64)),
                8 => SqlValue::Integer(0),
                9 => SqlValue::Integer(1),
                _ if kind >= 12 && kind % 2 == 0 => SqlValue::Blob(field.to_vec()),
                _ if kind >= 13 => SqlValue::Text(String::from_utf8_lossy(field).into_owned()),
                _ => SqlValue::Null,
            })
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
            record(&bytes, usize::MAX).expect("a whole record"),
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
    fn two_large_integers_are_told_apart() {
        let integer = |n: i64| SqlValue::Integer(n);

        assert_eq!(
            integer(9_007_199_254_740_993).compare(&integer(9_007_199_254_740_992)),
            Ordering::Greater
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
}
