/**
 * A WFS followed as the camera moves (`GeoMap.followWfs`): the features of the tiles in view requested box by box,
 * at one level, as iTowns' `WFSSource` does, cached, the requests of tiles left behind cancelled, and handed to a
 * feature layer as they arrive (one feature once, by its id, where it crosses tiles).
 */
import type { Feature, FeatureCollection, FeatureData, Properties } from '../layers/features.ts';
import { fetchOk } from '../util/fetch.ts';
import { latitude, longitude } from '../util/geo.ts';
import { withHeaders } from '../util/requests.ts';

/** A WFS followed (`GeoMap.followWfs`) */
export interface FollowWfsOptions {
  /** The feature type (`BDTOPO_V3:batiment`) */
  typeName: string;
  /** The service (WFS 2.0, GeoJSON output); default the Géoplateforme's */
  url?: string;
  /** The level of the tiles asked for, each a box (default 15: some 1.2 km at the latitude of Paris). The tiles of the
   * view at that level within three times the distance from the camera to the view's center */
  zoom?: number;
  /** Features a tile at most (default 5000) */
  count?: number;
  /** The CRS of the features asked for (default EPSG:4326; another is reprojected by the layer) */
  srsName?: string;
  /** Other parameters of the request (`CQL_FILTER`, `PROPERTYNAME`…) */
  params?: Record<string, string>;
  /** Tiles kept loaded out of view, the least recently seen dropped first (default 64) */
  kept?: number;
}

/** A WFS followed: its features drawn so far; `stop` lets the layer be (its data stays) */
export interface FollowedWfs<P = Properties> {
  readonly data: FeatureCollection<P>;
  /** Tiles requested and not answered yet */
  readonly pending: number;
  stop(): void;
}

/** What a layer takes: new data */
export interface FeatureDataLayer<P> {
  setData(data: FeatureData<P>): void;
}

/** What following needs of the map */
export interface FollowHost {
  /** The tiles of the view at `zoom` (z, x, y), the nearest first */
  tilesInView(zoom: number): [number, number, number][];
  /** Calls `listener` when the view may show other tiles: a move ended, a new size, the map idle (its first frames
   * drawn at its size) */
  onViewChange(listener: () => void): () => void;
}

const GEOPLATEFORME_WFS = 'https://data.geopf.fr/wfs/ows';
/** How far the tiles are asked for, in distances from the camera to the view's center: the same whatever the map's
 * quality (a box asked for far off fills the server and the layer for little seen) */
export const FOLLOW_REACH = 3;
/** Tiles asked at most for a view: the nearest (a view to the horizon has hundreds) */
const MAX_TILES = 48;
/** Milliseconds the arrivals are gathered before the layer's data is set again */
const SET_DATA_MS = 150;

/** A GeoJSON collection, its properties the service's (unchecked, as any GeoJSON) */
const isCollection = <P>(value: unknown): value is FeatureCollection<P> =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

/** Follows a WFS into `layer` (see `GeoMap.followWfs`) */
export const followWfs = <P = Properties>(
  host: FollowHost,
  layer: FeatureDataLayer<P>,
  options: FollowWfsOptions,
): FollowedWfs<P> => {
  const { typeName, url = GEOPLATEFORME_WFS, zoom = 15, count = 5000, srsName, params = {}, kept = 64 } = options;
  /** Tiles loaded, in the order last seen (a Map keeps its insertion order) */
  const loaded = new Map<string, Feature<P>[]>();
  const requests = new Map<string, AbortController>();
  let wanted: string[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  let data: FeatureCollection<P> = { type: 'FeatureCollection', features: [] };

  /** The features of the tiles in view, one feature once (by id), handed to the layer */
  const publish = () => {
    timer = undefined;
    if (stopped) return;

    const seen = new Set<unknown>();
    const features = wanted
      .flatMap((k) => loaded.get(k) ?? [])
      .filter((f) => f.id === undefined || (!seen.has(f.id) && seen.add(f.id) !== undefined));

    data = { type: 'FeatureCollection', features };
    if (srsName !== undefined) data.crs = { type: 'name', properties: { name: srsName } };
    layer.setData(data);
  };
  const publishSoon = () => {
    timer ??= setTimeout(publish, SET_DATA_MS);
  };
  const request = async (key: string, [z, x, y]: [number, number, number]) => {
    const n = 2 ** z;
    const [west, east] = [longitude(x / n), longitude((x + 1) / n)];
    const [north, south] = [latitude(y / n), latitude((y + 1) / n)];
    const query = new URL(url);
    const controller = new AbortController();

    query.search = new URLSearchParams({
      SERVICE: 'WFS',
      VERSION: '2.0.0',
      REQUEST: 'GetFeature',
      TYPENAMES: typeName,
      OUTPUTFORMAT: 'application/json',
      SRSNAME: srsName ?? 'EPSG:4326',
      // WFS 2.0 in EPSG:4326: latitude first
      BBOX: `${south},${west},${north},${east},urn:ogc:def:crs:EPSG::4326`,
      COUNT: String(count),
      ...params,
    }).toString();
    requests.set(key, controller);
    try {
      const response = await fetchOk(query, withHeaders(query, { signal: controller.signal }));
      const json: unknown = await response.json();

      if (isCollection<P>(json)) {
        loaded.set(key, json.features);
        publishSoon();
      }
    } catch {
      // Aborted (left behind) or failed: asked again when the view comes back to it
    } finally {
      if (requests.get(key) === controller) requests.delete(key);
    }
  };
  const update = () => {
    if (stopped) return;

    const tiles = host.tilesInView(zoom).slice(0, MAX_TILES);
    const next = tiles.map(([z, x, y]) => `${z}/${x}/${y}`);
    const keys = new Set(next);

    // The same tiles (an idle map, a size alike): nothing to ask, the layer left as it is
    if (next.length === wanted.length && wanted.every((k) => keys.has(k))) return;
    wanted = next;

    // Left behind: their requests cancelled; the tiles seen again first in the order kept, the oldest dropped
    requests.forEach((controller, key) => {
      if (!keys.has(key)) {
        controller.abort();
        requests.delete(key);
      }
    });
    wanted.forEach((key) => {
      const features = loaded.get(key);

      if (features) {
        loaded.delete(key);
        loaded.set(key, features);
      }
    });
    [...loaded.keys()].slice(0, Math.max(0, loaded.size - Math.max(kept, wanted.length))).forEach((key) => {
      loaded.delete(key);
    });
    tiles.forEach((tile, i) => {
      const key = wanted[i] ?? '';

      if (!loaded.has(key) && !requests.has(key)) void request(key, tile);
    });
    publishSoon();
  };
  const off = host.onViewChange(update);

  update();

  return {
    get data() {
      return data;
    },
    get pending() {
      return requests.size;
    },
    stop() {
      stopped = true;
      off();
      if (timer !== undefined) clearTimeout(timer);
      requests.forEach((controller) => {
        controller.abort();
      });
      requests.clear();
    },
  };
};
