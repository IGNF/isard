/**
 * SQLite files read in place (#267): MBTiles and GeoPackage are SQLite databases carried as files. Their pages are read
 * as a query needs them, by range requests of a URL or slices of a `Blob`, never the whole file: the schema, a table's
 * rows in order, a row by its id, or the first entry of an index starting with given values. Read only, no SQL: the
 * B-trees walked as the file format says (sqlite.org/fileformat.html), pages cached.
 */

/** A value of a record: NULL, an integer or a real, text, a blob */
export type SqlValue = null | number | string | Uint8Array;

/** A row of a table: its id, its columns' values in order (an `INTEGER PRIMARY KEY` holds the id) */
export interface SqlRow {
  rowid: number;
  values: SqlValue[];
}

/** What the schema says of a table, an index or a view */
export interface SchemaEntry {
  type: 'table' | 'index' | 'view' | 'trigger';
  name: string;
  table: string;
  rootPage: number;
  sql: string;
}

/** Bytes of a file from `offset`, `length` of them */
export type ReadBytes = (offset: number, length: number) => Promise<Uint8Array>;

/** Pages kept, most recent last */
const CACHED_PAGES = 512;

/** Page types */
const INTERIOR_INDEX = 2;
const INTERIOR_TABLE = 5;
const LEAF_INDEX = 10;
const LEAF_TABLE = 13;

/** A varint at `at`: its value and its length (1 to 9 bytes, the ninth all 8 bits) */
const varint = (bytes: Uint8Array, at: number): [number, number] => {
  let value = 0;

  for (let i = 0; i < 8; i += 1) {
    const b = bytes[at + i] ?? 0;

    value = value * 128 + (b & 0x7f);
    if (b < 0x80) return [value, i + 1];
  }

  return [value * 256 + (bytes[at + 8] ?? 0), 9];
};

/** A big-endian signed integer of `n` bytes (1 to 8; past 2^53, approximate) */
const integer = (bytes: Uint8Array, at: number, n: number): number => {
  let value = 0;

  for (let i = 0; i < n; i += 1) value = value * 256 + (bytes[at + i] ?? 0);

  return (bytes[at] ?? 0) & 0x80 ? value - 2 ** (8 * n) : value;
};

const utf8 = new TextDecoder();

/** The values of a record (its header of serial types, then its body) */
export const decodeRecord = (bytes: Uint8Array): SqlValue[] => {
  const [headerSize, first] = varint(bytes, 0);
  const types: number[] = [];

  for (let at = first; at < headerSize; ) {
    const [type, n] = varint(bytes, at);

    types.push(type);
    at += n;
  }

  let at = headerSize;

  return types.map((type): SqlValue => {
    const sizes = [0, 1, 2, 3, 4, 6, 8, 8, 0, 0];

    if (type < 10) {
      const n = sizes[type] ?? 0;
      const start = at;

      at += n;
      if (type === 0) return null;
      if (type === 7) return new DataView(bytes.buffer, bytes.byteOffset + start, 8).getFloat64(0);
      if (type === 8) return 0;
      if (type === 9) return 1;

      return integer(bytes, start, n);
    }

    const n = type >= 12 ? Math.floor((type - 12) / 2) : 0;
    const value = bytes.subarray(at, at + n);

    at += n;

    return type % 2 === 0 ? value : utf8.decode(value);
  });
};

/** SQLite's order of two values: NULL, then numbers, then text (binary), then blobs */
export const compareValues = (a: SqlValue, b: SqlValue): number => {
  const rank = (v: SqlValue) => {
    if (v === null) return 0;
    if (typeof v === 'number') return 1;

    return typeof v === 'string' ? 2 : 3;
  };
  const [ra, rb] = [rank(a), rank(b)];

  if (ra !== rb) return ra - rb;
  if (typeof a === 'number' && typeof b === 'number') return a - b;
  if (typeof a === 'string' && typeof b === 'string') return a < b ? -1 : Number(a > b);

  return 0;
};

/** Whether a key starts with `prefix` (0), else which way it is from it */
const comparePrefix = (key: SqlValue[], prefix: readonly SqlValue[]): number => {
  for (const [i, p] of prefix.entries()) {
    const c = compareValues(key[i] ?? null, p);

    if (c !== 0) return c;
  }

  return 0;
};

/** A column holding the row's id: of type `INTEGER` and its `PRIMARY KEY` (`NOT NULL` or not between) */
const isRowidAlias = (part: string) => /^\S+\s+integer\b/i.test(part) && /\bprimary\s+key\b/i.test(part);

/** The parts of a `CREATE` statement's parentheses, split at their top-level commas */
const partsOf = (sql: string): string[] => {
  const body = sql.slice(sql.indexOf('(') + 1, sql.lastIndexOf(')'));
  const parts: string[] = [];
  let depth = 0;
  let current = '';

  for (const c of body) {
    if (c === '(') depth += 1;
    if (c === ')') depth -= 1;
    if (c === ',' && depth === 0) {
      parts.push(current);
      current = '';
    } else current += c;
  }
  parts.push(current);

  return parts.map((p) => p.trim());
};

/** A column's name, its quotes taken off, lower case */
const nameOf = (part: string) => (/^["`[]?([^"`\]\s]+)/.exec(part)?.[1] ?? part).toLowerCase();

/** The columns of a `CREATE TABLE` (their names, an `INTEGER PRIMARY KEY` the row's id), or of a `CREATE INDEX` */
export const columnsOf = (sql: string): { names: string[]; rowidAlias: number } => {
  const columns = partsOf(sql).filter((p) => p && !/^(constraint|primary|unique|check|foreign)\b/i.test(p));
  const names = columns.map(nameOf);
  const rowidAlias = columns.findIndex(isRowidAlias);

  return { names, rowidAlias };
};

/** The columns of a table's `UNIQUE` and `PRIMARY KEY` constraints (an `INTEGER PRIMARY KEY` aside), in their order:
 * those of its indexes SQLite made itself (`sqlite_autoindex_<table>_<n>`, no SQL of their own) */
export const uniquesOf = (sql: string): string[][] =>
  partsOf(sql).flatMap((part): string[][] => {
    const constraint = /^(?:constraint\s+\S+\s+)?(?:unique|primary\s+key)\s*\(([^)]*)\)/i.exec(part);

    if (constraint) return [(constraint[1] ?? '').split(',').map((c) => nameOf(c.trim()))];
    if (/^(constraint|check|foreign)\b/i.test(part) || isRowidAlias(part)) return [];

    return /\b(unique|primary\s+key)\b/i.test(part) ? [[nameOf(part)]] : [];
  });

/** A SQLite file read in place (see the module) */
export class SqliteFile {
  private readonly pages = new Map<number, Promise<Uint8Array>>();
  private head: Promise<{ pageSize: number; usable: number }> | undefined;
  private entries: Promise<SchemaEntry[]> | undefined;

  constructor(private readonly read: ReadBytes) {}

  /** A file of a URL, its pages by range requests; a server ignoring them (or a `blob:` URL, local) has the file read
   * whole once, its pages then sliced from it */
  static fromUrl(url: string): SqliteFile {
    const state: { whole?: Promise<Uint8Array> } = {};
    const whole = () => {
      state.whole ??= fetch(url).then(async (r) => {
        if (!r.ok) throw new Error(`isard: ${url}: ${r.status}`);

        return new Uint8Array(await r.arrayBuffer());
      });
      state.whole.catch(() => {
        delete state.whole;
      });

      return state.whole;
    };

    if (url.startsWith('blob:')) {
      return new SqliteFile(async (offset, length) => (await whole()).subarray(offset, offset + length));
    }

    return new SqliteFile(async (offset, length) => {
      if (state.whole) return (await state.whole).subarray(offset, offset + length);

      const response = await fetch(url, { headers: { range: `bytes=${offset}-${offset + length - 1}` } });

      if (!response.ok) throw new Error(`isard: ${url}: ${response.status}`);
      if (response.status === 206) return new Uint8Array(await response.arrayBuffer());

      // The whole file answered: kept for the pages after
      state.whole ??= response.arrayBuffer().then((buffer) => new Uint8Array(buffer));

      return (await state.whole).subarray(offset, offset + length);
    });
  }

  /** A file of a `Blob` (a `File` dropped on the page), its pages sliced from it */
  static fromBlob(blob: Blob): SqliteFile {
    return new SqliteFile(
      async (offset, length) => new Uint8Array(await blob.slice(offset, offset + length).arrayBuffer()),
    );
  }

  /** The page size and the bytes of a page in use (its reserved end left out) */
  private header(): Promise<{ pageSize: number; usable: number }> {
    this.head ??= this.read(0, 100).then((bytes) => {
      if (utf8.decode(bytes.subarray(0, 15)) !== 'SQLite format 3') throw new Error('isard: not a SQLite file');

      const size = ((bytes[16] ?? 0) << 8) | (bytes[17] ?? 0);
      const pageSize = size === 1 ? 65_536 : size;

      return { pageSize, usable: pageSize - (bytes[20] ?? 0) };
    });

    return this.head;
  }

  /** Page `n` (from 1), cached */
  private page(n: number): Promise<Uint8Array> {
    const cached = this.pages.get(n);

    if (cached) {
      this.pages.delete(n);
      this.pages.set(n, cached);

      return cached;
    }

    const page = this.header().then(({ pageSize }) => this.read((n - 1) * pageSize, pageSize));

    page.catch(() => this.pages.delete(n));
    this.pages.set(n, page);
    if (this.pages.size > CACHED_PAGES) this.pages.delete(this.pages.keys().next().value ?? n);

    return page;
  }

  /** Pages `first` to `first + count - 1` read in one request, kept: the overflow pages of a long payload, which SQLite
   * writes one after the other (the chain is still followed page by page: one out of order is read on its own) */
  private async prefetch(first: number, count: number): Promise<void> {
    const wanted = Array.from({ length: count }, (_, i) => first + i).filter((n) => !this.pages.has(n));

    if (wanted.length < 2) return;

    const { pageSize } = await this.header();
    const [from = first] = wanted;
    const to = wanted.at(-1) ?? from;
    const block = this.read((from - 1) * pageSize, (to - from + 1) * pageSize);

    for (let n = from; n <= to; n += 1) {
      if (this.pages.has(n)) continue;

      const page = block.then((bytes) => bytes.subarray((n - from) * pageSize, (n - from + 1) * pageSize));

      page.catch(() => this.pages.delete(n));
      this.pages.set(n, page);
    }
    while (this.pages.size > CACHED_PAGES) this.pages.delete(this.pages.keys().next().value ?? first);
  }

  /** The payload of a cell of `size` bytes from `at` on `page`, its overflow pages followed */
  private async payload(page: Uint8Array, at: number, size: number, index: boolean): Promise<Uint8Array> {
    const { usable } = await this.header();
    const max = index ? Math.floor(((usable - 12) * 64) / 255) - 23 : usable - 35;

    if (size <= max) return page.subarray(at, at + size);

    const min = Math.floor(((usable - 12) * 32) / 255) - 23;
    const k = min + ((size - min) % (usable - 4));
    const local = k <= max ? k : min;
    const out = new Uint8Array(size);

    out.set(page.subarray(at, at + local));

    let filled = local;
    let next = integer(page, at + local, 4) >>> 0;

    // The overflow pages it takes, asked for at once
    await this.prefetch(next, Math.ceil((size - local) / (usable - 4)));
    while (filled < size && next > 0) {
      const overflow = await this.page(next);
      const take = Math.min(usable - 4, size - filled);

      out.set(overflow.subarray(4, 4 + take), filled);
      filled += take;
      next = integer(overflow, 0, 4) >>> 0;
    }

    return out;
  }

  /** A B-tree page's type, its cells' offsets and its right-most child */
  private static cells(page: Uint8Array, n: number): { type: number; offsets: number[]; right: number } {
    // Page 1 starts with the file header
    const start = n === 1 ? 100 : 0;
    const type = page[start] ?? 0;
    const count = ((page[start + 3] ?? 0) << 8) | (page[start + 4] ?? 0);
    const interior = type === INTERIOR_INDEX || type === INTERIOR_TABLE;
    const pointers = start + (interior ? 12 : 8);
    const offsets = Array.from(
      { length: count },
      (_, i) => ((page[pointers + 2 * i] ?? 0) << 8) | (page[pointers + 2 * i + 1] ?? 0),
    );

    return { type, offsets, right: interior ? integer(page, start + 8, 4) >>> 0 : 0 };
  }

  /** The rows of the table B-tree at `root`, in the order of their ids */
  async *rows(root: number): AsyncGenerator<SqlRow> {
    const page = await this.page(root);
    const { type, offsets, right } = SqliteFile.cells(page, root);

    if (type === INTERIOR_TABLE) {
      for (const at of offsets) yield* this.rows(integer(page, at, 4) >>> 0);
      yield* this.rows(right);

      return;
    }
    if (type !== LEAF_TABLE) return;
    for (const at of offsets) {
      const [size, a] = varint(page, at);
      const [rowid, b] = varint(page, at + a);

      yield { rowid, values: decodeRecord(await this.payload(page, at + a + b, size, false)) };
    }
  }

  /** The row of id `rowid` in the table B-tree at `root` */
  async row(root: number, rowid: number): Promise<SqlRow | undefined> {
    const page = await this.page(root);
    const { type, offsets, right } = SqliteFile.cells(page, root);

    if (type === INTERIOR_TABLE) {
      // The first cell whose key (the greatest id on its left) is at least the id
      const cell = offsets.find((at) => varint(page, at + 4)[0] >= rowid);

      return this.row(cell === undefined ? right : integer(page, cell, 4) >>> 0, rowid);
    }
    if (type !== LEAF_TABLE) return undefined;
    for (const at of offsets) {
      const [size, a] = varint(page, at);
      const [id, b] = varint(page, at + a);

      if (id === rowid) return { rowid, values: decodeRecord(await this.payload(page, at + a + b, size, false)) };
    }

    return undefined;
  }

  /** The first entry of the index B-tree at `root` whose key starts with `prefix`: its values, the row's id last */
  async find(root: number, prefix: readonly SqlValue[]): Promise<SqlValue[] | undefined> {
    const page = await this.page(root);
    const { type, offsets, right } = SqliteFile.cells(page, root);
    const interior = type === INTERIOR_INDEX;

    if (!interior && type !== LEAF_INDEX) return undefined;
    for (const at of offsets) {
      const skip = interior ? 4 : 0;
      const [size, n] = varint(page, at + skip);
      const key = decodeRecord(await this.payload(page, at + skip + n, size, true));
      const c = comparePrefix(key, prefix);

      if (c === 0 && !interior) return key;
      if (c >= 0) {
        // Equal or past it: the entries on its left first, then this one (an interior cell holds an entry too)
        const left = interior ? await this.find(integer(page, at, 4) >>> 0, prefix) : undefined;

        return left ?? (c === 0 ? key : undefined);
      }
    }

    return interior ? this.find(right, prefix) : undefined;
  }

  /** The schema: its tables, indexes, views and triggers */
  schema(): Promise<SchemaEntry[]> {
    this.entries ??= (async () => {
      const out: SchemaEntry[] = [];

      for await (const { values } of this.rows(1)) {
        const [type, name, table, rootPage, sql] = values;

        out.push({
          type: type === 'index' || type === 'view' || type === 'trigger' ? type : 'table',
          name: String(name ?? ''),
          table: String(table ?? ''),
          rootPage: typeof rootPage === 'number' ? rootPage : 0,
          sql: typeof sql === 'string' ? sql : '',
        });
      }

      return out;
    })();

    return this.entries;
  }

  /** A table by its name (case aside): its root page and columns */
  async table(name: string): Promise<{ root: number; names: string[]; rowidAlias: number } | undefined> {
    const entry = (await this.schema()).find((e) => e.type === 'table' && e.name.toLowerCase() === name.toLowerCase());

    return entry && { root: entry.rootPage, ...columnsOf(entry.sql) };
  }

  /** An index of a table whose first columns are `columns`, in that order (case aside) */
  async index(table: string, columns: readonly string[]): Promise<number | undefined> {
    const wanted = columns.map((c) => c.toLowerCase());
    const schema = await this.schema();
    const sql = schema.find((e) => e.type === 'table' && e.name.toLowerCase() === table.toLowerCase())?.sql ?? '';
    const uniques = uniquesOf(sql);
    const found = schema.find((e) => {
      if (e.type !== 'index' || e.table.toLowerCase() !== table.toLowerCase()) return false;

      // One SQLite made for a constraint: its columns are the constraint's, by its number
      const auto = /^sqlite_autoindex_.+_(\d+)$/.exec(e.name);
      const names = auto ? (uniques[Number(auto[1]) - 1] ?? []) : e.sql && columnsOf(e.sql).names;

      return Boolean(names) && wanted.every((c, i) => (names || [])[i] === c);
    });

    return found?.rootPage;
  }

  /** A table's rows as records by column name (an `INTEGER PRIMARY KEY` its id) */
  async *records(name: string): AsyncGenerator<Record<string, SqlValue>> {
    const table = await this.table(name);

    if (!table) return;
    for await (const row of this.rows(table.root)) yield named(table, row);
  }

  /** The first row of a table whose `columns` hold `values`: through an index starting with them, else a scan */
  async first(
    name: string,
    columns: readonly string[],
    values: readonly SqlValue[],
  ): Promise<Record<string, SqlValue> | undefined> {
    const table = await this.table(name);

    if (!table) return undefined;

    // The row's id itself: its row straight away
    const [only] = values;

    if (
      columns.length === 1 &&
      table.names[table.rowidAlias] === columns[0]?.toLowerCase() &&
      typeof only === 'number'
    ) {
      const row = await this.row(table.root, only);

      return row && named(table, row);
    }

    const index = await this.index(name, columns);

    if (index !== undefined) {
      const key = await this.find(index, values);
      const rowid = key?.at(-1);

      if (typeof rowid !== 'number') return undefined;

      const row = await this.row(table.root, rowid);

      return row && named(table, row);
    }
    for await (const row of this.rows(table.root)) {
      const record = named(table, row);

      if (columns.every((c, i) => compareValues(record[c.toLowerCase()] ?? null, values[i] ?? null) === 0))
        return record;
    }

    return undefined;
  }
}

/** A row as a record by its table's column names */
const named = (table: { names: string[]; rowidAlias: number }, row: SqlRow): Record<string, SqlValue> =>
  Object.fromEntries(
    table.names.map((name, i) => [name, i === table.rowidAlias ? row.rowid : (row.values[i] ?? null)]),
  );
