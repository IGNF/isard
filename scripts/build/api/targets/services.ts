/**
 * The SDK's services (`services/services.api.ts`), from the declarations of `bindings/services` and the records and
 * unions of `isard-services` they name. Each service makes the module ready (`servicesModule`, at once when it is),
 * has it write its requests (`ask`), downloads them with the page's `fetch` (`answer`, `answers`), has it read each
 * answer, and rebuilds the records from what crosses (`encoding`): numbers in one `Float64Array` and texts joined by
 * the unit separator (`records`, `record`), numbers alone (`numbers`), or JSON (`json`).
 */

import type { Output, Target } from 'wasm-facade';
import {
  type Api,
  camel,
  type Declared,
  enumOf,
  HEADER,
  joined,
  lowerFirst,
  type Param,
  structOf,
  text,
  tsDoc,
  tsTypeOf,
  variantNames,
} from '../model.ts';
import { type ModuleFunction, modelOf } from '../patterns.ts';

const OUT = 'packages/typescript/src/services/services.api.ts';

/** A Rust type of a record's field or a parameter in TypeScript: lists of records and strings, options, the rest as
 * wasm-facade writes it (numbers, strings, typed arrays, the declared unions and records) */
const typeOf = (api: Api, rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust)?.[1];

  if (option) return `${typeOf(api, option)} | undefined`;

  const list = /^Vec<(\w+)>$/.exec(rust)?.[1];

  if (list && (list === 'String' || /^[A-Z]/.test(list))) return `${typeOf(api, list)}[]`;

  return tsTypeOf(api, rust);
};

const paramType = (api: Api, p: Param): string => text(p.api?.ts) ?? typeOf(api, p.type).replace(/ \| undefined$/, '');

const recordCode = (api: Api, record: Declared): string[] => [
  tsDoc(record.doc),
  `export interface ${record.name} {`,
  ...(record.fields ?? []).flatMap((f) => {
    const type = text(f.api.ts) ?? typeOf(api, f.type);
    const optional = type.endsWith(' | undefined') ? '?' : '';

    return [tsDoc(f.doc, '  '), `  readonly ${camel(f.name)}${optional}: ${type};`];
  }),
  '}',
  '',
];

const valuesName = (union: Declared): string => `${lowerFirst(union.name)}Values`;

/** A union, and its values in their order where a record crossing as numbers holds one (`crossing`) */
const unionCode = (union: Declared, crossing: boolean): string[] => {
  const values = variantNames(union).map((v) => `'${v}'`);

  return [
    tsDoc(union.doc),
    `export type ${union.name} = ${values.join(' | ')};`,
    '',
    ...(crossing
      ? [
          `/** ${union.name}'s values in their order, as a number crosses for one */`,
          `const ${valuesName(union)} = [${values.join(', ')}] as const;`,
          '',
        ]
      : []),
  ];
};

/** `at` moved `by` places, as plainly as it reads */
const plus = (at: string, by: number): string => {
  if (by === 0) return at;

  return at === '0' ? String(by) : `${at} + ${by}`;
};

/** How many numbers a field crosses as, and the expression rebuilding it from `v` at `at` (a text from `texts`) */
const fieldOf = (api: Api, rust: string, at: string, textAt: string): { width: number; value: string } => {
  const tuple = /^\[f64;\s*(\d+)\]$/.exec(rust)?.[1];

  if (rust === 'String') return { width: 0, value: textAt };
  if (rust === 'f64' || rust === 'f32' || rust === 'u32') return { width: 1, value: `v[${at}] as number` };
  if (tuple) {
    const n = Number(tuple);
    const items = Array.from({ length: n }, (_, i) => `v[${plus(at, i)}] as number`);

    return { width: n, value: `[${items.join(', ')}]` };
  }

  const union = enumOf(api, rust);

  if (union) return { width: 1, value: `${valuesName(union)}[v[${at}] as number] as ${union.name}` };
  throw new Error(`api: a ${rust} does not cross as numbers (services' encodings)`);
};

/** The function rebuilding a list of flat records from their numbers and texts (`records`) */
const recordsDecoder = (api: Api, record: Declared): string[] => {
  const fields = record.fields ?? [];
  const texts = fields.filter((f) => f.type === 'String').length;
  let width = 0;
  let textIndex = 0;
  const built = fields.map((f) => {
    const field = fieldOf(
      api,
      f.type,
      plus('i * WIDTH', width),
      `texts[${plus(texts === 1 ? 'i' : `i * ${texts}`, textIndex)}] ?? ''`,
    );

    if (f.type === 'String') textIndex += 1;
    width += field.width;

    return `${camel(f.name)}: ${field.value}`;
  });

  return [
    `/** ${record.name}s from the numbers and texts the module wrote */`,
    `const ${lowerFirst(record.name)}s = (v: Float64Array, joined: string): ${record.name}[] => {`,
    `  const WIDTH = ${width};`,
    "  const texts = joined.split('\\u001f');",
    '',
    `  return Array.from({ length: v.length / WIDTH }, (_, i) => ({ ${built.join(', ')} }));`,
    '};',
    '',
  ];
};

/** The function rebuilding one record from its numbers: its fixed fields, then its one list of points (`record`) */
const recordDecoder = (api: Api, record: Declared): string[] => {
  const fields = record.fields ?? [];
  const fixed = fields.filter((f) => !f.type.startsWith('Vec<'));
  const list = fields.find((f) => f.type.startsWith('Vec<'));
  const point = Number(/^Vec<\[f64;\s*(\d+)\]>$/.exec(list?.type ?? '')?.[1] ?? Number.NaN);
  let width = 0;
  const built = fixed.map((f) => {
    const field = fieldOf(api, f.type, String(width), "''");

    width += field.width;

    return `${camel(f.name)}: ${field.value}`;
  });

  if (list && Number.isNaN(point)) throw new Error(`api: ${record.name}.${list.name} is not a list of points`);
  if (list) {
    const items = Array.from({ length: point }, (_, i) => `v[${plus(`${width} + j * ${point}`, i)}] as number`);

    built.push(
      `${camel(list.name)}: Array.from({ length: (v.length - ${width}) / ${point} }, (_, j): [${Array(point).fill('number').join(', ')}] => [${items.join(', ')}])`,
    );
  }

  return [
    `/** A ${record.name} from the numbers the module wrote */`,
    `const ${lowerFirst(record.name)}Of = (v: Float64Array): ${record.name} => ({ ${built.join(', ')} });`,
    '',
  ];
};

/** The record a service's result names (`Route | undefined` → `Route`, `GeocodedPlace[]` → `GeocodedPlace`) */
const recordOf = (f: ModuleFunction): string => f.returns.replace(/\[\]$/, '').replace(/ \| undefined$/, '');

/** A service's result rebuilt from an answer's `body`, as its encoding says */
const decoded = (f: ModuleFunction, body: string, url: string): string => {
  const read = `services.${f.read}(${body}${f.readsUrl ? `, ${url}` : ''})`;

  switch (f.encoding) {
    case 'records':
      return `${lowerFirst(recordOf(f))}s(${read}, services.readTexts())`;
    case 'record':
      return `${lowerFirst(recordOf(f))}Of(${read})`;
    case 'json':
      return `JSON.parse(${read}) as ${recordOf(f)}${f.returns.endsWith('[]') ? '[]' : ''}`;
    default:
      return read;
  }
};

/** What a service gives where there is nothing (204, 404, 410): no records, undefined, or an error */
const nothing = (f: ModuleFunction, url: string): string => {
  if (f.returns.endsWith('[]')) return 'return [];';
  if (f.returns.endsWith('| undefined')) return 'return undefined;';

  return `throw new Error(\`isard: \${${url}}: nothing there (HTTP 404 or 410)\`);`;
};

const functionCode = (api: Api, f: ModuleFunction): string[] => {
  const declared = [
    ...f.positional.map((p) => `${camel(p.name)}: ${paramType(api, p)}`),
    ...(f.options.length || f.ask
      ? [
          `options: { ${[...f.options.map((p) => `${camel(p.name)}?: ${paramType(api, p)}`), ...(f.ask ? ['signal?: AbortSignal'] : [])].join('; ')} } = {}`,
        ]
      : []),
  ];
  // Numbers the module takes as a Float64Array, given as a tuple or any list of numbers
  const passed = [
    ...f.positional.map((p) => (p.type === '&[f64]' ? `Float64Array.from(${camel(p.name)})` : camel(p.name))),
    ...f.options.map((p) => {
      const fallback = text(p.api?.default);

      return fallback ? `options.${camel(p.name)} ?? ${fallback}` : `options.${camel(p.name)}`;
    }),
  ];
  const ready = ['  const services = servicesReady() ?? (await servicesModule());', ''];
  const body = (() => {
    if (!f.ask) return [`  return ${decoded(f, passed.join(', '), "''")};`];
    if (f.encoding === 'numbers') {
      return [
        `  const urls = services.${f.ask}(${passed.join(', ')});`,
        '  const bodies = await answers(urls, options.signal);',
        '  const parts = bodies.map((body, i) => {',
        // biome-ignore lint/suspicious/noTemplateCurlyInString: the generated code's template
        "    if (body === undefined) throw new Error(`isard: ${urls[i] ?? ''}: nothing there (HTTP 404 or 410)`);",
        '',
        `    return ${decoded(f, 'body', 'urls[i]')};`,
        '  });',
        '  const all = new Float64Array(parts.reduce((n, part) => n + part.length, 0));',
        '',
        '  parts.reduce((at, part) => {',
        '    all.set(part, at);',
        '',
        '    return at + part.length;',
        '  }, 0);',
        '',
        '  return all;',
      ];
    }

    return [
      `  const [asked] = services.${f.ask}(${passed.join(', ')});`,
      '  const body = asked === undefined ? undefined : await answer(asked, options.signal);',
      '',
      `  if (asked === undefined || body === undefined) ${nothing(f, 'asked')}`,
      '',
      `  return ${decoded(f, 'body', 'asked')};`,
    ];
  })();

  return [
    tsDoc(f.declared.doc.replace(/\n\n# Errors\n\n/, '\n\nRejects: ')),
    `export const ${f.name} = async (${declared.join(', ')}): Promise<${f.returns}> => {`,
    ...ready,
    ...body,
    '};',
    '',
  ];
};

const servicesFile = (api: Api): string => {
  const model = modelOf(api);
  // The unions a record crossing as numbers holds: their values in order
  const crossing = new Set(
    model.moduleFunctions
      .filter((f) => f.encoding === 'records' || f.encoding === 'record')
      .flatMap((f) => (structOf(api, recordOf(f)).fields ?? []).map((field) => field.type)),
  );
  // Each record's decoder once, whatever the services returning it
  const decoders = new Map<string, string[]>();

  model.moduleFunctions.forEach((f) => {
    const key = `${f.encoding} ${recordOf(f)}`;

    if (f.encoding === 'records') decoders.set(key, recordsDecoder(api, structOf(api, recordOf(f))));
    if (f.encoding === 'record') decoders.set(key, recordDecoder(api, structOf(api, recordOf(f))));
  });

  return joined([
    `// ${HEADER}`,
    '/** The services over the services module (`bindings/services`, `isard-services`), and what they return */',
    '',
    "import { answer, answers, servicesModule, servicesReady } from './module.ts';",
    '',
    ...model.unions.flatMap((u) => unionCode(u, crossing.has(u.name))),
    ...model.records.flatMap((r) => recordCode(api, r)),
    ...[...decoders.values()].flat(),
    ...model.moduleFunctions.flatMap((f) => functionCode(api, f)),
  ]);
};

export const services: Target = {
  name: 'services',
  outputs: ({ api }): Output[] => [{ path: OUT, text: servicesFile(api) }],
};

export default services;
