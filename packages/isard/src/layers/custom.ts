/** The page's own WebGPU drawing as a layer, called in every frame with the map's matrices and targets */

import type { Engine } from '../engine-type.ts';
import type { GeoMap } from '../map.ts';
import type { LayerHost, LonLat } from '../types.ts';
import type { Camera } from '../wasm/isard.js';
import type { CustomTarget } from '../wasm/isard_webgpu.js';
import { Layer } from './layers.ts';

// ── The page's own 3D content: custom layers, glTF models ──

/** Reports an error of the page without throwing it here: the console shows it, as an uncaught one */
const report = (error: unknown): void => {
  if (typeof reportError === 'function') reportError(error);
  else
    queueMicrotask(() => {
      throw error;
    });
};

/** What a custom layer gets to draw a frame (`CustomLayerInterface.render`) */
export interface CustomFrame {
  /**
   * The model-view-projection matrix of a local frame at a position and altitude (metres above the ellipsoid, as the
   * relief is drawn: times its exaggeration), column-major, WebGPU's clip depth (0 to 1, as three.js's WebGPU renderer
   * takes it): x east, y north, z up, in metres. Made in double precision relative to the camera, so that what is
   * drawn stays exact at any zoom; draw within a few kilometres of the position (or take one matrix per object far
   * apart). Only during `render`.
   */
  matrixAt(lonLat: LonLat, altitude?: number): Float32Array;
  /** The camera of the frame */
  readonly camera: Camera;
  /** Where to draw: a texture at the canvas's size (`width` × `height` device pixels), cleared, laid over the frame at
   * the layer's place, its alpha premultiplied */
  readonly color: GPUTexture;
  readonly format: 'rgba8unorm';
  /** In the `'3d'` mode, the depth of the solid scene (the relief, the buildings, the 3D Tiles) to test against
   * (`depthLoadOp: 'load'`): what it hides of what is drawn is hidden. Copyable into a library's own depth target */
  readonly depth: GPUTexture | undefined;
  readonly depthFormat: 'depth32float';
  readonly width: number;
  readonly height: number;
}

/**
 * A layer drawn by the page with its own WebGPU code, on the map's `GPUDevice`: before every frame's pass, `render`
 * encodes and submits its passes into the layer's color texture (and tests against the scene's depth in the `'3d'`
 * mode); what it draws is laid over the frame at the layer's place. The map is busy drawing meanwhile: `render` reads
 * the frame, not the map (`getCamera` excepted); it may call `requestRender` for an animation.
 *
 * On a browser without WebGPU (the map on its WebGL2 fallback) custom layers are not drawn: the console says so once.
 */
export interface CustomLayerInterface {
  /** A name for the application (the map numbers its layers) */
  id?: string;
  /** `'2d'` (the default): drawn over what is under it; `'3d'`: tested against the depth of the solid scene */
  renderingMode?: '2d' | '3d';
  /** Creates the GPU objects: once added, and again on the device of a new engine (the GPU lost and given back) */
  onAdd?(device: GPUDevice, map: GeoMap): void;
  render(device: GPUDevice, frame: CustomFrame): void;
  /** Frees the GPU objects: the layer is removed, or the map destroyed */
  onRemove?(device: GPUDevice, map: GeoMap): void;
}

/** The model-view-projection of a local frame in the engine running the map (`Engine.customMatrix`) */
/** @internal */
export type CustomMatrix = (lon: number, lat: number, altitude: number) => Float32Array | undefined;

/** The page warned once that custom layers need WebGPU */
let warned = false;

/** A layer drawn by the page's WebGPU code (see `CustomLayerInterface`) */
export class CustomLayer extends Layer {
  /** The device `onAdd` made the layer's objects on (until `onRemove`), and whether it was lost since */
  private device: GPUDevice | undefined;
  private lost = false;
  private readonly matrix: CustomMatrix;
  private readonly camera: () => Camera;

  /** @internal */
  constructor(
    map: LayerHost,
    /** The application's object */
    readonly implementation: CustomLayerInterface,
    private readonly owner: GeoMap,
    matrix: CustomMatrix,
    camera: () => Camera,
  ) {
    super(map);
    this.matrix = matrix;
    this.camera = camera;
  }

  /** @internal */
  protected create(engine: Engine): number {
    const device = engine.gpuDevice();

    if (!device) {
      if (!warned) console.warn('isard: custom layers need WebGPU; on its WebGL2 fallback, the map does not draw them');
      warned = true;
    } else if (device !== this.device) {
      // Once, and again on the device of a new engine (its objects gone with the old one)
      this.device = device;
      this.lost = false;
      device.lost.then(() => {
        if (this.device === device) this.lost = true;
      });
      try {
        this.implementation.onAdd?.(device, this.owner);
      } catch (error) {
        report(error);
      }
    }

    return engine.addCustomLayer(this.draw, this.implementation.renderingMode === '3d');
  }

  /** Called by the engine before the frame's pass with the layer's targets; the page's errors are reported, the frame
   * goes on */
  private readonly draw = (target: CustomTarget): void => {
    const { matrix } = this;
    const camera = this.camera;

    try {
      this.implementation.render(target.device, {
        matrixAt: ([lon, lat], altitude = 0) => {
          const m = matrix(lon, lat, altitude);

          if (!m) throw new Error('isard: frame.matrixAt is only available during render');

          return m;
        },
        get camera() {
          return camera();
        },
        color: target.color,
        format: target.format,
        depth: target.depth,
        depthFormat: target.depthFormat,
        width: target.width,
        height: target.height,
      });
    } catch (error) {
      report(error);
    }
  };

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal The layer is removed or the map destroyed: `onRemove`, unless its device is lost */
  override dispose(): void {
    const device = this.device;

    if (!device) return;
    this.device = undefined;
    if (this.lost) return;
    try {
      this.implementation.onRemove?.(device, this.owner);
    } catch (error) {
      report(error);
    }
  }
}
