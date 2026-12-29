/** The visual tests' recorded answers: a server's refusal is never one of them */
import { afterAll, beforeEach, describe, expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fixtures } from './fixtures.ts';

const dir = mkdtempSync(join(tmpdir(), 'isard-fixtures-'));
const manifest = join(dir, 'manifest.json');
// The tiles' server: it refuses `/refused.b3dm`, as a CDN over its limit
const server = Bun.serve({
  port: 0,
  fetch: (request) =>
    request.url.endsWith('/refused.b3dm') ? new Response('over the limit', { status: 403 }) : new Response('a tile'),
});
const tile = `${server.url}tile.b3dm`;
const refused = `${server.url}refused.b3dm`;

beforeEach(() => writeFileSync(manifest, '{}'));
afterAll(() => {
  server.stop(true);
  rmSync(dir, { recursive: true, force: true });
});

describe('fixtures', () => {
  test('a recording keeps an answer and leaves out a refusal', async () => {
    const store = fixtures(dir, true);

    expect((await store.find(tile, undefined))?.body.toString()).toBe('a tile');
    expect(await store.find(refused, undefined)).toBeUndefined();
    store.save(true);
    expect(readFileSync(manifest, 'utf8')).toContain(tile);
    expect(readFileSync(manifest, 'utf8')).not.toContain(refused);
  });

  test('a manifest that holds a refusal is not replayed: its URL is named', () => {
    writeFileSync(manifest, JSON.stringify({ a: { url: refused, status: 403, type: 'text/plain' } }));

    expect(() => fixtures(dir, false)).toThrow(`HTTP 403 ${refused}`);
  });

  test("the repository's own fixtures hold none", () => {
    expect(() => fixtures(join(import.meta.dir, '../../../tests/visual/fixtures'), false)).not.toThrow();
  });
});
