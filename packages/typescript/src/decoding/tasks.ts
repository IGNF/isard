/**
 * The one protocol between the page and its task workers (`workers/tasks.worker.ts`), MapLibre's form: a task is
 * started by its name and its input bytes, cancelled, forgotten; a state the tasks of one name share is broadcast; a
 * task answers with its words (8-byte words, as the `Tasks` port of `isard-system` hands them natively) or an error.
 * The worker loads the wasm module of a task's name with the first task of that name. Nothing is posted outside these
 * types.
 */

import type { GeometryKind } from '../data/columns.ts';
import type { FeatureFileRead, FeatureFileSource } from '../data/files.ts';
import type { RequestRules } from '../util/requests.ts';
import type { CompressedTexture, TextureFormats } from '../wasm/isard_tiles3d.js';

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
}

/** What starts a task: its number (the pool's, unique among the tasks running), its name, its input as the engine
 * wrote it (`Task::input`), and for the tasks the page starts itself what cannot be bytes */
export type TaskStart = { type: 'start'; id: number } & TaskAsked;

/** A task by its name, with what the page gives beside its input */
export type TaskAsked =
  /** A 3D Tiles content (`Tiles3dTask::to_bytes`), a point cloud's node (`PointCloudTask::to_bytes`), a file of grids
   * (`GridsTask::to_bytes`), a street wind layer's square (`StreetWindTask::to_bytes`) */
  | { task: 'tiles3d' | 'pointCloud' | 'grids' | 'streetWind'; input: Uint8Array<ArrayBuffer> }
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

export type TaskRequest =
  /** Where the modules are, and the compressed texture formats the GPU reads: once, before any task */
  | { type: 'modules'; modules: TaskModules; formats: TextureFormats }
  /** The page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  | { type: 'requests'; rules: RequestRules }
  /** The state the tasks named `task` share from now on (`Tasks::broadcast`), in place of the one before */
  | { type: 'broadcast'; task: TaskName; version: number; state: Uint8Array<ArrayBuffer> }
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
  | { task: 'image'; attached: DecodedImage }
  | { task: 'pixels'; attached: Uint8Array<ArrayBuffer> }
  | { task: 'features'; attached: FeatureFileRead }
  /** `IfcFile.properties`' JSON: the element's sets by name, `{}` for a file not kept */
  | { task: 'ifcProperties'; attached: string };

export type TaskReply =
  /** `more`: the task goes on and answers again (an IFC file's storeys before its last). `kept`: the worker keeps
   * something for this task until `forget` (an IFC file open for its elements' properties) */
  | ({ type: 'result'; id: number; more?: true; kept?: true } & TaskResult)
  | { type: 'error'; id: number; error: string; aborted: boolean };

/** The bitmaps a result carries closed: nothing takes them (its task was cancelled) */
export const closeBitmaps = (result: TaskResult): void => {
  if (result.task === 'image') result.attached.bitmap.close();
  const images = result.task === 'tiles3d' || result.task === 'glb' || result.task === 'collada';

  if (!images || !Array.isArray(result.attached)) return;
  result.attached.forEach((image) => {
    if (image && 'close' in image) image.close();
  });
};
