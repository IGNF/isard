/**
 * isard's part of the API's model: its types (`Styled`, `Size`, `Color`) in TypeScript and Python, its documentation
 * in Python, the header of its generated files; the rest is wasm-facade's (names, declarations, documentation)
 */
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
  NONE,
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

/** What a generated file says it is */
export const HEADER = 'Made by `bun run api` from the Rust declarations (scripts/build/api.json): not to edit';

/** An enum's variants as the page writes them: wasm-facade's names, or in kebab case (`rename_all = "kebab-case"`,
 * which wasm-facade does not know: `TerrainTiles` is `'terrain-tiles'`) */
export const variantsOf = (declared: Declared): string[] =>
  declared.api.rename_all === 'kebab-case'
    ? (declared.variants ?? []).map((v) => kebab(lowerFirst(v.name)))
    : variantNames(declared);

/** The enums the facade names as types of their own (`api(union)`, not a module's): `type TerrainModel = 'ign' | …`,
 * written in `types.api.ts`; the other enums are written out where they are used */
export const namedUnions = (api: Api): Declared[] =>
  api.items.filter((item) => item.kind === 'enum' && item.api.union === true && item.api.module === undefined);

/** A Rust type as TypeScript says it; `P` the properties' type of a feature layer */
export const tsType = (api: Api, rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);

  if (option?.[1]) return `${tsType(api, option[1])} | undefined`;

  const array = /^\[(.*);\s*(\d+)\]$/.exec(rust);

  if (array?.[1]) return `[${Array(Number(array[2])).fill(tsType(api, array[1])).join(', ')}]`;

  const styled = /^Styled<(.*)>$/.exec(rust);

  if (styled?.[1]) return `Styled<${tsType(api, styled[1])}, P>`;
  if (rust === 'Color' || rust === 'String') return 'string';
  if (rust === 'Size') return 'Size';
  if (rust === 'f64' || rust === 'f32' || rust === 'u32' || rust === 'u8') return 'number';
  if (rust === 'bool') return 'boolean';

  const declared = enumOf(api, rust);

  if (declared && namedUnions(api).includes(declared)) return declared.name;
  if (declared)
    return variantsOf(declared)
      .map((name) => `'${name}'`)
      .join(' | ');
  // An object the API declares (`interface`, `keywords`): its interface, by its name
  if (
    api.items.some((item) => item.kind === 'struct' && item.name === rust && (item.api.interface || item.api.keywords))
  )
    return rust;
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
    return `Literal[${variantsOf(declared)
      .map((name) => `"${name}"`)
      .join(', ')}]`;

  return 'Any';
};

/** The documentation as Python reads it: the API's names in code (`minZoom`, `setValues`) in snake_case */
export const pyDoc = (doc: string): string =>
  doc.replace(/`([a-z]+[A-Z][A-Za-z0-9]*)`/g, (_, name: string) => `\`${snake(name)}\``).replace(/"/g, "'");
