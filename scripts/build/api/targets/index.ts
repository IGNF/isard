/**
 * What the package's entries export of the generated files. `generated/index.ts` names what `isard` does: the classes
 * of the layers, their options and styles, the declared types, the modules' functions. A class or a type declared in
 * Rust is thus public without a line of TypeScript. `projections.api.ts`, `formats.ts`, `geoplateforme.ts` and
 * `military.ts` (`ENTRIES`) do the same for the other entries, from the declarations that name them
 * (`entry = "projections"`). The entries themselves (`packages/typescript/src/index.ts`, `projections.ts`…) are written
 * by hand: their documentation, these names (`export *`), then the web host's.
 *
 * What a generated file exports for the SDK's own use stays out: a declaration whose documentation starts with
 * `@internal` (its Rust declaration says `internal`), a generated base class, the files of the other entries
 * (`isard/military`, `isard/element`). The public surface is frozen by
 * `tests/fixtures/public-surface.json`: a name that becomes public shows there.
 */

import type { Context, Output, Target } from 'wasm-facade';
import { type Api, camel, type Declared, GENERATED, HEADER, joined, text } from '../model.ts';
import { embeddedModules } from './embedded.ts';
import { services } from './services.ts';
import { typescript } from './typescript.ts';

const PATH = `${GENERATED}/index.ts`;

/** The generated files this entry leaves to another one, or to the SDK itself */
const OTHER_ENTRIES = [
  /^defense\//,
  /^element\.ts$/,
  /^map\.ts$/,
  /^map\/live-options\.ts$/,
  /^cartography\/vectortiles\/styles\.ts$/,
];

/**
 * The package's other entries (`isard/projections`…): each takes the names whose Rust declaration says
 * `entry = "<its name>"`, and the generated files it takes whole (`files`)
 */
const ENTRIES: Record<string, { files?: RegExp }> = {
  projections: {},
  formats: {},
  geoplateforme: {},
  military: { files: /^defense\// },
};

/** The names a declaration is written under in TypeScript: a function's (a callback's type), a record's, a class's
 * (with those of what stands for it, `like`), a preset's function and constants */
const namesOf = (declared: Declared): string[] => {
  const { api } = declared;
  const named = text(api.name);

  if (declared.kind === 'function') return [text(api.callback) ?? named ?? declared.export ?? camel(declared.name)];
  if (declared.kind === 'class')
    return [declared.name, ...(text(api.like) ? [`${declared.name}Like`, String(api.like)] : [])];

  const preset = text(api.preset);

  return preset
    ? [preset, ...(declared.fields ?? []).flatMap((field) => text(field.api.constant) ?? [])]
    : [named ?? declared.name];
};

/** What an entry exports of the generated files: the names it takes of each */
export const entryFile = (api: Api, entry: string, generated: Output[]): string => {
  const { files } = ENTRIES[entry] ?? {};
  const tagged = new Set(api.items.filter((item) => item.api.entry === entry).flatMap(namesOf));

  return joined([
    `// ${HEADER}`,
    `/** The generated names \`isard/${entry}\` exports (\`${entry}.ts\`) */`,
    '',
    ...generatedFiles(generated).flatMap(({ file, text: written }) =>
      exportsOf(
        file,
        publicNames(written).filter((e) => files?.test(file) || tagged.has(e.name)),
      ),
    ),
  ]);
};

/** The classes only the map makes (`addEffect`, `addPanoramas`, `addPhoto`, `addVideo`): exported as the type of their handle */
const HANDLES = ['Effect', 'Panoramas', 'ProjectedImage', 'Video'];

interface Exported {
  name: string;
  /** An interface, a type alias or a handle's class: exported as a type */
  type: boolean;
}

const DECLARATION =
  /(\/\*\*(?:(?!\*\/)[\s\S])*?\*\/\n)?^export (?:declare )?(?:abstract )?(?:async )?(class|interface|type|const|function) (\w+)/gm;

/** What a generated file exports for the applications: its declarations, but those said `@internal` and the generated
 * base of a hand-written class (`…Api`: `VectorLayerCompanionsApi`, as `GeoMapApi`; the class itself is the public one) */
export const publicNames = (text: string): Exported[] =>
  [...text.matchAll(DECLARATION)]
    .filter(([, doc, kind, name]) => !doc?.startsWith('/** @internal') && !(kind === 'class' && name?.endsWith('Api')))
    .map(([, , kind, name]) => ({
      name: name ?? '',
      type: kind !== 'class' ? kind === 'interface' || kind === 'type' : HANDLES.includes(name ?? ''),
    }));

export const exportsOf = (file: string, names: Exported[]): string[] => {
  const listed = (type: boolean): string =>
    names
      .filter((e) => e.type === type)
      .map((e) => e.name)
      .sort()
      .join(', ');
  const [types, values] = [listed(true), listed(false)];

  return [
    ...(types ? [`export type { ${types} } from './${file}';`] : []),
    ...(values ? [`export { ${values} } from './${file}';`] : []),
  ];
};

/** The generated files of the SDK, by their path under `generated/`, in order */
const generatedFiles = (generated: Output[]): { file: string; text: string }[] =>
  generated
    .filter((o) => o.path.startsWith(`${GENERATED}/`) && o.path.endsWith('.ts'))
    .map((o) => ({ file: o.path.slice(GENERATED.length + 1), text: o.text }))
    .sort((a, b) => (a.file < b.file ? -1 : 1));

export const indexFile = (generated: Output[]): string =>
  joined([
    `// ${HEADER}`,
    '/** The generated names `isard` exports (`index.ts`) */',
    '',
    ...generatedFiles(generated)
      .filter(({ file }) => !OTHER_ENTRIES.some((other) => other.test(file)))
      .flatMap(({ file, text: written }) => exportsOf(file, publicNames(written))),
  ]);

export const index: Target = {
  name: 'index',
  outputs: (context: Context): Output[] => {
    const generated = [typescript, embeddedModules, services].flatMap((target) => target.outputs(context));

    return [
      { path: PATH, text: indexFile(generated) },
      ...Object.keys(ENTRIES).map((entry) => ({
        path: `${GENERATED}/${entry}.ts`,
        text: entryFile(context.api, entry, generated),
      })),
    ];
  },
};

export default index;
