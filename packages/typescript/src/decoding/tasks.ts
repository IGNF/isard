/**
 * The one protocol between the page and its task workers (`workers/decoder.worker.ts`), MapLibre's form: a task is
 * started by its name and its input bytes, cancelled, forgotten; a state the tasks of one name share is broadcast; a
 * task answers with its words (8-byte words, as the `Tasks` port of `isard-system` hands them natively) or an error.
 * The worker loads the wasm module of a task's name with the first task of that name. Nothing is posted outside these
 * types.
 */

import type { CogRead, CogTile } from '../cartography/archives.ts';
import type { GeometryKind } from '../data/columns.ts';
import type { FeatureFileRead, FeatureFileSource } from '../data/files.ts';
import type { CompressedTexture, TextureFormats } from '../generated/wasm/isard_tiles3d.js';
import type { AskAgain } from '../util/fetch.ts';
import type { RequestRules } from '../util/requests.ts';

/** Fetch priority of a request (`fetch`'s `priority`, a hint to the browser) */
export type Priority = 'high' | 'low' | 'auto';

/** Megabytes of source tiles a pool's workers keep together (a vector tile always goes to the same worker); fewer at
 * a lower quality (`QualitySettings.cachedMegabytes`). Counted in bytes, not tiles: a tile of a city's middle takes
 * some 4 MB of a worker's heap, of a village under 1 */
const KEPT_MB = 192;
/** The least a worker keeps (megabytes): a few tiles of a city, those its tasks share as they come */
const LEAST_KEPT_MB = 16;
/** The same in bytes: what a worker keeps until its pool tells it its share */
export const LEAST_KEPT_BYTES = LEAST_KEPT_MB << 20;

/** The bytes the wasm modules of a worker may take while it runs nothing, the vector tiles' apart (`LEAST_KEPT_BYTES`): a
 * module's memory grows with the largest file it read and never shrinks, so past this the worker is stopped once idle.
 * 256 MB is over what tiles take, and what a file of some 100 MB leaves. The value remains a choice */
export const IDLE_MODULES_BYTES = 256 << 20;

/** The bytes of source tiles one worker of `workers` keeps, of the pool's `kept` megabytes */
export const keptShare = (workers: number, kept = KEPT_MB): number =>
  Math.max(LEAST_KEPT_BYTES, Math.ceil(kept / Math.max(1, workers)) << 20);

/**
 * A vector tile prepared for the engine by the vector tiles module, packed into one buffer
 * (`isard_layers::vector_tiles::packed`): its features styled in the layer's style (the sublayers, in their order),
 * cut to the tile in Mercator [0, 1] and made ready for the GPU, with its source tile's MVT bytes if the task asked
 * for them; or its features' styles alone, the task restyling it. The page hands it to the engine as it is
 * (`vectorTileArrived`), with where its patterns are in the icon atlas
 */
export interface TileVectors {
  /** The tile packed, read by the engine where it lies */
  packed: BigUint64Array<ArrayBuffer>;
  /** The names of the patterns its styles point at, by their index */
  patterns: string[];
}

/** web-ifc's build used by default (`ModelOptions.webIfc`): its module (`web-ifc-api.js`) and its WebAssembly
 * (`web-ifc.wasm`), which `isard assets` copies to self-host them */
export const WEB_IFC = 'https://cdn.jsdelivr.net/npm/web-ifc@0.0.78/';

/** An image the 3D Tiles module prepared for the GPU in a worker, by its index in a mesh's images: decoded (a bitmap),
 * compressed in BC1 or ETC1 or KTX2 transcoded (a texture), or null where it could not be read */
export type PreparedImage = ImageBitmap | CompressedTexture | null;

/** One storey of an IFC file as the worker meshed it: its index in the summary's storeys; the summary
 * (`IfcFile.summary`'s JSON) with the first one */
export interface IfcStorey {
  storey: number;
  summary?: string;
}

/** What the page gives with a model layer's file (`ModelOptions`): a COLLADA document's textures, the URL of each by
 * its path; the folder web-ifc is loaded from for an IFC file */
export interface ModelGiven {
  images?: Record<string, string>;
  webIfc?: string;
}

/** A model layer's file task, by its format's name (`ModelFormat::name`): each run in its format's module */
export const MODEL_TASKS = ['glb', 'collada', 'ifc'] as const;

export type ModelTask = (typeof MODEL_TASKS)[number];

/** A model task's input: its file's URL, as text */
export const modelUrl = (input: Uint8Array): string => new TextDecoder().decode(input);

/** A raster tile's image and its four edges' pixels: the top and bottom rows from the left, the left and right columns
 * from the top, `size` RGBA8 pixels each (`raster::blank::edges`) */
export interface DecodedImage {
  bitmap: ImageBitmap;
  edges: Uint8Array<ArrayBuffer>;
}

/** Where a worker loads each wasm module from (absolute URLs), each with the first task that needs it */
export interface TaskModules {
  /** `isard_tiles3d_bg.wasm`: 3D Tiles contents, glTF binaries, downloaded, decoded, their images prepared */
  tiles3d: string;
  /** `isard_draco_bg.wasm`: Draco geometry decoded (the decoder alone), for the Draco requests the 3D Tiles module
   * hands over */
  draco: string;
  /** `isard_ktx2_bg.wasm`: the 3D Tiles module with KTX2 images transcoded, for the files it hands over */
  ktx2: string;
  /** `isard_collada_bg.wasm`: a COLLADA model, its textures downloaded, decoded, its images decoded */
  collada: string;
  /** `isard_ifc_bg.wasm`: an IFC file read and kept open, its parts meshed by web-ifc put together */
  ifc: string;
  /** `isard_points_bg.wasm`: a point cloud's nodes */
  points: string;
  /** `isard_potree_bg.wasm`: a Potree `BROTLI` node */
  potree: string;
  /** `isard_sog_bg.wasm`: the 3D Tiles module with SOG files of Gaussian splats read, for the files it hands over */
  sog: string;
  /** `isard_grid_bg.wasm`: files of grids, the street wind */
  grid: string;
  /** `isard_vector_tiles_bg.wasm`: a vector tile downloaded, styled, cut and made ready for the GPU, the things
   * placed in it. The modules reading files of tiles are loaded from beside it (`cartography/module-beside.ts`:
   * archives, NITF, regrid) */
  vectorTiles: string;
}

/** What starts a task: its number (the pool's, unique among the tasks running), its name, its input as the engine
 * wrote it (`Task::input`), and for the tasks the page starts itself what cannot be bytes */
export type TaskStart = { type: 'start'; id: number } & TaskAsked;

/** A task by its name, with what the page gives beside its input */
export type TaskAsked =
  /** A 3D Tiles content (`Tiles3dTask::to_bytes`), a point cloud's node (`PointCloudTask::to_bytes`), a file of grids
   * (`GridsTask::to_bytes`), a street wind layer's square (`StreetWindTask::to_bytes`) */
  | { task: 'tiles3d' | 'pointCloud' | 'grids' | 'streetWind'; input: Uint8Array<ArrayBuffer> }
  /** A vector tile of a vector layer (`VectorTileTask::to_bytes`), prepared under the style its layer broadcast under
   * `key`. `covered`: where 3D buildings stand in place of the raised ones (`vectors({ buildings3d })`): boxes meeting
   * the tile, west, south, east and north (degrees) one after the other */
  | {
      task: 'vectors';
      key: number;
      input: Uint8Array<ArrayBuffer>;
      covered?: Float64Array<ArrayBuffer>;
      priority: Priority;
    }
  /** The things a layer of placed things places in a tile (`PlacingTask::to_bytes`), over the style layers and the
   * source its layer broadcast under `key` */
  | { task: 'place'; key: number; input: Uint8Array<ArrayBuffer>; priority: Priority }
  /** The tile of a COG at `url` (`cog://<file>/<level>/<column>/<row>`): an image, or its values (the relief) */
  | { task: 'cog'; url: string; read: CogRead; priority: Priority }
  /** The picture of a tile of a NITF file's image (`url`: `nitf://<file>/<image>/{z}/{x}/{y}`), made from the image's
   * blocks by the NITF module; every tile of a file goes to the same worker, which reads the file once */
  | { task: 'nitfTile'; url: string; priority: Priority }
  /** A model layer's file, by its format: its URL (`modelUrl`) */
  | { task: ModelTask; input: Uint8Array<ArrayBuffer>; given?: ModelGiven }
  /** A raster tile's image decoded at `size` × `size` with its four edges' pixels (`image`), or an image's pixels at
   * `size` × `size`, the nearest pixel, read as data (`pixels`: a relief's altitudes in their colors) */
  | { task: 'image' | 'pixels'; blob: Blob; size: number }
  /** A feature layer's file read in its kind (`data/files.ts`) by the features module the page compiled: sent with
   * each file (a compiled module is cloned, not compiled again) */
  | { task: 'features'; file: FeatureFileSource; kind: GeometryKind; module: WebAssembly.Module }
  /** The properties of element `element` of the IFC file a worker keeps for the model of task `model` */
  | { task: 'ifcProperties'; model: number; element: number };

/** A task's name: the engine's (`setTasks`) and those the page starts itself */
export type TaskName = TaskAsked['task'];

/** A module the page compiles for its workers: on its way (`'coming'`: the tasks that need it wait for it), compiled, or
 * not to be had from the page (`'failed'`: each worker loads its own) */
export type SharedModule = WebAssembly.Module | 'coming' | 'failed';

export type TaskRequest =
  /** Where the modules are, the compressed texture formats the GPU reads, the bytes of source tiles this worker keeps
   * for its vector tiles' tasks (`keptShare`) and the channel its request timings go on (`REQUEST_CHANNEL`): once,
   * before any task */
  | { type: 'modules'; modules: TaskModules; formats: TextureFormats; keptBytes: number; requestChannel: string }
  /** The page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  | { type: 'requests'; rules: RequestRules }
  /** The state the tasks named `task` share from now on (`Tasks::broadcast`), in place of the one before; `key`: the
   * layer whose tasks share it, when each layer has its own (a vector layer's style); a null state: that layer is
   * gone, its state forgotten */
  | { type: 'broadcast'; task: TaskName; key?: number; version: number; state: Uint8Array<ArrayBuffer> | null }
  /** The vector tiles module, compiled once in the page for every worker (`TaskPool.loadVectorTilesAhead`) */
  | { type: 'vectorTilesModule'; module: SharedModule }
  | TaskStart
  /** Task `id` is no longer wanted: aborted, answered as an error with `aborted` */
  | { type: 'cancel'; id: number }
  /** The result of task `id` is let go: what the worker kept for it goes too (an IFC file kept open) */
  | { type: 'forget'; id: number };

/** What a task gave: its words, and what a worker prepared beside them */
export type TaskResult =
  /** Words alone (`Loaded::to_words`, `fields::task::to_words`, `fields::street_wind::to_words`) */
  | { task: 'pointCloud' | 'grids' | 'streetWind'; words: BigUint64Array<ArrayBuffer> }
  /** A 3D Tiles content: its tile's images prepared for the GPU */
  | { task: 'tiles3d'; words: BigUint64Array<ArrayBuffer>; attached: PreparedImage[] }
  /** A model (`Mesh::to_words`): a glTF binary's or a COLLADA document's images prepared for the GPU, or one storey
   * of an IFC file */
  | { task: ModelTask; words: BigUint64Array<ArrayBuffer>; attached?: PreparedImage[] | IfcStorey }
  /** A vector tile packed (`TileVectors.packed`), and the names of the patterns its styles point at */
  | { task: 'vectors'; words: BigUint64Array<ArrayBuffer>; attached: string[] }
  /** What a tile's placing task placed (`placed::layer::to_words`), nothing where its source has no tile */
  | { task: 'place'; words: BigUint64Array<ArrayBuffer> }
  /** A COG's tile, undefined where the file has none */
  | { task: 'cog'; attached: CogTile | undefined }
  /** A picture's encoded bytes (a NITF image's tile), undefined past the image */
  | { task: 'nitfTile'; attached: Uint8Array<ArrayBuffer> | undefined }
  | { task: 'image'; attached: DecodedImage }
  | { task: 'pixels'; attached: Uint8Array<ArrayBuffer> }
  | { task: 'features'; attached: FeatureFileRead }
  /** `IfcFile.properties`' JSON: the element's sets by name, `{}` for a file not kept */
  | { task: 'ifcProperties'; attached: string };

/**
 * A task's reply. `outgrown`: the worker's modules take more than it may keep once idle (`IDLE_MODULES_BYTES`). `more`:
 * the task goes on and answers again (an IFC file's storeys before its last). `kept`: the worker keeps something for
 * this task until `forget` (an IFC file open for its elements' properties). `askAgain`: what the module that failed says
 * of asking again (`askAgainOf`)
 */
export type TaskReply = { outgrown?: true } & (
  | ({ type: 'result'; id: number; more?: true; kept?: true } & TaskResult)
  | { type: 'error'; id: number; error: string; aborted: boolean; askAgain?: AskAgain }
);

/** What a worker posts: `started` once its script has run (one that never does cannot be served from its URL), then
 * its tasks' replies */
export type WorkerMessage = { type: 'started' } | TaskReply;

/** The bitmaps a result carries closed: nothing takes them (its task was cancelled) */
export const closeBitmaps = (result: TaskResult): void => {
  if (result.task === 'image') result.attached.bitmap.close();
  if (result.task === 'cog' && result.attached instanceof ImageBitmap) result.attached.close();
  const images = result.task === 'tiles3d' || result.task === 'glb' || result.task === 'collada';

  if (!images || !Array.isArray(result.attached)) return;
  result.attached.forEach((image) => {
    if (image && 'close' in image) image.close();
  });
};
