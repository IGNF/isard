/**
 * Records the services' contract fixture: the real answers of the Géoplateforme (geocoding, reverse geocoding, routes,
 * isochrones, altitudes) and of an OGC API service (its collections) to the requests of `tests/fixtures/services.json`
 * (`answers`), each written to `tests/fixtures/services/<file>` as the server sent it, and checks that those of
 * `missing` still answer 404. Run again when a request changes or a service answers differently, then read the
 * expectations of `services.json` again. The WMTS capabilities (`wmts-capabilities.xml`) are a part of the
 * Géoplateforme's cut by hand (the whole document is 3 MB): not recorded here.
 *
 *   bun scripts/test/services-fixture.ts
 *
 * The TypeScript test (`packages/typescript/test/services/services.test.ts`) and the Rust test
 * (`crates/domain/services/tests/answers.rs`) answer each request from these files: no network in CI.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const fixture = JSON.parse(readFileSync(join(root, 'tests/fixtures/services.json'), 'utf8')) as {
  answers: Record<string, string>;
  missing: string[];
};
const get = (url: string) => fetch(url, { headers: { 'User-Agent': 'isard-fixtures' } });

for (const [url, file] of Object.entries(fixture.answers)) {
  const response = await get(url);
  const body = new Uint8Array(await response.arrayBuffer());

  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  writeFileSync(join(root, 'tests/fixtures/services', file), body);
  console.log(`${response.status} ${String(body.length).padStart(8)} ${file}`);
}

// The requests without a result (a route that does not exist): still answered 404, nothing kept
for (const url of fixture.missing) {
  const response = await get(url);

  if (response.status !== 404) throw new Error(`${url}: HTTP ${response.status}, 404 expected`);
  console.log(`404          ${url}`);
}
