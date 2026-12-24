/**
 * The web component `<isard-map>`: an attribute per setting (`max-pitch="60"`), read as a number where the setting is
 * one, taken again when it changes (through the options the TypeScript target writes). It exposes no layers: they
 * are the map's (`element.map`). A whole file, `element.api.ts`, that `element.ts` takes in
 */

import type { Output, Target } from 'wasm-facade';
import { HEADER, joined, kebab } from '../model.ts';
import { type Model, outputsOf } from '../patterns.ts';

const PATH = 'packages/typescript/src/element.api.ts';
const NUMERIC = new Set(['f64', 'f32', 'u32']);

const file = (model: Model): string =>
  joined([
    `// ${HEADER}`,
    "/** `<isard-map>`'s attributes of the settings, and those read as numbers (`element.ts` takes them in) */",
    '',
    "/** Each setting's attribute and the option it gives */",
    'export const SETTING_ATTRIBUTES = {',
    ...model.settings.filter((s) => s.attribute).map((s) => `  '${kebab(s.name)}': '${s.name}',`),
    '} as const;',
    '',
    "/** The settings' attributes read as numbers */",
    'export const SETTING_NUMBERS = [',
    ...model.settings.filter((s) => s.attribute && NUMERIC.has(s.field.type)).map((s) => `  '${kebab(s.name)}',`),
    '] as const;',
  ]);

export const element: Target = {
  name: 'element',
  outputs: outputsOf((model: Model): Output[] => [{ path: PATH, text: file(model) }]),
};

export default element;
