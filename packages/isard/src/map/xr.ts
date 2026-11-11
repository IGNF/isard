/**
 * Immersive sessions (WebXR, #185): the map in a headset (`'immersive-vr'`) or laid in the room through a phone or a
 * headset's cameras (`'immersive-ar'`). Drawn through the engine's WebGL2 fallback: the session's layer
 * (`XRWebGLLayer`) on the map's own WebGL2 context, each eye drawn by the engine (`Engine.renderXr`) in the session's
 * frames, the map's own frames paused meanwhile.
 */

import type { LonLat } from '../types.ts';

/** Where the map stands in the room */
export interface XRPlacement {
  /** The point of the map at the room's origin, on the floor (default the map's center) */
  center?: LonLat;
  /** Its altitude, metres above the ellipsoid as the relief is drawn (default the ground there) */
  altitude?: number;
  /** Metres of the map a metre of the room: 1 the city round you (the default in VR), 1000 a kilometre on a table (the
   * default in AR) */
  scale?: number;
  /** Degrees clockwise from the room's forward to the map's north (default 0) */
  heading?: number;
  /** Metres of the room above its floor the map's point stands at: 0 standing in the city (the default in VR), a
   * table's height (0.8, the default in AR) */
  lift?: number;
}

export interface XROptions extends XRPlacement {
  /** The session's reference space (default `'local-floor'`: its origin on the floor) */
  referenceSpace?: 'local-floor' | 'local';
}

/** An immersive session of the map (`GeoMap.enterXR`) */
export interface MapXRSession {
  /** Moves the map in the room */
  setPlacement(placement: XRPlacement): void;
  /** Ends the session: the map drawn in its page again */
  end(): Promise<void>;
  /** Resolves once the session has ended, by `end` or by the device */
  ended: Promise<void>;
}

/** The WebXR API the session uses (the DOM's types have none) */
interface XRView {
  projectionMatrix: Float32Array;
  transform: { inverse: { matrix: Float32Array } };
}
interface XRFrameLike {
  getViewerPose(space: unknown): { views: readonly XRView[] } | null;
}
interface XRWebGLLayerLike {
  framebuffer: WebGLFramebuffer | null;
  framebufferWidth: number;
  framebufferHeight: number;
  getViewport(view: XRView): { x: number; y: number; width: number; height: number } | null;
}
interface XRSessionLike {
  requestReferenceSpace(type: string): Promise<unknown>;
  requestAnimationFrame(callback: (time: number, frame: XRFrameLike) => void): number;
  updateRenderState(state: { baseLayer: unknown; depthNear?: number; depthFar?: number }): void;
  addEventListener(type: 'end', listener: () => void): void;
  end(): Promise<void>;
}
interface XRSystemLike {
  isSessionSupported(mode: string): Promise<boolean>;
  requestSession(mode: string, options?: { optionalFeatures?: string[] }): Promise<XRSessionLike>;
}

/** The engine's drawing of a session's frame (`Engine.renderXr`: the WebGL2 fallback's) */
type RenderXr = (
  framebuffer: WebGLFramebuffer | undefined,
  width: number,
  height: number,
  eyes: Float64Array,
  placement: Float64Array,
) => boolean;

const hasRenderXr = (engine: unknown): engine is { renderXr: RenderXr } =>
  typeof engine === 'object' && engine !== null && typeof Reflect.get(engine, 'renderXr') === 'function';

/** What a session needs of its map */
export interface XRHost {
  engine(): unknown;
  renderer(): 'webgpu' | 'webgl2';
  canvas(): HTMLCanvasElement;
  center(): LonLat;
  /** The ground's altitude at a point, if its relief is loaded */
  elevationAt(lonLat: LonLat): number | undefined;
  /** The map's own frames paused (true) or drawn again (false) */
  pause(paused: boolean): void;
}

const isXRSystem = (value: unknown): value is XRSystemLike =>
  typeof value === 'object' && value !== null && 'requestSession' in value;

/** Whether this browser offers sessions of `mode` */
export const xrSupported = async (mode: 'immersive-vr' | 'immersive-ar'): Promise<boolean> => {
  const xr: unknown = Reflect.get(navigator, 'xr');

  return isXRSystem(xr) && xr.isSessionSupported(mode).catch(() => false);
};

/** Starts an immersive session of the map */
export const startXR = async (
  host: XRHost,
  mode: 'immersive-vr' | 'immersive-ar',
  options: XROptions = {},
): Promise<MapXRSession> => {
  const xr: unknown = Reflect.get(navigator, 'xr');

  if (!isXRSystem(xr)) throw new Error('isard: this browser has no WebXR');
  if (host.renderer() !== 'webgl2') {
    throw new Error(
      "isard: an immersive session draws through the WebGL2 fallback: create the map with `renderer: 'webgl2'`",
    );
  }

  const gl = host.canvas().getContext('webgl2');

  if (!gl) throw new Error('isard: the map has no WebGL2 context');
  // The context made fit for the session's device (the DOM's types have no WebXR)
  const compatible: unknown = Reflect.get(gl, 'makeXRCompatible');

  if (typeof compatible === 'function') await Reflect.apply(compatible, gl, []);

  const session = await xr.requestSession(mode, { optionalFeatures: ['local-floor'] });
  const Layer: unknown = Reflect.get(globalThis, 'XRWebGLLayer');

  if (typeof Layer !== 'function') throw new Error('isard: this browser has no XRWebGLLayer');

  const layer = Reflect.construct(Layer, [session, gl]) as XRWebGLLayerLike;

  session.updateRenderState({ baseLayer: layer, depthNear: 0.05, depthFar: 100_000 });

  const space = await session
    .requestReferenceSpace(options.referenceSpace ?? 'local-floor')
    .catch(() => session.requestReferenceSpace('local'));
  const place = (p: XRPlacement): Float64Array => {
    const center = p.center ?? host.center();

    return Float64Array.of(
      center[0],
      center[1],
      p.altitude ?? host.elevationAt(center) ?? 0,
      p.scale ?? (mode === 'immersive-ar' ? 1000 : 1),
      p.heading ?? 0,
      p.lift ?? (mode === 'immersive-ar' ? 0.8 : 0),
    );
  };
  let placement = place(options);
  let running = true;
  const frame = (_time: number, xrFrame: XRFrameLike) => {
    if (!running) return;
    session.requestAnimationFrame(frame);

    const pose = xrFrame.getViewerPose(space);

    if (!pose) return;

    // Each eye: its viewport, its projection, its view (the inverse of its pose)
    const eyes = pose.views.flatMap((view) => {
      const viewport = layer.getViewport(view);

      return viewport
        ? [
            viewport.x,
            viewport.y,
            viewport.width,
            viewport.height,
            ...view.projectionMatrix,
            ...view.transform.inverse.matrix,
          ]
        : [];
    });

    const engine = host.engine();

    if (hasRenderXr(engine)) {
      // No framebuffer: the canvas's own (WebXR's default framebuffer)
      engine.renderXr(
        layer.framebuffer ?? undefined,
        layer.framebufferWidth,
        layer.framebufferHeight,
        Float64Array.from(eyes),
        placement,
      );
    }
  };
  const ended = new Promise<void>((resolve) => {
    session.addEventListener('end', () => {
      running = false;
      host.pause(false);
      resolve();
    });
  });

  host.pause(true);
  session.requestAnimationFrame(frame);

  return {
    setPlacement: (p) => {
      placement = place(p);
    },
    end: async () => {
      await session.end().catch(() => undefined);
      await ended;
    },
    ended,
  };
};
