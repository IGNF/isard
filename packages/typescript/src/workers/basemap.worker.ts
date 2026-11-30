/**
 * Worker of the vector basemaps: fetches and decodes vector tiles (kept for the tiles that share them), draws their
 * fills, lines and circles with a MapLibre style into images (Canvas 2D, off the main thread) for the raster pool,
 * with the style's raster layers under them, and lists the label candidates of the style's symbol layers (their texts
 * and icons) for the page to shape and place. Extrusions are drawn flat, as fills. Or it cuts the fills, lines and
 * buildings of a tile into geometry for the engine to draw as such (`vectors`), with their style per feature (a
 * building's color, height and base height). It also decodes the
 * altitudes of PNG relief tiles and draws the rasters reprojected from other grids (planned by the page), for the
 * map's other layers.
 *
 * A raster tile of level z covers 256 CSS pixels at map zoom z - 1 (MapLibre's 512 px convention): it is drawn from
 * the vector tile of level z - 1 (or the deepest one the source has), with the style at that zoom.
 *
 * This module answers the page's messages (typed in `../decoding/basemap/protocol.ts`), each work run by its job (`jobs`); the
 * jobs are in their trades' `worker/` folders: the images and the labels (`cartography/worker/`), the trees, lamps and
 * furniture (`city/worker/`), the streets' wind (`weather/worker/`); what they share in `decoding/basemap/`: their
 * messages (`protocol.ts`), their state (`tiles.ts`), a tile's geometry (`geometry.ts`), points along lines
 * (`lines.ts`).
 */

// The jobs last, in this order: the bundle lays its modules out as they are imported, the worker 0.4 KB smaller gzipped
// biome-ignore assist/source/organizeImports: the bundle's order
import { valuesResampler } from '../cartography/cog.ts';
import { resampler } from '../cartography/resample.ts';
import { loadGeodesy } from '../geodesy/module.ts';
import { fetchHeights, type Surface } from '../relief/terrain.ts';
import { vectorKind } from '../style/vectorstyle.ts';
import { fetchOk } from '../util/fetch.ts';
import { postRequestTimings } from '../util/request-timing.ts';
import { setRequestRules } from '../util/requests.ts';
import { decodeGrids } from '../weather/grid-module.ts';
import { furniture } from '../city/worker/furniture.ts';
import { polygons, tessellate, tileStyles, tileVectors } from '../decoding/basemap/geometry.ts';
import { loadVectorTilesModule, vectorTilesModule } from '../decoding/basemap/module.ts';
import { labels } from '../cartography/worker/labels.ts';
import { lamps } from '../city/worker/lamps.ts';
import type {
  BasemapReply,
  BasemapRequest,
  BasemapResponse,
  BasemapWork,
  TileVectors,
  WorkOf,
} from '../decoding/basemap/protocol.ts';
import { render } from '../cartography/worker/raster.ts';
import { streetFlowOf } from '../weather/worker/street.ts';
import {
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

/** Where this worker reads the colors of the relief tiles back */
const heightsSurface: Surface = {};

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

/** The works of a renderer's tiles (the others decode a file or a tile of another layer: `decodeTile`) */
type TileWork = Exclude<BasemapWork, { type: 'heights' | 'reproject' | 'values' | 'grids' }>['type'];

/** The buffers of a tile's geometry, and of its mesh (handed over, not copied) */
const vectorBuffers = ({ fills, lines, circles, styles, sublayer, mesh }: TileVectors): Transferable[] =>
  [
    fills.points,
    fills.ringStart,
    fills.polygonStart,
    fills.feature,
    fills.fillStart,
    fills.roofs,
    fills.roofHeights,
    fills.roofOutlines,
    fills.roofOutlineStart,
    lines.points,
    lines.start,
    lines.feature,
    lines.lineStart,
    circles?.points,
    circles?.feature,
    circles?.circleStart,
    styles,
    sublayer,
    mesh?.vertices,
    mesh?.indices,
    mesh?.fillRanges,
    mesh?.pieces,
    mesh?.lineTable,
    mesh?.lineRanges,
    mesh?.blocks,
    mesh?.blockIndices,
    mesh?.blockRanges,
    mesh?.bounds,
  ].flatMap((a) => (a ? [a.buffer] : []));

/** The job of each work on a renderer's tiles: its answer */
const jobs: { [T in TileWork]: (r: Renderer, work: WorkOf<T>) => Promise<Answer> } = {
  render: async (r, work) => {
    const image = await render(r, work);

    return image ? [{ image }, [image]] : undefined;
  },
  labels: async (r, work) => [{ labels: await labels(r, work) }, []],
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
  vectors: async (r, work) => {
    // The paint changed: the styles alone, of the same features
    if (work.styles) {
      const styles = await tileStyles(r, work);

      return styles && [styles, [styles.styles.buffer]];
    }

    const cut = await tileVectors(r, work);

    if (!cut) return undefined;

    // Made ready for the GPU here by the vector tiles module; without it, or after a trap (the module made again for
    // the next tiles), by the engine on the main thread
    const raised = Uint8Array.from(r.layers, (l) => (vectorKind(l) === 'extrusion' ? 1 : 0));
    const mesh = (await loadVectorTilesModule()) ? tessellate(cut, raised, work.prism === true) : undefined;
    const vectors = mesh ? { ...cut, mesh } : cut;

    return [{ vectors }, vectorBuffers(vectors)];
  },
};

/** Runs the job of a work of type `type` */
const run = <T extends TileWork>(r: Renderer, type: T, work: WorkOf<T>): Promise<Answer> => jobs[type](r, work);

// Its requests, while a page's report records
postRequestTimings();

self.onmessage = async ({ data }: MessageEvent<BasemapRequest>) => {
  if (data.type === 'requests') {
    setRequestRules(data.rules);

    return;
  }
  if (data.type === 'geodesy') {
    loadGeodesy(data.module);

    return;
  }
  if (data.type === 'vectorTilesModule') {
    vectorTilesModule.url = data.url;
    // Loaded now, while the style and the first tiles download, rather than once the first tile is in
    void loadVectorTilesModule();

    return;
  }
  if (data.type === 'init') {
    const restyled = renderers.get(data.key);

    if (data.workers !== undefined) cache.capacity = cacheShare(data.workers, data.cached);
    // A renderer restyled (`again`): its former style in the vector tiles module freed (a tile on its way compiles its
    // own, `geometry.ts`)
    if (restyled?.style?.instance === vectorTilesModule.instance) restyled.style.value.free();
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
  if (data.type === 'drop') {
    const r = renderers.get(data.key);

    // Its copy of the sprites, and its style in the vector tiles module (but one of an instance gone with a trap)
    r?.sprites.forEach((sprite) => {
      sprite.image.close();
    });
    if (r?.style?.instance === vectorTilesModule.instance) r.style.value.free();
    renderers.delete(data.key);

    return;
  }
  if (data.type === 'abort') {
    // An abort that arrives after the answer is ignored
    if (active.has(data.id)) aborted.add(data.id);
    controllers.get(data.id)?.abort();

    return;
  }
  if (data.type === 'heights' || data.type === 'reproject' || data.type === 'values' || data.type === 'grids') {
    await decodeTile(data);

    return;
  }
  active.add(data.id);

  try {
    const r = renderers.get(data.key);

    if (!r) throw new Error(`isard: no renderer ${data.key}`);

    const answer = await run(r, data.type, data);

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
const decodeTile = async (
  data: Extract<BasemapWork, { type: 'heights' | 'reproject' | 'values' | 'grids' }> & { id: number },
) => {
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
    } else if (data.type === 'heights') {
      const heights = await fetchHeights(data.url, data.encoding, data.floor, controller.signal, heightsSurface);

      if (heights) post({ id: data.id, heights }, [heights.buffer]);
      else post({ id: data.id, missing: true });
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
