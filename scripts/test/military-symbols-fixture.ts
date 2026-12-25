/**
 * Writes tests/fixtures/military-symbols.json and military-symbols.png, read by isard-layers' test
 * (crates/domain/layers/tests/defense_symbols.rs): what milsymbol (the free reference of MIL-STD-2525 and APP-6, the
 * version the SDK depends on) draws for a few hundred symbol codes, rasterized by the tests' Chrome from milsymbol's
 * SVG, all in one image with each symbol's place, size and anchor.
 *
 * milsymbol asks for Arial, which isard cannot embed: its letters are Arimo's (scripts/dev/military-glyphs.py), of
 * the same widths but 4 % shorter capitals. So that the comparison is of the drawing and not of two fonts, Chrome
 * writes the reference's letters with the same Arimo files (scripts/dev/arimo.json, downloaded and checked here),
 * given to each SVG under Arial's name.
 *
 *   bun scripts/test/military-symbols-fixture.ts
 *
 * The codes are taken from those of the tables isard draws from (tests/fixtures/military-symbols-codes.json, written
 * with the tables by scripts/dev/military-symbols.ts), one function
 * or entity in every few, turning through the affiliations, the statuses and the modifiers, so that each frame, each
 * echelon and each kind of modifier is met: MIL-STD-2525C's letter codes of the warfighting scheme, MIL-STD-2525D's
 * numeric codes of each symbol set. Then a few symbols with fields (`fields`, milsymbol's options: designation,
 * higher formation, quantity…), so that every line the fields take around a frame is met, for each layout milsymbol
 * has (letter codes, land units, equipment, installations, activities, air, sea, under the sea). A few codes isard
 * does not draw yet are recorded as such (`drawn: false`).
 */

import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import puppeteer from 'puppeteer-core';
import { testChrome } from '../shared/chrome.ts';

const root = join(import.meta.dir, '../..');
const sdk = createRequire(join(root, 'packages/typescript/package.json'));
const codes = JSON.parse(readFileSync(join(root, 'tests/fixtures/military-symbols-codes.json'), 'utf8'));
/** milsymbol's size of the symbols: a frame is 1.5 times as wide */
const SIZE = 100;
/** Arimo's files, the ones the letters' outlines are taken from */
const ARIMO: { commit: string; sha256: Record<string, string> } = JSON.parse(
  readFileSync(join(root, 'scripts/dev/arimo.json'), 'utf8'),
);
/** The image's width, pixels */
const WIDTH = 2048;

const every = <T>(list: T[], step: number) => list.filter((_, i) => i % step === 0);
const turn = <T>(list: T[], i: number): T => list[i % list.length] as T;

// Letter codes: echelons (A to M), headquarters, task force and feint (first letter A to G), installation, mobility
const LETTER_MODIFIERS = [
  ...['-A', '-B', '-C', '-D', '-E', '-F', '-G', '-H', '-I', '-J', '-K', '-L', '-M'],
  ...['A-', 'B-', 'C-', 'D-', 'E-', 'F-', 'G-', 'AD', 'BF', 'CH', 'DE', 'EG', 'FI', 'GJ', 'H-', 'HB'],
  ...['MO', 'MP', 'MQ', 'MR', 'MS', 'MT', 'MU', 'MV', 'MW', 'MX', 'MY', 'NS', 'NL'],
  ...['--', '--', '--', '--', '--', '--'],
];
const letterCodes = every((codes.letters as string[]).filter((code) => code[0] === 'S').sort(), 3);
const letters = letterCodes.map(
  (code, i) =>
    `S${turn([...codes.letterAffiliations], i)}${code[2]}${i % 3 === 2 ? 'A' : 'P'}${code.slice(4)}${turn(LETTER_MODIFIERS, i * 7)}---`,
);

// Numeric codes: the headquarters, task force and feint digit, then the amplifier (echelons 11 to 26, mobility 31
// to 37, towed arrays 41 and 42, naval 51 and 52, none)
const AMPLIFIERS = [
  ...['11', '12', '13', '14', '15', '16', '17', '18', '21', '22', '23', '24', '25', '26'],
  ...['31', '32', '33', '34', '35', '36', '37', '41', '42', '51', '52', '00', '00', '00', '00', '00'],
];
const numbers = Object.keys(codes.sets)
  .sort()
  .flatMap((set) => {
    const { entities, m1, m2 }: Record<'entities' | 'm1' | 'm2', string[]> = codes.sets[set];
    const [sector1, sector2] = [[...m1].sort(), [...m2].sort()];

    return every([...entities].sort(), 6).map((entity, i) => {
      const identity = i % 7;
      const context = i % 11 === 10 ? 1 + (i % 2) : 0;
      const first = i % 4 === 1 && sector1.length ? turn(sector1, i) : '00';
      const second = i % 4 === 2 && sector2.length ? turn(sector2, i) : '00';

      return `10${context}${identity}${set}${i % 3 === 2 ? 1 : 0}${i % 5 === 4 ? turn([1, 2, 3, 4, 5, 6, 7], i) : 0}${turn(AMPLIFIERS, i * 5)}${entity}${first}${second}`;
    });
  });

// With fields: each line on each side, for each of milsymbol's layouts; the quantity above, a headquarters element
// below, a special headquarters in the frame (its three sizes); a pair of letters kerned, accents
const GROUND = {
  dtg: '241200ZDEC26',
  altitudeDepth: '120M',
  location: '31UDQ4821',
  type: 'MECH',
  uniqueDesignation: 'A/1-7',
  speed: '30KPH',
  reinforcedReduced: '(+)',
  staffComments: 'RELIEF',
  additionalInformation: 'ATTACK',
  higherFormation: '3/7 INF',
  evaluationRating: 'A1',
  combatEffectiveness: 'GREEN',
  iffSif: 'M1',
};
const WITH_FIELDS: { sidc: string; fields: Record<string, string> }[] = [
  { sidc: 'SFGPUCI----D---', fields: GROUND },
  { sidc: 'SFGPUCI--------', fields: { uniqueDesignation: 'A' } },
  { sidc: 'SHGPUCA---AH---', fields: { uniqueDesignation: 'AVA', higherFormation: 'TAW', headquartersElement: 'TOC' } },
  { sidc: 'SNGPUCR----E---', fields: { specialHeadquarters: 'AV', quantity: '12' } },
  { sidc: 'SUGAUCI--------', fields: { specialHeadquarters: 'ABC', staffComments: "Équipe à l'été" } },
  { sidc: 'SFGPUCI--------', fields: { specialHeadquarters: 'LONGWORD', quantity: '1200 PAX WITH WAGONS' } },
  { sidc: 'SFAPMF---------', fields: { uniqueDesignation: 'VIPER 1', speed: '450KT', higherFormation: 'AVIATION' } },
  { sidc: 'OFOPA----------', fields: { country: 'FR', reinforcedReduced: '(+)', dtg: '0800Z' } },
  { sidc: '10031000001211000000', fields: GROUND },
  {
    sidc: '10061002001211000000',
    fields: { quantity: '40', headquartersElement: 'MAIN', uniqueDesignation: '2', higherFormation: '15 MR' },
  },
  {
    sidc: '10031500001101000000',
    fields: {
      type: 'T-72',
      platformType: 'ELNOT',
      commonIdentifier: 'TANK',
      country: 'RU',
      additionalInformation: 'NEW',
      equipmentTeardownTime: '15M',
      reinforcedReduced: '(-)',
    },
  },
  {
    sidc: '10032000001100000000',
    fields: { installationComposition: 'MIL', uniqueDesignation: 'BASE 7', type: 'DEPOT', country: 'DE' },
  },
  { sidc: '10034000001100000000', fields: { country: 'US', reinforcedReduced: '(+)', additionalInformation: 'OPEN' } },
  {
    sidc: '10030100001101000000',
    fields: {
      uniqueDesignation: 'EAGLE 2',
      iffSif: 'M3 5421',
      type: 'F-16',
      speed: '420KT',
      altitudeDepth: 'FL250',
      staffComments: 'CAP',
      additionalInformation: 'TANKED',
    },
  },
  {
    sidc: '10063000001200000000',
    fields: {
      guardedUnit: 'CVN',
      specialDesignator: 'SD',
      uniqueDesignation: 'KIROV',
      type: 'CGN',
      iffSif: 'M2',
      staffComments: 'NORTH',
      location: '45N 012E',
      speed: '18KT',
    },
  },
  {
    sidc: '10033500001101000000',
    fields: {
      specialDesignator: 'SSN',
      uniqueDesignation: 'RUBIS',
      type: 'S604',
      altitudeDepth: '-200M',
      staffComments: 'QUIET',
      additionalInformation: 'TOWED ARRAY',
    },
  },
];

// Not drawn yet: a unit damaged, destroyed, at full capacity; a numeric code's conditions; MIL-STD-2525E's version;
// a function and an entity no table has; a tactical point; a weather symbol
const NOT_DRAWN = [
  ...['SFGCUCI--------', 'SFGDUCI--------', 'SFGXUCI--------', 'SFGFUCI--------', 'SFGPZZZZZZ-----'],
  ...['10031020001211000000', '10031030001211000000', '10031040001211000000', '10031050001211000000'],
  ...['13031000001211000000', '10031000009999990000', 'GFGPGPRI-------', 'WAS-PLT---P----'],
];

/** Arimo under Arial's name, as a style sheet an SVG holds: an SVG drawn as an image reads no font of the page */
const fonts = (
  await Promise.all(
    Object.entries(ARIMO.sha256).map(async ([name, sha256]) => {
      const url = `https://github.com/googlefonts/Arimo/raw/${ARIMO.commit}/fonts/ttf/Arimo-${name}.ttf`;
      const file = Buffer.from(await (await fetch(url)).arrayBuffer());

      if (createHash('sha256').update(file).digest('hex') !== sha256) {
        throw new Error(`Arimo-${name}.ttf is not the file recorded (its SHA-256 differs)`);
      }

      const weight = name === 'Bold' ? 'bold' : 'normal';

      return `@font-face{font-family:Arial;font-weight:${weight};src:url(data:font/ttf;base64,${file.toString('base64')})}`;
    }),
  )
).join('');

const browser = await puppeteer.launch({ executablePath: await testChrome(), headless: true });
const page = await browser.newPage();

await page.addScriptTag({ path: sdk.resolve('milsymbol') });

const drawn = await page.evaluate(
  async (
    cases: { sidc: string; fields?: Record<string, string> }[],
    size: number,
    atlasWidth: number,
    fonts: string,
  ) => {
    // The page's own names: these scripts are typed without a browser's
    // biome-ignore lint/suspicious/noExplicitAny: milsymbol and the DOM on the page
    const { ms, document, Image } = globalThis as any;
    const symbols = cases.map(({ sidc, fields }) => {
      // Each symbol from a milsymbol that starts afresh: making an equipment's icon smaller leaves its stroke width
      // in the icons milsymbol keeps, and the symbols drawn after would depend on those drawn before
      ms._iconCache = {};

      const symbol = new ms.Symbol(sidc, { ...fields, size });
      const anchor = symbol.getAnchor();

      return {
        sidc,
        ...(fields ? { fields } : {}),
        // The fonts only where there are letters: they are a megabyte
        svg: symbol.asSVG().replace(/(?=<text)/, `<style>${fonts}</style>`),
        width: Math.ceil(symbol.width),
        height: Math.ceil(symbol.height),
        anchor: [anchor.x, anchor.y],
        x: 0,
        y: 0,
      };
    });
    // Placed in rows, left to right
    let [x, y, rowHeight] = [0, 0, 0];

    for (const symbol of symbols) {
      if (x + symbol.width > atlasWidth) [x, y, rowHeight] = [0, y + rowHeight, 0];
      [symbol.x, symbol.y] = [x, y];
      x += symbol.width;
      rowHeight = Math.max(rowHeight, symbol.height);
    }

    const canvas = document.createElement('canvas');

    [canvas.width, canvas.height] = [atlasWidth, y + rowHeight];

    const context = canvas.getContext('2d');

    if (!context) throw new Error('no 2D canvas');

    for (const symbol of symbols) {
      const image = new Image();

      image.src = `data:image/svg+xml;utf8,${encodeURIComponent(symbol.svg)}`;
      await image.decode();
      // In its own box: a symbol's pixels never run into its neighbor's
      context.save();
      context.beginPath();
      context.rect(symbol.x, symbol.y, symbol.width, symbol.height);
      context.clip();
      context.drawImage(image, symbol.x, symbol.y);
      context.restore();
    }

    return { png: canvas.toDataURL('image/png'), cases: symbols.map(({ svg: _, ...symbol }) => symbol) };
  },
  [...[...letters, ...numbers].map((sidc) => ({ sidc })), ...WITH_FIELDS],
  SIZE,
  WIDTH,
  fonts,
);
const chrome = await browser.version();

await browser.close();

const fixture = {
  reference: `milsymbol ${sdk('milsymbol/package.json').version} (MIT), its SVG rasterized by ${chrome}, scripts/test/military-symbols-fixture.ts`,
  size: SIZE,
  cases: [
    ...drawn.cases.map((symbol) => ({ drawn: true, ...symbol })),
    ...NOT_DRAWN.map((sidc) => ({ drawn: false, sidc })),
  ],
};

writeFileSync(join(root, 'tests/fixtures/military-symbols.png'), Buffer.from(drawn.png.split(',')[1], 'base64'));
writeFileSync(join(root, 'tests/fixtures/military-symbols.json'), `${JSON.stringify(fixture)}\n`);
console.log(
  `${letters.length} letter codes, ${numbers.length} numeric codes, ${WITH_FIELDS.length} with fields, ${NOT_DRAWN.length} not drawn`,
);
