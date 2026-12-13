/** Messages between the main thread and the decoding workers */

import type { GeometryKind } from '../data/columns.ts';
import type { FeatureFileRead, FeatureFileSource } from '../data/files.ts';
import type { RequestRules } from '../util/requests.ts';
import type { CompressedTexture, TextureFormats } from '../wasm/isard_ktx2.js';

/** web-ifc's build used by default (`ModelOptions.webIfc`): its module (`web-ifc-api.js`) and its WebAssembly
 * (`web-ifc.wasm`), which `isard-assets` copies to self-host them */
export const WEB_IFC = 'https://cdn.jsdelivr.net/npm/web-ifc@0.0.78/';

/** A model layer's file format (`ModelOptions.format`) */
export type ModelFormat = 'glb' | 'collada' | 'ifc';

/** One storey of an IFC file as the worker meshed it: its index in the summary's storeys, its primitives in words
 * (`IfcFile.meshStorey`); the summary (`IfcFile.summary`'s JSON) with the first one; whether it is the file's last */
export interface IfcStoreyPart {
  storey: number;
  words: BigUint64Array<ArrayBuffer>;
  summary?: string;
  last: boolean;
}

/** An image a worker prepared for the GPU, by its index in a mesh's images: decoded (a bitmap), compressed in BC1 or
 * ETC1 or KTX2 transcoded (a texture), or null where it could not be read */
export type PreparedImage = ImageBitmap | CompressedTexture | null;

/** What a task gave as words (`Loaded::to_words`, a model's `Mesh::to_words`), with its images prepared for the GPU
 * apart (none for a COLLADA document: the page decodes them) */
export interface TaskWords {
  words: BigUint64Array<ArrayBuffer>;
  images?: PreparedImage[];
}

/** A model layer's file decoded: a glTF binary or a COLLADA document as a mesh in words, an IFC file's last storey
 * (those before it handed over as each arrives) */
export type DecodedModel = TaskWords | IfcStoreyPart;

/** What the page gives with a model layer's file (`ModelOptions`): a COLLADA document's textures, the URL of each by
 * its path; the folder web-ifc is loaded from for an IFC file */
export interface ModelGiven {
  images?: Record<string, string>;
  webIfc?: string;
}

/** @internal The load of a model layer's file (`ModelTaskHost.start`): at rest, urgent */
export const modelLoad = (
  id: number,
  url: string,
  format: ModelFormat,
  { images, webIfc }: ModelGiven = {},
): Extract<WorkerRequest, { type: 'load' }> => ({
  type: 'load',
  id,
  url,
  transform: new Float64Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
  priority: 'high',
  format,
  ...(images ? { images } : {}),
  ...(webIfc ? { webIfc } : {}),
});

/** Where the decoding workers load the decoders' modules from (absolute URLs), each with the first tile that needs it */
export interface DecoderModules {
  /** The Draco module (`isard_draco_bg.wasm`, `bindings/draco`): a tile's Draco geometry decoded */
  draco: string;
  /** The KTX2 module (`isard_ktx2_bg.wasm`, `bindings/ktx2`): KTX2 images transcoded for the GPU */
  ktx2: string;
  /** The COLLADA module (`isard_collada_bg.wasm`, `bindings/collada`): a COLLADA model read */
  collada: string;
  /** The IFC module (`isard_ifc_bg.wasm`, `bindings/ifc`): an IFC file read and kept open, its parts meshed by web-ifc
   * put together storey by storey */
  ifc: string;
}

/** A raster tile's image and its four edges' pixels: the top and bottom rows from the left, the left and right columns
 * from the top, `size` RGBA8 pixels each (`raster::blank::edges`) */
export interface DecodedImage {
  bitmap: ImageBitmap;
  edges: Uint8Array<ArrayBuffer>;
}

export type WorkerRequest =
  /** The page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  | { type: 'requests'; rules: RequestRules }
  | {
      type: 'init';
      /** URL of the 3D Tiles module (`isard_tiles3d_bg.wasm`), loaded with the first tile */
      tiles3d: string;
      /** URLs of the Draco, KTX2 and COLLADA modules, loaded on first use */
      decoders: DecoderModules;
      formats: TextureFormats;
      /** URL of the point cloud module (`isard_points_bg.wasm`), loaded with the first COPC chunk */
      points: string;
      /** URL of the SOG module (`isard_sog_bg.wasm`), loaded with the first SOG file */
      sog: string;
      /** URL of the Potree module (`isard_potree_bg.wasm`), loaded with the first BROTLI Potree node */
      potree: string;
    }
  | {
      /** A 3D Tiles content's task (`Tiles3dTaskHost.start`: `Tiles3dTask::to_bytes`) */
      type: 'tiles3d';
      id: number;
      input: Uint8Array<ArrayBuffer>;
    }
  | {
      /** A model layer's file */
      type: 'load';
      id: number;
      url: string;
      /** A COLLADA document's place */
      transform: Float64Array;
      priority?: 'high' | 'low';
      /** Its format (`addModels`'s `format`). A COLLADA document's textures are fetched next to it */
      format: ModelFormat;
      /** A COLLADA document's textures the page gives (`addModels`'s `images`): the URL of each by its path */
      images?: Record<string, string>;
      /** The folder of web-ifc's module and WebAssembly for an IFC file (`addModels`'s `webIfc`; `WEB_IFC` without) */
      webIfc?: string;
    }
  | {
      type: 'points';
      id: number;
      url: string;
      offset: number;
      size: number;
      laz: Uint8Array;
      layout: Float64Array;
      grid: Float64Array;
      count: number;
      priority?: 'high' | 'low';
    }
  | {
      /** The files of a vector tile of LiDAR HD's tiles (`tile`: zoom, column, row) at `url`, as bytes
       * (`isard_layers::lidar::files::to_bytes`) */
      type: 'lidarHdTile';
      id: number;
      url: string;
      tile: number[];
    }
  | {
      /** An EPT node: its whole LAS or LAZ file, positioned by `grid` */
      type: 'pointsFile';
      id: number;
      url: string;
      grid: Float64Array;
      priority?: 'high' | 'low';
    }
  | {
      /** A Potree node: its range of `octree.bin` (2.0) or its whole file (1.x, `size` 0), stored as `layout` says (`potree::Layout::numbers`) */
      type: 'potree';
      id: number;
      url: string;
      offset: number;
      size: number;
      layout: Float64Array;
      grid: Float64Array;
      count: number;
      priority?: 'high' | 'low';
    }
  | {
      /** A raster tile's image decoded at `size` × `size`, its four edges' pixels read (`TileLoaderLike.decodeImage`) */
      type: 'image';
      id: number;
      blob: Blob;
      size: number;
    }
  | {
      /** An image's pixels at `size` × `size`, the nearest pixel, read as data (`TileLoaderLike.decodePixels`: a
       * relief's altitudes in their colors) */
      type: 'pixels';
      id: number;
      blob: Blob;
      size: number;
    }
  | {
      /** A feature layer's file read in its kind (`data/files.ts`), by the features module the page compiled: sent
       * with each file (a compiled module is cloned, not compiled again), instantiated with the first */
      type: 'features';
      id: number;
      file: FeatureFileSource;
      kind: GeometryKind;
      module: WebAssembly.Module;
    }
  | { type: 'abort'; id: number }
  /** The model of job `id` is let go (its layer removed, the engine freed): the IFC file kept for it closed */
  | { type: 'forget'; id: number }
  /** The properties of element `element` of the IFC file kept for the model of job `model` (a picked element) */
  | { type: 'ifcProperties'; id: number; model: number; element: number };

export type WorkerReply =
  /** A 3D Tiles content's task done: its words (`Loaded::to_words`), its tile's images prepared for the GPU */
  | ({ type: 'tiles3d'; id: number } & Required<TaskWords>)
  /** A model's file decoded into a mesh in words (`Mesh::to_words`), as the threads hand a model over natively; a glTF
   * binary's images prepared for the GPU */
  | ({ type: 'model'; id: number } & TaskWords)
  /** One storey of an IFC file, as soon as it is meshed (the job goes on until its `last`) */
  | ({ type: 'ifcStorey'; id: number } & IfcStoreyPart)
  /** An element's properties (`IfcFile.properties`' JSON: its sets by name, `{}` for a file not kept) */
  | { type: 'ifcProperties'; id: number; properties: string }
  | { type: 'points'; id: number; vertices: Uint8Array<ArrayBuffer> }
  | { type: 'image'; id: number; image: DecodedImage }
  | { type: 'pixels'; id: number; pixels: Uint8Array<ArrayBuffer> }
  | { type: 'features'; id: number; features: FeatureFileRead }
  | { type: 'error'; id: number; error: string; aborted: boolean };
