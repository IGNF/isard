/**
 * Worker of the vector basemaps: fetches and decodes vector tiles (kept for the tiles that share them), draws their
 * fills, lines and circles with a MapLibre style into images (Canvas 2D, off the main thread) for the raster pool,
 * with the style's raster layers under them, and lists the label candidates of the style's symbol layers (their texts
 * and icons) for the page to shape and place. Extrusions are drawn flat, as fills. Or it cuts the fills, lines and
 * buildings of a tile into geometry for the engine to draw as such (`vectors`: prepared by the vector tiles module in
 * one call, styled per feature, cut to the tile and made ready for the GPU). It also decodes the
 * altitudes of PNG relief tiles and draws the rasters reprojected from other grids (planned by the page), for the
 * map's other layers.
 *
 * A raster tile of level z covers 256 CSS pixels at map zoom z - 1 (MapLibre's 512 px convention): it is drawn from
 * the vector tile of level z - 1 (or the deepest one the source has), with the style at that zoom.
 *
 * This module answers the page's messages (typed in `../decoding/basemap/protocol.ts`), each work run by its job (`jobs`); the
 * jobs are in their trades' `worker/` folders: the images (`cartography/worker/`), the trees, lamps and furniture
 * (`city/worker/`), the streets' wind (`weather/worker/`); what they share in `decoding/basemap/`: their messages
 * (`protocol.ts`), their state (`tiles.ts`), a tile prepared for the engine and a tile's labels (`geometry.ts`, by the
 * vector tiles module), points along lines (`lines.ts`).
 */

// The jobs last, in this order: the bundle lays its modules out as they are imported, the worker 0.4 KB smaller gzipped
// biome-ignore assist/source/organizeImports: the bundle's order
import { valuesResampler } from '../cartography/cog.ts';
import { resampler } from '../cartography/resample.ts';
import { registerCrsDefinitions } from '../geodesy/geodesy.api.ts';
import { loadGeodesy } from '../geodesy/module.ts';
import { fetchOk } from '../util/fetch.ts';
import { postRequestTimings } from '../util/request-timing.ts';
import { setRequestRules } from '../util/requests.ts';
import { decodeGrids } from '../weather/grid-module.ts';
import { furniture } from '../city/worker/furniture.ts';
import { dropTaskStyle, setTaskStyle, tileLabels, tileVectors } from '../decoding/basemap/geometry.ts';
import { polygons } from '../decoding/basemap/polygons.ts';
import { sendRulesToArchives } from '../cartography/archives.ts';
import { loadVectorTilesModule, sendRulesToModule, vectorTilesModule } from '../decoding/basemap/module.ts';
import { lamps } from '../city/worker/lamps.ts';
import type {
  BasemapReply,
  BasemapRequest,
  BasemapResponse,
  BasemapWork,
  WorkOf,
} from '../decoding/basemap/protocol.ts';
import { render } from '../cartography/worker/raster.ts';
import { streetFlowOf } from '../weather/worker/street.ts';
import {
  abortDownloads,
  aborted,
  active,
  cache,
  cacheShare,
  MalformedTile,
  type Renderer,
  renderers,
} from '../decoding/basemap/tiles.ts';
import { trees } from '../city/worker/trees.ts';

/** The signals of the relief and reprojection requests in progress, aborted with them */
const controllers = new Map<number, AbortController>();

/** The reprojected rasters' source images this worker keeps, shared by every source */
const reprojection = resampler();
/** The COGs' source tiles of values this worker keeps (the relief) */
const values = valuesResampler();

// The worker's scope: the tests compile this file with Bun's types, whose `postMessage` takes Bun's transferables
// (not an `ImageBitmap`)
const post = (message: BasemapResponse, transfer: Transferable[] = []) =>
  (self as unknown as Worker).postMessage(message, transfer);

/** An answer and the buffers it hands over; undefined: nothing there (`missing`) */
type Answer = [reply: BasemapReply, transfer: Transferable[]] | undefined;

/** The works of a renderer's tiles (the others decode a file or a tile of another layer, `decodeTile`, or are a
 * vector layer's tasks, `vectorTask`) */
type TileWork = Exclude<BasemapWork, { type: 'reproject' | 'values' | 'grids' | 'vectors' | 'labels' }>['type'];

/** The job of each work on a renderer's tiles: its answer */
const jobs: { [T in TileWork]: (r: Renderer, work: WorkOf<T>) => Promise<Answer> } = {
  render: async (r, work) => {
    const image = await render(r, work);

    return image ? [{ image }, [image]] : undefined;
  },
  polygons: async (r, work) => {
    const tile = await polygons(r, work);

    if (!tile) return undefined;

    const { points, ringStart, polygonStart, feature } = tile.arrays;

    return [{ polygons: tile }, [points.buffer, ringStart.buffer, polygonStart.buffer, feature.buffer]];
  },
  trees: async (r, work) => {
    const found = await trees(r, work);

    return found && [{ trees: found }, [found.buffer]];
  },
  furniture: async (r, work) => {
    const found = await furniture(r, work);

    return found && [{ furniture: found }, [found.buffer]];
  },
  lamps: async (r, work) => {
    const found = await lamps(r, work);

    return found && [{ lamps: found }, [found.buffer]];
  },
  street: async (r, work) => {
    const street = await streetFlowOf(r, work);

    return [{ street }, [street.eastU, street.eastV, street.northU, street.northV].map((a) => a.buffer)];
  },
};

/** A vector layer's task (`geometry.ts`): its tile prepared (or its styles alone, restyled), its buffer handed over */
const vectorTask = async (work: WorkOf<'vectors'>): Promise<Answer> => {
  const vectors = await tileVectors(work);

  return vectors && [{ vectors }, [vectors.packed.buffer]];
};

/** A vector basemap's labels of a tile (`geometry.ts`), their buffers handed over */
const labelsTask = async (work: WorkOf<'labels'>): Promise<Answer> => {
  const labels = await tileLabels(work);
  const { layers, anchors, boxes, styles, quads, paths, glyphs, bitmaps, labelIcons } = labels ?? {};

  return (
    labels && [
      { labels },
      [layers, anchors, boxes, styles, quads, paths, glyphs, bitmaps, labelIcons].flatMap((a) => (a ? [a.buffer] : [])),
    ]
  );
};

/** The answer to a work: a vector layer's task, a basemap's labels, or a renderer's job */
const answerOf = (
  work: Extract<BasemapWork, { type: TileWork | 'vectors' | 'labels' }> & { id: number },
): Promise<Answer> => {
  if (work.type === 'vectors') return vectorTask(work);
  if (work.type === 'labels') return labelsTask(work);

  return run(renderer(work.key), work.type, work);
};

/** Runs the job of a work of type `type` */
const run = <T extends TileWork>(r: Renderer, type: T, work: WorkOf<T>): Promise<Answer> => jobs[type](r, work);

/** The renderer of key `key` */
const renderer = (key: string): Renderer => {
  const r = renderers.get(key);

  if (!r) throw new Error(`isard: no renderer ${key}`);

  return r;
};

// Its requests, while a page's report records
postRequestTimings();

self.onmessage = async ({ data }: MessageEvent<BasemapRequest>) => {
  if (data.type === 'requests') {
    setRequestRules(data.rules);
    sendRulesToModule();
    sendRulesToArchives();

    return;
  }
  if (data.type === 'geodesy') {
    loadGeodesy(data.module);

    return;
  }
  if (data.type === 'crs') {
    registerCrsDefinitions(data.names, data.parameters);

    return;
  }
  if (data.type === 'vectorTilesModule') {
    vectorTilesModule.url = data.url;
    // Loaded now, while the style and the first tiles download, rather than once the first tile is in
    void loadVectorTilesModule();

    return;
  }
  if (data.type === 'init') {
    if (data.workers !== undefined) cache.capacity = cacheShare(data.workers, data.cached);
    renderers.set(data.key, {
      tiles: data.tiles,
      maxzoom: data.maxzoom,
      layers: data.layers,
      rasters: data.rasters ?? {},
      sprites: data.sprites ?? [],
      ...(data.glyphs ? { glyphs: data.glyphs } : {}),
      patterns: new Map(),
    });

    return;
  }
  if (data.type === 'vectorStyle') {
    setTaskStyle(data.key, data.version, data.style);

    return;
  }
  if (data.type === 'drop') {
    dropTaskStyle(data.key);
    const r = renderers.get(data.key);

    // Its copy of the sprites, and its style in the vector tiles module (but one of an instance gone with a trap)
    r?.sprites.forEach((sprite) => {
      sprite.image.close();
    });
    renderers.delete(data.key);

    return;
  }
  if (data.type === 'abort') {
    // An abort that arrives after the answer is ignored
    if (active.has(data.id)) aborted.add(data.id);
    abortDownloads(data.id);
    controllers.get(data.id)?.abort();

    return;
  }
  if (data.type === 'reproject' || data.type === 'values' || data.type === 'grids') {
    await decodeTile(data);

    return;
  }
  active.add(data.id);

  try {
    const answer = await answerOf(data);

    if (answer) post({ id: data.id, ...answer[0] }, answer[1]);
    else post({ id: data.id, missing: true });
  } catch (error) {
    post({ id: data.id, error: String(error), ...(error instanceof MalformedTile ? { malformed: true } : {}) });
  } finally {
    active.delete(data.id);
    aborted.delete(data.id);
  }
};

/** A file's bytes, with the page's request rules */
const fetchBytes = async (url: string, signal: AbortSignal): Promise<ArrayBuffer> => {
  const response = await fetchOk(url, { signal });

  return response.arrayBuffer();
};

/** A tile of another layer: the altitudes of a relief tile, or a reprojected raster tile; or a file's grids */
const decodeTile = async (data: Extract<BasemapWork, { type: 'reproject' | 'values' | 'grids' }> & { id: number }) => {
  const controller = new AbortController();

  controllers.set(data.id, controller);
  try {
    if (data.type === 'grids') {
      const { module, url, bytes } = data;
      const file = bytes ?? (url ? await fetchBytes(url, controller.signal) : new ArrayBuffer(0));
      const { grids, values } = await decodeGrids(new Uint8Array(file), module);

      post(
        { id: data.id, grids, values },
        values.map((v) => v.buffer),
      );
    } else if (data.type === 'values') {
      values.cache.capacity = data.cached;

      const heights = await values.draw(data.job, controller.signal);

      if (heights) post({ id: data.id, heights }, [heights.buffer]);
      else post({ id: data.id, missing: true });
    } else {
      reprojection.cache.capacity = data.cached;

      const image = await reprojection.draw(data.job, controller.signal);

      if (image) post({ id: data.id, image }, [image]);
      else post({ id: data.id, missing: true });
    }
  } catch (error) {
    post({ id: data.id, error: String(error) });
  } finally {
    controllers.delete(data.id);
  }
};
