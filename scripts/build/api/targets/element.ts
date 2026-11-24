/**
 * The web component `<isard-map>`: an attribute per setting (`max-pitch="60"`), read as a number where the setting is
 * one, taken again when it changes (through the options the TypeScript target writes). It exposes no layers: they
 * are the map's (`element.map`)
 */

import type { Output, Target } from 'wasm-facade';
import { kebab } from '../model.ts';
import { type Model, outputsOf } from '../patterns.ts';

const PATH = 'packages/typescript/src/element.ts';
const NUMERIC = new Set(['f64', 'f32', 'u32']);

export const element: Target = {
  name: 'element',
  outputs: outputsOf((model: Model): Output[] => [
    {
      path: PATH,
      region: 'settings',
      text: model.settings.map((s) => `  '${kebab(s.name)}': '${s.name}',`).join('\n'),
    },
    {
      path: PATH,
      region: 'settings-numbers',
      text: model.settings
        .filter((s) => NUMERIC.has(s.field.type))
        .map((s) => `  '${kebab(s.name)}',`)
        .join('\n'),
    },
  ]),
};

export default element;
