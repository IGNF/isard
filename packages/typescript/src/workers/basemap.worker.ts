/**
 * REMAINDER, deleted with the `render` job (slice 15.4: a raster layer masked by vector tiles is cut by the engine).
 * Everything else the basemap workers did (the vector layers' tiles, the placed things, the COG and NITF tiles) runs
 * as tasks of the one task worker (`decoder.worker.ts`, `decoding/tasks.ts`). Goes with this file: `decoding/basemap/`,
 * `map/workerpool.ts`, `cartography/worker/raster.ts`, `data/mvt.ts`, `VectorTiles.tileLoader`, the built
 * `basemap.worker.js` and the `basemapWorkerUrl` option.
 *
 * What is left: it fetches and decodes vector tiles (kept for the tiles that share them) and draws their fills, lines
 * and circles with a MapLibre style into images (Canvas 2D, off the main thread) for the masks of raster layers, with
 * the style's raster layers under them. Extrusions are drawn flat, as fills.
 *
 * A raster tile of level z covers 256 CSS pixels at map zoom z - 1 (MapLibre's 512 px convention): it is drawn from
 * the vector tile of level z - 1 (or the deepest one the source has), with the style at that zoom.
 */

import { sendRulesToArchives } from '../cartography/archives.ts';
import { loadVectorTilesModule } from '../cartography/worker/module.ts';
import { render } from '../cartography/worker/raster.ts';
import type { BasemapRequest, BasemapResponse } from '../decoding/basemap/protocol.ts';
import { abortDownloads, aborted, active, cache, MalformedTile, renderers } from '../decoding/basemap/tiles.ts';
import { rulesChanged, setModules } from '../decoding/task-modules.ts';
import { keptShare } from '../decoding/tasks.ts';
import { postRequestTimings } from '../util/request-timing.ts';

// The worker's scope: the tests compile this file with Bun's types, whose `postMessage` takes Bun's transferables
// (not an `ImageBitmap`)
const post = (message: BasemapResponse, transfer: Transferable[] = []) =>
  (self as unknown as Worker).postMessage(message, transfer);

// Its requests, while a page's report records
postRequestTimings();

self.onmessage = async ({ data }: MessageEvent<BasemapRequest>) => {
  if (data.type === 'requests') {
    rulesChanged(data.rules);
    sendRulesToArchives();

    return;
  }
  if (data.type === 'vectorTilesModule') {
    setModules({ vectorTiles: data.url });
    // Loaded now, while the style and the first tiles download, rather than once the first tile is in; a failure is
    // reported there and fails each tile
    loadVectorTilesModule().catch(() => undefined);

    return;
  }
  if (data.type === 'init') {
    if (data.workers !== undefined) cache.capacity = keptShare(data.workers, data.cached);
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
    // Its copy of the sprites
    renderers.get(data.key)?.sprites.forEach((sprite) => {
      sprite.image.close();
    });
    renderers.delete(data.key);

    return;
  }
  if (data.type === 'abort') {
    // An abort that arrives after the answer is ignored
    if (active.has(data.id)) aborted.add(data.id);
    abortDownloads(data.id);

    return;
  }
  active.add(data.id);

  try {
    const renderer = renderers.get(data.key);

    if (!renderer) throw new Error(`isard: no renderer ${data.key}`);

    const image = await render(renderer, data);

    if (image) post({ id: data.id, image }, [image]);
    else post({ id: data.id, missing: true });
  } catch (error) {
    post({ id: data.id, error: String(error), ...(error instanceof MalformedTile ? { malformed: true } : {}) });
  } finally {
    active.delete(data.id);
    aborted.delete(data.id);
  }
};
