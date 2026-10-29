/** The page's own WebGL drawing as a layer, called in every frame with the map's matrices */

import type { Engine } from '../engine-type.ts';
import type { GeoMap } from '../map.ts';
import type { LayerHost, LonLat } from '../types.ts';
import type { Camera } from '../wasm/isard.js';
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
   * relief is drawn: times its exaggeration), column-major for `uniformMatrix4fv` or a three.js camera: x east, y
   * north, z up, in metres. Made in double precision relative to the camera, so that what is drawn stays exact at
   * any zoom; draw within a few kilometres of the position (or take one matrix per object far apart). Only during
   * `render`.
   */
  matrixAt(lonLat: LonLat, altitude?: number): Float32Array;
  /** The camera of the frame */
  readonly camera: Camera;
}

/**
 * A layer drawn by the page with its own WebGL code, as MapLibre's `CustomLayerInterface`: `render` is called at the
 * layer's place in every frame drawn. It starts with the canvas bound, its viewport set, blending on (`SRC_ALPHA`,
 * `ONE_MINUS_SRC_ALPHA`), no culling, and in `'3d'` mode the depth test on (`LEQUAL`, depth written): the relief, the
 * buildings and the 3D Tiles hide what it draws and what it draws hides them. Whatever WebGL state it changes is set
 * back afterwards; a library that caches the WebGL state (three.js) must forget it first (`renderer.resetState()`).
 *
 * The map is busy drawing meanwhile: `render` reads the frame, not the map (`getCamera` excepted); it may call
 * `requestRender` for an animation.
 */
export interface CustomLayerInterface {
  /** A name for the application (the map numbers its layers) */
  id?: string;
  /** `'2d'` (the default): drawn over what is under it; `'3d'`: with the depth buffer of the 3D layers */
  renderingMode?: '2d' | '3d';
  /** Creates the WebGL objects: once added, and again after the WebGL context was lost and restored */
  onAdd?(gl: WebGL2RenderingContext, map: GeoMap): void;
  render(gl: WebGL2RenderingContext, frame: CustomFrame): void;
  /** Frees the WebGL objects: the layer is removed, or the map destroyed */
  onRemove?(gl: WebGL2RenderingContext, map: GeoMap): void;
}

/** The model-view-projection of a local frame in the engine running the map (`Engine.customMatrix`) */
/** @internal */
export type CustomMatrix = (lon: number, lat: number, altitude: number) => Float32Array | undefined;

/** A layer drawn by the page's WebGL code (see `CustomLayerInterface`) */
export class CustomLayer extends Layer {
  /** The map's WebGL context, and whether `onAdd` made the layer's objects there (until `onRemove`) */
  private readonly gl: WebGL2RenderingContext;
  private added = false;
  /** The context was lost since `onAdd`: its objects are gone */
  private stale = false;
  private readonly lost = () => {
    this.stale = true;
  };
  private readonly frame: CustomFrame;

  /** @internal */
  constructor(
    map: LayerHost,
    /** The application's object */
    readonly implementation: CustomLayerInterface,
    private readonly canvas: HTMLCanvasElement,
    private readonly owner: GeoMap,
    matrix: CustomMatrix,
    camera: () => Camera,
  ) {
    super(map);
    // The context the engine made on the canvas (none once it is lost)
    const gl = canvas.getContext('webgl2');

    if (!gl) throw new Error('isard: a custom layer needs the WebGL2 context of the map');
    this.gl = gl;
    this.frame = {
      matrixAt: ([lon, lat], altitude = 0) => {
        const m = matrix(lon, lat, altitude);

        if (!m) throw new Error('isard: frame.matrixAt is only available during render');

        return m;
      },
      get camera() {
        return camera();
      },
    };
  }

  /** @internal */
  protected create(engine: Engine): number {
    // Once, and again on a context restored (not when the map moves onto another engine: the same context)
    if (!this.added || this.stale) {
      if (!this.added) this.canvas.addEventListener('webglcontextlost', this.lost);
      this.added = true;
      this.stale = false;
      this.implementation.onAdd?.(this.gl, this.owner);
    }

    return engine.addCustomLayer(this.draw, this.implementation.renderingMode === '3d');
  }

  /** Called by the engine at the layer's place in the frame; the page's errors are reported, the frame goes on */
  private readonly draw = (): void => {
    try {
      this.implementation.render(this.gl, this.frame);
    } catch (error) {
      report(error);
    }
  };

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal The layer is removed or the map destroyed: `onRemove`, unless the context is lost */
  override dispose(): void {
    if (!this.added) return;
    this.added = false;
    this.canvas.removeEventListener('webglcontextlost', this.lost);
    if (this.stale) return;
    try {
      this.implementation.onRemove?.(this.gl, this.owner);
    } catch (error) {
      report(error);
    }
  }
}
