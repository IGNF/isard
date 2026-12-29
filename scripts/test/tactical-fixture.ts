/**
 * Writes tests/fixtures/tactical.json, read by isard-layers' tests (crates/domain/layers/tests/defense_tactical.rs) and
 * the SDK's (packages/typescript/test/defense/tactical.test.ts): what the SDK's TypeScript tactical graphics
 * (`defense/tactical.ts`) gave before their port to Rust, for the example's plan and for each kind, identity, status
 * and echelon of either form of code, a characterization: no reference outside isard draws these graphics. It runs
 * that TypeScript, so it takes a checkout where it still is (commit d6c1e21e3, `git worktree add <folder> d6c1e21e3`):
 *
 *   bun scripts/test/tactical-fixture.ts <that checkout>
 *
 * What was corrected since: the place of a label in the middle of its line, calculated with PROJ
 * (`fixture-corrections.ts`), and the echelon of a letter code (its twelfth character), which that TypeScript did not
 * read and is given to it (`written`).
 */

import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { middleOf } from './fixture-corrections.ts';

const root = join(import.meta.dir, '../..');
const before = process.argv[2];

if (!before) throw new Error('usage: bun scripts/test/tactical-fixture.ts <a checkout of d6c1e21e3>');

const { tacticalGraphic, tacticalKind } = await import(join(before, 'packages/typescript/src/defense/tactical.ts'));
const { GRAPHICS } = await import(join(before, 'examples/shared/military.ts'));

interface Case {
  what: string;
  sidc: string;
  points: number[][];
  options?: { name?: string; echelon?: string; width?: number };
  /** The echelon its letter code says, as it is written */
  written?: string;
}

const LINE = [
  [5, 45],
  [5.1, 45.02],
  [5.2, 45.05],
];
const BENT = [
  [2.3, 48.8],
  [2.4, 48.85],
  [2.42, 48.95],
  [2.3, 49.0],
  [2.2, 48.97],
];
const RING = [
  [5, 45],
  [5.1, 45],
  [5.1, 45.1],
];

const cases: Case[] = [
  ...(GRAPHICS as Omit<Case, 'what'>[]).map((graphic, i) => ({ what: `the example's plan, graphic ${i}`, ...graphic })),
  // Letters (MIL-STD-2525C): each kind
  {
    what: 'a boundary in letters, its echelon given',
    sidc: 'GFGPGLB--------',
    points: LINE,
    options: { echelon: 'XX' },
  },
  { what: 'a boundary in letters, its echelon an army', sidc: 'GFGPGLB----KUSX', points: LINE, written: 'XXXX' },
  { what: 'a phase line, hostile and planned', sidc: 'GHGAGLP--------', points: LINE, options: { name: 'BLUE' } },
  { what: 'a phase line without a name', sidc: 'GFGPGLP--------', points: LINE },
  { what: 'a code in lower case, spaces around it', sidc: ' ghgaglp-------x ', points: LINE, options: { name: 'RED' } },
  { what: 'a main attack', sidc: 'GFGPOLAGM------', points: LINE, options: { width: 2000, name: 'AXIS A' } },
  { what: 'a supporting attack', sidc: 'GFGPOLAGS------', points: LINE, options: { width: 2000 } },
  { what: 'an axis of two points, its width a tenth of its length', sidc: 'GFGPOLAGM------', points: LINE.slice(0, 2) },
  { what: 'an axis bending four times', sidc: 'GNGPOLAGS------', points: BENT, options: { name: 'BEND' } },
  { what: 'an axis wider than its head allows', sidc: 'GFGPOLAGM------', points: LINE, options: { width: 40_000 } },
  { what: 'an assembly area', sidc: 'GFGPGAA--------', points: RING, options: { name: 'EAGLE' } },
  { what: 'an objective, unknown', sidc: 'GUGPOAO--------', points: RING, options: { name: 'FOX' } },
  { what: 'an area already closed, without a name', sidc: 'GLGPGAG--------', points: [...RING, [5, 45]] },
  { what: 'an area of two points', sidc: 'GFGPGAG--------', points: RING.slice(0, 2), options: { name: 'AO' } },
  {
    what: 'points with altitudes: only their longitudes and latitudes',
    sidc: 'GSGPGLB--------',
    points: LINE.map((p) => [...p, 120]),
  },
  // Digits (MIL-STD-2525D and E, APP-6D and E): each kind, the identities, the echelons
  { what: 'a boundary in digits, its echelon a division', sidc: '10032500211101000000', points: LINE },
  {
    what: "a boundary's echelon given over the code's",
    sidc: '10032500211101000000',
    points: LINE,
    options: { echelon: 'III' },
  },
  { what: 'a boundary in digits without an echelon', sidc: '10032500001101000000', points: LINE },
  { what: 'a phase line planned, hostile', sidc: '10062510001403000000', points: LINE, options: { name: 'RED' } },
  { what: 'a phase line, suspect', sidc: '10052500001403000000', points: LINE },
  { what: 'a phase line, neutral', sidc: '10042500001403000000', points: LINE },
  { what: 'a phase line, unknown', sidc: '10012500001403000000', points: LINE },
  { what: 'a phase line, pending', sidc: '10002500001403000000', points: LINE },
  { what: 'a phase line, assumed friend', sidc: '10022500001403000000', points: LINE },
  { what: 'an identity past the table', sidc: '10092500001403000000', points: LINE },
  {
    what: 'a main attack in digits',
    sidc: '10032500001514030000',
    points: BENT,
    options: { name: 'GOLD', width: 2500 },
  },
  { what: 'a supporting attack in digits', sidc: '10032500001514040000', points: BENT },
  { what: 'an assembly area in digits', sidc: '10032500001502000000', points: RING, options: { name: 'A' } },
  { what: 'an assembly area of the other entity', sidc: '10032500001503000000', points: RING },
  { what: 'an objective in digits', sidc: '10032500001517000000', points: RING, options: { name: 'EAGLE' } },
  { what: 'an area of operations', sidc: '10032500001201000000', points: RING, options: { name: 'AO NORTH' } },
  ...['11', '12', '13', '14', '15', '16', '17', '18', '22', '23', '24', '25', '26'].map((echelon) => ({
    what: `a boundary of echelon ${echelon}`,
    sidc: `10032500${echelon}1101000000`,
    points: LINE.slice(0, 2),
  })),
  // Not drawn
  { what: 'a function not drawn', sidc: 'GFGPXXX--------', points: LINE },
  { what: 'a unit in letters, not a graphic', sidc: 'SFGPUCI----D---', points: LINE },
  { what: 'a unit in digits (symbol set 10)', sidc: '10031000001211000000', points: LINE },
  { what: 'an entity not drawn', sidc: '10032500001102000000', points: LINE },
  { what: 'nineteen digits', sidc: '1003250000110100000', points: LINE },
  { what: 'an empty code', sidc: '', points: LINE },
  { what: 'one point only', sidc: 'GFGPGLB--------', points: [[5, 45]] },
];

/** The kinds whose label stands in the middle of their line */
const LABELLED_IN_THE_MIDDLE = ['boundary', 'main-attack', 'supporting-attack'];

/** A case's graphic, its labels in the middle of its line placed there */
const graphicOf = ({ sidc, points, options, written }: Case) => {
  const graphic = tacticalGraphic(sidc, points, written ? { ...options, echelon: written } : options);

  if (graphic && LABELLED_IN_THE_MIDDLE.includes(tacticalKind(sidc) ?? '')) {
    for (const label of graphic.labels.features) {
      label.geometry.coordinates = middleOf(points.map(([lon = 0, lat = 0]) => [lon, lat]));
    }
  }

  return graphic ?? null;
};

const fixture = {
  generator:
    "scripts/test/tactical-fixture.ts: what the SDK's TypeScript tactical graphics (defense/tactical.ts at d6c1e21e3) gave before their port to isard-layers::defense::tactical: for each code, its kind (null when not drawn) and, from its control points and options, its lines, areas and labels as GeoJSON (null without a graphic); since then, the labels in the middle of a line stand at half its length on the ground (calculated with PROJ's cct: scripts/test/fixture-corrections.ts), and the echelon of a letter code (its twelfth character) is written",
  tolerances: {
    // A tenth of a millimetre on the ground: the cosine and the square roots are the platform's
    degrees: 1e-9,
  },
  graphics: cases.map((c) => {
    const { what, sidc, points, options } = c;

    return {
      what,
      sidc,
      points,
      ...(options ? { options } : {}),
      kind: tacticalKind(sidc) ?? null,
      graphic: graphicOf(c),
    };
  }),
};

writeFileSync(join(root, 'tests/fixtures/tactical.json'), `${JSON.stringify(fixture)}\n`);
// As the repository formats its JSON
Bun.spawnSync(['bunx', 'biome', 'format', '--write', 'tests/fixtures/tactical.json'], { cwd: root });

// The time of the example's plan, to compare with the port's
const plan = GRAPHICS as Omit<Case, 'what'>[];
const rounds = 20_000;
const start = performance.now();

for (let i = 0; i < rounds; i++) {
  for (const graphic of plan) tacticalGraphic(graphic.sidc, graphic.points, graphic.options);
}
console.log(
  `${fixture.graphics.length} cases written; the example's plan (${plan.length} graphics): ${(((performance.now() - start) / rounds) * 1000).toFixed(2)} µs`,
);
