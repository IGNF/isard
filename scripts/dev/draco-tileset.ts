/**
 * Writes the data of the `tiles3d-draco` example: a piece of the Lille photomesh (Métropole Européenne de Lille, 2020,
 * Licence Ouverte 2.0) with its geometry compressed with Draco, so that an example loads many small Draco tiles.
 *
 *   bun scripts/dev/draco-tileset.ts <folder>    # then the folder copied to graffkevin/isard-data, tiles3d/lille-draco
 *
 * The tiles kept are those of the source's tree whose bounding sphere comes within `RADIUS` metres of `CENTER` (Lille's
 * old town), down to a geometric error of `MIN_ERROR` metres: the source's own sub-tilesets are read and their tiles put
 * in a single `tileset.json`, with the source's bounding volumes and geometric errors. Each tile's glTF is compressed
 * by glTF Transform `draco()` (its defaults: edgebreaker, 14 bits for positions); the b3dm container around it, its
 * feature table (`RTC_CENTER`) and its batch table are kept as the source has them, its JPEG texture too. The folder
 * also gets a README that says where the data comes from and its licence.
 */

import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, posix } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { draco } from '@gltf-transform/functions';
import draco3d from 'draco3dgltf';
import { ecefToLonLat } from '../../packages/typescript/src/geodesy/geodesy.api.ts';

/** The source: the photomesh the `tiles3d` example streams */
const SOURCE = 'https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/';
/** The middle of the piece kept (longitude, latitude: the Grand Place) and its radius (metres) */
const CENTER = [3.0635, 50.6366] as const;
const RADIUS = 400;
/** The finest tiles kept: their geometric error (metres); the tiles under them are left out */
const MIN_ERROR = 0.25;
/** Tiles downloaded and compressed at once */
const PARALLEL = 8;

interface Tile {
  boundingVolume: { sphere?: number[] };
  geometricError: number;
  refine?: string;
  content?: { uri: string };
  children?: Tile[];
}

const folder = process.argv[2];

if (!folder) throw new Error('usage: bun scripts/dev/draco-tileset.ts <folder>');

const fetchOk = async (url: string) => {
  const response = await fetch(url);

  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);

  return response;
};

/** Whether a tile's bounding sphere comes within `RADIUS` of `CENTER` (horizontally) */
const near = (tile: Tile) => {
  const [x = 0, y = 0, z = 0, radius = 0] = tile.boundingVolume.sphere ?? [];
  const [lon, lat] = ecefToLonLat(x, y, z);
  const metresPerDegree = (6_371_000 * Math.PI) / 180;
  const east = (lon - CENTER[0]) * metresPerDegree * Math.cos((CENTER[1] * Math.PI) / 180);
  const north = (lat - CENTER[1]) * metresPerDegree;

  return Math.hypot(east, north) <= RADIUS + radius;
};

/** The b3dm files to compress (their path in the source), filled while the tree is read */
const files: string[] = [];

/** The part of `tile` kept, its sub-tilesets read in place (`base`: the folder its URIs are relative to); undefined when
 * nothing of it is kept */
const keep = async (tile: Tile, base: string): Promise<Tile | undefined> => {
  if (tile.geometricError < MIN_ERROR || !near(tile)) return undefined;
  const uri = tile.content?.uri;

  if (uri?.endsWith('.json')) {
    const path = posix.join(base, uri);
    const tileset = (await (await fetchOk(SOURCE + path)).json()) as { root: Tile };

    return keep(tileset.root, posix.dirname(path));
  }
  const children = (await Promise.all((tile.children ?? []).map((child) => keep(child, base)))).filter(
    (child) => child !== undefined,
  );
  const content = uri ? { uri: posix.join(base, uri) } : undefined;

  if (content) files.push(content.uri);
  if (!content && children.length === 0) return undefined;

  return {
    boundingVolume: tile.boundingVolume,
    geometricError: tile.geometricError,
    ...(tile.refine ? { refine: tile.refine } : {}),
    ...(content ? { content } : {}),
    ...(children.length > 0 ? { children } : {}),
  };
};

const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({
  'draco3d.decoder': await draco3d.createDecoderModule(),
  'draco3d.encoder': await draco3d.createEncoderModule(),
});

/** A b3dm with its glTF compressed with Draco, its header, feature table and batch table kept */
const compress = async (b3dm: Uint8Array) => {
  const view = new DataView(b3dm.buffer, b3dm.byteOffset, b3dm.byteLength);
  const tables = [12, 16, 20, 24].reduce((sum, offset) => sum + view.getUint32(offset, true), 0);
  const start = 28 + tables;
  const document = await io.readBinary(b3dm.subarray(start));

  await document.transform(draco());
  const glb = await io.writeBinary(document);
  // The glb starts and ends on an 8-byte boundary, as the b3dm specification asks
  const length = start + Math.ceil(glb.byteLength / 8) * 8;
  const out = new Uint8Array(length);

  out.set(b3dm.subarray(0, start));
  out.set(glb, start);
  new DataView(out.buffer).setUint32(8, length, true);

  return out;
};

const source = (await (await fetchOk(`${SOURCE}tileset.json`)).json()) as { asset: unknown; root: Tile };
const root = await keep(source.root, '');

if (!root) throw new Error('no tile near the center');
let [before, after] = [0, 0];

for (let i = 0; i < files.length; i += PARALLEL) {
  await Promise.all(
    files.slice(i, i + PARALLEL).map(async (file) => {
      const original = new Uint8Array(await (await fetchOk(SOURCE + file)).arrayBuffer());
      const compressed = await compress(original);
      const path = join(folder, file);

      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, compressed);
      before += original.byteLength;
      after += compressed.byteLength;
    }),
  );
}
writeFileSync(
  join(folder, 'tileset.json'),
  `${JSON.stringify({ asset: source.asset, geometricError: root.geometricError, root })}\n`,
);
writeFileSync(
  join(folder, 'README.md'),
  `# The Lille photomesh, Draco

A piece of the 3D model of the Métropole Européenne de Lille (2020, 5 cm, photogrammetry), its geometry compressed with
Draco: the ${files.length} tiles within ${RADIUS} m of the Grand Place (${CENTER.join(', ')}) down to a geometric error
of ${MIN_ERROR} m, ${(after / 1e6).toFixed(1)} MB (${(before / 1e6).toFixed(1)} MB in the source). Made by isard's
\`scripts/dev/draco-tileset.ts\` from ${SOURCE}tileset.json; textures, bounding volumes and geometric errors unchanged.

Source: Métropole Européenne de Lille, « Maquette 3D - 2020 - MEL »,
https://www.data.gouv.fr/datasets/maquette-3d-2020-mel-1, under the Licence Ouverte / Open Licence 2.0 (Etalab,
https://www.etalab.gouv.fr/licence-ouverte-open-licence). Modified: geometry re-encoded with Draco, a subset of tiles.
`,
);
console.log(
  `${files.length} tiles, ${(after / 1e6).toFixed(1)} MB (${(before / 1e6).toFixed(1)} MB in the source), in ${folder}`,
);
