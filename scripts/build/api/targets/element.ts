/**
 * The web component `<isard-map>`: an attribute per setting (`max-pitch="60"`) and per field or value marked
 * `attribute` (the camera's, the map options' `basemap`…, `setTerrain`'s `terrain`), read as a number, a position or a
 * flag where its type is one, taken again when it changes (through the options the TypeScript target writes). It exposes no layers: they
 * are the map's (`element.map`). Its events are the map's, by their names. A whole file, `element.api.ts`, that `element.ts` takes in
 */

import type { Output, Target } from 'wasm-facade';
import { HEADER, joined, kebab } from '../model.ts';
import { type Model, outputsOf } from '../patterns.ts';
import { hostEvents } from './typescript.ts';

const PATH = 'packages/typescript/src/element.api.ts';
const NUMERIC = new Set(['f64', 'f32', 'u32']);

const file = (model: Model): string => {
  const attributes = [
    ...model.attributes.filter((a) => a.camera),
    ...model.settings
      .filter((s) => s.attribute)
      .map((s) => ({
        name: kebab(s.name),
        option: s.name,
        read: NUMERIC.has(s.field.type) ? 'number' : 'text',
        camera: false,
      })),
    ...model.attributes.filter((a) => !a.camera),
  ];

  return joined([
    `// ${HEADER}`,
    "/** `<isard-map>`'s attributes (`element.ts` takes them in) */",
    '',
    "import type { GeoMapOptions, MapEvents } from './types.api.ts';",
    '',
    '/** Each attribute: the option it gives, how its text is read (a number, a position `lon,lat`, a flag that may be a',
    ' * name, text), and whether a change moves the camera rather than gives the option again */',
    'export const ATTRIBUTES = {',
    ...attributes.map(
      (a) =>
        `  ${/^[a-z]+$/.test(a.name) ? a.name : `'${a.name}'`}: { option: '${a.option}', read: '${a.read}', camera: ${a.camera} },`,
    ),
    "} as const satisfies Record<string, { option: keyof GeoMapOptions; read: 'number' | 'position' | 'flag' | 'text'; camera: boolean }>;",
    '',
    "/** The map's events, each told as `isard-<name>` */",
    `export const EVENTS = [${hostEvents(model.api)
      .filter((host) => host.host === 'GeoMap')
      .flatMap((host) => host.events.map((e) => `'${e.name}'`))
      .join(', ')}] as const satisfies readonly (keyof MapEvents)[];`,
  ]);
};

export const element: Target = {
  name: 'element',
  outputs: outputsOf((model: Model): Output[] => [{ path: PATH, text: file(model) }]),
};

export default element;
