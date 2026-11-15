#!/usr/bin/env node
/**
 * `npx isard-assets <folder> --base <url>`: the files isard loads from third-party hosts by default gathered into a
 * folder, for a closed network (`src/cli/assets.ts`); prints what to give the map. Run where the internet is reachable,
 * the folder then copied to the network's server.
 */
import { mkdir, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { parseArguments, selfHost } from '../dist/cli/assets.js';

/** The arguments, or the usage and an exit */
const args = (() => {
  try {
    return parseArguments(process.argv.slice(2));
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
})();
const { folder, base, parts, lastCode } = args;

const hosted = await selfHost({
  base,
  parts,
  lastCode,
  get: async (url) => {
    const response = await fetch(url);

    if (response.status === 404) return undefined;
    if (!response.ok) throw new Error(`isard-assets: ${url}: HTTP ${response.status}`);

    return new Uint8Array(await response.arrayBuffer());
  },
  write: async (path, bytes) => {
    const file = join(folder, path);

    await mkdir(dirname(file), { recursive: true });
    await writeFile(file, bytes);
  },
  log: (line) => console.log(line),
});

console.log(`\n${folder}, to serve at ${base}: give the map\n${JSON.stringify(hosted, null, 2)}`);
