/** The page's own WebGPU drawing as a layer, called in every frame with the map's matrices and targets */

import type { Camera, CanvasTarget, CustomTarget, Engine } from '../generated/wasm/isard_webgpu.js';
import type { GeoMap } from '../map.ts';
import type { LayerHost, LonLat, Point } from '../types.ts';
import { webglDepth } from '../util/clip-depth.ts';
import { report } from '../util/report.ts';
import { Layer } from './layers.ts';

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

/** What a custom layer gets to draw a frame into a canvas of its own (`CustomLayerInterface.renderCanvas`) */
export interface CanvasFrame {
  /**
   * The model-view-projection matrix of a local frame at a position and altitude, as `CustomFrame.matrixAt` but in
   * WebGL's clip depth (-1 to 1, as three.js's `WebGLRenderer` takes it): `gl_FragCoord.z` is then the depth to pack
   * in the `'3d'` mode. Only during `renderCanvas`.
   */
  matrixAt(lonLat: LonLat, altitude?: number): Float32Array;
  /** The camera of the frame */
  readonly camera: Camera;
  /** The size to draw at, in device pixels: the canvas is `width` × `height`, or `2 × width` × `height` in the `'3d'`
   * mode */
  readonly width: number;
  readonly height: number;
}

/**
 * A layer drawn by the page with its own code, in every frame, at its place among the layers. Two ways:
 *
 * - `render`: with WebGPU, on the map's `GPUDevice`. Before every frame's pass, `render` encodes and submits its
 *   passes into the layer's color texture (and tests against the scene's depth in the `'3d'` mode).
 * - `renderCanvas`: with a context of the page's own, a WebGL2 library (three.js's `WebGLRenderer`, GLSL shaders), into
 *   a canvas the map copies at the layer's place.
 *
 * `render` is taken when given, else `renderCanvas`. The map is busy drawing meanwhile: both read the frame (its
 * `camera`, its matrices), not the map; they may call `requestRender` for an animation.
 */
export interface CustomLayerInterface {
  /** A name for the application (the map numbers its layers) */
  id?: string;
  /** `'2d'` (the default): drawn over what is under it; `'3d'`: tested against the depth of the solid scene */
  renderingMode?: '2d' | '3d';
  /** Creates the layer's objects once added: on the map's device for `render` (and again on the device of a new
   * engine, the GPU lost and given back), the device undefined for `renderCanvas` */
  onAdd?(device: GPUDevice | undefined, map: GeoMap): void;
  render?(device: GPUDevice, frame: CustomFrame): void;
  /**
   * Draws the frame into the page's canvas and returns it (undefined: nothing this frame). Its alpha premultiplied (a
   * WebGL canvas's), drawn without antialiasing in the `'3d'` mode. There, the canvas is twice as wide: the color on
   * the left half, and on the right half each pixel's depth (`gl_FragCoord.z` with `frame.matrixAt`) packed in 24 bits
   * (`d = round(z × 16777215)`: red its low byte, green the next, blue the high one), alpha 1 where drawn and 0
   * elsewhere. The map lays the color over the frame where the scene does not hide it.
   */
  renderCanvas?(frame: CanvasFrame): HTMLCanvasElement | OffscreenCanvas | undefined;
  /** Frees the layer's objects: the layer is removed, or the map destroyed (with `onAdd`'s device) */
  onRemove?(device: GPUDevice | undefined, map: GeoMap): void;
  /**
   * What the layer drew under a screen point (CSS pixels), for `map.pickFeature`: given, the layer is picked where what
   * it drew shows, before what stands behind it in the `'3d'` mode (over everything in the `'2d'` one), and this
   * answers what is there (`FeatureHit.object`; `isard/three`: three's nearest `Intersection`)
   */
  pick?(point: Point): unknown;
}

/** @internal The model-view-projection of a local frame in the engine running the map (`Engine.customMatrix`) */
export type CustomMatrix = (lon: number, lat: number, altitude: number) => Float32Array | undefined;

/** A layer drawn by the page's own code (see `CustomLayerInterface`) */
export class CustomLayer extends Layer {
  /** The device `onAdd` made the layer's objects on (until `onRemove`), and whether it was lost since; or whether
   * `onAdd` ran for `renderCanvas` */
  private device: GPUDevice | undefined;
  private lost = false;
  private canvas = false;
  private visible = true;
  private readonly matrix: CustomMatrix;

  /** @internal */
  constructor(
    map: LayerHost,
    /** The application's object */
    readonly implementation: CustomLayerInterface,
    private readonly owner: GeoMap,
    matrix: CustomMatrix,
  ) {
    super(map);
    this.matrix = matrix;
  }

  /** @internal */
  protected create(engine: Engine): number {
    const device = engine.gpuDevice();
    const { render, renderCanvas, renderingMode, pick } = this.implementation;
    const depth = renderingMode === '3d';
    const pickable = pick !== undefined;

    if (!render && renderCanvas) {
      if (!this.canvas) {
        this.canvas = true;
        try {
          this.implementation.onAdd?.(undefined, this.owner);
        } catch (error) {
          report(error);
        }
      }

      return this.withVisibility(engine, engine.addCanvasLayer(this.drawCanvas, depth, pickable));
    }
    if (device && device !== this.device) {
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

    return this.withVisibility(engine, engine.addCustomLayer(this.draw, depth, pickable));
  }

  /** Layer `id`, just created in `engine`, hidden if the layer is */
  private withVisibility(engine: Engine, id: number): number {
    if (!this.visible) engine.setLayerVisible(id, false);

    return id;
  }

  /** Shows the layer or hides it: hidden, its drawing functions are not called */
  setVisible(visible: boolean): void {
    this.visible = visible;
    if (this.id >= 0) this.map.engine.setLayerVisible(this.id, visible);
    this.map.requestRender();
  }

  getVisible(): boolean {
    return this.visible;
  }

  /** @internal What the application's `pick` answers at a screen point, its errors reported */
  pickAt(point: Point): unknown {
    try {
      return this.implementation.pick?.(point);
    } catch (error) {
      report(error);

      return undefined;
    }
  }

  /** `matrixAt` of the frame being drawn, its errors outside the callbacks */
  private matrixAt(lonLat: LonLat, altitude: number): Float32Array {
    const m = this.matrix(lonLat[0], lonLat[1], altitude);

    if (!m) throw new Error('isard: frame.matrixAt is only available while the layer draws');

    return m;
  }

  /** Called by the engine before the frame's pass for the page's canvas; the page's errors are reported, nothing
   * drawn */
  private readonly drawCanvas = (target: CanvasTarget): HTMLCanvasElement | OffscreenCanvas | undefined => {
    try {
      return this.implementation.renderCanvas?.({
        matrixAt: (lonLat, altitude = 0) => {
          const matrix = this.matrixAt(lonLat, altitude);

          return matrix.map(webglDepth(matrix));
        },
        camera: target.camera,
        width: target.width,
        height: target.height,
      });
    } catch (error) {
      report(error);

      return undefined;
    }
  };

  /** Called by the engine before the frame's pass with the layer's targets; the page's errors are reported, the frame
   * goes on */
  private readonly draw = (target: CustomTarget): void => {
    try {
      this.implementation.render?.(target.device, {
        matrixAt: (lonLat, altitude = 0) => this.matrixAt(lonLat, altitude),
        camera: target.camera,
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

    if (this.canvas) {
      this.canvas = false;
      try {
        this.implementation.onRemove?.(undefined, this.owner);
      } catch (error) {
        report(error);
      }
    }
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
