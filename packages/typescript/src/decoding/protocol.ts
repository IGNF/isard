/** Messages between the main thread and the decoding workers */

import type { RequestRules } from '../util/requests.ts';
import type { DecodedTile, TextureFormats } from '../wasm/isard_tiles3d.js';
import type { DecoderModules } from './decoders.ts';

export type WorkerRequest =
  /** The page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  | { type: 'requests'; rules: RequestRules }
  | {
      type: 'init';
      /** URL of the 3D Tiles module (`isard_tiles3d_bg.wasm`), loaded with the first tile */
      tiles3d: string;
      /** URLs of the Draco and KTX2 modules, loaded on first use */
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
      type: 'load';
      id: number;
      url: string;
      transform: Float64Array;
      yUp: boolean;
      reload: boolean;
      /** Its vertices quantized (a 3D Tiles layer's tile; a model's keep f32) */
      quantized: boolean;
      /** Its opaque images compressed for the GPU, BC1 or ETC1 (a 3D Tiles layer's, unless `compressTextures: false`) */
      compressed: boolean;
      priority?: 'high' | 'low';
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
       * (`isard_lidar::files::to_bytes`) */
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
  | { type: 'abort'; id: number }
  | {
      /** The order of a tile's splats along `direction`: their `centers` the first time, kept under `key` */
      type: 'sortSplats';
      id: number;
      key: number;
      centers?: Float32Array;
      direction: Float32Array;
    }
  /** A tile's splat centers no longer sorted: let go */
  | { type: 'forgetSplats'; key: number };

export type WorkerReply =
  | { type: 'tile'; id: number; tile: DecodedTile }
  | { type: 'points'; id: number; vertices: Uint8Array<ArrayBuffer> }
  | { type: 'order'; id: number; order: Uint32Array<ArrayBuffer> }
  | { type: 'error'; id: number; error: string; aborted: boolean };
