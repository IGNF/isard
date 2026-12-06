/**
 * The JSON Schema of a map's description (`MapDescription`), made from the type `bun run api` writes from its keys
 * declared in Rust (isard_map's `map::api::DescriptionKey`, `types.api.ts`): checked by editors and validators, the
 * same for TypeScript, Python, React Native and the web component. Each key's own schema still comes from the TypeScript
 * type of `GeoMapOptions` it names, until the layers' and the scene's options are declared in Rust too. Written into
 * the package (`isard/map.schema.json`) and the docs site (`/map.schema.json`): by `bun run build` and the docs' build
 * (scripts/docs/docs.ts), not kept in the repository.
 *
 *   bun scripts/build/api/schema.ts
 *
 * What JSON cannot hold is left out: the functions (styles, loaders, callbacks: their expressions remain), and the
 * options that take one of the map's objects (`before`, a layer to go under: a description's order says it; a mask's
 * or a drape's raster layer).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createGenerator } from 'ts-json-schema-generator';

const root = join(import.meta.dir, '../../..');
/** The map's objects a description cannot hold */
const OBJECTS = /^#\/definitions\/(Layer|RasterLayer|VectorTiles)$/;
const OUTPUTS = ['packages/typescript/dist/map.schema.json', 'docs/public/map.schema.json'];

type Schema = { [key: string]: unknown };

const isSchema = (value: unknown): value is Schema =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** Whether a schema is, or holds only, one of the map's objects */
const isObject = (schema: unknown): boolean =>
  isSchema(schema) &&
  ((typeof schema.$ref === 'string' && OBJECTS.test(schema.$ref)) ||
    (Array.isArray(schema.anyOf) && schema.anyOf.length > 0 && schema.anyOf.every(isObject)) ||
    (isSchema(schema.items) && isObject(schema.items)));

/** The schema without the properties that take one of the map's objects, nor the alternatives that require one */
const prune = (value: unknown): unknown => {
  if (Array.isArray(value)) return value.map(prune);
  if (!isSchema(value)) return value;

  const entries = Object.entries(value).map(([key, inner]): [string, unknown] => [key, prune(inner)]);
  const schema: Schema = Object.fromEntries(entries);

  if (isSchema(schema.properties)) {
    const kept = Object.entries(schema.properties).filter(([, property]) => !isObject(property));
    const dropped = Object.keys(schema.properties).filter((key) => !kept.some(([name]) => name === key));
    const required = Array.isArray(schema.required) ? schema.required : [];

    // An alternative that requires one of them cannot be written: left out by its parent
    if (dropped.some((key) => required.includes(key))) return { not: {} };
    schema.properties = Object.fromEntries(kept);
  }
  if (Array.isArray(schema.anyOf)) {
    schema.anyOf = schema.anyOf.filter((alternative) => !(isSchema(alternative) && isSchema(alternative.not)));
  }

  return schema;
};

/** The definitions reachable from the root, the others removed */
const reachable = (schema: Schema): Schema => {
  const definitions = isSchema(schema.definitions) ? schema.definitions : {};
  const seen = new Set<string>();
  const visit = (value: unknown): void => {
    if (Array.isArray(value)) value.forEach(visit);
    if (!isSchema(value)) return;
    if (typeof value.$ref === 'string') {
      // The generator writes the names encoded (`FeatureCollection%3CProperties%3E`)
      const name = decodeURIComponent(value.$ref.replace('#/definitions/', ''));

      if (!seen.has(name)) {
        seen.add(name);
        visit(definitions[name]);
      }
    }
    Object.entries(value)
      .filter(([key]) => key !== 'definitions')
      .forEach(([, inner]) => {
        visit(inner);
      });
  };

  visit(schema);

  return { ...schema, definitions: Object.fromEntries(Object.entries(definitions).filter(([k]) => seen.has(k))) };
};

/** The schema of a map's description, made from its type */
export const mapSchema = (): Schema => {
  const generated = createGenerator({
    path: join(root, 'packages/typescript/src/types.api.ts'),
    tsconfig: join(root, 'packages/typescript/tsconfig.json'),
    type: 'MapDescription',
    functions: 'hide',
    skipTypeCheck: true,
    additionalProperties: false,
  }).createSchema('MapDescription');
  const pruned = prune(generated);

  return reachable({
    $schema: 'http://json-schema.org/draft-07/schema#',
    $id: 'https://unpkg.com/isard/dist/map.schema.json',
    title: "An isard map's description",
    ...(isSchema(pruned) ? pruned : {}),
  });
};

/** Writes it into the package and the docs site */
export const writeSchema = (): void => {
  const schema = mapSchema();
  const text = `${JSON.stringify(schema, null, 2)}\n`;

  OUTPUTS.forEach((path) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  });
  console.log(
    `map.schema.json: ${Object.keys(isSchema(schema.definitions) ? schema.definitions : {}).length} definitions`,
  );
};

if (import.meta.main) writeSchema();
