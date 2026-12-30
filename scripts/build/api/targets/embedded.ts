/**
 * The embedded modules' functions in the SDK: each `#[wasm_bindgen]` function of `bindings/geodesy` declared with
 * `api(function, module = "geodesy")`, written in `generated/geodesy/geodesy.ts` as a function that makes the module
 * ready (`geodesy()`, compiled the first time) then calls it; those of `bindings/geodesy-texts` (`module =
 * "geodesy-texts"`) the same way on their own module (`geodesyTexts()`); those of `bindings/map` (`module = "map"`) in
 * `generated/map/module.ts` on the map module (`mapModule()`), those of `bindings/imagery` (`module = "imagery"`) in
 * `generated/imagery/module.ts` on the imagery module (`imageryModule()`), those of `bindings/panoramax` (`module =
 * "panoramax"`) in `generated/imagery/panoramax.ts` on the Panoramax module (`panoramaxModule()`), those of
 * `bindings/defense` (`module = "defense"`) in `generated/defense/module.ts` on the defense module (`defenseModule()`);
 * and the records they take and give (`api(record)`), a record of another file imported from it, and the names a
 * record's field is one of (an enum `api(union, module = "…")`, a type of its own).
 *
 * isard's conventions, read from the declaration:
 * - two parameters `lon`, `lat` one after the other are one `lonLat: LonLat`;
 * - a parameter `time` (milliseconds since 1970) is a `Date` or its milliseconds;
 * - `takes = "Utm"`: the parameters named as a record's fields are one object of it (a `Pick` of it for some fields);
 * - `default = "precision = 5"`: a parameter's default; an `Option` parameter last is optional;
 * - `read = "readProj4"` on a parameter: a text given there is first read by that function, with the arguments up to
 *   it, its result passed instead (`registerCrs`: the texts module reads a proj4 definition, the geodesy module takes
 *   its parameters);
 * - `returns = "Utm"`: the TypeScript type of the result; a record crosses as the numbers of its fields in their order
 *   (`fieldsOf`), made the object here; a record marked `input` is only taken, its `Option` fields optional, their
 *   `default` (else NaN) given here;
 * - `json` on a function: its result crosses as JSON, read back here (a record of records, a list of them: a drone
 *   video's packets); on a parameter, the value given crosses as JSON; on a record, it crosses so, its `Option` fields
 *   then optional (left out of the JSON), its TypeScript name `name` where given;
 * - an `async` function (one reading the network through the `Fetch` port: Panoramax's) gives a promise of its result;
 * - `internal`: a function the SDK calls for itself, or a record only such functions take and give, marked
 *   `@internal` (out of its declarations and its reference);
 * - a class (`api(class, module = "geodesy")` on a `#[wasm_bindgen] impl` block) is a TypeScript class holding the
 *   module's object; a function returning it gives the class. Its methods marked `out = 2` take a pair and give the
 *   pair the call left in the module's memory (`lastPoint`, no allocation); those marked `many = "forward"` convert an
 *   array in place, a part at a time (`inChunks`), nothing done when the method `unless` names says so;
 * - `like = "ApplicationCrs"` on a class: the application may give its own object of the class's point conversions
 *   instead (proj4js's for a CRS). The class's name or that object is a `CrsLike`; the function marked `lookup` gives
 *   the class or the object of a name (kept until a function marked `registers` is called), and each method marked
 *   `many` or `application = "<function>"` is also a function over a `CrsLike`, which calls the class's method, or the
 *   application's object a point at a time (`many`) or through that function.
 */

import { basename, dirname } from 'node:path';
import type { Output, Param, Signature, Target } from 'wasm-facade';
import {
  type Api,
  camel,
  type Declared,
  GENERATED,
  HEADER,
  importsFrom,
  joined,
  lowerFirst,
  text,
  tsDoc,
  tsPrimitive,
  variantsOf,
} from '../model.ts';

/** The embedded modules whose functions are declared (`module = "…"`): the glue wasm-bindgen writes, what makes the
 * module ready (`module.ts` next to the file written) and the file its functions are written in */
const MODULES: Record<string, { glue: string; as: string; ready: string; file: string }> = {
  geodesy: { glue: '../wasm/isard_geodesy.js', as: 'projections', ready: 'geodesy', file: 'geodesy' },
  'geodesy-texts': { glue: '../wasm/isard_geodesy_texts.js', as: 'texts', ready: 'geodesyTexts', file: 'geodesy' },
  map: { glue: '../wasm/isard_map.js', as: 'mapWasm', ready: 'mapModule', file: 'map' },
  imagery: { glue: '../wasm/isard_imagery.js', as: 'imageryWasm', ready: 'imageryModule', file: 'imagery' },
  panoramax: { glue: '../wasm/isard_panoramax.js', as: 'panoramaxWasm', ready: 'panoramaxModule', file: 'panoramax' },
  defense: { glue: '../wasm/isard_defense.js', as: 'defenseWasm', ready: 'defenseModule', file: 'defense' },
};

/** The files written: where, what their header says, the module `LonLat` comes from, the hand-written types their
 * declarations name (`types`, an import) */
const FILES: Record<string, { path: string; about: string[]; lonLat: string; types?: string }> = {
  geodesy: {
    path: `${GENERATED}/geodesy/geodesy.ts`,
    about: [
      'The functions of the geodesy modules (bindings/geodesy, bindings/geodesy-texts on crates/domain/geodesy): each makes',
      'its module ready, compiled from the package the first time (`geodesy/module.ts`), then calls it',
    ],
    // The public LonLat from its own module, not `types.ts`: the workers import this file
    lonLat: 'geodesy/lon-lat.ts',
  },
  map: {
    path: `${GENERATED}/map/module.ts`,
    about: [
      "The functions of the map module (bindings/map on crates/domain/map): the map's time, each making the module ready,",
      'compiled from the package the first time (`map/module.ts`), then calling it',
    ],
    lonLat: 'types.ts',
  },
  imagery: {
    path: `${GENERATED}/imagery/module.ts`,
    about: [
      "The functions of the imagery module (bindings/imagery on crates/domain/layers' imagery): a drone video's metadata",
      "and the panoramas' walk, each making the module ready, compiled from the package the first time",
      '(`imagery/module.ts`), then calling it',
    ],
    lonLat: 'types.ts',
  },
  panoramax: {
    path: `${GENERATED}/imagery/panoramax.ts`,
    about: [
      "The functions of the Panoramax module (bindings/panoramax on crates/domain/layers' imagery::panoramax): its photos",
      'and sequences read from its STAC API, each making the module ready, compiled from the package the first time',
      '(`imagery/module.ts`), then calling it',
    ],
    lonLat: 'types.ts',
  },
  defense: {
    path: `${GENERATED}/defense/module.ts`,
    about: [
      "The functions of the defense module (bindings/defense on crates/domain/layers' defense): a military plan's tactical",
      'graphics, each making the module ready, compiled from the package the first time (`defense/module.ts`), then',
      'calling it',
    ],
    lonLat: 'types.ts',
    types: "import type { FeatureCollection, Position } from '../../data/features.ts';",
  },
};

const moduleOf = (declared: Declared) => {
  const found = MODULES[text(declared.api.module) ?? ''];

  if (!found) throw new Error(`api: ${declared.name}'s module ${String(declared.api.module)} is not known`);

  return found;
};

/** The classes the modules declare (`api(class, module = "…")`), by name */
const classesOf = (api: Api): Map<string, Declared> =>
  new Map(api.items.filter((item) => item.kind === 'class' && item.api.module).map((item) => [item.name, item]));

/** A Rust type of the boundary as TypeScript says it; a class of the modules by its name */
const tsOf = (rust: string, classes: ReadonlyMap<string, Declared> = new Map()): string => {
  const option = /^Option<(.*)>$/.exec(rust);
  const result = /^Result<(.*), Js(?:Error|Value)>$/.exec(rust);

  if (option?.[1]) return `${tsOf(option[1], classes)} | undefined`;
  if (result?.[1]) return tsOf(result[1], classes);
  if (classes.has(rust)) return rust;
  if (rust === '()') return 'void';
  if (rust === 'JsValue' || rust === '&JsValue') return 'unknown';

  const primitive = tsPrimitive(rust);

  if (primitive) return primitive;
  if (rust === 'Vec<String>') return 'string[]';
  if (rust === '&[f64]' || rust === '&mut [f64]' || rust === 'Vec<f64>') return 'Float64Array';
  if (rust === 'Vec<i32>') return 'Int32Array';
  if (rust === '&[u8]') return 'Uint8Array';
  if (rust === 'Vec<u8>') return 'Uint8Array<ArrayBuffer>';
  const array = /^\[(.+);\s*(\d+)\]$/.exec(rust);

  if (array?.[1]) return `[${Array(Number(array[2])).fill(tsOf(array[1], classes)).join(', ')}]`;
  throw new Error(`api: no TypeScript for the embedded modules' type ${rust}`);
};

/** A doc comment without its Rust sections (`# Errors`) */
const docOf = (doc: string): string => doc.split(/\n#+ /)[0]?.trim() ?? '';

/** A record's interface: an `Option` field of a record only taken (`input`) or crossing as JSON may be left out */
const recordFile = (record: Declared): string[] => [
  // `internal`: what the SDK's own functions take and give, out of its declarations
  tsDoc(`${record.api.internal ? '@internal ' : ''}${docOf(record.doc)}`),
  `export interface ${text(record.api.name) ?? record.name} {`,
  ...(record.fields ?? []).flatMap((field) => {
    const optional = (record.api.input === true || record.api.json === true) && /^Option</.test(field.type);
    const type = text(field.api.ts) ?? tsOf(optional ? field.type.slice(7, -1) : field.type);

    return [...(field.doc ? [tsDoc(field.doc, '  ')] : []), `  ${camel(field.name)}${optional ? '?' : ''}: ${type};`];
  }),
  '}',
];

/** The names a record's field is one of, as a type of its own: `type TacticalKind = 'boundary' | …` */
const unionFile = (union: Declared): string[] => [
  tsDoc(docOf(union.doc)),
  `export type ${union.name} = ${variantsOf(union)
    .map((name) => `'${name}'`)
    .join(' | ')};`,
];

/** A function's parameters as the SDK takes them, and the arguments of the module's call */
const signatureOf = (api: Api, fn: Declared): { params: string[]; args: string[] } => {
  const params: string[] = [];
  const args: string[] = [];
  const declared: Param[] = fn.params ?? [];
  const takes = text(fn.api.takes);
  const record = takes ? api.items.find((item) => item.kind === 'struct' && item.name === takes) : undefined;

  if (takes && !record) throw new Error(`api: ${fn.name} takes ${takes}, a struct not declared`);

  const fields = new Set((record?.fields ?? []).map((field) => field.name));
  const defaults = new Map(
    (text(fn.api.default) ?? '')
      .split(',')
      .filter((entry) => entry.includes('='))
      .map((entry) => entry.split('=').map((part) => part.trim()) as [string, string]),
  );
  const taken = declared.filter((param) => fields.has(param.name));
  const optionals = new Set(
    (record?.fields ?? []).filter((field) => /^Option</.test(field.type)).map((field) => field.name),
  );

  if (takes && taken.length > 0) {
    const name = lowerFirst(takes);
    const type =
      taken.length === fields.size ? takes : `Pick<${takes}, ${taken.map((p) => `'${camel(p.name)}'`).join(' | ')}>`;

    params.push(`${name}: ${type}`);
  }
  declared.forEach((param, i) => {
    if (fields.has(param.name)) {
      const field = `${lowerFirst(takes ?? '')}.${camel(param.name)}`;
      const left = optionals.has(param.name) ? (defaults.get(param.name) ?? 'Number.NaN') : undefined;

      args.push(left === undefined ? field : `${field} ?? ${left}`);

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

    // `read = "readProj4"`: a text given is first read by that function (of either module), with the arguments up to
    // it, and its result passed instead (a proj4 definition's parameters: the geodesy module reads no text)
    const read = text(param.api?.read);

    // A default says its parameter's type, but for a record's (`options: TacticalOptions = {}`)
    const defaulted = param.api?.ts ? `${name}: ${type} = ${given}` : `${name} = ${given}`;

    params.push(given === undefined ? `${name}${optional ? '?' : ''}: ${type}` : defaulted);
    if (param.api?.json) args.push(`JSON.stringify(${name})`);
    else args.push(read ? `typeof ${name} === 'string' ? ${read}(${[...args, name].join(', ')}) : ${name}` : name);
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

/** The class a module's function gives, made from the module's object; another value as it is */
const madeOf = (returns: string, classes: ReadonlyMap<string, Declared>, call: string): string[] => {
  const option = /^(?:Option<)?(\w+)>?$/.exec(returns)?.[1] ?? '';

  // Bytes wasm-bindgen copies out of the module's memory into a buffer of their own, never a shared one
  if (returns === 'Vec<u8>') return [`  return ${call} as Uint8Array<ArrayBuffer>;`];
  if (!classes.has(option)) return [`  return ${call};`];

  return returns.startsWith('Option<')
    ? [`  const made = ${call};`, '', `  return made && ${option}.of(made);`]
    : [`  return ${option}.of(${call});`];
};

/** A class's object in its module's glue (`js_class`, else its name) */
const moduleClassOf = (cls: Declared): string => `${moduleOf(cls).as}.${text(cls.api.js_class) ?? cls.name}`;

/** The class whose application objects a module's functions take (`like`), if one */
const likeOf = (api: Api, module: string) =>
  [...classesOf(api).values()].find((item) => item.api.like && item.api.module === module);

/** A function: the module made ready, then its call */
const functionFile = (api: Api, fn: Declared): string[] => {
  const { params, args } = signatureOf(api, fn);
  const classes = classesOf(api);
  const returns = text(fn.api.returns) ?? tsOf(fn.returns ?? '()', classes);
  const exported = fn.export ?? camel(fn.name);
  const record = api.items.find((item) => item.kind === 'struct' && item.api.record && item.name === returns);
  const { as, ready } = moduleOf(fn);
  const call = `${fn.async ? 'await ' : ''}${as}.${exported}(${args.join(', ')})`;
  const fields = fieldsOf(record);
  const like = likeOf(api, text(fn.api.module) ?? '');

  if (fn.api.lookup && like) return lookupFile(fn, like, call);

  const body = (): string[] => {
    // Crossing as JSON: `null` for none
    if (fn.api.json) {
      return returns.endsWith(' | undefined')
        ? [`  return (JSON.parse(${call}) as ${returns.slice(0, -12)} | null) ?? undefined;`]
        : [`  return JSON.parse(${call}) as ${returns};`];
    }
    if (record) return [`  const result = ${call};`, '', `  return { ${fields} };`];
    if (fn.api.registers && like) return [`  ${call};`, `  ${namesOf(like)}.clear();`];

    return madeOf((fn.returns ?? '').replace(/^Result<(.*), Js(?:Error|Value)>$/, '$1'), classes, call);
  };

  return [
    // `internal`: the SDK's own use, out of its declarations
    tsDoc(`${fn.api.internal ? '@internal ' : ''}${docOf(fn.doc)}`),
    fn.async
      ? `export const ${exported} = async (${params.join(', ')}): Promise<${returns}> => {`
      : `export const ${exported} = (${params.join(', ')}): ${returns} => {`,
    `  ${ready}();`,
    '',
    ...body(),
    '};',
  ];
};

/** The cache of a class's objects by name (`lookup`) */
const namesOf = (like: Declared): string => `${lowerFirst(like.name)}OfNames`;

/** The function giving the class (or the application's object) of a name: a given object as it is, a name's once */
const lookupFile = (fn: Declared, like: Declared, call: string): string[] => {
  const cls = like.name;
  const application = text(like.api.like) ?? '';
  const names = namesOf(like);
  const { ready } = moduleOf(fn);

  return [
    `/** The ${cls}s of the names asked so far, until the next registration */`,
    `const ${names} = new Map<string, ${cls} | ${application}>();`,
    '',
    tsDoc(`${docOf(fn.doc)}; the ${cls} or object given, itself`),
    `export const ${fn.export} = (${lowerFirst(cls)}: ${cls}Like): ${cls} | ${application} => {`,
    `  if (typeof ${lowerFirst(cls)} !== 'string') return ${lowerFirst(cls)};`,
    '',
    `  const known = ${names}.get(${lowerFirst(cls)});`,
    '',
    '  if (known) return known;',
    `  ${ready}();`,
    '',
    `  const found: ${moduleClassOf(like)} | ${application} = ${call.replace(/\(name\)$/, `(${lowerFirst(cls)})`)};`,
    `  const made = found instanceof ${moduleClassOf(like)} ? ${cls}.of(found) : found;`,
    '',
    `  ${names}.set(${lowerFirst(cls)}, made);`,
    '',
    '  return made;',
    '};',
  ];
};

/** A method's pair of numbers in one parameter: `lon`, `lat` as `lonLat`, `x`, `y` as `xy` */
const pairOf = (params: Param[]): string =>
  params.every((p) => p.name.length === 1)
    ? params.map((p) => p.name).join('')
    : `${params[0]?.name ?? ''}${params
        .slice(1)
        .map((p) => p.name.charAt(0).toUpperCase() + p.name.slice(1))
        .join('')}`;

/** A class's method in TypeScript, on the module's object `#field` */
const methodOf = (cls: Declared, method: Signature): string[] => {
  const field = `this.#${lowerFirst(cls.name)}`;
  const params = method.params;
  const name = method.export;
  const many = text(method.api.many);
  const unless = text(method.api.unless);
  const skip = cls.methods?.find((m) => m.name === unless)?.export;

  if (unless && !skip) throw new Error(`api: ${cls.name}.${method.name}: no method ${unless} (\`unless\`)`);

  if (method.api.out === 2) {
    const pair = pairOf(params);

    return [
      tsDoc(docOf(method.doc), '  '),
      `  ${name}(${pair}: [number, number]): [number, number] {`,
      `    ${field}.${name}(${pair}[0], ${pair}[1]);`,
      '',
      '    const out = lastPoint();',
      '',
      '    return [out[0] ?? Number.NaN, out[1] ?? Number.NaN];',
      '  }',
    ];
  }
  if (many) {
    return [
      tsDoc(docOf(method.doc), '  '),
      `  ${name}(points: Float64Array, stride = 2): void {`,
      ...(skip ? [`    if (${field}.${skip}()) return;`] : []),
      '    inChunks(points, stride, (chunk) => {',
      `      ${field}.${name}(chunk, stride);`,
      '    });',
      '  }',
    ];
  }

  const { params: declared, args } = signatureOf({ schema: 1, items: [], calls: {} }, { ...cls, params, api: {} });

  return [
    tsDoc(docOf(method.doc), '  '),
    `  ${name}(${declared.join(', ')}): ${tsOf(method.returns ?? '()')} {`,
    `    return ${field}.${name}(${args.join(', ')});`,
    '  }',
  ];
};

/** A class of a module: its module's object kept, its methods; with `like`, the application's objects' interface */
const classFile = (cls: Declared): string[] => {
  const inModule = moduleClassOf(cls);
  const field = lowerFirst(cls.name);
  const application = text(cls.api.like);
  const conversions = (cls.methods ?? []).filter((m) => m.api.out === 2);

  return [
    ...(application
      ? [
          tsDoc(text(cls.api.like_doc) ?? ''),
          `export interface ${application} {`,
          ...conversions.map((m) => `  ${m.export}(${pairOf(m.params)}: [number, number]): readonly number[];`),
          '}',
          '',
          `/** A ${cls.name} by name (built in or registered), a ${cls.name}, or the application's own */`,
          `export type ${cls.name}Like = string | ${cls.name} | ${application};`,
          '',
        ]
      : []),
    tsDoc(docOf(cls.doc)),
    `export class ${cls.name} {`,
    `  readonly #${field}: ${inModule};`,
    '',
    `  private constructor(${field}: ${inModule}) {`,
    `    this.#${field} = ${field};`,
    '  }',
    '',
    `  /** The ${cls.name} of the module's object (what the module's functions give)`,
    '   * @internal */',
    `  static of(${field}: ${inModule}): ${cls.name} {`,
    `    return new ${cls.name}(${field});`,
    '  }',
    '',
    ...(cls.methods ?? []).flatMap((method) => [...methodOf(cls, method), '']),
    '}',
  ];
};

/** With `like`, a class's methods `many` and `application` as functions over a name, the class or the application's
 * object: the SDK's own (`@internal`), an application calls the methods of what the lookup gives it (`getCrs`) */
const likeFunctions = (api: Api, cls: Declared): string[] => {
  const lookup = api.items.find(
    (item) => item.kind === 'function' && item.api.lookup && item.api.module === cls.api.module,
  );
  const getter = lookup?.export ?? '';
  const name = cls.name;
  const value = lowerFirst(name);

  if (!cls.api.like || !lookup) return [];

  return (cls.methods ?? []).flatMap((method) => {
    const many = text(method.api.many);
    const application = text(method.api.application);
    const doc = tsDoc(`@internal ${docOf(method.doc)}. Of a ${name} by name or the application's too`);

    if (many) {
      return [
        doc,
        `export const ${method.export} = (${value}: ${name}Like, points: Float64Array, stride = 2): void => {`,
        `  const found = ${getter}(${value});`,
        '',
        `  if (found instanceof ${name}) {`,
        `    found.${method.export}(points, stride);`,
        '',
        '    return;',
        '  }',
        "  // A point at a time through the application's own conversion",
        '  for (let i = 0; i + 1 < points.length; i += stride) {',
        `    const [x = Number.NaN, y = Number.NaN] = found.${many}([points[i] ?? 0, points[i + 1] ?? 0]);`,
        '',
        '    points[i] = x;',
        '    points[i + 1] = y;',
        '  }',
        '};',
        '',
      ];
    }
    if (application) {
      const { params } = signatureOf(api, { ...cls, params: method.params, api: {} });
      const names = params.map((param) => param.split(':')[0] ?? '');
      const returns = tsOf(method.returns ?? '()');

      return [
        doc,
        `export const ${method.export} = (${[`${value}: ${name}Like`, ...params].join(', ')}): ${returns} => {`,
        `  const found = ${getter}(${value});`,
        '',
        `  return found instanceof ${name}`,
        `    ? found.${method.export}(${names.join(', ')})`,
        `    : ${application}(${['found', ...names].join(', ')});`,
        '};',
        '',
      ];
    }
    return [];
  });
};

const moduleFile = (api: Api, file: string): string => {
  const modules = Object.values(MODULES).filter((m) => m.file === file);
  const { path, about, lonLat, types } = FILES[file] ?? { path: '', about: [], lonLat: '' };
  const fromHere = importsFrom(path);
  const ours = api.items.filter((item) => MODULES[text(item.api.module) ?? '']?.file === file);
  const records = ours.filter((item) => item.kind === 'struct' && item.api.record);
  const unions = ours.filter((item) => item.kind === 'enum' && item.api.union);
  const classes = ours.filter((item) => item.kind === 'class');
  const functions = ours
    .filter((item) => item.kind === 'function' && item.api.function)
    .sort((a, b) => (a.export ?? a.name).localeCompare(b.export ?? b.name));
  const written = functions.flatMap((fn) => [...functionFile(api, fn), '']);
  // The records of another file this one's functions name (`PanoramaPhoto`, the imagery's, given by Panoramax's)
  const imported = api.items.filter((item) => {
    const theirs = MODULES[text(item.api.module) ?? '']?.file;
    const name = text(item.api.name) ?? item.name;

    return (
      item.kind === 'struct' &&
      item.api.record &&
      theirs !== undefined &&
      theirs !== file &&
      written.some((line) => new RegExp(`\\b${name}\\b`).test(line))
    );
  });
  const importsOf = (other: string) =>
    imported
      .filter((item) => MODULES[text(item.api.module) ?? '']?.file === other)
      .map((item) => text(item.api.name) ?? item.name);

  return joined([
    `// ${HEADER}`,
    '/**',
    ...about.map((line) => ` * ${line}`),
    ' */',
    '',
    ...modules.map(({ glue, as }) => `import * as ${as} from '${glue}';`),
    ...(types ? [types] : []),
    `import type { LonLat } from '${fromHere(lonLat)}';`,
    `import { ${[...(classes.length > 0 ? ['inChunks', 'lastPoint'] : []), ...modules.map(({ ready }) => ready)].join(', ')} } from '${fromHere(`${basename(dirname(path))}/module.ts`)}';`,
    ...Object.entries(FILES)
      .filter(([other]) => importsOf(other).length > 0)
      .map(([other, { path }]) => `import type { ${importsOf(other).join(', ')} } from './${basename(path)}';`),
    '',
    ...unions.flatMap((union) => [...unionFile(union), '']),
    ...records.flatMap((record) => [...recordFile(record), '']),
    ...classes.flatMap((cls) => [...classFile(cls), '']),
    ...written,
    ...classes.flatMap((cls) => likeFunctions(api, cls)),
  ]);
};

export const embeddedModules: Target = {
  name: 'embedded',
  outputs: ({ api }): Output[] =>
    Object.entries(FILES).map(([file, { path }]) => ({ path, text: moduleFile(api, file) })),
};

export default embeddedModules;
