/**
 * The embedded modules' functions in the SDK: each `#[wasm_bindgen]` function of `bindings/geodesy` declared with
 * `api(function, module = "geodesy")`, written in `geodesy/geodesy.api.ts` as a function that makes the module ready
 * (`geodesy()`, compiled the first time) then calls it; those of `bindings/geodesy-texts` (`module = "geodesy-texts"`)
 * the same way on their own module (`geodesyTexts()`); those of `bindings/map` (`module = "map"`) in `map/module.api.ts`
 * on the map module (`mapModule()`); and the records they take and give (`api(record)`), the objects they give
 * (`api(object)`).
 *
 * isard's conventions, read from the declaration:
 * - two parameters `lon`, `lat` one after the other are one `lonLat: LonLat`;
 * - a parameter `time` (milliseconds since 1970) is a `Date` or its milliseconds;
 * - `takes = "Utm"`: the parameters named as a record's fields are one object of it (a `Pick` of it for some fields);
 * - `default = "precision = 5"`: a parameter's default; an `Option` parameter last is optional;
 * - `returns = "Utm"`: the TypeScript type of the result; a record crosses as the numbers of its fields in their order
 *   (`fieldsOf`), made the object here; an object (`api(object)`), whose fields are not all numbers, made in Rust
 *   (js-sys) with its declared fields;
 * - `#[api(ts = "object")]` on a parameter: its TypeScript type (a page's value read in Rust through js-sys).
 */

import type { Output, Param, Target } from 'wasm-facade';
import { type Api, camel, type Declared, HEADER, joined, lowerFirst, text, tsDoc } from '../model.ts';

/** The embedded modules whose functions are declared (`module = "…"`): the glue wasm-bindgen writes, what makes the
 * module ready (`module.ts` next to the file written) and the file its functions are written in */
const MODULES: Record<string, { glue: string; as: string; ready: string; file: string }> = {
  geodesy: { glue: '../wasm/isard_geodesy.js', as: 'projections', ready: 'geodesy', file: 'geodesy' },
  'geodesy-texts': { glue: '../wasm/isard_geodesy_texts.js', as: 'texts', ready: 'geodesyTexts', file: 'geodesy' },
  map: { glue: '../wasm/isard_map.js', as: 'mapWasm', ready: 'mapModule', file: 'map' },
};

/** The files written: where, what their header says, where `LonLat` comes from */
const FILES: Record<string, { path: string; about: string[]; lonLat: string }> = {
  geodesy: {
    path: 'packages/typescript/src/geodesy/geodesy.api.ts',
    about: [
      'The functions of the geodesy modules (bindings/geodesy, bindings/geodesy-texts on crates/domain/geodesy): each makes',
      'its module ready, compiled from the package the first time (`geodesy/module.ts`), then calls it',
    ],
    // The public LonLat from its own module, not `types.ts`: the workers import this file through `crs.ts`
    lonLat: './lon-lat.ts',
  },
  map: {
    path: 'packages/typescript/src/map/module.api.ts',
    about: [
      "The functions of the map module (bindings/map on crates/domain/map): the map's time, what changes between two of its",
      'descriptions (`map.setSpec`), each making the module ready, compiled from the package the first time',
      '(`map/module.ts`), then calling it',
    ],
    lonLat: '../types.ts',
  },
};

const moduleOf = (declared: Declared) => {
  const found = MODULES[text(declared.api.module) ?? ''];

  if (!found) throw new Error(`api: ${declared.name}'s module ${String(declared.api.module)} is not known`);

  return found;
};

/** A Rust type of the boundary as TypeScript says it */
const tsOf = (rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);
  const result = /^Result<(.*), JsError>$/.exec(rust);

  if (option?.[1]) return `${tsOf(option[1])} | undefined`;
  if (result?.[1]) return tsOf(result[1]);
  if (rust === 'String' || rust === '&str') return 'string';
  if (['f64', 'f32', 'u32', 'u8', 'i32'].includes(rust)) return 'number';
  if (rust === '&[f64]' || rust === 'Vec<f64>') return 'Float64Array';
  if (rust === 'Vec<i32>') return 'Int32Array';
  if (rust === 'bool') return 'boolean';
  if (rust === '[f64;2]') return '[number, number]';
  throw new Error(`api: no TypeScript for the geodesy module's type ${rust}`);
};

/** A doc comment without its Rust sections (`# Errors`) */
const docOf = (doc: string): string => doc.split(/\n#+ /)[0]?.trim() ?? '';

/** A record's interface */
const recordFile = (record: Declared): string[] => [
  tsDoc(docOf(record.doc)),
  `export interface ${record.name} {`,
  ...(record.fields ?? []).flatMap((field) => [
    ...(field.doc ? [tsDoc(field.doc, '  ')] : []),
    `  ${camel(field.name)}: ${text(field.api.ts) ?? tsOf(field.type)};`,
  ]),
  '}',
];

/** A function's parameters as the SDK takes them, and the arguments of the module's call */
const signatureOf = (api: Api, fn: Declared): { params: string[]; args: string[] } => {
  const params: string[] = [];
  const args: string[] = [];
  const declared: Param[] = fn.params ?? [];
  const takes = text(fn.api.takes);
  const record = takes ? api.items.find((item) => item.kind === 'struct' && item.name === takes) : undefined;
  const fields = new Set((record?.fields ?? []).map((field) => field.name));
  const defaults = new Map(
    (text(fn.api.default) ?? '')
      .split(',')
      .filter((entry) => entry.includes('='))
      .map((entry) => entry.split('=').map((part) => part.trim()) as [string, string]),
  );
  const taken = declared.filter((param) => fields.has(param.name));

  if (takes && taken.length > 0) {
    const name = lowerFirst(takes);
    const type =
      taken.length === fields.size ? takes : `Pick<${takes}, ${taken.map((p) => `'${camel(p.name)}'`).join(' | ')}>`;

    params.push(`${name}: ${type}`);
  }
  declared.forEach((param, i) => {
    if (fields.has(param.name)) {
      args.push(`${lowerFirst(takes ?? '')}.${camel(param.name)}`);

      return;
    }
    if (param.name === 'lat' && declared[i - 1]?.name === 'lon') {
      args.push('lonLat[1]');

      return;
    }
    if (param.name === 'time' && param.type === 'f64') {
      params.push('time: Date | number');
      args.push('Number(time)');

      return;
    }
    if (param.name === 'lon' && declared[i + 1]?.name === 'lat') {
      params.push('lonLat: LonLat');
      args.push('lonLat[0]');

      return;
    }

    const name = camel(param.name);
    const given = defaults.get(param.name);
    const optional = /^Option</.test(param.type) && i === declared.length - 1;
    const type = text(param.api?.ts) ?? tsOf(optional ? param.type.slice(7, -1) : param.type);

    params.push(given === undefined ? `${name}${optional ? '?' : ''}: ${type}` : `${name} = ${given}`);
    args.push(name);
  });

  return { params, args };
};

/**
 * A record's fields read from the numbers it crossed as (a `Float64Array`, one allocation and no object made in
 * WebAssembly): each field's number in its order, a pair for `[f64; 2]`, a flag 0 or 1 for a `bool`, NaN for an
 * `Option` left out, and for a union of texts (`ts = "'N' | 'S'"`) the index of its text
 */
const fieldsOf = (record: Declared | undefined): string => {
  let at = 0;

  return (record?.fields ?? [])
    .map((field) => {
      const name = camel(field.name);
      const ts = text(field.api.ts);
      const texts = ts?.split('|').map((t) => t.trim());
      const i = at;

      at += field.type === '[f64;2]' ? 2 : 1;
      if (field.type === '[f64;2]') return `${name}: [result[${i}] ?? Number.NaN, result[${i + 1}] ?? Number.NaN]`;
      if (field.type === 'bool') return `${name}: result[${i}] === 1`;
      if (/^Option</.test(field.type)) return `${name}: Number.isNaN(result[${i}]) ? undefined : result[${i}]`;
      if (texts && texts.length > 1 && texts.every((t) => /^'.*'$/.test(t))) {
        return `${name}: ([${texts.join(', ')}] as const)[result[${i}] ?? 0] ?? ${texts[0]}`;
      }

      return `${name}: result[${i}] ?? Number.NaN`;
    })
    .join(', ');
};

/** A function: the module made ready, then its call */
const functionFile = (api: Api, fn: Declared): string[] => {
  const { params, args } = signatureOf(api, fn);
  const returns = text(fn.api.returns) ?? tsOf(fn.returns ?? '()');
  const exported = fn.export ?? camel(fn.name);
  const record = api.items.find((item) => item.kind === 'struct' && item.api.record && item.name === returns);
  const object = api.items.some((item) => item.kind === 'struct' && item.api.object && item.name === returns);
  const { as, ready } = moduleOf(fn);
  const call = `${as}.${exported}(${args.join(', ')})`;
  const fields = fieldsOf(record);
  const result = object
    ? [
        `  // Made in Rust with the fields of its declaration there, the contract TypeScript cannot check`,
        `  return ${call} as ${returns};`,
      ]
    : [`  return ${call};`];

  return [
    tsDoc(docOf(fn.doc)),
    `export const ${exported} = (${params.join(', ')}): ${returns} => {`,
    `  ${ready}();`,
    '',
    ...(record ? [`  const result = ${call};`, '', `  return { ${fields} };`] : result),
    '};',
  ];
};

const moduleFile = (api: Api, file: string): string => {
  const modules = Object.values(MODULES).filter((m) => m.file === file);
  const { about, lonLat } = FILES[file] ?? { about: [], lonLat: '' };
  const ours = api.items.filter((item) => MODULES[text(item.api.module) ?? '']?.file === file);
  const records = ours.filter((item) => item.kind === 'struct' && (item.api.record || item.api.object));
  const functions = ours
    .filter((item) => item.kind === 'function' && item.api.function)
    .sort((a, b) => (a.export ?? a.name).localeCompare(b.export ?? b.name));

  return joined([
    `// ${HEADER}`,
    '/**',
    ...about.map((line) => ` * ${line}`),
    ' */',
    '',
    ...modules.map(({ glue, as }) => `import * as ${as} from '${glue}';`),
    `import type { LonLat } from '${lonLat}';`,
    `import { ${modules.map(({ ready }) => ready).join(', ')} } from './module.ts';`,
    '',
    ...records.flatMap((record) => [...recordFile(record), '']),
    ...functions.flatMap((fn) => [...functionFile(api, fn), '']),
  ]);
};

export const embeddedModules: Target = {
  name: 'embedded',
  outputs: ({ api }): Output[] =>
    Object.entries(FILES).map(([file, { path }]) => ({ path, text: moduleFile(api, file) })),
};

export default embeddedModules;
