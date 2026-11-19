/** A layer described by its type and options, as an application's configuration gives it, and the map adding it. */

import type { GeoPackageOptions } from '../cartography/geopackage.ts';
import type { NitfOptions } from '../cartography/nitflayer.ts';
import type { MbtilesOptions, PmtilesOptions } from '../cartography/pmtileslayer.ts';
import type { RasterLayer } from '../cartography/raster.ts';
import type { SymbolOptions } from '../cartography/symbols.ts';
import type { VectorTiles } from '../cartography/vectortiles.ts';
import type { ExtrusionOptions } from '../city/extrusions.ts';
import type { ModelOptions } from '../city/models.ts';
import type { TreeOptions } from '../city/trees.ts';
import type { VolumeOptions } from '../city/volumes.ts';
import type { CircleOptions, FillOptions, LineOptions } from '../data/features.ts';
import type { PhotoOptions } from '../imagery/photos.ts';
import type { Layer } from '../layers/layers.ts';
import type { ShaderLayerOptions } from '../layers/shader.ts';
import type { PointCloudOptions } from '../lidar/pointclouds.ts';
import type { SplatsOptions } from '../lidar/splats.ts';
import type { GeoMap } from '../map.ts';
import type { GroundOptions } from '../relief/ground.ts';
import type { NetworkOptions, RasterOptions, Tiles3dOptions } from '../types.ts';
import { type FeatureData, isFeatureData } from '../util/geojson.ts';
import type { FlowOptions } from '../weather/flow.ts';

/** A layer by its type and the options of its `add…` method (`GeoMap.add`) */
export type LayerSpec<P = Record<string, unknown>> =
  | ({ type: 'lines' } & LineOptions<P>)
  | ({ type: 'circles' } & CircleOptions<P>)
  | ({ type: 'fills' } & FillOptions<P>)
  | ({ type: 'volumes' } & VolumeOptions<P>)
  | ({ type: 'symbols' } & SymbolOptions<P>)
  | ({ type: 'extrusions' } & ExtrusionOptions<P>)
  | ({ type: 'raster' } & RasterOptions)
  | ({ type: 'ground' } & GroundOptions)
  | ({ type: 'shader' } & ShaderLayerOptions)
  | ({ type: 'network' } & NetworkOptions)
  | ({ type: 'tiles3d' } & Tiles3dOptions)
  | ({ type: 'pointcloud' } & PointCloudOptions)
  | ({ type: 'models' } & ModelOptions)
  | ({ type: 'trees' } & TreeOptions<P>)
  | ({ type: 'flow' } & FlowOptions)
  | ({ type: 'splats' } & SplatsOptions);

/** The layers read from a file or a server before they are added: `map.load` waits for them (`addPmtiles`,
 * `addMbtiles`, `addGeoPackage`, `addNitf`, `addPhoto`) */
export type LoadedLayerSpec =
  | ({ type: 'pmtiles' } & PmtilesOptions)
  | ({ type: 'mbtiles' } & MbtilesOptions)
  | ({ type: 'geopackage' } & GeoPackageOptions)
  | ({ type: 'nitf' } & NitfOptions)
  | ({ type: 'photo' } & PhotoOptions);

/** The types whose `data` are GeoJSON features: given as a URL too in a description */
export type FeatureType = 'lines' | 'circles' | 'fills' | 'volumes' | 'symbols' | 'extrusions';

/** A layer as a description gives it (`GeoMapOptions.layers`, `map.load`): any type; a feature layer's `data` the
 * URL of a GeoJSON file too, downloaded before the layer is added */
export type LayerDescription<P = Record<string, unknown>> =
  | Exclude<LayerSpec<P>, { type: FeatureType }>
  | WithDataUrl<Extract<LayerSpec<P>, { type: FeatureType }>>
  | LoadedLayerSpec;

/** Each type's description, its `data` the URL of a GeoJSON file too */
export type WithDataUrl<S> = S extends { data: unknown } ? Omit<S, 'data'> & { data: S['data'] | string } : S;

/** A layer of a map's description: its description, and the `id` that keeps it across `map.setSpec` (without one, a
 * layer is known by its place and its type) */
export type DescribedLayer<P = Record<string, unknown>> = LayerDescription<P> & { id?: string };

/** What a description gives once loaded: its layer; a PMTiles or MBTiles archive's raster layer or vector tiles; a
 * GeoPackage's or a NITF file's raster layers */
export type Loaded = Layer | RasterLayer | VectorTiles | RasterLayer[];

/** Adds the layer a description gives with the `add…` method of its type; an unknown type throws */
export const addSpec = <P = Record<string, unknown>>(map: GeoMap, spec: LayerSpec<P>): Layer => {
  switch (spec.type) {
    case 'lines':
      return map.addLines<P>(spec);
    case 'circles':
      return map.addCircles<P>(spec);
    case 'fills':
      return map.addFills<P>(spec);
    case 'volumes':
      return map.addVolumes<P>(spec);
    case 'symbols':
      return map.addSymbols<P>(spec);
    case 'extrusions':
      return map.addExtrusions<P>(spec);
    case 'raster':
      return map.addRaster(spec);
    case 'ground':
      return map.addGround(spec);
    case 'shader':
      return map.addShaderLayer(spec);
    case 'network':
      return map.addNetwork(spec);
    case 'tiles3d':
      return map.addTiles3d(spec);
    case 'pointcloud':
      return map.addPointCloud(spec);
    case 'models':
      return map.addModels(spec);
    case 'trees':
      return map.addTrees<P>(spec);
    case 'flow':
      return map.addFlow(spec);
    case 'splats':
      return map.addSplats(spec);
    default: {
      // Only from an application's configuration, untyped: the cases above cover every type
      const { type }: { type?: unknown } = spec;

      throw new Error(`isard: no layer of type ${String(type)}`);
    }
  }
};

/** Whether a description is ready to add as it is: no data, or its data in place, not a URL */
const inPlace = (spec: LayerDescription): spec is LayerSpec => !('data' in spec) || typeof spec.data !== 'string';

const FEATURE_TYPES: ReadonlySet<string> = new Set<FeatureType>([
  'lines',
  'circles',
  'fills',
  'volumes',
  'symbols',
  'extrusions',
]);

/** Whether a description is a feature layer's whose data is a URL */
const byUrl = (spec: LayerDescription): spec is Extract<LayerDescription, { type: FeatureType }> & { data: string } =>
  FEATURE_TYPES.has(spec.type) && 'data' in spec && typeof spec.data === 'string';

/** A GeoJSON file's features, checked */
export const download = async (url: string): Promise<FeatureData> => {
  const response = await fetch(url);

  if (!response.ok) throw new Error(`isard: ${url} answered ${response.status}`);

  const data: unknown = await response.json();

  if (!isFeatureData(data)) throw new Error(`isard: ${url} holds no GeoJSON features`);

  return data;
};

/** The GeoJSON files a description reads, each downloaded once whatever the layers reading it (a city's communes as
 * fills and as outlines: one download, the same features) */
export type Downloads = Map<string, Promise<FeatureData>>;

/** A file's features, downloaded once for all the layers of `downloads` reading it */
export const downloaded = (url: string, downloads: Downloads): Promise<FeatureData> => {
  const known = downloads.get(url);

  if (known) return known;

  const data = download(url);

  downloads.set(url, data);

  return data;
};

/** Adds the layer a description gives, once what it reads is there: a feature layer's data downloaded from its URL
 * (once for the layers sharing `downloads`), an archive or a file read (`addPmtiles`…); the other types as `addSpec`
 * adds them */
export const loadSpec = async (
  map: GeoMap,
  spec: LayerDescription,
  downloads: Downloads = new Map(),
): Promise<Loaded> => {
  switch (spec.type) {
    case 'pmtiles':
      return map.addPmtiles(spec);
    case 'mbtiles':
      return map.addMbtiles(spec);
    case 'geopackage':
      return map.addGeoPackage(spec);
    case 'nitf':
      return map.addNitf(spec);
    case 'photo':
      return map.addPhoto(spec);
    default: {
      if (inPlace(spec)) return addSpec(map, spec);

      // Not in place: its data is a URL
      const data = await downloaded(byUrl(spec) ? spec.data : '', downloads);

      // The same description, its data downloaded: what `addSpec` takes (the type cannot follow `data` through the
      // conditional type of the URL's case)
      return addSpec(map, { ...spec, data } as LayerSpec);
    }
  }
};

/** Adds the layers a description lists, in its order (the first under the others): their data downloaded all at once
 * first, a file read by several of them once, then each added, an archive's or a file's waited for in turn */
export const loadAll = async (map: GeoMap, specs: readonly LayerDescription[]): Promise<Loaded[]> => {
  const downloads: Downloads = new Map();
  const ready = await Promise.all(
    specs.map(async (spec) => (byUrl(spec) ? { ...spec, data: await downloaded(spec.data, downloads) } : spec)),
  );
  const loaded: Loaded[] = [];

  for (const spec of ready) loaded.push(await loadSpec(map, spec));

  return loaded;
};
