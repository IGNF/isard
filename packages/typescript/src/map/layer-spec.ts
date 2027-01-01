/** A layer described by its type and options, as an application's configuration gives it, and the map adding it. */

import type { VectorTiles } from '../cartography/vectortiles.ts';
import type { RasterLayer } from '../generated/cartography/raster.ts';
import { type FeatureLayerType, isFeatureLayerSpec } from '../generated/map/feature-layers.ts';
import { addSpec, type LayerSpec } from '../generated/map/layer-descriptions.ts';
import type { ArchiveOptions, GeoPackageOptions, NitfOptions } from '../generated/types.ts';
import type { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import type { PhotoOptions } from '../types.ts';
import { fetchOk } from '../util/fetch.ts';
import { type FeatureData, isFeatureData } from '../util/geojson.ts';

/** The layers read from a file or a server before they are added: `map.load` waits for them (`addPmtiles`,
 * `addMbtiles`, `addGeoPackage`, `addNitf`, `addPhoto`) */
export type LoadedLayerSpec =
  | ({ type: 'pmtiles' } & ArchiveOptions)
  | ({ type: 'mbtiles' } & ArchiveOptions)
  | ({ type: 'geopackage' } & GeoPackageOptions)
  | ({ type: 'nitf' } & NitfOptions)
  | ({ type: 'photo' } & PhotoOptions);

/** The types whose `data` are GeoJSON features (the feature layers'): given as a URL too in a description */
export type FeatureType = FeatureLayerType;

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

/** How the map reads each layer of a file or a server */
const LOADERS: {
  [T in LoadedLayerSpec['type']]: (map: GeoMap, spec: Extract<LoadedLayerSpec, { type: T }>) => Promise<Loaded>;
} = {
  pmtiles: (map, spec) => map.addPmtiles(spec),
  mbtiles: (map, spec) => map.addMbtiles(spec),
  geopackage: (map, spec) => map.addGeoPackage(spec),
  nitf: (map, spec) => map.addNitf(spec),
  photo: (map, spec) => map.addPhoto(spec),
};

/** Whether a description's layer is read from a file or a server before it is added */
export const isLoadedSpec = (spec: LayerDescription): spec is LoadedLayerSpec => Object.hasOwn(LOADERS, spec.type);

/** Whether a description is ready to add as it is: no data, or its data in place, not a URL */
const inPlace = (spec: LayerDescription): spec is LayerSpec => !('data' in spec) || typeof spec.data !== 'string';

/** Whether a description is a feature layer's whose data is a URL */
const byUrl = (spec: LayerDescription): spec is Extract<LayerDescription, { type: FeatureType }> & { data: string } =>
  isFeatureLayerSpec(spec) && 'data' in spec && typeof spec.data === 'string';

/** The URL of the GeoJSON file a description reads its data from, if it does */
export const dataUrl = (spec: LayerDescription): string | undefined => (byUrl(spec) ? spec.data : undefined);

/** A GeoJSON file's features, checked; given up when `signal` aborts */
export const download = async (url: string, signal?: AbortSignal): Promise<FeatureData> => {
  const response = await fetchOk(url, signal ? { signal } : {});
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
  // Each type's own loader: the compiler does not follow the type from the table to the description
  if (isLoadedSpec(spec)) return LOADERS[spec.type](map, spec as never);
  if (inPlace(spec)) return addSpec(map, spec);
  // Not in place: its data is a URL. The types refuse it for the other layers, a JSON file does not
  if (!byUrl(spec)) throw new Error(`isard: the data of a ${spec.type} layer is given in place, not as a URL`);

  const data = await downloaded(spec.data, downloads);

  // The same description, its data downloaded: what `addSpec` takes (the type cannot follow `data` through the
  // conditional type of the URL's case)
  return addSpec(map, { ...spec, data } as LayerSpec);
};

/** Adds the layers a description lists, in its order (the first under the others): their data downloaded all at once
 * first, a file read by several of them once, then each added, an archive's or a file's waited for in turn */
export const loadAll = async (
  map: GeoMap,
  specs: readonly LayerDescription[],
  failed: (error: unknown, place: number) => void,
): Promise<(Loaded | undefined)[]> => {
  const downloads: Downloads = new Map();
  const loaded: (Loaded | undefined)[] = [];

  // All asked at once; one that fails is told below, at its layer's place
  specs.forEach((spec) => {
    if (byUrl(spec)) downloaded(spec.data, downloads).catch(() => undefined);
  });
  for (const [place, spec] of specs.entries()) {
    try {
      loaded.push(await loadSpec(map, spec, downloads));
    } catch (error) {
      failed(error, place);
      loaded.push(undefined);
    }
  }

  return loaded;
};
