/**
 * isard's part of the API's model: its types (`Styled`, `Size`, `Color`) in TypeScript and Python, its documentation
 * in Python, the header of its generated files; the rest is wasm-facade's (names, declarations, documentation)
 */
import { dirname, relative } from 'node:path';
import { type Api, type Declared, enumOf, type Field, kebab, lowerFirst, snake, text, variantNames } from 'wasm-facade';

export {
  type Api,
  type Attributes,
  type Call,
  camel,
  type Declared,
  enumOf,
  type Field,
  joined,
  kebab,
  lowerFirst,
  type Param,
  type Signature,
  snake,
  structOf,
  text,
  tsDoc,
  tsTypeOf,
  upperFirst,
  variantNames,
  wrap,
} from 'wasm-facade';

/** How each generated file starts, whatever it is made from (`scripts/lint/generated-folder.ts` tells them by it) */
export const MADE_BY = 'Made by `bun run api`';

/** What a generated file says it is */
export const HEADER = `${MADE_BY} from the Rust declarations (scripts/build/api.json): not to edit`;

/** An enum's variants as the page writes them: wasm-facade's names, or in kebab case (`rename_all = "kebab-case"`,
 * which wasm-facade does not know: `TerrainTiles` is `'terrain-tiles'`) */
export const variantsOf = (declared: Declared): string[] =>
  declared.api.rename_all === 'kebab-case'
    ? (declared.variants ?? []).map((v) => kebab(lowerFirst(v.name)))
    : variantNames(declared);

/** The enums the facade names as types of their own (`api(union)`, not a module's): `type TerrainModel = 'ign' | …`,
 * written in `generated/types.ts`; the other enums are written out where they are used */
export const namedUnions = (api: Api): Declared[] =>
  api.items.filter((item) => item.kind === 'enum' && item.api.union === true && item.api.module === undefined);

/** The functions the page gives (`api(callback = "<its type>")`): an option's function, its TypeScript type named */
export const callbacks = (api: Api): Declared[] =>
  api.items.filter((item) => item.kind === 'function' && typeof item.api.callback === 'string');

/** The typed array of a list of numbers, as wasm-bindgen gives and takes it (`&[f64]`, `Vec<f64>`: `Float64Array`) */
const TYPED_ARRAYS: Record<string, string> = {
  f64: 'Float64Array',
  f32: 'Float32Array',
  u32: 'Uint32Array',
  u16: 'Uint16Array',
  u8: 'Uint8Array',
  i32: 'Int32Array',
};

/** The numbers of Rust that cross as a JavaScript number, and those of them that are integers */
const INTEGERS = new Set(['u8', 'u16', 'u32', 'i32', 'usize']);
const FLOATS = new Set(['f64', 'f32']);

/** Whether a Rust type is a number for the page */
export const isNumber = (rust: string): boolean => INTEGERS.has(rust) || FLOATS.has(rust);

/** A Rust type that is a value by itself, as TypeScript says it; undefined for the others */
export const tsPrimitive = (rust: string): string | undefined => {
  if (isNumber(rust)) return 'number';
  if (rust === 'String' || rust === '&str') return 'string';

  return rust === 'bool' ? 'boolean' : undefined;
};

/** The sources of the SDK: written by hand, but for their folder `generated/` */
export const SOURCES = 'packages/typescript/src';

/** Where all the generated TypeScript is, under paths that mirror the trades'; nothing there is written by hand */
export const GENERATED = `${SOURCES}/generated`;

/** How the file at `from` names the one at `to` in an import (`../types.ts`), both paths from the repository's root */
export const relativeImport = (from: string, to: string): string => {
  const found = relative(dirname(from), to);

  return found.startsWith('.') ? found : `./${found}`;
};

/** How the generated file at `path` names another module of the SDK's sources: a hand-written one by its path under
 * them (`types.ts`), a generated one under `generated/` (`generated/types.ts`) */
export const importsFrom =
  (path: string) =>
  (module: string): string =>
    relativeImport(path, `${SOURCES}/${module}`);

/** A dictionary's key and value types (`BTreeMap<u8, ClassStyle>`), if the type is one */
const dictionaryOf = (rust: string): { key: string; value: string } | undefined => {
  const map = /^(?:BTreeMap|HashMap)<\s*([^,]+),\s*(.*)>$/.exec(rust);

  return map?.[1] && map[2] ? { key: map[1].trim(), value: map[2].trim() } : undefined;
};

/** Whether a struct is an object the API declares (`interface`, `keywords`) or a type it names (`alias`), written by
 * its name */
const isObject = (api: Api, rust: string): boolean =>
  api.items.some(
    (item) =>
      item.kind === 'struct' && item.name === rust && (item.api.interface || item.api.keywords || item.api.alias),
  );

/** Whether an enum is a union of types rather than of names: its variants say their type (`ts`) or carry one value
 * (`Enabled(bool)`, `Tuned(EdlStyle)`: `boolean | EdlStyle`) */
export const isTypedUnion = (declared: Declared): boolean =>
  (declared.variants ?? []).some((v) => text(v.api?.ts) !== undefined || v.fields?.length === 1);

/** A Rust type as TypeScript says it; `P` the properties' type of a feature layer */
export const tsType = (api: Api, rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);

  if (option?.[1]) return `${tsType(api, option[1])} | undefined`;

  const array = /^\[(.*);\s*(\d+)\]$/.exec(rust);

  if (array?.[1]) return `[${Array(Number(array[2])).fill(tsType(api, array[1])).join(', ')}]`;

  // A list: of numbers a typed array, crossing to the engine and back flat; of anything else an array
  const list = /^(?:&\[(.*)\]|Vec<(.*)>)$/.exec(rust);
  const item = list?.[1] ?? list?.[2];

  if (item) return TYPED_ARRAYS[item] ?? `${tsType(api, item)}[]`;

  // A dictionary: by integer keys (a class code) `Record<number, …>`, by text `Record<string, …>`
  const dictionary = dictionaryOf(rust);

  if (dictionary)
    return `Record<${INTEGERS.has(dictionary.key) ? 'number' : 'string'}, ${tsType(api, dictionary.value)}>`;

  const styled = /^Styled<(.*)>$/.exec(rust);

  if (styled?.[1]) return `Styled<${tsType(api, styled[1])}, P>`;

  const primitive = tsPrimitive(rust);

  if (primitive) return primitive;
  if (rust === 'Color') return 'string';
  if (rust === 'Size') return 'Size';
  // What the page gives a function to stop its work (`fetch`'s): its own type
  if (rust === 'AbortSignal') return 'AbortSignal';
  if (callbacks(api).some((c) => c.api.callback === rust)) return rust;

  const declared = enumOf(api, rust);

  if (declared && namedUnions(api).includes(declared)) return declared.name;
  if (declared && isTypedUnion(declared))
    throw new Error(`api: ${declared.name}'s variants carry values: a union named as a type (\`api(union)\`)`);
  if (declared)
    return variantsOf(declared)
      .map((name) => `'${name}'`)
      .join(' | ');
  // An object the API declares (`interface`, `keywords`): its interface, by its name
  if (isObject(api, rust)) return rust;
  throw new Error(`api: no TypeScript for the Rust type ${rust}`);
};

/** A field's TypeScript type: its `ts` when it says one */
export const fieldType = (api: Api, field: Field): string => text(field.api.ts) ?? tsType(api, field.type);

/** A Rust type as a Python hint: what a notebook gives (`prop(…)`'s dict or an expression where a value is styled); `ts` what the
 * declaration says of it in TypeScript, a type Python has no name for then being any */
export const pyType = (api: Api, rust: string, ts?: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);

  if (option?.[1]) return pyType(api, option[1], ts);

  const styled = /^Styled<(.*)>$/.exec(rust);

  if (styled?.[1]) return `${pyType(api, styled[1], ts)} | dict[str, Any] | list[Any]`;

  const list = /^(?:&\[(.*)\]|Vec<(.*)>)$/.exec(rust);
  const item = list?.[1] ?? list?.[2];

  if (item) return `list[${pyType(api, item, ts)}]`;

  // A dictionary's integer keys are given as Python's ints (JSON makes them texts, the page reads them back as numbers)
  const dictionary = dictionaryOf(rust);

  if (dictionary) return `dict[${INTEGERS.has(dictionary.key) ? 'int' : 'str'}, ${pyType(api, dictionary.value, ts)}]`;
  if (rust === 'Color' || rust === 'String') return 'str';
  if (rust === 'Size') return 'float | list[tuple[float, float]]';
  if (isNumber(rust)) return 'float';
  if (rust === 'bool') return 'bool';

  const declared = enumOf(api, rust);

  // A union of values (`bool | dict[str, Any]`): each variant's value as Python gives it, any where one is the page's
  if (declared && isTypedUnion(declared)) {
    const types = [
      ...new Set((declared.variants ?? []).map((v) => (v.fields?.[0] ? pyType(api, v.fields[0].type, ts) : 'Any'))),
    ];

    return types.includes('Any') ? 'Any' : types.join(' | ');
  }
  if (declared)
    return `Literal[${variantsOf(declared)
      .map((name) => `"${name}"`)
      .join(', ')}]`;
  // An object the API declares: Python gives it as a dict
  if (isObject(api, rust)) return 'dict[str, Any]';
  // A type its declaration writes in TypeScript, what the page alone gives (`Page`), a function, a signal
  if (ts || rust === 'Page' || rust === 'AbortSignal' || callbacks(api).some((c) => c.api.callback === rust))
    return 'Any';
  throw new Error(`api: no Python hint for the Rust type ${rust}`);
};

/** The documentation as Python reads it: the API's names in code (`minZoom`, `setValues`) in snake_case */
export const pyDoc = (doc: string): string =>
  doc.replace(/`([a-z]+[A-Z][A-Za-z0-9]*)`/g, (_, name: string) => `\`${snake(name)}\``).replace(/"/g, "'");
