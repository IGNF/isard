/** SQLite read in place against SQLite itself: the databases of `tests/fixtures/sqlite.json` (pages of 512 to 65,536
 * bytes, rows past a page, an index), their schema, every row in rowid order and rows found through an index, as SQLite
 * answered (`scripts/test/archives-fixture.ts`). The Rust reader reads the same file
 * (`crates/technique/graphic-engine/tests/sqlite.rs`). */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { SqliteFile, type SqlValue } from '../../src/data/sqlite.ts';

interface Database {
  file: string;
  pageSize: number;
  schema: { type: string; name: string; tableName: string; sql: string | null }[];
  tables: Record<string, Record<string, unknown>[]>;
  lookups: { table: string; columns: string[]; values: SqlValue[]; row: Record<string, unknown> | null }[];
}

const fixtures = join(import.meta.dir, '../../../../tests/fixtures');
const fixture = JSON.parse(readFileSync(join(fixtures, 'sqlite.json'), 'utf8')) as { databases: Database[] };

/** A value as the fixture writes it: bytes as `{ blob: base64 }` */
const written = (value: SqlValue | undefined): unknown =>
  value instanceof Uint8Array ? { blob: Buffer.from(value).toString('base64') } : value;
const writtenRecord = (record: Record<string, SqlValue>) =>
  Object.fromEntries(Object.entries(record).map(([key, value]) => [key, written(value)]));

describe('SQLite against SQLite (tests/fixtures/sqlite.json)', () => {
  for (const database of fixture.databases) {
    const bytes = readFileSync(join(fixtures, database.file));
    const file = () =>
      new SqliteFile(async (offset, length) => new Uint8Array(bytes.subarray(offset, offset + length)));

    test(`${database.file}: its schema, its tables in rowid order, rows through an index`, async () => {
      const sqlite = file();
      const schema = await sqlite.schema();

      const read: Database['schema'] = schema.map(({ type, name, table, sql }) => ({
        type,
        name,
        tableName: table,
        sql: sql || null,
      }));

      expect(read).toEqual(database.schema);

      for (const [name, rows] of Object.entries(database.tables)) {
        const table = await sqlite.table(name);
        const read: Record<string, unknown>[] = [];

        if (!table) throw new Error(`no table ${name}`);
        for await (const row of sqlite.rows(table.root)) {
          const values = Object.fromEntries(
            table.names.map((column, i) => [column, i === table.rowidAlias ? row.rowid : (row.values[i] ?? null)]),
          );

          read.push({ rowid: row.rowid, ...writtenRecord(values) });
        }
        expect(read).toEqual(rows);
      }

      for (const { table, columns, values, row } of database.lookups) {
        const found = await sqlite.first(table, columns, values);
        const expected = row && Object.fromEntries(Object.entries(row).filter(([key]) => key !== 'rowid'));

        expect(found ? writtenRecord(found) : null).toEqual(expected);
      }
    });
  }
});
