/**
 * Writes crates/domain/layers/data/defense/symbols.bin (and the list of its codes, tests/fixtures/military-symbols-codes.json), the military symbols' definitions isard-layers draws
 * (`defense::symbols`): milsymbol's (MIT, the free reference of MIL-STD-2525 and APP-6), taken by running the package
 * the SDK depends on, so that nothing is typed by hand. Run it again when milsymbol's version changes:
 *
 *   bun scripts/dev/military-symbols.ts
 *
 * What is recorded. milsymbol builds a symbol from parts (its frame, its icon, its modifiers, its affiliation's
 * letter), each a list of drawing instructions and a box. For each code the script asks milsymbol for these parts and
 * keeps them once each:
 *
 * - `paths`: every outline, rewritten with absolute `M`, `L`, `Q`, `C` and `Z` only (arcs as curves), so that the
 *   reader needs no SVG path grammar;
 * - `draws`: lists of shapes ready to fill and stroke: groups flattened, inherited colors and widths resolved;
 * - `parts`: a part's shapes drawn before and after the others', and its box;
 * - `letters`: MIL-STD-2525C's codes. For each scheme, dimension and function, the frame and the icon for each
 *   affiliation and status (a row of `LETTER_AFFILIATIONS` × present, planned), and the modifiers (echelon,
 *   headquarters, task force, feint, mobility) by frame;
 * - `numbers`: MIL-STD-2525D and APP-6D's codes. For each symbol set, the frame of each entity and its icon, the
 *   sector 1 and 2 modifiers, for each context, standard identity and status (a row), and the amplifiers by frame;
 * - `widths`: the width milsymbol counts for each character of a text amplifier (its `string-width.js`), from which
 *   it widens the symbol's box: measured on its text fields' box, one character at a time, and the width of a
 *   character it does not know.
 *
 * The script then draws codes picked at random both ways (milsymbol whole, and from the tables as the Rust does) and
 * stops if more than a few differ: a table keyed by too little would show there.
 */

import { writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const sdk = createRequire(join(root, 'packages/typescript/package.json'));
// biome-ignore lint/suspicious/noExplicitAny: milsymbol's internals (its parts, its icon tables) have no types
const ms: any = sdk('milsymbol');
const VERSION: string = sdk('milsymbol/package.json').version;

/** The affiliations of a letter code (its second letter), in the order of a row */
export const LETTER_AFFILIATIONS = 'PUAFNSHGWMDLJK';
/** The schemes of letter codes drawn as symbols: warfighting, intelligence, stability operations, emergency */
const LETTER_SCHEMES = 'SIOE';
/** The symbol sets drawn: air, air missile, space, space missile, land unit, land civilian, land equipment, land
 * installation, sea surface, sea subsurface, mine warfare, activities */
const SYMBOL_SETS = ['01', '02', '05', '06', '10', '11', '15', '20', '30', '35', '36', '40'];
/** A numeric code's contexts (reality, exercise, simulation) and standard identities (pending to hostile) */
const CONTEXTS = 3;
const IDENTITIES = 7;
/** Land equipment whose icon keeps its size when it has modifiers (milsymbol's `symbolfunctions/icon.js`); the
 * others are drawn smaller to leave room */
const KEEPS_SIZE = [
  130100, 170000, 170400, 170600, 170700, 170800, 170900, 171100, 200200, 200300, 200600, 200700, 200800, 200900,
  201100, 201301, 201302, 201400, 210100, 210200, 210300, 210400, 210500, 230200, 250000,
];

// milsymbol's parts by their place in its list (their names are minified in its bundle)
const [, FRAME, ICON, MODIFIER, , , AFFILIATION, TEXT_FIELDS] = ms.getSymbolParts();

// ---- Outlines: absolute M, L, Q, C, Z ----

const round = (n: number) => Math.round(n * 1000) / 1000;

/** An elliptical arc as cubic curves (SVG's implementation notes, F.6) */
const arc = (
  x1: number,
  y1: number,
  rx: number,
  ry: number,
  degrees: number,
  large: boolean,
  sweep: boolean,
  x2: number,
  y2: number,
): number[][] => {
  if (rx === 0 || ry === 0) return [[x2, y2]];

  const phi = (degrees * Math.PI) / 180;
  const cos = Math.cos(phi);
  const sin = Math.sin(phi);
  const dx = (x1 - x2) / 2;
  const dy = (y1 - y2) / 2;
  const xp = cos * dx + sin * dy;
  const yp = -sin * dx + cos * dy;
  let a = Math.abs(rx);
  let b = Math.abs(ry);
  const lambda = (xp * xp) / (a * a) + (yp * yp) / (b * b);

  if (lambda > 1) {
    a *= Math.sqrt(lambda);
    b *= Math.sqrt(lambda);
  }

  const numerator = a * a * b * b - a * a * yp * yp - b * b * xp * xp;
  const factor = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, numerator / (a * a * yp * yp + b * b * xp * xp)));
  const cxp = (factor * a * yp) / b;
  const cyp = (-factor * b * xp) / a;
  const cx = cos * cxp - sin * cyp + (x1 + x2) / 2;
  const cy = sin * cxp + cos * cyp + (y1 + y2) / 2;
  const start = Math.atan2((yp - cyp) / b, (xp - cxp) / a);
  let sweepAngle = Math.atan2((-yp - cyp) / b, (-xp - cxp) / a) - start;

  if (sweep && sweepAngle < 0) sweepAngle += 2 * Math.PI;
  if (!sweep && sweepAngle > 0) sweepAngle -= 2 * Math.PI;

  const count = Math.max(1, Math.ceil(Math.abs(sweepAngle) / (Math.PI / 2) - 1e-9));
  const step = sweepAngle / count;
  const handle = (4 / 3) * Math.tan(step / 4);
  const point = (angle: number, along: number) => {
    const ex = a * (Math.cos(angle) - along * Math.sin(angle));
    const ey = b * (Math.sin(angle) + along * Math.cos(angle));

    return [cos * ex - sin * ey + cx, sin * ex + cos * ey + cy];
  };

  return Array.from({ length: count }, (_, i) => {
    const from = start + i * step;
    const to = from + step;

    return [...point(from, handle), ...point(to, -handle), ...point(to, 0)];
  });
};

/** An SVG path with absolute `M`, `L`, `Q`, `C` and `Z` only, its numbers separated by spaces */
const absolutePath = (d: string): string => {
  const tokens = d.match(/[a-zA-Z]|-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g) ?? [];
  const out: string[] = [];
  let at = 0;
  let [x, y, startX, startY, controlX, controlY] = [0, 0, 0, 0, 0, 0];
  let command = '';
  let previous = '';
  const number = () => Number(tokens[at++]);
  /** A smooth curve's missing control point: the previous curve's, mirrored, when it was of the same family */
  const mirrored = (family: string): [number, number] =>
    family.includes(previous) ? [2 * x - controlX, 2 * y - controlY] : [x, y];
  const emit = (letter: string, ...numbers: number[]) => out.push(letter, ...numbers.map((n) => String(round(n))));

  while (at < tokens.length) {
    if (/^[a-zA-Z]$/.test(tokens[at] ?? '')) command = tokens[at++] ?? command;

    const relative = command === command.toLowerCase();
    const [ox, oy] = relative ? [x, y] : [0, 0];
    const upper = command.toUpperCase();

    if (upper === 'M') {
      [x, y] = [ox + number(), oy + number()];
      [startX, startY] = [x, y];
      emit('M', x, y);
      // The pairs that follow a move are lines
      command = relative ? 'l' : 'L';
    } else if (upper === 'L') {
      [x, y] = [ox + number(), oy + number()];
      emit('L', x, y);
    } else if (upper === 'H') {
      x = ox + number();
      emit('L', x, y);
    } else if (upper === 'V') {
      y = oy + number();
      emit('L', x, y);
    } else if (upper === 'C' || upper === 'S') {
      const [ax, ay]: [number, number] = upper === 'C' ? [ox + number(), oy + number()] : mirrored('CS');

      [controlX, controlY] = [ox + number(), oy + number()];
      [x, y] = [ox + number(), oy + number()];
      emit('C', ax, ay, controlX, controlY, x, y);
    } else if (upper === 'Q' || upper === 'T') {
      [controlX, controlY] = upper === 'Q' ? [ox + number(), oy + number()] : mirrored('QT');
      [x, y] = [ox + number(), oy + number()];
      emit('Q', controlX, controlY, x, y);
    } else if (upper === 'A') {
      const [rx, ry, degrees, large, sweep] = [number(), number(), number(), number(), number()];
      const [toX, toY] = [ox + number(), oy + number()];

      for (const curve of arc(x, y, rx, ry, degrees, large !== 0, sweep !== 0, toX, toY)) {
        emit(curve.length === 2 ? 'L' : 'C', ...curve);
      }
      [x, y] = [toX, toY];
    } else if (upper === 'Z') {
      [x, y] = [startX, startY];
      emit('Z');
    } else {
      throw new Error(`path command ${command} in ${d}`);
    }
    previous = upper;
  }

  return out.join(' ');
};

// ---- Shapes: groups flattened, inherited paint resolved ----

class Undrawn extends Error {}

const NAMED: Record<string, string> = {
  black: '000000',
  white: 'ffffff',
  red: 'ff0000',
  yellow: 'ffff00',
  green: '008000',
  blue: '0000ff',
  orange: 'ffa500',
  gray: '808080',
  grey: '808080',
};

/** A CSS color as `rrggbb` or `rrggbbaa`, its opacity multiplied in */
const color = (css: string, opacity: number): string => {
  const text = css.trim().toLowerCase();
  const hex = (n: number) => Math.round(n).toString(16).padStart(2, '0');
  const rgb = text.match(/^rgba?\(([^)]+)\)$/);
  let [r, g, b, a] = [0, 0, 0, 1];

  if (rgb) {
    [r = 0, g = 0, b = 0, a = 1] = (rgb[1] ?? '').split(',').map(Number);
  } else if (/^#[0-9a-f]{6}$/.test(text)) {
    [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => Number.parseInt(text.slice(i, i + 2), 16));
  } else if (/^#[0-9a-f]{3}$/.test(text)) {
    [r = 0, g = 0, b = 0] = [1, 2, 3].map((i) => Number.parseInt(text.charAt(i).repeat(2), 16));
  } else if (NAMED[text]) {
    return color(`#${NAMED[text]}`, opacity);
  } else {
    throw new Error(`color ${css}`);
  }

  const alpha = a * opacity;

  return hex(r) + hex(g) + hex(b) + (alpha < 1 ? hex(alpha * 255) : '');
};

/** A shape ready to draw. `p`: its outline in `paths`; `c`: a circle (center, radius); `t`: a text (the string, x,
 * y, size, 1 bold, anchor 0 start 1 middle 2 end, 1 centered on the x-height); `f`, `s`: fill and stroke colors, none
 * when absent; `w`: stroke width; `d`: dashes; `r`: 1 round caps and joins, 2 square caps; `m`: its transform (a b c d
 * e f) when not the identity; `n`: the stroke width milsymbol was given, when a scaled group made `w` differ from it
 * (an icon drawn smaller beside its modifiers starts again from it) */
interface Shape {
  p?: number;
  c?: number[];
  t?: (string | number)[];
  f?: string;
  s?: string;
  w?: number;
  d?: number[];
  r?: number;
  m?: number[];
  n?: number;
}

interface Paint {
  fill: string | null;
  stroke: string | null;
  width: number;
  given: number;
  dash: string;
  cap: string;
  opacity: number;
}

type Matrix = [number, number, number, number, number, number];

const IDENTITY: Matrix = [1, 0, 0, 1, 0, 0];
/** `outer` then `inner`: the transform of a group inside another */
const multiply = (o: Matrix, i: Matrix): Matrix => [
  o[0] * i[0] + o[2] * i[1],
  o[1] * i[0] + o[3] * i[1],
  o[0] * i[2] + o[2] * i[3],
  o[1] * i[2] + o[3] * i[3],
  o[0] * i[4] + o[2] * i[5] + o[4],
  o[1] * i[4] + o[3] * i[5] + o[5],
];

const paths = new Map<string, number>();
const absolute = new Map<string, number>();
const pathIndex = (d: string): number => {
  let index = absolute.get(d);

  if (index === undefined) {
    const path = absolutePath(d);

    index = paths.get(path) ?? paths.size;
    paths.set(path, index);
    absolute.set(d, index);
  }

  return index;
};

/** milsymbol's instructions as shapes, the way its `asSVG` writes them and a browser reads that SVG: an element's
 * stroke, fill, width, dashes and caps are its own when it says them, its group's otherwise */
// biome-ignore lint/suspicious/noExplicitAny: milsymbol's instructions
const flatten = (instruction: any, paint: Paint, matrix: Matrix, out: Shape[]): Shape[] => {
  if (Array.isArray(instruction)) {
    for (const each of instruction) flatten(each, paint, matrix, out);

    return out;
  }
  if (!instruction || typeof instruction !== 'object') return out;
  if (instruction.clipPath !== undefined) throw new Undrawn('a clipped shape');

  const own = { ...paint };

  if (instruction.stroke !== undefined) {
    own.given = instruction.strokewidth ?? 4;
    own.width = (instruction.non_scaling_stroke ?? 1) * own.given;
    if (instruction.strokedasharray) own.dash = String(instruction.strokedasharray);
    if (instruction.linecap) own.cap = String(instruction.linecap);
    own.stroke = instruction.stroke ? instruction.stroke : null;
  }
  if (instruction.fill !== undefined) own.fill = instruction.fill ? instruction.fill : null;
  if (instruction.fillopacity !== undefined) own.opacity = Math.min(Math.max(Number(instruction.fillopacity), 0), 1);

  const shape = (): Shape => {
    const drawn: Shape = {};

    if (own.fill) drawn.f = color(own.fill, own.opacity);
    if (own.stroke) {
      drawn.s = color(own.stroke, 1);
      drawn.w = round(own.width);
      if (own.dash) drawn.d = own.dash.split(/[\s,]+/).map(Number);
      if (own.cap === 'round') drawn.r = 1;
      if (own.cap === 'square') drawn.r = 2;
    }
    if (matrix.some((n, i) => n !== IDENTITY[i])) drawn.m = matrix.map(round);
    if (own.stroke && own.given !== own.width) drawn.n = round(own.given);

    return drawn;
  };

  switch (instruction.type) {
    case 'path':
      out.push({ p: pathIndex(instruction.d), ...shape() });
      break;
    case 'circle':
      out.push({ c: [instruction.cx, instruction.cy, instruction.r].map(Number), ...shape() });
      break;
    case 'text': {
      const anchor = ['start', 'middle', 'end'].indexOf(instruction.textanchor ?? 'start');
      const baseline = instruction.alignmentBaseline;

      if (anchor < 0 || (baseline !== undefined && baseline !== 'middle')) throw new Undrawn('a text placed otherwise');
      if (instruction.fontfamily !== undefined && instruction.fontfamily !== 'Arial') throw new Undrawn('another font');
      out.push({
        t: [
          String(instruction.text),
          Number(instruction.x),
          Number(instruction.y),
          Number(instruction.fontsize ?? 12),
          instruction.fontweight === 'bold' ? 1 : 0,
          anchor,
          baseline === 'middle' ? 1 : 0,
        ],
        ...shape(),
      });
      break;
    }
    case 'translate':
      flatten(instruction.draw, own, multiply(matrix, [1, 0, 0, 1, Number(instruction.x), Number(instruction.y)]), out);
      break;
    case 'scale':
      flatten(instruction.draw, own, multiply(matrix, [instruction.factor, 0, 0, instruction.factor, 0, 0]), out);
      break;
    case 'rotate': {
      const angle = (Number(instruction.degree) * Math.PI) / 180;
      const [cos, sin, x, y] = [Math.cos(angle), Math.sin(angle), Number(instruction.x), Number(instruction.y)];

      flatten(
        instruction.draw,
        own,
        multiply(matrix, [cos, sin, -sin, cos, x - cos * x + sin * y, y - sin * x - cos * y]),
        out,
      );
      break;
    }
    default:
      throw new Undrawn(`an instruction ${instruction.type}`);
  }

  return out;
};

const START: Paint = { fill: 'black', stroke: null, width: 1, given: 1, dash: '', cap: '', opacity: 1 };

/** Keeps each distinct value once and gives its index */
const table = () => {
  const indexes = new Map<string, number>();

  return {
    index: (value: unknown): number => {
      const key = JSON.stringify(value);
      const index = indexes.get(key) ?? indexes.size;

      indexes.set(key, index);

      return index;
    },
    values: () => [...indexes.keys()].map((key) => JSON.parse(key)),
  };
};

const draws = table();
const parts = table();
const NONE = -1;

/** The index of a list of instructions' shapes in `draws`, none when it draws nothing */
// biome-ignore lint/suspicious/noExplicitAny: milsymbol's instructions
const drawIndex = (instructions: any): number => {
  const shapes = flatten(instructions, START, IDENTITY, []);

  return shapes.length ? draws.index(shapes) : NONE;
};

/** The index in `parts` of what a part of milsymbol gives for a symbol: what it draws before and after the other
 * parts, and its box when it draws (milsymbol counts the box only then) */
// biome-ignore lint/suspicious/noExplicitAny: milsymbol's symbol
const partIndex = (part: (m: unknown) => any, symbol: any): number => {
  const { pre, post, bbox } = part.call(symbol, ms);

  if (!pre.length && !post.length) return NONE;

  return parts.index([drawIndex(pre), drawIndex(post), [bbox.x1, bbox.y1, bbox.x2, bbox.y2].map((n) => n ?? null)]);
};

/** A value per row, or one value when the rows all have the same */
type Row = number | number[];

/** A row with a single value when all its values are the same */
const packed = (row: number[]): Row => {
  const [first] = row;

  return first !== undefined && row.every((value) => value === first) ? first : row;
};

const symbolOf = (sidc: string) => new ms.Symbol(sidc, { size: 100 });

/** What a symbol is drawn from, as milsymbol gives it whole: its shapes, box, size and anchor */
// biome-ignore lint/suspicious/noExplicitAny: milsymbol's symbol
const whole = (symbol: any) =>
  JSON.stringify([
    flatten(symbol.drawInstructions, START, IDENTITY, []).map(({ n: _, ...shape }) => shape),
    symbol.width,
    symbol.height,
    symbol.getAnchor(),
  ]);

// ---- The modifiers by frame ----

/** What milsymbol's modifiers depend on beside their own characters (its `symbolfunctions/modifier.js`): the frame's
 * box (a symbol without a frame has it too), the affiliation and the dimension, the colors, whether it is an
 * installation, what its function says of them by itself, and how low the frame and the icon go (the mobility is drawn under them). For each, its index and a
 * code that has it: the modifiers are asked once per set */
const modifierSets = new Map<string, number>();
const setExamples: ((modifier: string) => string)[] = [];
// biome-ignore lint/suspicious/noExplicitAny: milsymbol's symbol
const modifierSet = (symbol: any, sidcWith: (modifier: string) => string): number => {
  const { baseGeometry, affiliation, dimension, dimensionType, affiliationType, installation } = symbol.metadata;
  const { headquarters, taskForce, feintDummy, echelon, mobility, leadership } = symbol.metadata;
  const lowest = [FRAME, ICON]
    .map((part) => part.call(symbol, ms))
    .reduce((y, { pre, post, bbox }) => (pre.length || post.length ? Math.max(y, bbox.y2 ?? y) : y), 100);
  const key = JSON.stringify([
    baseGeometry?.bbox,
    affiliation,
    dimension,
    dimensionType,
    affiliationType,
    installation,
    // What a function says by itself (a headquarters unit has its staff without a modifier)
    [headquarters, taskForce, feintDummy, echelon, mobility, leadership],
    symbol.colors.iconColor[affiliation],
    symbol.colors.frameColor[affiliation],
    lowest,
  ]);
  let index = modifierSets.get(key);

  if (index === undefined) {
    index = modifierSets.size;
    modifierSets.set(key, index);
    setExamples.push(sidcWith);
  }

  return index;
};

/** The modifiers of each set: for each value of the modifier's characters that draws something or moves the
 * anchor (a headquarters' staff), its part and that anchor */
const modifiersOf = (values: string[]): Record<string, number[]> => {
  const modifiers: Record<string, number[]> = {};

  for (const [set, sidcWith] of setExamples.entries()) {
    for (const value of values) {
      const symbol = symbolOf(sidcWith(value));
      const part = partIndex(MODIFIER, symbol);
      const box = symbol.metadata.baseGeometry?.bbox;
      const anchor = symbol.metadata.headquarters && box ? [box.x1, box.y2 + ms.getHqStaffLength()] : [];

      if (part !== NONE || anchor.length) modifiers[`${set}:${value}`] = [part, ...anchor];
    }
  }
  modifierSets.clear();
  setExamples.length = 0;

  return modifiers;
};

// ---- Letter codes ----

const letterRows = LETTER_AFFILIATIONS.length * 2;
const letterSidc = (code: string, row: number, modifier = '--') =>
  `${code[0]}${LETTER_AFFILIATIONS[row >> 1]}${code[2]}${row & 1 ? 'A' : 'P'}${code.slice(4)}${modifier}---`;

symbolOf('SFGPUCI--------');

const letterIcons: Record<string, unknown> = Object.values<{ letterSIDC?: { icons: object } }>(ms._iconCache).find(
  (cache) => cache.letterSIDC,
)?.letterSIDC?.icons as Record<string, unknown>;
const letterCodes = Object.keys(letterIcons).filter(
  (code) => LETTER_SCHEMES.includes(code.charAt(0)) && code.length === 10,
);

// A scheme and dimension without a function: the frame alone
for (const pair of new Set(letterCodes.map((code) => code.slice(0, 4)))) letterCodes.push(`${pair}------`);
letterCodes.sort();

const letterFrameRows = table();
const letters: Record<string, (number | number[])[]> = {};
const undrawn: string[] = [];

for (const code of letterCodes) {
  try {
    const frames: number[] = [];
    const icons: number[] = [];
    const modifiers: number[] = [];

    for (let row = 0; row < letterRows; row++) {
      const symbol = symbolOf(letterSidc(code, row));
      const frame = partIndex(FRAME, symbol);

      frames.push(frame, partIndex(AFFILIATION, symbol));
      icons.push(partIndex(ICON, symbol));
      modifiers.push(modifierSet(symbol, (modifier) => letterSidc(code, row, modifier)));
    }
    letters[code] = [letterFrameRows.index(frames), packed(icons), packed(modifiers)];
  } catch (error) {
    if (!(error instanceof Undrawn)) throw error;
    undrawn.push(code);
  }
}

const LETTERS = '-ABCDEFGHIJKLMNOPQRSTUVWXYZ'.split('');
const letterModifiers = modifiersOf(LETTERS.flatMap((first) => LETTERS.map((second) => first + second)));

// ---- Numeric codes ----

const numberRows = CONTEXTS * IDENTITIES * 2;
const numberSidc = (set: string, row: number, entity = '0000000000', amplifier = '000') =>
  `10${Math.floor(row / (IDENTITIES * 2))}${Math.floor(row / 2) % IDENTITIES}${set}${row & 1}${amplifier}${entity.padEnd(10, '0')}`;

const numberFrameRows = table();
const sets: Record<string, unknown> = {};

for (const set of SYMBOL_SETS) {
  // milsymbol's tables of the set (icons, sector 1 and 2 modifiers, boxes), one per row
  const tables = Array.from({ length: numberRows }, (_, row) => {
    ms._iconCache = {};
    symbolOf(numberSidc(set, row));

    const [cache] = Object.values<{
      iconParts: Record<string, unknown>;
      numberSIDC: { symbolSet: Record<string, Record<string, Record<string, unknown>>> };
    }>(ms._iconCache);

    if (!cache) throw new Error(`milsymbol kept no icons for the set ${set}`);

    const of: Record<string, Record<string, unknown>> = cache.numberSIDC.symbolSet[set] ?? {};

    return { icons: of.icons ?? {}, m1: of.m1 ?? {}, m2: of.m2 ?? {}, bbox: of.bbox ?? {}, parts: cache.iconParts };
  });
  const first = tables[0] as (typeof tables)[number];
  // The icon of each code of a table, by row
  const rowsOf = (name: 'm1' | 'm2') =>
    Object.fromEntries(
      // The codes of three digits are those of MIL-STD-2525E's longer codes, not read here
      Object.keys(first[name] ?? {})
        .filter((code) => code.length === 2)
        .flatMap((code) => {
          try {
            return [[code, packed(tables.map((each) => drawIndex(each[name]?.[code])))]];
          } catch (error) {
            if (!(error instanceof Undrawn)) throw error;
            undrawn.push(`${set} ${name} ${code}`);

            return [];
          }
        }),
    );
  const entities: Record<string, unknown> = {};

  for (const entity of ['000000', ...Object.keys(first.icons ?? {})]) {
    const frames: number[] = [];
    const modifiers: number[] = [];
    const icons: number[] = [];
    const undrawnRows: number[] = [];

    for (let row = 0; row < numberRows; row++) {
      const symbol = symbolOf(numberSidc(set, row, entity));
      const frame = partIndex(FRAME, symbol);

      frames.push(frame, partIndex(AFFILIATION, symbol));
      modifiers.push(modifierSet(symbol, (amplifier) => numberSidc(set, row, entity, amplifier)));
      // The icon as the symbol has it rather than from the set's table: an entity drawn without a frame (a ship's
      // own track) has other colors than the table of its row
      try {
        icons.push(entity === '000000' ? NONE : drawIndex(ICON.call(symbol, ms).post));
      } catch (error) {
        if (!(error instanceof Undrawn)) throw error;
        icons.push(NONE);
        undrawnRows.push(row);
      }
    }
    if (undrawnRows.length)
      undrawn.push(`${set} ${entity}${undrawnRows.length < numberRows ? ` (rows ${undrawnRows.join(' ')})` : ''}`);
    entities[entity] = [numberFrameRows.index(frames), packed(icons), packed(modifiers)];
  }

  sets[set] = {
    entities,
    m1: rowsOf('m1'),
    m2: rowsOf('m2'),
    // The boxes of the icons larger than the frame's octagon
    boxes: Object.fromEntries(
      Object.entries(first.bbox as Record<string, Record<string, number>>).map(([entity, box]) => [
        entity,
        [box.x1 ?? 100, box.y1 ?? 100, box.x2 ?? 100, box.y2 ?? 100],
      ]),
    ),
    // What an entity's last two digits 95 to 98 add: headquarters, division, corps and theatre support
    support: Object.fromEntries(
      Object.entries({
        '95': 'GR.IC.FF.HEADQUARTERS OR HEADQUARTERS ELEMENT',
        '96': 'GR.IC.FF.DIVISION AND BELOW SUPPORT',
        '97': 'GR.IC.FF.CORPS SUPPORT',
        '98': 'GR.IC.FF.THEATRE SUPPORT',
      }).map(([digits, name]) => [digits, packed(tables.map((each) => drawIndex(each.parts[name])))]),
    ),
  };
}

const AMPLIFIERS = Array.from({ length: 800 }, (_, i) => String(i).padStart(3, '0'));
const numberModifiers = modifiersOf(AMPLIFIERS);

// ---- Text amplifiers' widths ----

/** The width milsymbol counts for a text of one character (`strWidth`, at a text size of 30), read back from the box
 * its text fields give a friendly unit whose designation is that character: the box reaches the frame's left side
 * (25) less the text's width at a size of 40 and the 20 units between the text and the frame */
const widthOf = (character: string): number => {
  const { bbox } = TEXT_FIELDS.call(new ms.Symbol('SFGPUCI--------', { size: 100, uniqueDesignation: character }), ms);

  return Math.round((((25 - 20 - bbox.x1) * 30) / 40) * 1000) / 1000;
};
/** A character milsymbol does not know (a CJK ideograph): the width it counts for any other */
const unknownWidth = widthOf('\u4e00');
/** The characters it knows, among Basic Latin, Latin-1, Cyrillic and the euro sign */
const widths = [...Array.from({ length: 0x500 - 0x20 }, (_, i) => 0x20 + i), 0x20ac]
  .map((unit) => [unit, widthOf(String.fromCharCode(unit))] as const)
  .filter(([, width]) => width !== unknownWidth);

// ---- Written ----

const data = {
  notice: `Generated by scripts/dev/military-symbols.ts from milsymbol ${VERSION} (https://github.com/spatialillusions/milsymbol), Copyright (c) 2017 Måns Beckman, MIT License: see LICENSE-milsymbol beside this file. Do not edit by hand.`,
  milsymbol: VERSION,
  letterAffiliations: LETTER_AFFILIATIONS,
  contexts: CONTEXTS,
  identities: IDENTITIES,
  keepsSize: KEEPS_SIZE,
  paths: [...paths.keys()],
  draws: draws.values(),
  parts: parts.values(),
  letters: { codes: letters, frameRows: letterFrameRows.values(), modifiers: letterModifiers },
  numbers: { sets, frameRows: numberFrameRows.values(), modifiers: numberModifiers },
};
// The tables as bytes (little-endian), laid out as `defense::symbols`' `tables.rs` reads them in one pass, without a
// parser: a JSON of this size took several milliseconds to read at the first symbol. Counts are `u32` unless said;
// an index of nothing is -1 (`i32`).
//
//   "ISMS", version u32, notice (u16 length, UTF-8)
//   affiliations (u8 length, ASCII), contexts u8, identities u8, keepsSize (count, u32 each)
//   paths: count, then each: its length in bytes u32, its commands (u8: 0 M, 1 L, 2 Q, 3 C, 4 Z; f32 coordinates)
//   draws: count, then each: shapes u16, then each shape:
//     kind u8 (0 path, 1 circle, 2 text), flags u8 (1 fill, 2 stroke, 4 dashes, 8 transform, 16 given width), ends u8
//     path: index u32 | circle: x y r f32 | text: length u8, UTF-8, x y size f32, bold u8, anchor u8, centered u8
//     fill: r g b a u8 | stroke: r g b a u8, width f32 | dashes: count u8, f32 each | transform: 6 f32 | given: f32
//   parts: count, then each: before i32, after i32, sides said u8 (bits 1 2 4 8), x1 y1 x2 y2 f64
//   letters: codes (count; scheme, dimension, function: 8 ASCII; frame row u32; icons row; modifier sets row),
//     frame rows (count; length u16, i32 each), modifiers (count; set u32, 2 ASCII, part i32, anchor u8 then x y f64)
//   numbers: sets (count; set 2 ASCII; entities: count, 6 ASCII, frame row u32, icons row, modifier sets row;
//     m1 and m2: count, 2 ASCII, row; boxes: count, 6 ASCII, 4 f64; support: count, 2 ASCII, row),
//     frame rows, modifiers (as the letters', 3 ASCII)
//   a row: u8 0 then one i32, or u8 1 then length u16 and i32 each
//   widths: count; UTF-16 code unit u16, width f32 (at a text size of 30); then the width of any other f32
class Bytes {
  #view = new DataView(new ArrayBuffer(1 << 20));
  #length = 0;

  #room(size: number): number {
    if (this.#length + size > this.#view.byteLength) {
      const grown = new Uint8Array(this.#view.byteLength * 2);

      grown.set(new Uint8Array(this.#view.buffer));
      this.#view = new DataView(grown.buffer);
    }
    this.#length += size;

    return this.#length - size;
  }

  u8(value: number) {
    // The room first: growing replaces the view
    const at = this.#room(1);

    this.#view.setUint8(at, value);
  }

  u16(value: number) {
    if (value > 0xffff) throw new Error(`${value} does not fit 16 bits`);
    // The room first: growing replaces the view
    const at = this.#room(2);

    this.#view.setUint16(at, value, true);
  }

  u32(value: number) {
    // The room first: growing replaces the view
    const at = this.#room(4);

    this.#view.setUint32(at, value, true);
  }

  i32(value: number) {
    // The room first: growing replaces the view
    const at = this.#room(4);

    this.#view.setInt32(at, value, true);
  }

  f32(value: number) {
    // The room first: growing replaces the view
    const at = this.#room(4);

    this.#view.setFloat32(at, value, true);
  }

  f64(value: number) {
    // The room first: growing replaces the view
    const at = this.#room(8);

    this.#view.setFloat64(at, value, true);
  }

  /** A text's bytes; `length` checks a key of fixed length */
  text(value: string, length?: number) {
    const bytes = new TextEncoder().encode(value);

    if (length !== undefined && bytes.length !== length) throw new Error(`${value} is not ${length} bytes`);
    for (const byte of bytes) this.u8(byte);
  }

  row(row: Row) {
    if (typeof row === 'number') {
      this.u8(0);
      this.i32(row);
    } else {
      this.u8(1);
      this.u16(row.length);
      for (const value of row) this.i32(value);
    }
  }

  /** A table: its count, then each entry */
  table<T>(entries: T[], each: (entry: T) => void) {
    this.u32(entries.length);
    entries.forEach(each);
  }

  bytes(): Uint8Array {
    return new Uint8Array(this.#view.buffer, 0, this.#length);
  }
}

const out = new Bytes();
const rgba = (hex: string) => {
  for (const at of [0, 2, 4, 6]) out.u8(Number.parseInt(hex.slice(at, at + 2) || 'ff', 16));
};
const frameRows = (rows: number[][]) =>
  out.table(rows, (row) => {
    out.u16(row.length);
    for (const value of row) out.i32(value);
  });
const modifiers = (table: Record<string, number[]>, length: number) =>
  out.table(Object.entries(table), ([key, [part = NONE, ...anchor]]) => {
    const [set = '', value = ''] = key.split(':');

    out.u32(Number(set));
    out.text(value, length);
    out.i32(part);
    out.u8(anchor.length ? 1 : 0);
    for (const coordinate of anchor) out.f64(coordinate);
  });
const rows = (table: Record<string, Row>) =>
  out.table(Object.entries(table), ([key, row]) => {
    out.text(key, 2);
    out.row(row);
  });
const entries = (table: Record<string, [number, Row, Row]>, key: (code: string) => string, length: number) =>
  out.table(Object.entries(table), ([code, [frameRow, icons, sets]]) => {
    out.text(key(code), length);
    out.u32(frameRow);
    out.row(icons);
    out.row(sets);
  });

out.text('ISMS', 4);
out.u32(2);
out.u16(new TextEncoder().encode(data.notice).length);
out.text(data.notice);
out.u8(LETTER_AFFILIATIONS.length);
out.text(LETTER_AFFILIATIONS);
out.u8(CONTEXTS);
out.u8(IDENTITIES);
out.table(KEEPS_SIZE, (entity) => out.u32(entity));
out.table(data.paths, (path) => {
  const tokens = path.split(' ');

  out.u32(tokens.reduce((size, token) => size + ('MLQCZ'.includes(token) ? 1 : 4), 0));
  for (const token of tokens) {
    if ('MLQCZ'.includes(token)) out.u8('MLQCZ'.indexOf(token));
    else out.f32(Number(token));
  }
});
out.table(data.draws as Shape[][], (shapes) => {
  out.u16(shapes.length);
  for (const shape of shapes) {
    out.u8([shape.p, shape.c, shape.t].findIndex((value) => value !== undefined));
    out.u8(
      (shape.f ? 1 : 0) | (shape.s ? 2 : 0) | (shape.d ? 4 : 0) | (shape.m ? 8 : 0) | (shape.n === undefined ? 0 : 16),
    );
    out.u8(shape.r ?? 0);
    if (shape.p !== undefined) {
      out.u32(shape.p);
    } else if (shape.c) {
      for (const value of shape.c) out.f32(value);
    } else if (shape.t) {
      const [text, x, y, size, bold, anchor, centered] = shape.t as [
        string,
        number,
        number,
        number,
        number,
        number,
        number,
      ];

      out.u8(new TextEncoder().encode(text).length);
      out.text(text);
      for (const value of [x, y, size]) out.f32(value);
      for (const value of [bold, anchor, centered]) out.u8(value);
    }
    if (shape.f) rgba(shape.f);
    if (shape.s) {
      rgba(shape.s);
      out.f32(shape.w ?? 1);
    }
    if (shape.d) {
      out.u8(shape.d.length);
      for (const value of shape.d) out.f32(value);
    }
    for (const value of shape.m ?? []) out.f32(value);
    if (shape.n !== undefined) out.f32(shape.n);
  }
});
out.table(data.parts as [number, number, (number | null)[]][], ([before, after, box]) => {
  out.i32(before);
  out.i32(after);
  out.u8(box.reduce<number>((said, side, i) => said | (side === null ? 0 : 1 << i), 0));
  for (const side of box) out.f64(side ?? 0);
});
entries(letters as Record<string, [number, Row, Row]>, (code) => code.charAt(0) + code.charAt(2) + code.slice(4), 8);
frameRows(data.letters.frameRows);
modifiers(letterModifiers, 2);
out.table(Object.entries(sets as Record<string, SetTables>), ([set, of]) => {
  out.text(set, 2);
  entries(of.entities, (entity) => entity, 6);
  rows(of.m1);
  rows(of.m2);
  out.table(Object.entries(of.boxes), ([entity, box]) => {
    out.text(entity, 6);
    for (const side of box) out.f64(side ?? 0);
  });
  rows(of.support);
});
frameRows(data.numbers.frameRows);
modifiers(numberModifiers, 3);
out.table(widths, ([unit, width]) => {
  out.u16(unit);
  out.f32(width);
});
out.f32(unknownWidth);
console.log(
  `${letterCodes.length} letter codes, ${Object.values(sets).length} symbol sets, ${data.paths.length} paths, ${data.draws.length} draws, ${data.parts.length} parts, ${(out.bytes().length / 1024).toFixed(0)} KB`,
);
if (undrawn.length)
  console.log(
    `${undrawn.length} not drawn (clipped shapes, texts placed otherwise): ${undrawn.slice(0, 12).join(', ')}…`,
  );

// ---- Checked: codes at random, whole and from the tables ----

type Box = [number | null, number | null, number | null, number | null];
type Part = [number, number, Box];
/** A symbol set's tables as written above */
interface SetTables {
  entities: Record<string, [number, Row, Row]>;
  m1: Record<string, Row>;
  m2: Record<string, Row>;
  boxes: Record<string, Box>;
  support: Record<string, Row>;
}

/** An icon put together here, its shapes themselves rather than their index */
type Drawn = [before: number, after: Shape[], box: Box];

/** A symbol from the tables, as `defense::symbols` composes it: the parts in milsymbol's order (frame, icon,
 * modifier, affiliation's letter), what each draws first in reverse order, then what each draws after */
const composed = (list: (Part | Drawn | undefined)[], anchor: number[]) => {
  const drawn = list.filter((part) => part !== undefined);
  const shapes = [...drawn.map((part) => part[0]).reverse(), ...drawn.map((part) => part[1])].flatMap((drawing) => {
    if (Array.isArray(drawing)) return drawing;

    return drawing === NONE ? [] : data.draws[drawing];
  });
  const box: [number, number, number, number] = [100, 100, 100, 100];

  for (const [, , [x1, y1, x2, y2]] of drawn) {
    if (x1 !== null && x1 <= box[0]) box[0] = x1;
    if (y1 !== null && y1 <= box[1]) box[1] = y1;
    if (x2 !== null && x2 >= box[2]) box[2] = x2;
    if (y2 !== null && y2 >= box[3]) box[3] = y2;
  }

  const [x = 100, y = 100] = anchor;

  return JSON.stringify([
    shapes.map(({ n: _, ...shape }: Shape) => shape),
    box[2] - box[0] + 8,
    box[3] - box[1] + 8,
    { x: x - box[0] + 4, y: y - box[1] + 4 },
  ]);
};
const partOf = (index: number): Part | undefined => (index === NONE ? undefined : data.parts[index]);
const at = (row: Row, index: number): number => (typeof row === 'number' ? row : (row[index] ?? NONE));
/** A shape under one more transform, its stroke as wide as milsymbol was told (its `_scale` with its third argument
 * sets the width again from the one given, whatever a scaled group inside the icon had made of it) */
const moved = ({ m, n, ...shape }: Shape, scale: number, x: number, y: number): Shape => {
  const matrix = multiply([scale, 0, 0, scale, x, y], (m as Matrix) ?? IDENTITY).map(round);

  return {
    ...shape,
    ...(shape.w === undefined ? {} : { w: round((n ?? shape.w) / scale) }),
    ...(matrix.some((value, i) => value !== IDENTITY[i]) ? { m: matrix } : {}),
  };
};

let seed = 1;
const random = (below: number) => {
  seed = (seed * 48271) % 2147483647;

  return seed % below;
};
const pick = <T>(list: T[]): T => list[random(list.length)] as T;
const failures: string[] = [];
const compare = (sidc: string, ours: string) => {
  // milsymbol's icons start afresh: making an equipment's icon smaller writes the new stroke width into the icon it
  // keeps, and a later symbol that shares a shape with it (a sector modifier) is drawn with that width. The tables
  // hold what milsymbol draws first, before any such leftover
  ms._iconCache = {};

  const symbol = symbolOf(sidc);

  const theirs = whole(symbol);

  if (theirs === ours || !symbol.isValid()) return;

  // The first shape that differs, or the size and anchor, to see what a table misses
  const [[theirShapes, ...theirRest], [ourShapes, ...ourRest]] = [JSON.parse(theirs), JSON.parse(ours)];
  const at = theirShapes.findIndex((shape: Shape, i: number) => JSON.stringify(shape) !== JSON.stringify(ourShapes[i]));
  const difference =
    at < 0
      ? `${JSON.stringify(theirRest)} | ${JSON.stringify(ourRest)} (${theirShapes.length}, ${ourShapes.length} shapes)`
      : `${JSON.stringify(theirShapes[at])} | ${JSON.stringify(ourShapes[at])}`;

  failures.push(`${sidc}: ${difference}`);
};
const drawnCodes = Object.keys(letters);
const usedModifiers = [...new Set(Object.keys(letterModifiers).map((key) => key.split(':')[1])), '--'];

for (let i = 0; i < 4000; i++) {
  const code = pick(drawnCodes);
  const row = random(letterRows);
  const modifier = pick(usedModifiers);
  const [frameRow, icons, modifierSets] = letters[code] as [number, Row, Row];
  const frame = data.letters.frameRows[frameRow][row * 2];
  const [modifierPart = NONE, ...anchor] = letterModifiers[`${at(modifierSets, row)}:${modifier}`] ?? [NONE];

  compare(
    letterSidc(code, row, modifier),
    composed(
      [
        partOf(frame),
        partOf(at(icons, row)),
        partOf(modifierPart),
        partOf(data.letters.frameRows[frameRow][row * 2 + 1]),
      ],
      anchor,
    ),
  );
}

const usedAmplifiers = [...new Set(Object.keys(numberModifiers).map((key) => key.split(':')[1])), '000'];

for (let i = 0; i < 4000; i++) {
  const set = pick(SYMBOL_SETS);
  const of = sets[set] as SetTables;
  const entity = pick(Object.keys(of.entities));
  const row = random(numberRows);
  const amplifier = pick(usedAmplifiers);
  const m1 = random(3) ? '00' : (pick(Object.keys(of.m1)) ?? '00');
  const m2 = random(3) ? '00' : (pick(Object.keys(of.m2)) ?? '00');
  const [frameRow, icon, modifierSets] = of.entities[entity] as [number, Row, Row];
  const frame = data.numbers.frameRows[frameRow][row * 2];
  const [modifierPart = NONE, ...anchor] = numberModifiers[`${at(modifierSets, row)}:${amplifier}`] ?? [NONE];
  const shapesOf = (index: number): Shape[] => (index === NONE ? [] : data.draws[index]);
  let main = shapesOf(at(icon, row));

  // Land equipment's icon made smaller beside its modifiers (see KEEPS_SIZE)
  if (set === '15' && !KEEPS_SIZE.includes(Number(entity))) {
    if (m1 !== '00' && m2 !== '00') main = main.map((shape) => moved(shape, 0.45, 55, 55));
    else if (m2 !== '00') main = main.map((shape) => moved(shape, 0.7, 30, 20));
    else if (m1 !== '00') main = main.map((shape) => moved(shape, 0.7, 30, 40));
    else main = main.map((shape) => moved(shape, 1, 0, 0));
  }

  const supportRow = of.support[entity.slice(4)];
  const support = supportRow === undefined ? [] : shapesOf(at(supportRow, row));
  const shapes = [
    ...main,
    ...support,
    ...(m1 === '00' ? [] : shapesOf(at(of.m1[m1] ?? NONE, row))),
    ...(m2 === '00' ? [] : shapesOf(at(of.m2[m2] ?? NONE, row))),
  ];
  const iconPart: Drawn | undefined = shapes.length
    ? [NONE, shapes, of.boxes[entity] ?? [50, 50, 150, 150]]
    : undefined;

  compare(
    numberSidc(set, row, entity + m1 + m2, amplifier),
    composed(
      [partOf(frame), iconPart, partOf(modifierPart), partOf(data.numbers.frameRows[frameRow][row * 2 + 1])],
      anchor,
    ),
  );
}

// One code in several thousand is let through: an equipment's icon made smaller beside its modifiers, when it holds
// a scaled group nested in a list, keeps in milsymbol a stroke width its `_scale` does not reach (a detail's line
// a pixel wider); more than that is a table keyed by too little
if (failures.length)
  console.log(`${failures.length} of 8000 differ (milsymbol's | the tables'):\n${failures.join('\n')}`);
if (failures.length > 4) throw new Error(`${failures.length} of 8000 codes differ from milsymbol`);
if (!failures.length) console.log('8000 codes at random: the tables give what milsymbol draws');

// ---- Written, once checked ----

writeFileSync(join(root, 'crates/domain/layers/data/defense/symbols.bin'), out.bytes());
// The codes the tables hold, for the script that records milsymbol's rendering of some of them
// (scripts/test/military-symbols-fixture.ts): the tables themselves are not read back in TypeScript
writeFileSync(
  join(root, 'tests/fixtures/military-symbols-codes.json'),
  `${JSON.stringify({
    letterAffiliations: LETTER_AFFILIATIONS,
    letters: Object.keys(letters),
    sets: Object.fromEntries(
      Object.entries(sets as Record<string, SetTables>).map(([set, of]) => [
        set,
        { entities: Object.keys(of.entities), m1: Object.keys(of.m1), m2: Object.keys(of.m2) },
      ]),
    ),
  })}\n`,
);
