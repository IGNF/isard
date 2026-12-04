/**
 * The rules of a vector layer's style layers, characterized: `tests/fixtures/vector-layer-rules.json` holds what the
 * SDK's `sublayer` (TypeScript, before the rules were read in Rust) gave for each style layer `vectors()` draws, at the
 * zooms 0, 5.5, 12, 14.5, 18 and 22, for the styles the visual tests recorded (`tests/visual/fixtures/`: Positron,
 * Liberty, PLAN IGN grey, the closed network's): kind, zoom range, visibility, opacity (a number or its zoom stops),
 * caps, joins, miter limit, translation, patterns, glow, dashes. The Rust rules (`isard_layers::maplibre_style::rule`)
 * are checked against it by `crates/domain/layers/tests/maplibre_style_rules.rs`.
 *
 *   bun scripts/test/vector-layer-rules-fixture.ts
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { isStreet, sublayer } from '../../packages/typescript/src/cartography/vectortiles/vectors.ts';
import { isStyle, vectorKind } from '../../packages/typescript/src/style/vectorstyle.ts';

const root = join(import.meta.dir, '../..');
const recorded = join(root, 'tests/visual/fixtures');
const FIXTURE = join(root, 'tests/fixtures/vector-layer-rules.json');

const manifest: Record<string, { url: string; status: number }> = JSON.parse(
  readFileSync(join(recorded, 'manifest.json'), 'utf8'),
);
const body = (url: string): unknown => {
  const hash = Object.entries(manifest).find(([, r]) => r.url === url && r.status === 200)?.[0];

  if (!hash) throw new Error(`not recorded: ${url}`);

  return JSON.parse(gunzipSync(readFileSync(join(recorded, `${hash}.gz`))).toString('utf8'));
};

const STYLES = {
  Positron: 'https://tiles.openfreemap.org/styles/positron',
  Liberty: 'https://tiles.openfreemap.org/styles/liberty',
  'PLAN IGN grey': 'https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/gris.json',
  'closed network': 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v7/closed-network/styles/standard.json',
};
const ZOOMS = [0, 5.5, 12, 14.5, 18, 22];

const cases = Object.entries(STYLES).map(([name, url]) => {
  const style = body(url);

  if (!isStyle(style)) throw new Error(`not a style: ${url}`);

  const drawn = style.layers.filter((l) => vectorKind(l) !== undefined);

  return {
    name,
    url,
    // Per layer, what does not depend on the zoom once; per zoom of ZOOMS, a row: cap, join, miter limit, translation
    // x and y, four dashes
    layers: drawn.map((l) => {
      const { id, kind, minZoom, maxZoom, visible, opacity, translateAnchor, patterned, lit } = sublayer(
        l,
        0,
        isStreet,
      );

      return {
        id,
        kind,
        minZoom,
        maxZoom,
        visible,
        opacity,
        translateAnchor,
        patterned,
        lit,
        atZooms: ZOOMS.map((zoom) => {
          const at = sublayer(l, zoom, isStreet);

          return [at.cap, at.join, at.miterLimit, ...(at.translate ?? [0, 0]), ...at.dash];
        }),
      };
    }),
  };
});

writeFileSync(
  FIXTURE,
  `${JSON.stringify({
    about:
      "What the SDK's `sublayer` (TypeScript) gave for the style layers `vectors()` draws, recorded by scripts/test/vector-layer-rules-fixture.ts before the rules were read in Rust (the script left with it). Opacity: a number, or its zoom stops [zoom, value], linear between. Per zoom of `zooms`: cap, join, miter limit, translation x and y, four dashes. Bright and PLAN IGN standard are not among the recorded responses.",
    zooms: ZOOMS,
    cases,
  })}\n`,
);
console.log(`${FIXTURE}: ${cases.length} styles`);
