/**
 * The package's entry, `packages/typescript/src/index.ts`: every name the generated files export (`*.api.ts`: the
 * classes of the layers, their options and styles, the declared types, the modules' functions), and the hand-written
 * web host's public names (`index.hand-written.ts`: the DOM's controls and overlays, the layers not declared yet). A
 * class or a type declared in Rust is thus public without a line of TypeScript.
 *
 * What a generated file exports for the SDK's own use stays out: a declaration whose documentation starts with
 * `@internal`, the files of the other entries (`isard/military`, `isard/element`), and, until their declarations say
 * `internal` themselves, the names of `KEPT_OUT`. The public surface is frozen by
 * `tests/fixtures/public-surface.json`: a name leaving `KEPT_OUT` shows there.
 */

import type { Context, Output, Target } from 'wasm-facade';
import { HEADER, joined } from '../model.ts';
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
 * Names the generated files export for the SDK or for another entry (`isard/projections`) without saying `@internal`:
 * each one leaves this list when its Rust declaration says `internal`, or when it is made public on purpose.
 */
const KEPT_OUT: Record<string, string[]> = {
  'cartography/symbols.api.ts': ['symbolStyle'],
  'cartography/vectors.api.ts': ['VectorLayerCompanionsApi'],
  'city/extrusions.api.ts': ['extrusionStyle'],
  'city/volumes.api.ts': ['volumeStyle'],
  'data/features.api.ts': ['FEATURE_DEFAULTS', 'circleStyle', 'fillStyle', 'lineStyle'],
  'geodesy/geodesy.api.ts': [
    'WktRead',
    'areaOfUse',
    'coordinatesText',
    'epsgCode',
    'gridNorthOf',
    'isBuiltInCrs',
    'isGeographic',
    'isKnownCrs',
    'mgrsCoordinatesText',
    'readProj4',
    'readWkt',
    'utmCoordinatesText',
    'forwardMany',
    'inverseMany',
    'gridNorth',
  ],
  'imagery/module.api.ts': [
    'CameraCalibration',
    'CameraDistortion',
    'GridPanorama',
    'PanoramaOrientations',
    'panoramaAhead',
    'panoramaEyeHeight',
    'panoramaNearest',
    'panoramaPhotoCamera',
    'panoramasToTrueNorth',
    'readPanoramaCalibrations',
    'readPanoramaOrientations',
  ],
  'map/feature-layers.api.ts': [
    'FeatureLayerType',
    'FeatureLayerHandles',
    'FEATURE_LAYER_STYLE_KEYS',
    'FEATURE_LAYER_CREATION_KEYS',
    'FEATURE_LAYER_OWN_SETTERS',
    'isFeatureLayerSpec',
    'addFeatureLayer',
  ],
  'map/module.api.ts': [
    'MatrixSetLevels',
    'MinimapCamera',
    'RasterBasemapLook',
    'Rgb',
    'ScaleBarShown',
    'basemapSea',
    'geoplateformeGrid',
    'geoplateformeMatrixSet',
    'geoplateformeWmsTemplate',
    'geoplateformeWmtsTemplate',
    'minimapOutline',
    'minimapView',
    'rasterBasemapLook',
    'rasterBasemapTemplate',
    'renamedBasemap',
    'scaleBar',
    'stepAtOrBefore',
    'stepsAround',
    'sunNight',
    'urlAtTime',
  ],
  'types.api.ts': ['GeoMapSettings', 'ClipVolumeBase', 'GeoMapEvents'],
};

/** The classes only the map makes (`addPanoramas`, `addPhoto`, `addVideo`): exported as the type of their handle */
const HANDLES = ['Panoramas', 'ProjectedImage', 'Video'];

interface Exported {
  name: string;
  /** An interface, a type alias or a handle's class: exported as a type */
  type: boolean;
}

const DECLARATION =
  /(\/\*\*(?:(?!\*\/)[\s\S])*?\*\/\n)?^export (?:declare )?(?:abstract )?(?:async )?(class|interface|type|const|function) (\w+)/gm;

/** What a generated file exports for the applications: its declarations, but those said `@internal` */
export const publicNames = (file: string, text: string): Exported[] =>
  [...text.matchAll(DECLARATION)]
    .filter(([, doc]) => !doc?.startsWith('/** @internal'))
    .map(([, , kind, name]) => ({
      name: name ?? '',
      type: kind !== 'class' ? kind === 'interface' || kind === 'type' : HANDLES.includes(name ?? ''),
    }))
    .filter((e) => !KEPT_OUT[file]?.includes(e.name));

const exportsOf = (file: string, names: Exported[]): string[] => {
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

export const indexFile = (generated: Output[]): string =>
  joined([
    `// ${HEADER}`,
    ...ABOUT,
    '',
    ...generated
      .filter((o) => o.path.startsWith(`${SOURCES}/`) && o.path.endsWith('.api.ts'))
      .map((o) => ({ file: o.path.slice(SOURCES.length + 1), text: o.text }))
      .filter(({ file }) => !OTHER_ENTRIES.some((other) => other.test(file)))
      .sort((a, b) => (a.file < b.file ? -1 : 1))
      .flatMap(({ file, text }) => exportsOf(file, publicNames(file, text))),
    "export * from './index.hand-written.ts';",
  ]);

export const index: Target = {
  name: 'index',
  outputs: (context: Context): Output[] => [
    {
      path: PATH,
      text: indexFile([typescript, embeddedModules, services].flatMap((target) => target.outputs(context))),
    },
  ],
};

export default index;
