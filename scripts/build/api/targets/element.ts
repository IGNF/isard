/**
 * The web component `<isard-map>`: an attribute per setting (`max-pitch="60"`), read as a number where the setting is
 * one, taken again when it changes (through the options the TypeScript target writes). It exposes no layers: they
 * are the map's (`element.map`)
 */
import { kebab } from '../model.ts';
import type { Model } from '../patterns.ts';
import type { Output, Target } from '../target.ts';

const PATH = 'packages/typescript/src/element.ts';
const NUMERIC = new Set(['f64', 'f32', 'u32']);

export const element: Target = {
  name: 'element',
  outputs: (model: Model): Output[] => [
    {
      path: PATH,
      region: 'settings',
      text: model.settings.map((s) => `  '${kebab(s.name)}': '${s.name}',`).join('\n'),
      format: 'biome',
    },
    {
      path: PATH,
      region: 'settings-numbers',
      text: model.settings
        .filter((s) => NUMERIC.has(s.field.type))
        .map((s) => `  '${kebab(s.name)}',`)
        .join('\n'),
      format: 'biome',
    },
  ],
};
