/**
 * The services module (`bindings/services` on `crates/domain/services`): it writes the requests of geocoding, routes,
 * altitudes and catalogs and reads their answers; the page downloads them in between, with its own `fetch` and request
 * rules (`answers`). Fetched from its file and compiled as it streams the first time a service is asked, or before:
 * when a search box is focused, or at idle once its map has drawn (`prepareServices`). A page that asks none never
 * loads it. The SDK's functions over it are generated (`generated/services/services.ts`); the features asked page by
 * page (a WFS, OGC API - Features) gathered here into one collection (`featureCollection`).
 */

import { assetUrl } from '../engine-loader.ts';
import type * as Services from '../generated/wasm/isard_services.js';
import { compileModule } from '../util/compile.ts';
import { httpError, request } from '../util/fetch.ts';
import type { Feature, FeatureCollection, Properties } from '../util/geojson.ts';
import { whenPageIdle } from '../util/when-page-idle.ts';

/** Where the module is (`setServicesUrl`), and the module once loaded or being loaded */
const state: { url?: string | URL; loading?: Promise<typeof Services> | undefined; ready?: typeof Services } = {};

/** Where the module is loaded from: a map's assets (`assetsUrl`, set by `GeoMap`), else beside the package */
export const setServicesUrl = (url: string | URL): void => {
  state.url = url;
};

/** @internal Where the module is loaded from now */
export const servicesModuleUrl = (): string | URL => state.url ?? assetUrl('isard_services_bg.wasm', undefined);

/** The module if it is ready, without waiting: a service's call then pays no promise to reach it */
export const servicesReady = (): typeof Services | undefined => state.ready;

/** The module ready: fetched and compiled the first time, again after a failure (a network error, a wrong URL) */
export const servicesModule = (): Promise<typeof Services> => {
  state.loading ??= Promise.all([
    compileModule(servicesModuleUrl(), 'the services module'),
    import('../generated/wasm/isard_services.js'),
  ]).then(
    ([module, services]) => {
      services.initSync({ module });
      state.ready = services;

      return services;
    },
    (error: unknown) => {
      state.loading = undefined;
      throw error;
    },
  );

  return state.loading;
};

/** A completion read once, small, with every kind of value an answer holds: what a geocoding runs in the module */
const WARM_COMPLETION = new TextEncoder().encode(
  '{"status":"OK","results":[{"x":2.5,"y":48,"country":"StreetAddress","city":"Paris","kind":"street","metropole":true,"fulltext":"Rue é, 75001 Paris","classification":7,"poiType":["a"],"o":{"n":null}}]}',
);

/** The module loaded when the page is idle (`whenPageIdle`), so that a search box's
 * first suggestion finds it ready: the box calls it once its map has drawn, and as it is focused. Each function of a
 * module is compiled by the engine at its first call (V8's and JavaScriptCore's lazy compilation): a geocoding run
 * once on a tiny answer, there too, so that the first suggestion pays none of it. A failure is reported by the first
 * service asked */
export const prepareServices = (): void => {
  whenPageIdle(() => {
    if (state.ready) return;
    servicesModule().then(
      (services) => {
        services.geoplateformeGeocodeUrls('warm', 1);
        services.readGeocode(WARM_COMPLETION);
        services.readTexts();
      },
      () => undefined,
    );
  });
};

/** The body of one of the module's requests, downloaded by the page (its request rules, `signal`): undefined where
 * there is nothing (204, 404, 410), an error `isard: <url>: HTTP <status>` for another failure */
export const answer = async (url: string, signal: AbortSignal | undefined): Promise<Uint8Array | undefined> => {
  const response = await request(url, signal ? { signal } : undefined);

  if (response.status === 204 || response.status === 404 || response.status === 410) return undefined;
  if (!response.ok) throw httpError(url, response.status);

  return new Uint8Array(await response.arrayBuffer());
};

/** The bodies of several requests, asked together */
export const answers = (urls: string[], signal: AbortSignal | undefined): Promise<(Uint8Array | undefined)[]> =>
  Promise.all(urls.map((url) => answer(url, signal)));

export type { FeatureCollection, Properties };

/** A step of a service of features asked page by page: the next pages, asked together, and the state their reads take
 * again; or how their features are gathered (`featureCollection`) */
export type Pages = { ask: string[]; carry: string } | { done: { unique: boolean; count: number; crs?: string } };

const utf8 = new TextDecoder();

/** A page of features as the server answered it, and the URL it was asked at */
export interface Page {
  url: string;
  body: Uint8Array;
}

const featuresOf = <P>({ url, body }: Page): Feature<P>[] => {
  try {
    const { features } = JSON.parse(utf8.decode(body)) as { features: Feature<P>[] };

    if (Array.isArray(features)) return features;
  } catch {
    // Not JSON (a WFS's XML exception): said below, with the page's URL
  }
  throw new Error(`isard: ${url}: not a GeoJSON feature collection`);
};

/** The features of the pages read, gathered: `count` at most, each feature once by its id where pages may overlap
 * (`unique`: a WFS's, where the server's order shifts), the collection naming `crs` (a CRS the layers reproject) */
export const featureCollection = <P = Properties>(
  pages: Page[],
  { unique, count, crs }: { unique: boolean; count: number; crs?: string },
): FeatureCollection<P> => {
  const seen = new Set<unknown>();
  const features = pages
    .flatMap((page) => featuresOf<P>(page))
    .filter((f) => !unique || f.id === undefined || (!seen.has(f.id) && seen.add(f.id) !== undefined))
    .slice(0, count);

  return {
    type: 'FeatureCollection',
    features,
    ...(crs === undefined ? {} : { crs: { type: 'name', properties: { name: crs } } }),
  };
};
