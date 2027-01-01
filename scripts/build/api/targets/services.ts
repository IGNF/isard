/**
 * The SDK's services (`generated/services/services.ts`), from the declarations of `bindings/services` and
 * `isard-services` (`module = "services"`). What is isard's: a service is a request the page downloads between two
 * calls of the module. Each service makes the module ready (`servicesModule`, at once when it is), has it write its
 * requests (`ask`), downloads them with the page's `fetch` and request rules (`answer`, `answers`), has it read each
 * answer, and gives the result: rebuilt by wasm-facade's flat decoders (`flat`), read from JSON (a record that nests),
 * or numbers (the answers' joined). A service of several requests in a row (`follows`) asks and reads step by step
 * until its result; one of GeoJSON features page by page (`pages`) asks its next pages together, and the pages'
 * features are gathered on the page (`featureCollection`). The records, the unions, the options and the decoders are
 * wasm-facade's.
 */

import { flatDecoderCode, type Output, records, type Target, unions } from 'wasm-facade';
import {
  type Api,
  camel,
  GENERATED,
  HEADER,
  joined,
  lowerFirst,
  type Param,
  structOf,
  text,
  tsDoc,
  tsTypeOf,
} from '../model.ts';
import { type ModuleFunction, modelOf } from '../patterns.ts';

const OUT = `${GENERATED}/services/services.ts`;

const paramType = (api: Api, p: Param): string => text(p.api?.ts) ?? tsTypeOf(api, p.type.replace(/^&/, ''));

/** The records, as read-only interfaces */
const recordsCode = (services: Api): string[] =>
  records(services).flatMap((r) => [
    tsDoc(r.doc),
    `export interface ${r.name} {`,
    ...r.fields.flatMap((f) => {
      const type = f.ts ?? tsTypeOf(services, f.optional ? f.rust.replace(/^Option<(.*)>$/, '$1') : f.rust);

      return [tsDoc(f.doc, '  '), `  readonly ${f.name}${f.optional ? '?' : ''}: ${type};`];
    }),
    '}',
    '',
  ]);

/** The unions, and their values in order where a flat record holds one (`<union>List`, the decoders read it) */
const unionsCode = (services: Api, listed: Set<string>): string[] =>
  unions(services).flatMap((u) => {
    const values = u.values.map((v) => `'${v.value}'`);

    return [
      tsDoc(u.doc),
      `export type ${u.name} = ${values.join(' | ')};`,
      '',
      ...(listed.has(u.name) ? [`const ${lowerFirst(u.name)}List = [${values.join(', ')}] as const;`, ''] : []),
    ];
  });

/** A service's result from an answer's `body` */
const decoded = (f: ModuleFunction, body: string, url: string): string => {
  const read = `services.${f.read}(${body}${f.readsUrl ? `, ${url}` : ''})`;
  const record = f.returns.replace(/\[\]$/, '').replace(/ \| undefined$/, '');

  if (f.flat) {
    const decoder = `${lowerFirst(f.flat.record)}${f.flat.list ? 's' : ''}Of`;

    return `${decoder}(${read}${f.flat.texts ? `, services.${f.flat.texts}()` : ''})`;
  }
  if (record === 'Float64Array') return read;

  return `JSON.parse(${read}) as ${f.returns.replace(/ \| undefined$/, '')}`;
};

/** What a service gives where there is nothing (204, 404, 410): no records, undefined, or an error */
const nothing = (f: ModuleFunction, url: string): string => {
  if (f.returns.endsWith('[]')) return 'return [];';
  if (f.returns.endsWith('| undefined')) return 'return undefined;';

  return `throw new Error(\`isard: \${${url}}: nothing there (HTTP 404 or 410)\`);`;
};

const functionCode = (api: Api, f: ModuleFunction): string[] => {
  const optionFields = [
    ...f.options.map((p) => `${camel(p.name)}?: ${paramType(api, p)}`),
    ...(f.ask ? ['signal?: AbortSignal'] : []),
  ];
  const declared = [
    ...f.positional.map((p) => `${camel(p.name)}: ${paramType(api, p)}`),
    ...(optionFields.length ? [`options: { ${optionFields.join('; ')} } = {}`] : []),
  ];
  // Numbers the module takes as a Float64Array, given as a tuple or any list of numbers
  const passed = [
    ...f.positional.map((p) => (p.type === '&[f64]' ? `Float64Array.from(${camel(p.name)})` : camel(p.name))),
    ...f.options.map((p) => {
      const fallback = text(p.api?.default);

      return fallback ? `options.${camel(p.name)} ?? ${fallback}` : `options.${camel(p.name)}`;
    }),
  ].join(', ');
  const body = (() => {
    if (!f.ask) return [`  return ${decoded(f, passed, "''")};`];
    if (f.pages) {
      return [
        `  let step = JSON.parse(services.${f.ask}(${passed})) as Pages;`,
        '  const pages: Page[] = [];',
        '',
        "  while (!('done' in step)) {",
        '    const { ask, carry } = step;',
        '    const bodies = await answers(ask, options.signal);',
        '',
        '    for (const [i, body] of bodies.entries()) {',
        // biome-ignore lint/suspicious/noTemplateCurlyInString: the generated code's template
        "      if (body === undefined) throw new Error(`isard: ${ask[i] ?? ''}: nothing there (HTTP 404 or 410)`);",
        "      pages.push({ url: ask[i] ?? '', body });",
        `      step = JSON.parse(services.${f.read}(body, ask[i] ?? '', carry)) as Pages;`,
        '    }',
        '  }',
        '',
        '  return featureCollection<P>(pages, step.done);',
      ];
    }
    if (f.follows) {
      return [
        `  let step = JSON.parse(services.${f.ask}(${passed})) as Step<${f.returns}>;`,
        '',
        "  while (!('done' in step)) {",
        '    const body = await answer(step.ask, options.signal);',
        '',
        // biome-ignore lint/suspicious/noTemplateCurlyInString: the generated code's template
        '    if (body === undefined) throw new Error(`isard: ${step.ask}: nothing there (HTTP 404 or 410)`);',
        `    step = JSON.parse(services.${f.read}(body, step.ask, step.carry)) as Step<${f.returns}>;`,
        '  }',
        '',
        '  return step.done;',
      ];
    }
    if (f.returns === 'Float64Array') {
      return [
        `  const urls = services.${f.ask}(${passed});`,
        '  const bodies = await answers(urls, options.signal);',
        '  const parts = bodies.map((body, i) => {',
        "    const url = urls[i] ?? '';",
        '',
        // biome-ignore lint/suspicious/noTemplateCurlyInString: the generated code's template
        '    if (body === undefined) throw new Error(`isard: ${url}: nothing there (HTTP 404 or 410)`);',
        '',
        `    return ${decoded(f, 'body', 'url')};`,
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
      `  const [asked] = services.${f.ask}(${passed});`,
      '  const body = asked === undefined ? undefined : await answer(asked, options.signal);',
      '',
      `  if (asked === undefined || body === undefined) ${nothing(f, 'asked')}`,
      '',
      `  return ${decoded(f, 'body', 'asked')};`,
    ];
  })();

  return [
    tsDoc(f.declared.doc.replace(/\n\n# Errors\n\n/, '\n\nRejects: ')),
    // A collection of features takes the type of their properties (`geoplateformeWfs<Building>`)
    `export const ${f.name} = async ${f.pages ? '<P = Properties>' : ''}(${declared.join(', ')}): Promise<${f.returns}> => {`,
    '  const services = servicesReady() ?? (await servicesModule());',
    '',
    ...body,
    '};',
    '',
  ];
};

const servicesFile = (api: Api): string => {
  const { moduleFunctions, services } = modelOf(api);
  const flats = [
    ...new Map(
      moduleFunctions.flatMap((f) => (f.flat ? [[`${f.flat.record} ${f.flat.list}`, f.flat] as const] : [])),
    ).values(),
  ];
  const listed = new Set(flats.flatMap((flat) => (structOf(services, flat.record).fields ?? []).map((f) => f.type)));

  return joined([
    `// ${HEADER}`,
    '/** The services over the services module (`bindings/services`, `isard-services`), and what they return */',
    '',
    moduleFunctions.some((f) => f.pages)
      ? "import { answer, answers, type FeatureCollection, featureCollection, type Page, type Pages, type Properties, servicesModule, servicesReady } from '../../services/module.ts';"
      : "import { answer, answers, servicesModule, servicesReady } from '../../services/module.ts';",
    '',
    ...unionsCode(services, listed),
    ...recordsCode(services),
    ...flats.flatMap((flat) => flatDecoderCode(services, flat)),
    ...(moduleFunctions.some((f) => f.follows)
      ? [
          '/** A step of a service of several requests: the next request and the state its read takes again, or the result */',
          'type Step<T> = { ask: string; carry: string } | { done: T };',
          '',
        ]
      : []),
    ...moduleFunctions.flatMap((f) => functionCode(services, f)),
  ]);
};

export const services: Target = {
  name: 'services',
  outputs: ({ api }): Output[] => [{ path: OUT, text: servicesFile(api) }],
};

export default services;
