/**
 * The benchmark scenarios, the same for every engine, driven frame by frame, with the main-thread frame times, long
 * tasks and loading times measured per phase. The 3D scenes (`scenes.ts`): poses in engine-neutral terms (target,
 * distance, tilt, heading), `tiles3d` (the default) over the Lille photomesh, `buildings`, `lidar` and `relief` over the
 * IGN's data (`?scenario=`). `moves` (`?scenario=moves`): camera moves over the PLAN IGN vector basemap, in MapLibre's
 * terms (center, zoom, pitch, bearing), the WebGL calls and the bytes sent to the GPU counted per frame. Each run also
 * gives the time to its first image and the memory held at its end: JavaScript and WebAssembly (in every worker, where
 * the page is cross-origin isolated), and the GPU's as the engine allocates it (`gpu-memory.ts`).
 */
import { gpuMb } from './gpu-memory.ts';
import { FRANCE, SCENES, type Scene, type SceneName } from './scenes.ts';

/** Camera looking at a ground point */
export interface Pose {
  lon: number;
  lat: number;
  /** Distance from the camera to the target, metres */
  range: number;
  /** Degrees from the vertical (0: looking straight down) */
  tilt: number;
  /** Degrees clockwise from the north */
  heading: number;
}

/** A camera in MapLibre's terms, which isard takes too */
export interface View {
  center: [number, number];
  zoom: number;
  pitch: number;
  bearing: number;
}

/** The scenarios, by `?scenario=` */
export type Scenario = SceneName | 'moves';

const isScenario = (name: string | null): name is Scenario => name === 'moves' || (name !== null && name in SCENES);

/** The scenario of the page (`?scenario=`, `tiles3d` by default) */
export const scenario = (): Scenario => {
  const name = new URLSearchParams(location.search).get('scenario');

  return isScenario(name) ? name : 'tiles3d';
};

/** What the scenario needs from an engine */
export interface BenchEngine {
  readonly name: string;
  setPose(pose: Pose): void;
  /** The camera of the `moves` scenario (its engines only) */
  setView?(view: View): void;
  /** Nothing left to load or to refine for the current view: the ground (basemap) and the 3D mesh */
  idle(): { ground: boolean; mesh: boolean };
  /** Something of the ground drawn: the first image */
  shown(): boolean;
  /** 3D mesh tiles drawn in the last frame */
  meshTiles(): number;
  /** Engine-specific counters, shown with the results */
  info(): string;
}

export interface PhaseResult {
  phase: string;
  durationMs: number;
  frames: number;
  fps: number;
  frameP50: number;
  frameP95: number;
  frameP99: number;
  /** Share of the frames longer than 33 ms (under 30 fps), percent */
  slowFrames: number;
  /** The longest frame, and the frames longer than 50 ms (hitches) */
  frameMax?: number;
  over50?: number;
  /** WebGL calls and bytes sent to the GPU, per frame (`moves`) */
  gl?: GlCounts;
  /** Main-thread tasks over 50 ms, total duration; undefined where the browser does not report them (Firefox) */
  longTaskMs?: number;
  /** Settling phases: time until the ground (basemap), the 3D mesh, both, were complete; undefined if never */
  groundAfterMs?: number;
  meshAfterMs?: number;
  idleAfterMs?: number;
  /** Mesh tiles drawn at the end of the phase, and the time when half of them were drawn */
  meshTilesEnd?: number;
  meshHalfMs?: number;
}

export interface BenchResult {
  engine: string;
  phases: PhaseResult[];
  /** The page's JavaScript heap (Chrome), MB */
  heapMb?: number;
  /** JavaScript and WebAssembly in the page and its workers (`measureUserAgentSpecificMemory`, cross-origin isolated
   * pages only), MB */
  jsMb?: number;
  /** The GPU memory the engine allocated, MB (`gpu-memory.ts`) */
  gpuMb?: number;
  /** From the page's start to its first image, ms */
  firstImageMs?: number;
  info: string;
}

declare global {
  interface Window {
    /** The result of the run, for a script driving the page */
    benchResult?: BenchResult;
  }
}

/** Field of view shared by both engines (vertical, degrees) */
export const FOV = 36.87;
/** Screen-space error target of the 3D Tiles, the same for both engines */
export const SSE = 8;
export const LILLE_MESH = 'https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json';
export const ORTHO = {
  url: 'https://data.geopf.fr/wmts',
  layer: 'ORTHOIMAGERY.ORTHOPHOTOS',
  tileMatrixSet: 'PM',
  format: 'image/jpeg',
};

export const START = FRANCE;

/** The `moves` scenario's start: Saint-Mandé, east of Paris (geo-reach's camera in issue #138) */
export const MOVES_START: View = { center: [2.42514, 48.84584], zoom: 14.96, pitch: 45, bearing: -17 };

/** The camera moves of issue #138, each from the end of the one before: pan, zoom out, pan to Paris, zoom in, rotate,
 * tilt, back */
const MOVES: [phase: string, view: View, ms: number][] = [
  ['2 pan', { center: [2.445, 48.846], zoom: 15, pitch: 45, bearing: -17 }, 2000],
  ['3 zoom out', { center: [2.445, 48.846], zoom: 12, pitch: 45, bearing: -17 }, 2000],
  ['4 pan to Paris', { center: [2.35, 48.86], zoom: 12, pitch: 45, bearing: -17 }, 2000],
  ['5 zoom in', { center: [2.35, 48.86], zoom: 15.5, pitch: 45, bearing: -17 }, 2500],
  ['6 rotate', { center: [2.35, 48.86], zoom: 15.5, pitch: 45, bearing: 43 }, 2000],
  ['7 tilt', { center: [2.35, 48.86], zoom: 15.5, pitch: 60, bearing: 43 }, 1500],
  ['8 back', MOVES_START, 3000],
];

/** The WebGL calls counted, by name, and the bytes the uploads sent */
const COUNTED = [
  'drawElements',
  'drawArrays',
  'drawElementsInstanced',
  'drawArraysInstanced',
  'bindTexture',
  'texImage2D',
  'texSubImage2D',
  'texImage3D',
  'texSubImage3D',
  'bufferData',
  'bufferSubData',
  'useProgram',
  'getParameter',
] as const;

/** WebGL calls per frame: the draws in all, some calls by name, the MB uploaded */
export interface GlCounts {
  draws: number;
  bindTexture: number;
  texUploads: number;
  bufferUploads: number;
  useProgram: number;
  getParameter: number;
  uploadMb: number;
}

/** The counts since the page started (`countWebGl`) */
const counts: Record<string, number> = { bytes: 0 };

/** The bytes an upload sends: its data's (its last argument, or a buffer's second), or an image's RGBA (an
 * `ImageBitmap`, a canvas: isard's basemap tiles), whatever the overload */
const uploaded = (args: unknown[]): number => {
  const data = [args.at(-1), args[1]].find((a) => ArrayBuffer.isView(a) || a instanceof ArrayBuffer);

  if (data) return data.byteLength;

  const image = args.at(-1);

  return image instanceof ImageBitmap || image instanceof HTMLCanvasElement || image instanceof OffscreenCanvas
    ? image.width * image.height * 4
    : 0;
};

/** Counts the WebGL calls of the page (its engine's), wrapping them on the prototype: before the engine is made */
export const countWebGl = (): void => {
  const gl = WebGL2RenderingContext.prototype as unknown as Record<string, (...args: unknown[]) => unknown>;

  COUNTED.forEach((name) => {
    const call = gl[name];

    if (typeof call !== 'function') return;
    counts[name] = 0;
    gl[name] = function (this: unknown, ...args: unknown[]) {
      counts[name] = (counts[name] ?? 0) + 1;
      if (name !== 'getParameter') counts.bytes = (counts.bytes ?? 0) + uploaded(args);

      return call.apply(this, args);
    };
  });
};

/** The counts per frame between two snapshots */
const glPerFrame = (before: Record<string, number>, frames: number): GlCounts => {
  const d = (name: string) => ((counts[name] ?? 0) - (before[name] ?? 0)) / Math.max(frames, 1);
  const round = (v: number) => Math.round(v * 10) / 10;

  return {
    draws: round(d('drawElements') + d('drawArrays') + d('drawElementsInstanced') + d('drawArraysInstanced')),
    bindTexture: round(d('bindTexture')),
    texUploads: round(d('texImage2D') + d('texSubImage2D') + d('texImage3D') + d('texSubImage3D')),
    bufferUploads: round(d('bufferData') + d('bufferSubData')),
    useProgram: round(d('useProgram')),
    getParameter: round(d('getParameter')),
    uploadMb: Math.round((d('bytes') / 1048576) * 100) / 100,
  };
};

/** Interpolated pose: distances geometrically (constant zoom speed), angles linearly */
const between = (a: Pose, b: Pose, t: number): Pose => {
  const k = t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;

  return {
    lon: a.lon + (b.lon - a.lon) * k,
    lat: a.lat + (b.lat - a.lat) * k,
    range: a.range * (b.range / a.range) ** k,
    tilt: a.tilt + (b.tilt - a.tilt) * k,
    heading: a.heading + (b.heading - a.heading) * k,
  };
};

const frame = () => new Promise<number>((resolve) => requestAnimationFrame(resolve));

/** Long tasks of the main thread, collected while the scenario runs */
const longTasks: { start: number; duration: number }[] = [];
const longTasksReported = PerformanceObserver.supportedEntryTypes.includes('longtask');
if (longTasksReported) {
  new PerformanceObserver((list) => {
    list.getEntries().forEach((e) => {
      longTasks.push({ start: e.startTime, duration: e.duration });
    });
  }).observe({ type: 'longtask', buffered: true });
}

const summary = (phase: string, times: number[], start: number, end: number): PhaseResult => {
  const gaps = times.slice(1).map((t, i) => t - (times[i] ?? t));
  const sorted = [...gaps].sort((a, b) => a - b);
  const at = (q: number) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0;
  const duration = end - start;

  return {
    phase,
    durationMs: Math.round(duration),
    frames: gaps.length,
    fps: Math.round((gaps.length / duration) * 1000 * 10) / 10,
    frameP50: Math.round(at(0.5) * 10) / 10,
    frameP95: Math.round(at(0.95) * 10) / 10,
    frameP99: Math.round(at(0.99) * 10) / 10,
    slowFrames: gaps.length ? Math.round((gaps.filter((g) => g > 33.4).length / gaps.length) * 100) : 0,
    frameMax: Math.round(sorted.at(-1) ?? 0),
    over50: gaps.filter((g) => g > 50).length,
    ...(longTasksReported && {
      longTaskMs: Math.round(
        longTasks.filter((l) => l.start >= start && l.start < end).reduce((s, l) => s + l.duration, 0),
      ),
    }),
  };
};

/** Moves the camera from `from` to `to` over `ms`, one pose per frame */
const animate = async (engine: BenchEngine, phase: string, from: Pose, to: Pose, ms: number): Promise<PhaseResult> => {
  Object.assign(window, { benchPhase: phase });

  const times: number[] = [];
  const start = await frame();

  for (let now = start; now - start < ms; now = await frame()) {
    times.push(now);
    engine.setPose(between(from, to, (now - start) / ms));
  }
  engine.setPose(to);

  return summary(phase, times, start, performance.now());
};

/** A view between `a` and `b`: the zoom linearly (a constant zoom speed), the center and the angles too, eased as
 * `between` */
const viewBetween = (a: View, b: View, t: number): View => {
  const k = t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;
  const at = (x: number, y: number) => x + (y - x) * k;

  return {
    center: [at(a.center[0], b.center[0]), at(a.center[1], b.center[1])],
    zoom: at(a.zoom, b.zoom),
    pitch: at(a.pitch, b.pitch),
    bearing: at(a.bearing, b.bearing),
  };
};

/** Moves the camera from `from` to `to` over `ms`, one view per frame, the WebGL calls counted */
const move = async (engine: BenchEngine, phase: string, from: View, to: View, ms: number): Promise<PhaseResult> => {
  Object.assign(window, { benchPhase: phase });

  const times: number[] = [];
  const before = { ...counts };
  const start = await frame();

  for (let now = start; now - start < ms; now = await frame()) {
    times.push(now);
    engine.setView?.(viewBetween(from, to, (now - start) / ms));
  }
  engine.setView?.(to);

  const result = summary(phase, times, start, performance.now());

  return { ...result, gl: glPerFrame(before, result.frames) };
};

/** Waits until the engine is idle (or `maxMs`), measuring the frames meanwhile; a part counts as complete from the
 * last time it was still busy */
const settle = async (engine: BenchEngine, phase: string, maxMs: number): Promise<PhaseResult> => {
  // The current phase, for inspection from outside (screenshots at given times of a phase)
  Object.assign(window, { benchPhase: phase });

  const times: number[] = [];
  const start = await frame();
  let groundBusy = start;
  let meshBusy = start;
  let done = false;
  const counts: [number, number][] = [];

  for (let now = start; now - start < maxMs; now = await frame()) {
    times.push(now);
    counts.push([now, engine.meshTiles()]);
    firstImage ??= engine.shown() ? now : undefined;

    const idle = engine.idle();

    if (!idle.ground) groundBusy = now;
    if (!idle.mesh) meshBusy = now;
    // Both idle for 500 ms: done (a pause between two tile batches does not count)
    if (now - Math.max(groundBusy, meshBusy) > 500) {
      done = true;
      break;
    }
  }

  const end = performance.now();
  const result = summary(phase, times, start, end);
  const after = (busy: number) => Math.round(busy === start ? 0 : busy - start);

  if (done || end - groundBusy > 500) result.groundAfterMs = after(groundBusy);
  if (done || end - meshBusy > 500) result.meshAfterMs = after(meshBusy);
  if (done) result.idleAfterMs = after(Math.max(groundBusy, meshBusy));

  const final = counts.at(-1)?.[1] ?? 0;

  result.meshTilesEnd = final;

  const half = counts.find(([, n]) => n >= final / 2 && n > 0);

  if (half && final > 0) result.meshHalfMs = Math.round(half[0] - start);

  return result;
};

/** The first frame something of the ground was drawn on, from the page's start (ms) */
let firstImage: number | undefined;

/** The bytes of the JavaScript heap: Chrome's `performance.memory`, non-standard (undefined elsewhere) */
const usedHeap = (): number | undefined => {
  const memory: unknown = 'memory' in performance ? performance.memory : undefined;

  return typeof memory === 'object' &&
    memory !== null &&
    'usedJSHeapSize' in memory &&
    typeof memory.usedJSHeapSize === 'number'
    ? memory.usedJSHeapSize
    : undefined;
};

/** JavaScript and WebAssembly in the page and its workers, MB: where the page is cross-origin isolated (Chrome) */
const allMemory = async (): Promise<number | undefined> => {
  const measure: unknown = Reflect.get(performance, 'measureUserAgentSpecificMemory');

  if (!crossOriginIsolated || typeof measure !== 'function') return undefined;

  const result: unknown = await measure.call(performance);

  return typeof result === 'object' && result !== null && 'bytes' in result && typeof result.bytes === 'number'
    ? Math.round(result.bytes / 1048576)
    : undefined;
};

/** What a run holds at its end and how soon it showed something */
const finish = async (engine: BenchEngine, phases: PhaseResult[]): Promise<BenchResult> => {
  const result: BenchResult = { engine: engine.name, phases, info: engine.info(), gpuMb: gpuMb() };
  const heap = usedHeap();
  const js = await allMemory().catch(() => undefined);

  if (heap !== undefined) result.heapMb = Math.round(heap / 1048576);
  if (js !== undefined) result.jsMb = js;
  if (firstImage !== undefined) result.firstImageMs = Math.round(firstImage);

  return result;
};

/** The `moves` scenario: the basemap loaded at the start, then the moves one after the other, without a pause (the
 * tiles load while the camera moves, as in an application) */
export const runMoves = async (engine: BenchEngine): Promise<BenchResult> => {
  const phases: PhaseResult[] = [];

  engine.setView?.(MOVES_START);
  phases.push(await settle(engine, '1 load Saint-Mandé', 30_000));

  let from = MOVES_START;

  for (const [phase, to, ms] of MOVES) {
    phases.push(await move(engine, phase, from, to, ms));
    from = to;
  }

  return finish(engine, phases);
};

/** A 3D scene: France, a flight to it, an orbit, back to France, then a jump to a spot of it never seen */
export const run = async (engine: BenchEngine, scene: Scene): Promise<BenchResult> => {
  const phases: PhaseResult[] = [];
  const { target, targetName, jump, jumpName } = scene;

  engine.setPose(FRANCE);
  phases.push(await settle(engine, '1 load France', 30_000));
  phases.push(await animate(engine, `2 flight to ${targetName}`, FRANCE, target, 6000));
  phases.push(await settle(engine, `3 settle ${targetName}`, 40_000));
  phases.push(await animate(engine, '4 orbit 360°', target, { ...target, heading: target.heading + 360 }, 10_000));
  phases.push(await settle(engine, '5 settle orbit', 20_000));
  phases.push(await animate(engine, '6 back to France', target, FRANCE, 6000));
  // The 3D data alone: a jump (no flight) to a spot never seen, nothing of it loaded
  engine.setPose(jump);
  phases.push(await settle(engine, `7 jump to ${jumpName}`, 40_000));

  return finish(engine, phases);
};

/** Runs the scenario and hands the result to the runner page; `?still=target`, `?still=jump` or `?still=france` only
 * holds a pose (to check what an engine shows; `moves`: any `still` holds its start) */
export const benchmark = async (engine: BenchEngine): Promise<void> => {
  const still = new URLSearchParams(location.search).get('still');
  const name = scenario();

  if (still) {
    if (name === 'moves') engine.setView?.(MOVES_START);
    else engine.setPose({ france: FRANCE, jump: SCENES[name].jump }[still] ?? SCENES[name].target);

    return;
  }

  const result = await (name === 'moves' ? runMoves(engine) : run(engine, SCENES[name]));

  parent.postMessage({ type: 'bench-result', result }, '*');
  window.benchResult = result;
};
