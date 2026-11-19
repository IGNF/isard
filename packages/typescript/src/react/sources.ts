/**
 * What a component loads, declared rather than written as an effect: `useSource(wfs(typeName, box))` gives the
 * Géoplateforme's features once fetched (undefined before), to give to a `<Layer>`'s `data`; `geojson(url)`,
 * `gpx(url)`, `shapefile(url)`, `collada(url)`, `windGrids(url)` the same, `useLoaded(key, load)` anything else. Loaded again only when
 * the source changes (its key), given up when the component goes; React's strict mode, mounting twice, loads once what
 * it keeps. A source is plain data compared by its key: written inline at each render, it loads nothing again.
 */

import { useEffect, useRef, useState } from 'react';
import type { OgcFeaturesOptions } from '../cartography/ogcapi.ts';
import type { FeatureCollection, Properties } from '../data/features.ts';
import type { GeoMap } from '../map.ts';
import { request } from '../util/fetch.ts';
import type { TimedField } from '../weather/flow.ts';
import type * as Grids from '../weather/grids.ts';
import { useMap } from './context.ts';

/** Something a component loads: `$source` tells two sources apart (the same key, the same thing loaded), `load` loads
 * it, given up when `signal` aborts; `map` the map it needs (loaded inside an `<IsardMap>` then, once the map is there) */
export interface Source<T> {
  readonly $source: string;
  readonly map?: true;
  load(signal: AbortSignal, map: GeoMap | undefined): Promise<T>;
}

/** A source of its own: `key` the same for the same thing loaded (its URL and options, say) */
export const source = <T>(key: string, load: (signal: AbortSignal) => Promise<T>): Source<T> => ({
  $source: key,
  load,
});

/** A GeoJSON file */
export const geojson = <P = Properties>(url: string): Source<FeatureCollection<P>> =>
  source(`geojson:${url}`, async (signal) => {
    const response = await request(url, { signal });

    if (!response.ok) throw new Error(`${url}: ${response.status}`);

    return response.json();
  });

/** A Shapefile's features (`loadShapefile`): its zip, or its `.shp` with its parts beside it, reprojected from its
 * `.prj` */
export const shapefile = <P = Properties>(url: string): Source<FeatureCollection<P>> =>
  source(`shapefile:${url}`, async (signal) => {
    const { loadShapefile } = await import('../data/shapefile.ts');

    signal.throwIfAborted();

    return loadShapefile<P>(url);
  });

/** A GPX file's tracks, routes and waypoints (`parseGpx`) */
export const gpx = <P = Properties>(url: string): Source<FeatureCollection<P>> =>
  source(`gpx:${url}`, async (signal) => {
    const [{ parseGpx }, response] = await Promise.all([import('../data/gpx.ts'), request(url, { signal })]);

    if (!response.ok) throw new Error(`${url}: ${response.status}`);

    return parseGpx<P>(await response.text());
  });

/** The Géoplateforme's features of a type in a box (`geoplateformeWfs`) */
export const wfs = <P = Properties>(
  typeName: string,
  box: [west: number, south: number, east: number, north: number],
  options: { count?: number; srsName?: string } = {},
): Source<FeatureCollection<P>> =>
  source(`wfs:${JSON.stringify([typeName, box, options])}`, async (signal) => {
    const { geoplateformeWfs } = await import('../cartography/geoplateforme.ts');

    return geoplateformeWfs<P>(typeName, box, { ...options, signal });
  });

/** The features of a collection of an OGC API - Features service (`ogcFeatures`): by box, by a CQL2 filter */
export const ogcFeatures = <P = Properties>(
  url: string,
  collection: string,
  options: Omit<OgcFeaturesOptions, 'signal'> = {},
): Source<FeatureCollection<P>> =>
  source(`ogcFeatures:${JSON.stringify([url, collection, options])}`, async (signal) => {
    const { ogcFeatures: load } = await import('../cartography/ogcapi.ts');

    return load<P>(url, collection, { ...options, signal });
  });

/** A COLLADA model read into a glTF binary (`loadCollada`): a models layer's `data` */
export const collada = (url: string): Source<Uint8Array<ArrayBuffer>> =>
  source(`collada:${url}`, async (signal) => {
    const { loadCollada } = await import('../city/collada.ts');

    return loadCollada(url, { signal });
  });

/** The wind of a GRIB2 or NetCDF file (`map.readGrids`, `windFields`): a flow layer's `fields`, read by the map's
 * workers (inside an `<IsardMap>`) */
export const windGrids = (url: string, options: Parameters<typeof Grids.windFields>[1] = {}): Source<TimedField[]> => ({
  $source: `wind:${url}:${JSON.stringify(options)}`,
  map: true,
  load: async (_, map) => {
    if (!map) throw new Error('windGrids: no map');

    const { windFields } = await import('../weather/grids.ts');

    return windFields(await map.readGrids(url), options);
  },
});

/**
 * What `load` gives, once loaded (undefined before, or when it failed: `onError`). Loaded again when `key` changes (a
 * string, or an object compared by identity: `useStableOptions`'), given up when the component goes (its signal
 * aborted), what it gave let go then by `dispose`; nothing loaded while `key` is undefined
 */
export const useLoaded = <T>(
  key: unknown,
  load: (signal: AbortSignal) => Promise<T>,
  { onError = console.error, dispose }: { onError?: (error: unknown) => void; dispose?: (value: T) => void } = {},
): T | undefined => {
  const [loaded, setLoaded] = useState<{ key: unknown; value: T }>();
  // Read when the key changes only: inline functions at each render load nothing again
  const latest = useRef({ load, onError, dispose });

  latest.current = { load, onError, dispose };
  // Loading while mounted and the key the same; a strict mode's first mount aborted, what it gave let go
  useEffect(() => {
    if (key === undefined) return;

    const controller = new AbortController();
    const kept: { value?: T } = {};
    const { load, onError, dispose } = latest.current;

    load(controller.signal).then(
      (value) => {
        if (controller.signal.aborted) {
          dispose?.(value);

          return;
        }
        kept.value = value;
        setLoaded({ key, value });
      },
      (error: unknown) => {
        if (!controller.signal.aborted) onError(error);
      },
    );

    return () => {
      controller.abort();
      if (kept.value !== undefined) dispose?.(kept.value);
    };
  }, [key]);

  return loaded && loaded.key === key ? loaded.value : undefined;
};

/** What a source loads, once loaded (undefined before; none without a source). A source needing the map takes the one
 * around, or `map` (outside an `<IsardMap>`: the one its `onLoad` gave); a failure given to `onError` */
export const useSource = <T>(
  source: Source<T> | undefined,
  options: { map?: GeoMap | undefined; onError?: (error: unknown) => void } = {},
): T | undefined => {
  const around = useMap();
  const map = options.map ?? around;

  // A source needing the map waits for it
  return useLoaded(
    source && (!source.map || map) ? source.$source : undefined,
    (signal) => source?.load(signal, map) ?? Promise.reject(new Error('no source')),
    options.onError ? { onError: options.onError } : {},
  );
};

/** Calls `listener` once with each value loaded (the listener may change at each render) */
export const useLoadedEvent = <T>(value: T | undefined, listener: ((value: T) => void) | undefined): void => {
  const latest = useRef(listener);

  latest.current = listener;
  useEffect(() => {
    if (value !== undefined) latest.current?.(value);
  }, [value]);
};
