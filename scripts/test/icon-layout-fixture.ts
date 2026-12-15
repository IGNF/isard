/**
 * Writes the icon layout's characterization, `tests/fixtures/icon-layout.json`: the page's `layoutIcon`
 * (`packages/typescript/src/cartography/icons.ts`, the only icon layout before slice 16.3) on icons that cover its cases
 * (the nine anchors, an offset, a size, a turn, a distance field, fitted to a text's width, its height or both, with
 * padding, stretchable zones and a content box), each with its quads and its box. Recorded once on the legacy layout,
 * then read by the Rust one (`crates/technique/graphic-engine/tests/icon_layout.rs`).
 *
 *   bun scripts/test/icon-layout-fixture.ts
 */

import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');

/** The page's types, written here: the layout is imported by a path the type checker does not follow (the page's
 * modules are checked with the browser's types, the scripts without) */
interface Icon {
  x: number;
  y: number;
  width: number;
  height: number;
  pixelRatio: number;
  sdf: boolean;
  stretchX: [number, number][] | undefined;
  stretchY: [number, number][] | undefined;
  content: [number, number, number, number] | undefined;
}
interface Options {
  size: number;
  anchor: string;
  offset: [number, number];
  rotate: number;
  fit: 'none' | 'width' | 'height' | 'both';
  padding: [number, number, number, number];
  text?: [number, number, number, number] | undefined;
}
type LayoutIcon = (icon: Icon, options: Options) => { quads: number[][]; box: number[] };

const iconsModule = '../../packages/typescript/src/cartography/icons.ts';
const { layoutIcon } = (await import(iconsModule)) as { layoutIcon: LayoutIcon };

const plain: Icon = {
  x: 100,
  y: 40,
  width: 21,
  height: 15,
  pixelRatio: 1,
  sdf: false,
  stretchX: undefined,
  stretchY: undefined,
  content: undefined,
};
/** A shield as road numbers stand on: stretchable in its middle, its content inside its border, drawn at twice the
 * pixels */
const shield: Icon = {
  ...plain,
  width: 40,
  height: 36,
  pixelRatio: 2,
  stretchX: [
    [8, 16],
    [24, 32],
  ],
  stretchY: [[10, 26]],
  content: [6, 6, 34, 30],
};
const base: Options = { size: 1, anchor: 'center', offset: [0, 0], rotate: 0, fit: 'none', padding: [0, 0, 0, 0] };
const text: [number, number, number, number] = [-30.5, -9, 30.5, 9];
const ANCHORS = ['center', 'top', 'bottom', 'left', 'right', 'top-left', 'top-right', 'bottom-left', 'bottom-right'];

const cases: { name: string; icon: Icon; options: Options }[] = [
  ...ANCHORS.map((anchor) => ({ name: `anchored ${anchor}`, icon: plain, options: { ...base, anchor } })),
  { name: 'offset and size', icon: plain, options: { ...base, size: 1.5, offset: [3, -4] } },
  { name: 'turned', icon: plain, options: { ...base, rotate: 30, anchor: 'bottom' } },
  { name: 'distance field at twice the pixels', icon: { ...plain, sdf: true, pixelRatio: 2 }, options: base },
  { name: 'fitted to both', icon: plain, options: { ...base, fit: 'both', text } },
  { name: 'fitted to the width', icon: plain, options: { ...base, fit: 'width', size: 1.2, text } },
  { name: 'fitted to the height', icon: plain, options: { ...base, fit: 'height', size: 0.8, text } },
  { name: 'fitted with padding', icon: plain, options: { ...base, fit: 'both', padding: [2, 4, 3, 5], text } },
  { name: 'shield stretched', icon: shield, options: { ...base, fit: 'both', padding: [1, 2, 1, 2], text } },
  { name: 'shield stretched and turned', icon: shield, options: { ...base, fit: 'both', rotate: -15, text } },
  { name: 'fitted without text', icon: plain, options: { ...base, fit: 'both' } },
];

const fixture = {
  note: 'Written by scripts/test/icon-layout-fixture.ts from the legacy layoutIcon; read by the Rust icon layout',
  tolerance: 1e-3,
  cases: cases.map(({ name, icon, options }) => ({ name, icon, options, ...layoutIcon(icon, options) })),
};

writeFileSync(join(root, 'tests/fixtures/icon-layout.json'), `${JSON.stringify(fixture, null, 1)}\n`);
console.log(`icon-layout.json: ${fixture.cases.length} cases`);
