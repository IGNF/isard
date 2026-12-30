/**
 * The package's entry, `packages/typescript/src/index.ts`: every name the generated files export (`*.api.ts`: the
 * classes of the layers, their options and styles, the declared types, the modules' functions), and the hand-written
 * web host's public names (`index.hand-written.ts`: the DOM's controls and overlays, the layers not declared yet). A
 * class or a type declared in Rust is thus public without a line of TypeScript. And the package's other entries
 * (`ENTRIES`: `projections.ts`, `formats.ts`, `geoplateforme.ts`, `military.ts`), each from the declarations that name
 * it (`entry = "projections"`).
 *
 * What a generated file exports for the SDK's own use stays out: a declaration whose documentation starts with
 * `@internal` (its Rust declaration says `internal`), a generated base class, the files of the other entries
 * (`isard/military`, `isard/element`). The public surface is frozen by
 * `tests/fixtures/public-surface.json`: a name that becomes public shows there.
 */

import type { Context, Output, Target } from 'wasm-facade';
import { type Api, camel, type Declared, HEADER, joined, text } from '../model.ts';
import { embeddedModules } from './embedded.ts';
import { services } from './services.ts';
import { typescript } from './typescript.ts';

const SOURCES = 'packages/typescript/src';
const PATH = `${SOURCES}/index.ts`;

/** The package's documentation, shown by the editors and at the top of its declarations */
const ABOUT = [
  '/**',
  ' * isard: a WebGPU map engine for large, interactive data layers, labels and 3D Tiles.',
  ' *',
  ' * ```ts',
  " * import { GeoMap } from 'isard';",
  " * import { Marker, NavigationControl, Popup } from 'isard/ui';",
  ' * const map = await GeoMap.create(container, { center: [2.4246, 48.8457], zoom: 13 });',
  ' * const network = map.addNetwork({ nodes, edges, max: 1800, contour: 300 });',
  " * map.on('hover', ({ lonLat }) => lonLat && network.setValues(travelTimes(lonLat)));",
  " * map.addTiles3d({ url: 'https://…/tileset.json' });",
  ' * map.addControl(new NavigationControl());',
  " * new Marker().setLonLat([2.4246, 48.8457]).setPopup(new Popup({ offset: [0, -34] }).setText('Here')).addTo(map);",
  ' * ```',
  ' */',
];

/** The generated files this entry leaves to another one, or to the SDK itself */
const OTHER_ENTRIES = [
  /^defense\//,
  /^element\.api\.ts$/,
  /^map\.api\.ts$/,
  /^map\/live-options\.api\.ts$/,
  /^cartography\/vectortiles\/styles\.api\.ts$/,
];

/**
 * The package's other entries (`isard/projections`…), each a file beside `index.ts`: its documentation, the generated
 * files it takes whole (`files`), and the names whose Rust declaration says `entry = "<its name>"`; then its
 * hand-written part (`<entry>.hand-written.ts`)
 */
const ENTRIES: Record<string, { about: string[]; files?: RegExp }> = {
  projections: {
    about: [
      '/**',
      ' * `isard/projections`: coordinate reference systems (Lambert-93, the CC zones, UTM, or any proj4 converter), GeoJSON',
      ' * reprojected into longitudes and latitudes, and the tile grids of rasters served in another projection.',
      ' *',
      ' * ```ts',
      " * import { reproject, wmtsGrid } from 'isard/projections';",
      " * map.addFills({ data: reproject(parcels, 'EPSG:2154') });",
      " * map.addRaster({ url, grid: await wmtsGrid(capabilitiesUrl, 'PLANIGNV2.L93', { matrixSet: '2154_10cm_6_20' }) });",
      ' * ```',
      ' */',
    ],
  },
  formats: {
    about: [
      '/**',
      " * `isard/formats`: a `.prj`'s CRS (`crsOfWkt`) and a video's KLV metadata (`parseKlv`). The feature layers read their",
      " * files themselves: `map.addLines({ data: { url: 'track.gpx', format: 'gpx' } })` (GeoJSON, KML, GPX, CSV, TopoJSON,",
      " * Shapefile), the models layer its COLLADA and IFC models (`map.addModels({ url, format: 'collada' })`).",
      ' */',
    ],
  },
  geoplateforme: {
    about: [
      "/** `isard/geoplateforme`: the Géoplateforme's data (IGN, France), from the cartography trade, and its services */",
    ],
  },
  military: {
    about: [
      '/**',
      ' * `isard/military` (#266): military symbols and tactical graphics. Points drawn as the standard symbols of their code',
      " * (APP-6, MIL-STD-2525), their images asked of the application's provider (the contract `MilitarySymbolProvider`:",
      ' * a symbol code and a size in, an image and its anchor out); the lines and areas of a plan (boundaries, phase lines,',
      ' * axes of advance, areas) from their code and control points.',
      ' *',
      " * On the web the provider is milsymbol (MIT), the application's (`npm install milsymbol`), handed over by",
      " * `milsymbolProvider`: isard imports none, so it comes from the application's bundle (on a closed network too).",
      ' *',
      " *   import ms from 'milsymbol';",
      ' *',
      " *   import { addMilitarySymbols, addTacticalGraphics, milsymbolProvider, tacticalGraphic } from 'isard/military';",
      ' *',
      ' *   addMilitarySymbols(map, { provider: milsymbolProvider(ms), data: units, sidc: (p) => p.sidc });',
      " *   addTacticalGraphics(map, tacticalGraphic('10032500211101000000', [[5.6, 45.1], [5.8, 45.3]]));",
      ' */',
    ],
    files: /^defense\//,
  },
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

/** An entry's file: what the generated files export of its names, then its hand-written part */
export const entryFile = (api: Api, entry: string, generated: Output[]): string => {
  const { about, files } = ENTRIES[entry] ?? { about: [] };
  const tagged = new Set(api.items.filter((item) => item.api.entry === entry).flatMap(namesOf));

  return joined([
    `// ${HEADER}`,
    ...about,
    '',
    ...generatedFiles(generated).flatMap(({ file, text: written }) =>
      exportsOf(
        file,
        publicNames(written).filter((e) => files?.test(file) || tagged.has(e.name)),
      ),
    ),
    `export * from './${entry}.hand-written.ts';`,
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

/** The generated files of the SDK's sources, by their path under them, in order */
const generatedFiles = (generated: Output[]): { file: string; text: string }[] =>
  generated
    .filter((o) => o.path.startsWith(`${SOURCES}/`) && o.path.endsWith('.api.ts'))
    .map((o) => ({ file: o.path.slice(SOURCES.length + 1), text: o.text }))
    .sort((a, b) => (a.file < b.file ? -1 : 1));

export const indexFile = (generated: Output[]): string =>
  joined([
    `// ${HEADER}`,
    ...ABOUT,
    '',
    ...generatedFiles(generated)
      .filter(({ file }) => !OTHER_ENTRIES.some((other) => other.test(file)))
      .flatMap(({ file, text: written }) => exportsOf(file, publicNames(written))),
    "export * from './index.hand-written.ts';",
  ]);

export const index: Target = {
  name: 'index',
  outputs: (context: Context): Output[] => {
    const generated = [typescript, embeddedModules, services].flatMap((target) => target.outputs(context));

    return [
      { path: PATH, text: indexFile(generated) },
      ...Object.keys(ENTRIES).map((entry) => ({
        path: `${SOURCES}/${entry}.ts`,
        text: entryFile(context.api, entry, generated),
      })),
    ];
  },
};

export default index;
