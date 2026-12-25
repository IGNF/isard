/**
 * Worker of the vector basemaps: fetches and decodes vector tiles (kept for the jobs that share them), cuts the fills,
 * lines and buildings of a tile into geometry for the engine to draw, with its labels (`vectors`: prepared by the vector
 * tiles module in one call, styled per feature, cut to the tile and made ready for the GPU), and places trees, lamps and
 * street furniture over it (`place`). It also reads the tiles of the files of the map's other layers: a COG's (an image,
 * or its values) and a NITF image's.
 *
 * This module answers the page's messages (typed in `../decoding/basemap/protocol.ts`), each work run by its job; the trees,
 * lamps and furniture are placed in `city/worker/`; what the jobs share is in `decoding/basemap/`: their messages
 * (`protocol.ts`), their state (`tiles.ts`), a tile prepared for the engine with its labels (`geometry.ts`, by the vector tiles module),
 * points along lines (`lines.ts`).
 */

// The jobs last, in this order: the bundle lays its modules out as they are imported, the worker 0.4 KB smaller gzipped
// biome-ignore assist/source/organizeImports: the bundle's order
import { postRequestTimings } from '../util/request-timing.ts';
import { setRequestRules } from '../util/requests.ts';
import { place } from '../city/worker/placed.ts';
import { dropTaskStyle, setTaskStyle, tileVectors } from '../decoding/basemap/geometry.ts';
import { cogTile, sendRulesToArchives } from '../cartography/archives.ts';
import { nitfTilePicture, sendRulesToNitf } from '../cartography/nitf.ts';
import { loadVectorTilesModule, sendRulesToModule, vectorTilesModule } from '../decoding/basemap/module.ts';
import type {
  BasemapReply,
  BasemapRequest,
  BasemapResponse,
  BasemapWork,
  WorkOf,
} from '../decoding/basemap/protocol.ts';
import {
  abortDownloads,
  aborted,
  active,
  cache,
  cacheShare,
  MalformedTile,
  renderers,
} from '../decoding/basemap/tiles.ts';

/** The signals of the requests of files' tiles in progress, aborted with them */
const controllers = new Map<number, AbortController>();

// The worker's scope: the tests compile this file with Bun's types, whose `postMessage` takes Bun's transferables
// (not an `ImageBitmap`)
const post = (message: BasemapResponse, transfer: Transferable[] = []) =>
  (self as unknown as Worker).postMessage(message, transfer);

/** An answer and the buffers it hands over; undefined: nothing there (`missing`) */
type Answer = [reply: BasemapReply, transfer: Transferable[]] | undefined;

/** The things placed in a tile of a renderer's source, their buffer handed over */
const placeTask = async (work: WorkOf<'place'>): Promise<Answer> => {
  const r = renderers.get(work.key);

  if (!r) throw new Error(`isard: no renderer ${work.key}`);

  const placed = await place(r, work);

  return placed && [{ placed }, [placed.buffer]];
};

/** A vector layer's task (`geometry.ts`): its tile prepared with its labels (or its styles alone, restyled), its
 * buffer handed over */
const vectorTask = async (work: WorkOf<'vectors'>): Promise<Answer> => {
  const vectors = await tileVectors(work);

  return vectors && [{ vectors }, [vectors.packed.buffer]];
};

// Its requests, while a page's report records
postRequestTimings();

self.onmessage = async ({ data }: MessageEvent<BasemapRequest>) => {
  if (data.type === 'requests') {
    setRequestRules(data.rules);
    sendRulesToModule();
    sendRulesToArchives();
    sendRulesToNitf();

    return;
  }
  if (data.type === 'modules') {
    vectorTilesModule.url ??= data.url;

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
    });

    return;
  }
  if (data.type === 'vectorStyle') {
    setTaskStyle(data.key, data.version, data.style);

    return;
  }
  if (data.type === 'drop') {
    dropTaskStyle(data.key);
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
  if (data.type === 'cog' || data.type === 'nitfTile') {
    await fileTile(data);

    return;
  }
  active.add(data.id);

  try {
    const answer = await (data.type === 'vectors' ? vectorTask(data) : placeTask(data));

    if (answer) post({ id: data.id, ...answer[0] }, answer[1]);
    else post({ id: data.id, missing: true });
  } catch (error) {
    post({ id: data.id, error: String(error), ...(error instanceof MalformedTile ? { malformed: true } : {}) });
  } finally {
    active.delete(data.id);
    aborted.delete(data.id);
  }
};

/** A tile of another layer, read from its file: a COG's tile (an image, or its values), or the picture of a NITF
 * image's tile */
const fileTile = async (data: Extract<BasemapWork, { type: 'cog' | 'nitfTile' }> & { id: number }) => {
  const controller = new AbortController();

  controllers.set(data.id, controller);
  try {
    if (data.type === 'nitfTile') {
      const picture = await nitfTilePicture(data.url, data.priority, controller.signal);

      if (picture) post({ id: data.id, picture }, [picture.buffer]);
      else post({ id: data.id, missing: true });
    } else {
      const tile = await cogTile(data.url, 'auto', controller.signal, data.read);

      if (tile instanceof ImageBitmap) post({ id: data.id, image: tile }, [tile]);
      else if (tile) post({ id: data.id, ...tile }, [tile.values.buffer]);
      else post({ id: data.id, missing: true });
    }
  } catch (error) {
    post({ id: data.id, error: String(error) });
  } finally {
    controllers.delete(data.id);
  }
};
