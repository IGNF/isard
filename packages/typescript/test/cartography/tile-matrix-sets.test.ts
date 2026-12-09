import { afterEach, describe, expect, test } from 'bun:test';
import { parseTileMatrixSet, parseWmtsGrid } from '../../src/projections.ts';
import { ogcMapTiles, ogcTiles } from '../../src/services/services.api.ts';
import { loadServices } from '../shared/services.ts';

/** The tile matrix sets read from WMTS capabilities, OGC's JSON and OGC API - Tiles tilesets, as first recorded on
 * the TypeScript readers (`scripts/test/tile-matrix-sets-fixture.ts`); the Rust test reads the same file */
interface Case {
  expected?: unknown;
  error?: string;
}

const fixtures = new URL('../../../../tests/fixtures/', import.meta.url);
const fixture = (await Bun.file(new URL('tile-matrix-sets.json', fixtures)).json()) as {
  tolerance: number;
  wmts: (Case & { capabilities?: string; xml?: string; layer: string; matrixSet?: string })[];
  ogc: (Case & { json: string; limits?: object[] })[];
  tilesets: (Case & { url: string; answers: Record<string, unknown>; tileMatrixSet?: string; mapTiles?: boolean })[];
};

await loadServices();

/** A value as JSON writes it, an unbounded size left out */
const plain = (value: unknown): unknown =>
  JSON.parse(JSON.stringify(value, (_, v: unknown) => (v === Number.POSITIVE_INFINITY ? undefined : v)));

/** Where `actual` differs from `expected` (numbers within the fixture's relative tolerance), undefined where nowhere */
const difference = (actual: unknown, expected: unknown, at = ''): string | undefined => {
  if (typeof expected === 'number' && typeof actual === 'number') {
    const close = Math.abs(actual - expected) <= fixture.tolerance * Math.max(1, Math.abs(expected));

    return close ? undefined : `${at}: ${actual}, expected ${expected}`;
  }
  if (typeof expected === 'object' && expected !== null && typeof actual === 'object' && actual !== null) {
    const keys = new Set([...Object.keys(expected), ...Object.keys(actual)]);

    return [...keys]
      .map((k) =>
        difference((actual as Record<string, unknown>)[k], (expected as Record<string, unknown>)[k], `${at}.${k}`),
      )
      .find((d) => d !== undefined);
  }

  return actual === expected ? undefined : `${at}: ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`;
};

/** A case's reading against what was recorded: its result, or its error */
const check = async (c: Case, reading: () => Promise<unknown>) => {
  if (c.error !== undefined) {
    await expect(reading()).rejects.toThrow(c.error);

    return;
  }
  expect(difference(plain(await reading()), c.expected)).toBeUndefined();
};

const read = (file: string) => Bun.file(new URL(file, fixtures)).text();

describe('tile matrix sets', () => {
  const original = globalThis.fetch;

  afterEach(() => {
    globalThis.fetch = original;
  });

  test.each(fixture.wmts.map((c) => [`${c.layer} ${c.matrixSet ?? ''}`, c] as const))(
    'from WMTS capabilities: %s',
    async (_, c) => {
      const xml = c.capabilities ? await read(c.capabilities) : (c.xml ?? '');

      await check(c, () => parseWmtsGrid(xml, c.layer, c.matrixSet ? { matrixSet: c.matrixSet } : {}));
    },
  );

  // A tileset's limits are applied by `ogcTiles`, below (and by the Rust test on each set)
  test.each(fixture.ogc.flatMap((c, i) => (c.limits ? [] : [[i, c] as const])))(
    'from OGC JSON, case %i',
    async (_, c) => {
      await check(c, () => parseTileMatrixSet(c.json));
    },
  );

  test.each(fixture.tilesets.map((c, i) => [i, c.url, c] as const))(
    'an OGC API tileset, case %i: %s',
    async (...[, , c]) => {
      globalThis.fetch = (async (input: URL | string) => {
        const answer = c.answers[String(input)];

        return answer === undefined ? new Response('', { status: 404 }) : Response.json(answer);
      }) as unknown as typeof fetch;

      const options = c.tileMatrixSet ? { tileMatrixSet: c.tileMatrixSet } : {};

      await check(c, () => (c.mapTiles ? ogcMapTiles(c.url, options) : ogcTiles(c.url, options)));
    },
  );
});
