/**
 * The public API as `isard api` reads it from the Rust declarations (`scripts/build/api.json`), and what every target
 * shares: the names in each language's case, the Rust types in each language, the documentation for each.
 */

/** An `api(…)` attribute's keys: a string, a number or a flag */
export interface Attributes {
  [key: string]: string | number | boolean | undefined;
}

export interface Field {
  name: string;
  type: string;
  doc: string;
  api: Attributes;
}

export interface Declared {
  kind: 'struct' | 'enum';
  name: string;
  doc: string;
  api: Attributes;
  fields?: Field[];
  variants?: { name: string; doc: string }[];
}

/** An engine call as the exported `Engine` declares it */
export interface EngineCall {
  doc: string;
  params: { name: string; type: string }[];
}

export interface Api {
  items: Declared[];
  engine: Record<string, EngineCall>;
}

/** What a generated file says it is */
export const HEADER = 'Made by `bun run api` from the Rust declarations (scripts/build/api.json): not to edit';

// ── Names

/** `stroke_color` as TypeScript names it: `strokeColor` */
export const camel = (name: string): string => name.replace(/_([a-z0-9])/g, (_, c: string) => c.toUpperCase());

/** `strokeColor` as Python names it: `stroke_color` */
export const snake = (name: string): string => name.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

/** `minZoom` as an attribute of an element names it: `min-zoom` */
export const kebab = (name: string): string => snake(camel(name)).replaceAll('_', '-');

export const lowerFirst = (name: string): string => name.charAt(0).toLowerCase() + name.slice(1);
export const upperFirst = (name: string): string => name.charAt(0).toUpperCase() + name.slice(1);

/** An attribute's value when it is a string */
export const text = (value: Attributes[string]): string | undefined => (typeof value === 'string' ? value : undefined);

// ── The declarations

export const structOf = (api: Api, name: string): Declared => {
  const found = api.items.find((item) => item.name === name && item.kind === 'struct');

  if (!found?.fields) throw new Error(`api: no declared struct ${name}`);

  return found;
};

const enumOf = (api: Api, name: string): Declared | undefined =>
  api.items.find((item) => item.name === name && item.kind === 'enum');

/** An enum's variants as the strings the API takes */
export const variantNames = (declared: Declared): string[] =>
  (declared.variants ?? []).map((v) => (declared.api.rename_all === 'lowercase' ? v.name.toLowerCase() : v.name));

// ── Types

/** A Rust type as TypeScript says it; `P` the properties' type of a feature layer */
export const tsType = (api: Api, rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);

  if (option?.[1]) return `${tsType(api, option[1])} | undefined`;

  const styled = /^Styled<(.*)>$/.exec(rust);

  if (styled?.[1]) return `Styled<${tsType(api, styled[1])}, P>`;
  if (rust === 'Color' || rust === 'String') return 'string';
  if (rust === 'Size') return 'Size';
  if (rust === 'f64' || rust === 'f32' || rust === 'u32') return 'number';
  if (rust === 'bool') return 'boolean';

  const declared = enumOf(api, rust);

  if (declared)
    return variantNames(declared)
      .map((name) => `'${name}'`)
      .join(' | ');
  throw new Error(`api: no TypeScript for the Rust type ${rust}`);
};

/** A field's TypeScript type: its `ts` when it says one */
export const fieldType = (api: Api, field: Field): string => text(field.api.ts) ?? tsType(api, field.type);

/** A Rust type as a Python hint: what a notebook gives (`prop(…)`'s dict or an expression where a value is styled) */
export const pyType = (api: Api, rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);

  if (option?.[1]) return pyType(api, option[1]);

  const styled = /^Styled<(.*)>$/.exec(rust);

  if (styled?.[1]) return `${pyType(api, styled[1])} | dict[str, Any] | list[Any]`;
  if (rust === 'Color' || rust === 'String') return 'str';
  if (rust === 'Size') return 'float | list[tuple[float, float]]';
  if (rust === 'f64' || rust === 'f32' || rust === 'u32') return 'float';
  if (rust === 'bool') return 'bool';

  const declared = enumOf(api, rust);

  if (declared)
    return `Literal[${variantNames(declared)
      .map((name) => `"${name}"`)
      .join(', ')}]`;

  return 'Any';
};

// ── Documentation

/** A doc comment at `indent` spaces, its lines kept; nothing (`NONE`) without documentation */
export const NONE = '\u0000';

export const tsDoc = (doc: string, indent = ''): string => {
  if (!doc) return NONE;

  const lines = doc.split('\n');

  return lines.length === 1 ? `${indent}/** ${lines[0]} */` : `${indent}/** ${lines.join(`\n${indent} * `)} */`;
};

/** Lines joined, the `NONE` ones left out */
export const joined = (lines: string[]): string => lines.filter((line) => line !== NONE).join('\n');

/** The documentation as Python reads it: the API's names in code (`minZoom`, `setValues`) in snake_case */
export const pyDoc = (doc: string): string =>
  doc.replace(/`([a-z]+[A-Z][A-Za-z0-9]*)`/g, (_, name: string) => `\`${snake(name)}\``).replace(/"/g, "'");

/** Words wrapped at `width` columns, the lines after the first indented by `indent` */
export const wrap = (words: string, width: number, indent: string): string[] =>
  words.split(' ').reduce<string[]>((lines, word) => {
    const last = lines.at(-1);

    if (last !== undefined && last.length + word.length + 1 <= width) lines[lines.length - 1] = `${last} ${word}`;
    else lines.push(lines.length === 0 ? word : `${indent}${word}`);

    return lines;
  }, []);
