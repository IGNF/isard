/** The wind through the streets of a vector basemap (`VectorTiles.streetWind`): a flow round its buildings */

import type { BasemapWork } from '../../decoding/basemap/protocol.ts';
import type { StyleLayer } from '../../style/vectorstyle.ts';
import type { FlowField } from '../../types.api.ts';
import { EARTH_METRES, latitude, longitude, mercatorX, mercatorY, RAD } from '../../util/geo.ts';
import type { FlowLayer, FlowOptions } from '../../weather/flow.api.ts';
import type { StreetFlows } from '../../weather/worker/street.ts';
import type { VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { isBuildings, isPolygonLayer } from './style.ts';
import { STREET_ZOOM } from './tiles.ts';

/** Pause before the first square that failed is asked for again (ms) */
const RETRY_FIRST_MS = 1000;

/** Longest pause before a square that failed again and again is asked for again (ms) */
const RETRY_MAX_MS = 30_000;

/** The options of `VectorTiles.streetWind` */
export type StreetWindOptions = Omit<FlowOptions, 'fields' | 'time' | 'clock'> & {
  wind?: [u: number, v: number];
  size?: number;
  cell?: number;
  iterations?: number;
  layers?: (layer: StyleLayer) => boolean;
  minZoom?: number;
};

/** The layer of `VectorTiles.streetWind` */
export type StreetWindLayer = FlowLayer & { setWind(wind: [u: number, v: number]): void; computed: Promise<void> };

export const streetWind = (context: VectorTilesContext, options: StreetWindOptions = {}): StreetWindLayer => {
  const { map } = context;
  const { size = 1200, cell = 4, iterations = 300, layers = isBuildings, minZoom = STREET_ZOOM, ...flow } = options;
  const renderer = context.renderer(isPolygonLayer(layers), []);
  /** No square: a field of no value at the view's center, where no particle is born nor moves (the map idles) */
  const empty = (): FlowField => {
    const [lon, lat] = map.getCamera().center;

    return {
      width: 2,
      height: 2,
      u: [NaN, NaN, NaN, NaN],
      v: [NaN, NaN, NaN, NaN],
      bounds: [lon, lat, lon + 1e-4, lat + 1e-4],
    };
  };
  const layer = map.addFlow({ height: 3, ...flow, fields: empty() });
  const state: {
    wind: [number, number];
    /** The square solved (Mercator: west, north, east, south), its grid, the flows of its basis */
    square?: [number, number, number, number] | undefined;
    grid?: { width: number; height: number; bounds: [number, number, number, number] };
    flows?: StreetFlows | undefined;
    /** Bumped by each square asked for: only the last one's answer is taken */
    asked: number;
    /** After a failure, the square asked for again in `wait` ms (doubled each time) */
    retry?: number;
    wait: number;
  } = { wind: options.wind ?? [3, 2], asked: 0, wait: RETRY_FIRST_MS };
  /** The flow of the wind far away: `u` times the flow towards the east plus `v` times the one towards the north,
   * mixed by the engine (the two flows sent once a square, a new wind two numbers) */
  const send = () => {
    const { flows, grid, wind } = state;

    if (!flows || !grid) return;
    layer.setBasis({
      east: { ...grid, u: flows.eastU, v: flows.eastV },
      north: { ...grid, u: flows.northU, v: flows.northV },
    });
    layer.setWeights(wind);
  };
  /** The square asked for, its only request (under `square`) */
  const requests = new TileRequests();
  const first: { resolve?: () => void } = {};
  const computed = new Promise<void>((resolve) => {
    first.resolve = resolve;
  });
  const update = async () => {
    if (context.destroyed()) return;

    const camera = map.getCamera();
    const [x, y] = [mercatorX(camera.center[0]), mercatorY(camera.center[1])];
    // Half the square in Mercator, at its latitude
    const half = size / 2 / (EARTH_METRES * Math.cos(camera.center[1] * RAD));
    const square = state.square;

    // Off street level: no square (its particles gone, asked for again back at street level)
    if (camera.zoom < minZoom) {
      if (state.square) {
        state.asked++;
        state.square = undefined;
        state.flows = undefined;
        requests.abortAll();
        layer.setBasis(undefined);
        layer.setFields(empty());
      }

      return;
    }
    // Still in the square's middle: nothing to compute
    if (
      square &&
      Math.abs(x - (square[0] + square[2]) / 2) < half / 3 &&
      Math.abs(y - (square[1] + square[3]) / 2) < half / 3
    ) {
      return;
    }

    const { key, maxzoom } = await renderer;
    const bounds: [number, number, number, number] = [x - half, y - half, x + half, y + half];
    const n = 2 ** maxzoom;
    const tiles: number[] = [];

    for (let ty = Math.floor(bounds[1] * n); ty <= Math.floor(bounds[3] * n); ty++) {
      for (let tx = Math.floor(bounds[0] * n); tx <= Math.floor(bounds[2] * n); tx++) tiles.push(tx, ty);
    }

    const sides = Math.max(8, Math.round(size / cell));
    const work: BasemapWork = {
      type: 'street',
      key,
      module: map.gridUrl,
      z: maxzoom,
      tiles,
      bounds,
      width: sides,
      height: sides,
      iterations,
    };
    const asked = ++state.asked;

    requests.abortAll();

    const signal = requests.start('square');

    state.square = bounds;

    const answer = await context
      .request(maxzoom, Math.floor(x * n), Math.floor(y * n), work, signal)
      .catch((error: unknown) => ({ error }));

    if (asked !== state.asked || signal.aborted) return;
    // Failed (a tile or the grid module not fetched, a worker of an older build): the square asked for again later,
    // a while after each failure
    if (!('street' in answer)) {
      console.warn("isard: the streets' wind not computed, tried again", 'error' in answer ? answer.error : answer);
      state.square = undefined;
      clearTimeout(state.retry);
      state.retry = window.setTimeout(() => {
        update().catch(() => undefined);
      }, state.wait);
      state.wait = Math.min(state.wait * 2, RETRY_MAX_MS);

      return;
    }
    state.wait = RETRY_FIRST_MS;
    state.flows = answer.street;
    state.grid = {
      width: sides,
      height: sides,
      bounds: [longitude(bounds[0]), latitude(bounds[3]), longitude(bounds[2]), latitude(bounds[1])],
    };
    send();
    first.resolve?.();
  };

  renderer.catch(() => undefined);
  context.layers.push(layer);
  context.followView(layer, update, requests, () => undefined);
  context.stopWith(layer, () => {
    clearTimeout(state.retry);
  });

  return Object.assign(layer, {
    computed,
    setWind: (wind: [u: number, v: number]) => {
      state.wind = wind;
      layer.setWeights(wind);
    },
  });
};
