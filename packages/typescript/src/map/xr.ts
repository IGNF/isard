/**
 * Immersive sessions (WebXR, #185): the map in a headset (`'immersive-vr'`) or laid in the room through a phone or a
 * headset's cameras (`'immersive-ar'`), each eye drawn by the engine in the session's frames, the map's own frames
 * paused meanwhile. Through WebGPU where the browser binds WebXR to it (`XRGPUBinding`): a projection layer of the
 * map's own device, an eye a layer of its texture (`Engine.renderXrTexture`); on the WebGL2 fallback, the session's
 * layer (`XRWebGLLayer`) on the map's own WebGL2 context (`Engine.renderXr`).
 */

import type { FeatureHit, LonLat } from '../types.ts';
import { anchor, groundHit, Hands, type Placed, toMap, type Vec3 } from './xr-hands.ts';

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

/** A controller's trigger pressed while its ray met the map (`XROptions.onSelect`) */
export interface XRSelectEvent {
  /** Where the ray met the map's ground (the plane at its point's altitude: the relief and buildings left out),
   * undefined if it did not (a ray pointing at a façade, up the sky) */
  lonLat?: LonLat;
  /** The feature the ray points at, nearest along it (a building, a road, a fill, a 3D tile): its layer handle and
   * index, as `map.pickFeature` gives them */
  feature?: FeatureHit;
  /** The controller's hand */
  hand: 'left' | 'right' | 'none';
}

export interface XROptions extends XRPlacement {
  /** The session's reference space (default `'local-floor'`: its origin on the floor) */
  referenceSpace?: 'local-floor' | 'local';
  /** A trigger pressed on the map's ground takes you there, as you stood (default in VR; not in AR, the map on its
   * table) */
  teleport?: boolean;
  /** Called as a controller's trigger is pressed with its ray on the map's ground or on a feature (a tap on a phone's
   * screen too), a frame or two later: the GPU's picking read back */
  onSelect?: (event: XRSelectEvent) => void;
  /** In AR, the map laid on a real surface: it follows the one the device looks at (a table, the floor; WebXR's
   * hit-test) until a tap or a trigger lays it there, its `center` on it (default true where the device finds
   * surfaces; else, or false, the map stands at its `lift` in front of you at once) */
  surface?: boolean;
}

/** An immersive session of the map (`GeoMap.enterXR`) */
export interface MapXRSession {
  /** Moves the map in the room */
  setPlacement(placement: XRPlacement): void;
  /** Where the map stands in the room now: as set, or as the controllers moved it (a teleport, the hands gripping) */
  getPlacement(): Required<XRPlacement>;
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
interface XRPoseLike {
  transform: { position: { x: number; y: number; z: number }; matrix: Float32Array };
}
interface XRFrameLike {
  getViewerPose(space: unknown): (XRPoseLike & { views: readonly XRView[] }) | null;
  getPose(space: unknown, base: unknown): XRPoseLike | null;
  /** The surfaces a hit-test source meets this frame, nearest first (where the device has the hit-test module) */
  getHitTestResults?(source: XRHitTestSourceLike): readonly { getPose(base: unknown): XRPoseLike | null }[];
}
interface XRHitTestSourceLike {
  cancel(): void;
}
interface XRInputSourceLike {
  handedness: 'left' | 'right' | 'none';
  /** `'tracked-pointer'` a controller or a hand, `'screen'` a tap on a phone, `'gaze'` the head */
  targetRayMode: string;
  targetRaySpace: unknown;
  gripSpace?: unknown;
}
/** A controller's event: its source, the frame it came in */
interface XRInputEventLike {
  inputSource: XRInputSourceLike;
  frame: XRFrameLike;
}
interface XRWebGLLayerLike {
  framebuffer: WebGLFramebuffer | null;
  framebufferWidth: number;
  framebufferHeight: number;
  getViewport(view: XRView): { x: number; y: number; width: number; height: number } | null;
}
/** A projection layer's image of a view, through WebGPU */
interface XRGPUSubImageLike {
  colorTexture: GPUTexture;
  viewport: { x: number; y: number; width: number; height: number };
  getViewDescriptor(): { baseArrayLayer?: number };
}
interface XRGPUBindingLike {
  getPreferredColorFormat(): GPUTextureFormat;
  createProjectionLayer(init: { colorFormat: GPUTextureFormat }): unknown;
  getViewSubImage(layer: unknown, view: XRView): XRGPUSubImageLike;
}
interface XRSessionLike {
  requestReferenceSpace(type: string): Promise<unknown>;
  requestAnimationFrame(callback: (time: number, frame: XRFrameLike) => void): number;
  updateRenderState(state: { baseLayer?: unknown; layers?: unknown[]; depthNear?: number; depthFar?: number }): void;
  readonly inputSources: Iterable<XRInputSourceLike>;
  requestHitTestSource?(options: { space: unknown }): Promise<XRHitTestSourceLike>;
  addEventListener(type: 'end', listener: () => void): void;
  addEventListener(type: 'select' | 'squeezestart' | 'squeezeend', listener: (event: XRInputEventLike) => void): void;
  end(): Promise<void>;
}
interface XRSystemLike {
  isSessionSupported(mode: string): Promise<boolean>;
  requestSession(
    mode: string,
    options?: { requiredFeatures?: string[]; optionalFeatures?: string[] },
  ): Promise<XRSessionLike>;
}

/** The engine's drawing of a session's frame (`Engine.renderXr`: the WebGL2 fallback's) */
type RenderXr = (
  framebuffer: WebGLFramebuffer | undefined,
  width: number,
  height: number,
  eyes: Float64Array,
  placement: Float64Array,
  rays: Float64Array,
) => boolean;

/** Metres of the room a controller's ray reaches the ground within: a city round you (VR), a table (AR) */
const VR_REACH = 300;
const AR_REACH = 5;
/** Metres of the room a ray meeting nothing is drawn along */
const RAY_METRES = 3;

/** A hit-test source along the viewer's gaze (the middle of a phone's screen, ahead of a headset), if the session has
 * the module */
const surfaceSource = async (session: XRSessionLike): Promise<XRHitTestSourceLike | undefined> => {
  if (!session.requestHitTestSource) return undefined;

  const viewer = await session.requestReferenceSpace('viewer').catch(() => undefined);

  return viewer === undefined ? undefined : session.requestHitTestSource({ space: viewer }).catch(() => undefined);
};

/** The engine's picking along a controller's ray (`Engine.requestPickXr`, the WebGL2 fallback's), its answer read as
 * `map.pick`'s */
interface PickXr {
  requestPickXr(ray: Float64Array, placement: Float64Array, ground: Float64Array): number;
  pollPick(id: number): { hit?: { layer: number; index: number } } | undefined;
}

const hasPickXr = (engine: unknown): engine is PickXr =>
  typeof engine === 'object' &&
  engine !== null &&
  typeof Reflect.get(engine, 'requestPickXr') === 'function' &&
  typeof Reflect.get(engine, 'pollPick') === 'function';

/** Frames of the session a controller's picking waits for its answer at most */
const MAX_PICK_FRAMES = 30;

/** A placement as the engine takes it (`renderXr`, `requestPickXr`): longitude, latitude, altitude, scale, heading,
 * lift */
const placementOf = ({ center: [lon, lat], altitude, scale, heading, lift }: Placed): Float64Array =>
  Float64Array.of(lon, lat, altitude, scale, heading, lift);

const hasRenderXr = (engine: unknown): engine is { renderXr: RenderXr } =>
  typeof engine === 'object' && engine !== null && typeof Reflect.get(engine, 'renderXr') === 'function';

/** The engine's drawing of a session's frame through WebGPU (`Engine.renderXrTexture`), and its device */
interface RenderXrTexture {
  renderXrTexture(
    texture: GPUTexture,
    format: string,
    width: number,
    height: number,
    layers: number,
    eyes: Float64Array,
    eyeLayers: Uint32Array,
    placement: Float64Array,
    rays: Float64Array,
  ): boolean;
  gpuDevice(): GPUDevice | undefined;
}

const hasRenderXrTexture = (engine: unknown): engine is RenderXrTexture =>
  typeof engine === 'object' &&
  engine !== null &&
  typeof Reflect.get(engine, 'renderXrTexture') === 'function' &&
  typeof Reflect.get(engine, 'gpuDevice') === 'function';

/** WebXR's binding of WebGPU, where the browser has it */
const gpuBindingClass = (): (new (session: XRSessionLike, device: GPUDevice) => XRGPUBindingLike) | undefined => {
  const Binding: unknown = Reflect.get(globalThis, 'XRGPUBinding');

  return typeof Binding === 'function'
    ? (Binding as new (
        session: XRSessionLike,
        device: GPUDevice,
      ) => XRGPUBindingLike)
    : undefined;
};

/** A WebGPU session's projection (its depth 0 to 1) with OpenGL's depth (-1 to 1), as the engine takes them all:
 * z' = 2z - w */
export const openGlDepth = (projection: ArrayLike<number>): number[] =>
  Array.from(projection, (value, k) => (k % 4 === 2 ? 2 * value - (projection[k + 1] ?? 0) : value));

/**
 * Runs `make` (a WebGPU engine's creation) with the adapters WebGPU gives fit for an immersive session
 * (`xrCompatible`) where the browser binds WebXR to WebGPU: `XRGPUBinding` refuses a device of any other adapter, and
 * no device can be made fit afterwards. An adapter the browser cannot give so (no XR device) is asked again as usual.
 */
export const withXrAdapters = async <T>(make: () => Promise<T>): Promise<T> => {
  const gpu: unknown = typeof navigator === 'undefined' ? undefined : Reflect.get(navigator, 'gpu');
  const request: unknown = gpu && typeof gpu === 'object' ? Reflect.get(gpu, 'requestAdapter') : undefined;

  if (!gpu || typeof gpu !== 'object' || typeof request !== 'function' || !gpuBindingClass()) return make();

  const own = Object.hasOwn(gpu, 'requestAdapter');
  const ask = (options: object): Promise<unknown> => Reflect.apply(request, gpu, [options]);

  Reflect.set(gpu, 'requestAdapter', async (options: object = {}) => {
    const fit = await ask({ ...options, xrCompatible: true }).catch(() => null);

    return fit ?? ask(options);
  });
  try {
    return await make();
  } finally {
    if (own) Reflect.set(gpu, 'requestAdapter', request);
    else Reflect.deleteProperty(gpu, 'requestAdapter');
  }
};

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
  /** The layer handle and feature of an engine's picking hit */
  featureAt(hit: { layer: number; index: number }): FeatureHit | undefined;
}

const isXRSystem = (value: unknown): value is XRSystemLike =>
  typeof value === 'object' && value !== null && 'requestSession' in value;

/** Whether this browser offers sessions of `mode` */
export const xrSupported = async (mode: 'immersive-vr' | 'immersive-ar'): Promise<boolean> => {
  const xr: unknown = Reflect.get(navigator, 'xr');

  return isXRSystem(xr) && xr.isSessionSupported(mode).catch(() => false);
};

/** What a session's frames are drawn into: the session, and the drawing of a frame's views by the engine */
interface Presenter {
  session: XRSessionLike;
  draw(engine: unknown, views: readonly XRView[], placement: Float64Array, rays: Float64Array): void;
}

/** The depths the sessions' projections clip at, metres of the room */
const DEPTHS = { depthNear: 0.05, depthFar: 100_000 };

/** A session drawn through WebGPU: a projection layer of an `XRGPUBinding` of the map's own device (its adapter asked
 * fit for it, `withXrAdapters`), each eye into its layer of the layer's texture */
const webGpuPresenter = async (
  xr: XRSystemLike,
  host: XRHost,
  mode: string,
  optionalFeatures: string[],
): Promise<Presenter> => {
  const Binding = gpuBindingClass();
  const engine = host.engine();
  const device = hasRenderXrTexture(engine) ? engine.gpuDevice() : undefined;

  if (!Binding || !device) {
    throw new Error(
      "isard: this browser does not bind WebXR to WebGPU (XRGPUBinding): create the map with `renderer: 'webgl2'`",
    );
  }

  const session = await xr.requestSession(mode, { requiredFeatures: ['webgpu'], optionalFeatures });
  let binding: XRGPUBindingLike;

  try {
    binding = new Binding(session, device);
  } catch (error) {
    await session.end().catch(() => undefined);
    throw new Error(
      `isard: the map's GPU device cannot draw the session (${String(error)}): create the map with \`renderer: 'webgl2'\``,
    );
  }

  const format = binding.getPreferredColorFormat();
  const layer = binding.createProjectionLayer({ colorFormat: format });

  session.updateRenderState({ layers: [layer], ...DEPTHS });

  return {
    session,
    draw: (current, views, placement, rays) => {
      if (!hasRenderXrTexture(current)) return;

      const images = views.map((view) => ({ view, image: binding.getViewSubImage(layer, view) }));
      // One texture for all the views, a layer each
      const texture = images[0]?.image.colorTexture;

      if (!texture) return;

      // Each eye: its viewport, its projection (OpenGL's depth), its view (the inverse of its pose)
      const eyes = images.flatMap(({ view, image: { viewport } }) => [
        viewport.x,
        viewport.y,
        viewport.width,
        viewport.height,
        ...openGlDepth(view.projectionMatrix),
        ...view.transform.inverse.matrix,
      ]);
      const layers = Uint32Array.from(images, ({ image }) => image.getViewDescriptor().baseArrayLayer ?? 0);

      current.renderXrTexture(
        texture,
        format,
        texture.width,
        texture.height,
        texture.depthOrArrayLayers,
        Float64Array.from(eyes),
        layers,
        placement,
        rays,
      );
    },
  };
};

/** A session drawn on the WebGL2 fallback: its layer (`XRWebGLLayer`) on the map's own WebGL2 context, made fit for
 * the session's device */
const webGlPresenter = async (
  xr: XRSystemLike,
  host: XRHost,
  mode: string,
  optionalFeatures: string[],
): Promise<Presenter> => {
  const gl = host.canvas().getContext('webgl2');

  if (!gl) throw new Error('isard: the map has no WebGL2 context');
  // The context made fit for the session's device (the DOM's types have no WebXR)
  const compatible: unknown = Reflect.get(gl, 'makeXRCompatible');

  if (typeof compatible === 'function') await Reflect.apply(compatible, gl, []);

  const session = await xr.requestSession(mode, { optionalFeatures });
  const Layer: unknown = Reflect.get(globalThis, 'XRWebGLLayer');

  if (typeof Layer !== 'function') throw new Error('isard: this browser has no XRWebGLLayer');

  const layer = Reflect.construct(Layer, [session, gl]) as XRWebGLLayerLike;

  session.updateRenderState({ baseLayer: layer, ...DEPTHS });

  return {
    session,
    draw: (engine, views, placement, rays) => {
      if (!hasRenderXr(engine)) return;

      // Each eye: its viewport, its projection, its view (the inverse of its pose)
      const eyes = views.flatMap((view) => {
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

      // No framebuffer: the canvas's own (WebXR's default framebuffer)
      engine.renderXr(
        layer.framebuffer ?? undefined,
        layer.framebufferWidth,
        layer.framebufferHeight,
        Float64Array.from(eyes),
        placement,
        rays,
      );
    },
  };
};

/** Starts an immersive session of the map */
export const startXR = async (
  host: XRHost,
  mode: 'immersive-vr' | 'immersive-ar',
  options: XROptions = {},
): Promise<MapXRSession> => {
  const xr: unknown = Reflect.get(navigator, 'xr');

  if (!isXRSystem(xr)) throw new Error('isard: this browser has no WebXR');

  const ar = mode === 'immersive-ar';
  const optionalFeatures = ar ? ['local-floor', 'hit-test'] : ['local-floor'];
  const { session, draw } =
    host.renderer() === 'webgpu'
      ? await webGpuPresenter(xr, host, mode, optionalFeatures)
      : await webGlPresenter(xr, host, mode, optionalFeatures);

  const space = await session
    .requestReferenceSpace(options.referenceSpace ?? 'local-floor')
    .catch(() => session.requestReferenceSpace('local'));
  const place = (p: XRPlacement): Placed => {
    const center = p.center ?? host.center();

    return {
      center,
      altitude: p.altitude ?? host.elevationAt(center) ?? 0,
      scale: p.scale ?? (ar ? 1000 : 1),
      heading: p.heading ?? 0,
      lift: p.lift ?? (ar ? 0.8 : 0),
    };
  };
  let placed = place(options);
  // The altitude follows the ground where the map moves to, unless it was set
  let altitudeSet = options.altitude !== undefined;
  const moveTo = (next: Placed) => {
    placed = altitudeSet ? next : { ...next, altitude: host.elevationAt(next.center) ?? next.altitude };
  };
  // In AR, the surface the device looks at, which the map follows until it is laid there
  let surface = ar && (options.surface ?? true) ? await surfaceSource(session) : undefined;
  /** The point of the map laid on the surface; whether the last frame found a surface to lay it on */
  let laid = placed.center;
  let found = false;
  const lay = () => {
    surface?.cancel();
    surface = undefined;
  };
  const reach = ar ? AR_REACH : VR_REACH;
  const teleport = options.teleport ?? !ar;
  const hands = new Hands<XRInputSourceLike>();
  /** A controller's ray (its origin and direction, room metres), and where it meets the map's ground */
  const rayOf = (source: XRInputSourceLike, xrFrame: XRFrameLike) => {
    const pose = xrFrame.getPose(source.targetRaySpace, space);

    if (!pose) return undefined;

    const { position, matrix } = pose.transform;
    const origin: Vec3 = [position.x, position.y, position.z];
    // The ray along the pose's -z
    const direction: Vec3 = [-(matrix[8] ?? 0), -(matrix[9] ?? 0), -(matrix[10] ?? 0)];

    return { origin, direction, hit: groundHit(placed, origin, direction, reach) };
  };
  /** The hands' places (their grip, else their ray's origin), room metres */
  const handsAt = (xrFrame: XRFrameLike) =>
    new Map(
      [...session.inputSources].flatMap((source): [XRInputSourceLike, Vec3][] => {
        const pose = xrFrame.getPose(source.gripSpace ?? source.targetRaySpace, space);
        const at = pose?.transform.position;

        return at ? [[source, [at.x, at.y, at.z]]] : [];
      }),
    );
  /** The controllers' pickings in flight: their request, the frames waited, what the trigger met on the ground */
  const picks: { id: number; frames: number; lonLat: LonLat | undefined; hand: XRSelectEvent['hand'] }[] = [];
  /** The answers come in: each selection with the feature its ray points at, if it met something */
  const answer = (engine: PickXr) => {
    for (const pick of [...picks]) {
      const result = engine.pollPick(pick.id);

      pick.frames += 1;
      if (!result && pick.frames < MAX_PICK_FRAMES) continue;
      picks.splice(picks.indexOf(pick), 1);

      const feature = result?.hit && host.featureAt(result.hit);

      if (pick.lonLat || feature) {
        options.onSelect?.({
          hand: pick.hand,
          ...(pick.lonLat && { lonLat: pick.lonLat }),
          ...(feature && { feature }),
        });
      }
    }
  };
  let running = true;
  const frame = (_time: number, xrFrame: XRFrameLike) => {
    if (!running) return;
    session.requestAnimationFrame(frame);

    const engine = host.engine();

    if (picks.length && hasPickXr(engine)) answer(engine);

    const pose = xrFrame.getViewerPose(space);

    if (!pose) return;
    if (hands.gripping) moveTo(hands.move(placed, handsAt(xrFrame)));

    // Still to lay: the map's point on the surface looked at, the surface marked
    const on = surface && xrFrame.getHitTestResults?.(surface)[0]?.getPose(space)?.transform.position;
    const mark: Vec3 | undefined = on ? [on.x, on.y, on.z] : undefined;

    found = mark !== undefined;
    if (mark) placed = anchor({ ...placed, lift: mark[1] }, mark, laid);

    // The controllers' rays (a phone's taps and the head's gaze have none to show): to the ground they meet, else a
    // few metres long
    const rays = [...session.inputSources]
      .filter((source) => source.targetRayMode === 'tracked-pointer')
      .flatMap((source) => {
        const ray = rayOf(source, xrFrame);

        if (!ray) return [];

        const { origin, direction, hit } = ray;
        const length = Math.hypot(...direction) || 1;
        const end = hit ?? origin.map((o, k) => o + ((direction[k] ?? 0) * RAY_METRES) / length);

        return [...origin, ...end, hit ? 1 : 0];
      })
      .concat(mark ? [...mark, ...mark, 1] : []);

    draw(engine, pose.views, placementOf(placed), Float64Array.from(rays));
  };

  session.addEventListener('select', ({ inputSource, frame: xrFrame }) => {
    // Laid where it is once on a surface, the surface no longer followed (no surface found yet: nothing to lay)
    if (surface) {
      if (found) lay();

      return;
    }

    const ray = rayOf(inputSource, xrFrame);

    if (!ray) return;

    const lonLat = ray.hit && toMap(placed, ray.hit);
    const hand = inputSource.handedness;
    const engine = host.engine();
    // What the ray points at, read back on a later frame of the session
    const id = hasPickXr(engine)
      ? engine.requestPickXr(
          Float64Array.of(...ray.origin, ...ray.direction),
          placementOf(placed),
          Float64Array.from(lonLat ?? []),
        )
      : 0;

    if (id) picks.push({ id, frames: 0, lonLat, hand });
    else if (lonLat) options.onSelect?.({ lonLat, hand });

    // Taken there as you stand: the point under your feet
    const viewer = xrFrame.getViewerPose(space)?.transform.position;

    if (teleport && viewer && lonLat) moveTo(anchor(placed, [viewer.x, 0, viewer.z], lonLat));
  });
  session.addEventListener('squeezestart', ({ inputSource, frame: xrFrame }) => {
    const at = handsAt(xrFrame).get(inputSource);

    if (at) hands.grip(placed, inputSource, at);
  });
  session.addEventListener('squeezeend', ({ inputSource, frame: xrFrame }) => {
    hands.release(placed, inputSource, handsAt(xrFrame));
  });

  const ended = new Promise<void>((resolve) => {
    session.addEventListener('end', () => {
      lay();
      running = false;
      host.pause(false);
      resolve();
    });
  });

  host.pause(true);
  session.requestAnimationFrame(frame);

  return {
    setPlacement: (p) => {
      lay();
      placed = place(p);
      laid = placed.center;
      altitudeSet = p.altitude !== undefined;
    },
    getPlacement: () => ({ ...placed, center: [...placed.center] }),
    end: async () => {
      await session.end().catch(() => undefined);
      await ended;
    },
    ended,
  };
};
