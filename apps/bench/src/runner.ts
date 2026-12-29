/** Runner page: plays a scenario (`?scenario=`) with each of its engines in turn, then compares them phase by phase */
import { type BenchResult, LILLE_MESH, type PhaseResult, type Scenario, scenario } from './scenario.ts';
import { SCENES, type SceneName } from './scenes.ts';

/** The engines' pages, and the names their results start with */
const ENGINE_NAMES = {
  isard: 'isard',
  itowns: 'iTowns',
  'tiles-renderer': '3DTilesRendererJS',
  maplibre: 'MapLibre',
  cesium: 'CesiumJS',
  horizon: 'Horizon',
};
type Engine = keyof typeof ENGINE_NAMES;

/** A metric of a phase, whether higher is better, and what an engine without a value shows (`never` by default) */
type Metric = [label: string, higher: boolean, value: (p: PhaseResult) => number | undefined, missing?: string];

/** A line of the summary: a few numbers that tell the story, in plain words */
interface SummaryLine {
  label: string;
  unit: string;
  higher: boolean;
  value: (r: BenchResult) => number | undefined;
  /** Shown when there is no value: by default the event never happened, here the browser does not measure it */
  missing?: string;
}

/** What a scenario shows: its engines, its phases in motion, its summary and its details */
interface ScenarioSpec {
  title: string;
  description: string;
  engines: readonly Engine[];
  /** The phases where the camera moves, by their number */
  motion: readonly string[];
  summary: SummaryLine[];
  metrics: Metric[];
  /** Run before each engine (a server to wake) */
  warmUp: () => Promise<void>;
}

declare global {
  interface Window {
    /** The results of each round, for a script driving the page */
    benchResults?: BenchResult[][];
  }
}

const element = <T extends HTMLElement>(id: string, type: new () => T): T => {
  const found = document.getElementById(id);

  if (!(found instanceof type)) throw new Error(`#${id} missing`);

  return found;
};

const button = element('run', HTMLButtonElement);
const status = element('status', HTMLSpanElement);
let frame = element('frame', HTMLIFrameElement);
const output = element('results', HTMLDivElement);

/** An engine stuck this long (a crashed page, a lost GPU) is marked as timed out instead of blocking the run */
const ENGINE_TIMEOUT_MS = 4 * 60_000;

/**
 * Frees the GPU of the engine that just ran, then puts a fresh frame in place: browsers (Firefox notably) keep the
 * WebGL context of a navigated-away page until garbage collection, so the engines would pile up on the GPU
 */
const freshFrame = async (): Promise<void> => {
  try {
    frame.contentDocument?.querySelectorAll('canvas').forEach((canvas) => {
      const gl = canvas.getContext('webgl2') ?? canvas.getContext('webgl');

      gl?.getExtension('WEBGL_lose_context')?.loseContext();
    });
  } catch {
    // Nothing to free (an empty or cross-origin frame)
  }

  const next = document.createElement('iframe');

  next.id = frame.id;
  next.title = frame.title;
  frame.replaceWith(next);
  frame = next;
  // A moment for the browser to release the old page
  await new Promise((resolve) => setTimeout(resolve, 1000));
};

/**
 * Opens the connection to the mesh server before an engine starts: through the IGN proxy, the first tunnel to it after
 * a while takes ~10 s (its name resolves slowly), and Firefox holds the page's other requests back meanwhile; without
 * this, whichever engine came first after the proxy forgot the name paid for it
 */
const warmUp = async (): Promise<void> => {
  try {
    await fetch(new URL('Data/L11_32.b3dm', LILLE_MESH), { mode: 'no-cors', cache: 'no-store' });
  } catch {
    // The engines will meet the same error
  }
};

const once = async (page: Engine): Promise<BenchResult> => {
  await freshFrame();
  await SPEC.warmUp();

  return new Promise((resolve) => {
    const finish = (result: BenchResult) => {
      clearTimeout(timer);
      removeEventListener('message', listener);
      resolve(result);
    };
    const listener = (event: MessageEvent<{ type?: string; result?: BenchResult }>) => {
      if (event.data.type === 'bench-result' && event.data.result) finish(event.data.result);
    };
    const name = ENGINE_NAMES[page];
    const timer = setTimeout(() => finish({ engine: `${name} (timed out)`, phases: [], info: '' }), ENGINE_TIMEOUT_MS);

    addEventListener('message', listener);
    frame.src = `./${page}.html?scenario=${scenario()}&run=${Date.now()}`;
  });
};

/** Detailed metrics per phase of a 3D scene, its 3D data and what is counted of it by their names in the lines */
const sceneMetrics = (data: string, counted: string): Metric[] => [
  ['fps', true, (p) => p.fps],
  ['frame p95 ms', false, (p) => p.frameP95],
  ['% frames > 33 ms', false, (p) => p.slowFrames],
  ['long tasks ms', false, (p) => p.longTaskMs],
  ['basemap complete ms', false, (p) => p.groundAfterMs],
  [`${data} complete ms`, false, (p) => p.meshAfterMs],
  [`${data} half shown ms`, false, (p) => p.meshHalfMs],
  [`${counted} shown`, true, (p) => p.meshTilesEnd],
];

const TILES3D_METRICS = sceneMetrics('3D mesh', '3D mesh tiles');

/** Shown for the calls to the GPU an engine could not be counted on, never scored as 0 (`gpu-calls.ts`) */
const NOT_MEASURED = 'not measured';

/** Shown for a WebGL call to an engine drawing with WebGPU, which has no such call */
const WEBGL_ONLY = 'n/a (WebGL only)';

/** Detailed metrics per phase of the camera moves: the frames, then the calls to the GPU a frame */
const MOVES_METRICS: Metric[] = [
  ['fps', true, (p) => p.fps],
  ['frame p50 ms', false, (p) => p.frameP50],
  ['frame p95 ms', false, (p) => p.frameP95],
  ['frame p99 ms', false, (p) => p.frameP99],
  ['worst frame ms', false, (p) => p.frameMax],
  ['frames > 50 ms', false, (p) => p.over50],
  ['long tasks ms', false, (p) => p.longTaskMs],
  ['basemap complete ms', false, (p) => p.groundAfterMs],
  ['draws / frame', false, (p) => p.gpu?.draws, NOT_MEASURED],
  ['texture uploads / frame', false, (p) => p.gpu?.textureUploads, NOT_MEASURED],
  ['buffer uploads / frame', false, (p) => p.gpu?.bufferUploads, NOT_MEASURED],
  ['MB uploaded / frame', false, (p) => p.gpu?.uploadMb, NOT_MEASURED],
  ['bindTexture / frame', false, (p) => p.gpu?.bindTexture, WEBGL_ONLY],
  ['getParameter / frame', false, (p) => p.gpu?.getParameter, WEBGL_ONLY],
];

const phase = (result: BenchResult, name: string): PhaseResult | undefined => {
  return result.phases.find((p) => p.phase.startsWith(name));
};

/** The phases of a result where the camera moves */
const moving = (result: BenchResult): PhaseResult[] =>
  result.phases.filter((p) => SPEC.motion.includes(p.phase.split(' ')[0] ?? ''));

/** Frame-weighted average of a metric over the motion phases */
const motion = (result: BenchResult, key: 'fps' | 'slowFrames'): number | undefined => {
  const phases = moving(result);
  const frames = phases.reduce((n, p) => n + p.frames, 0);

  if (!frames) return undefined;
  if (key === 'fps') {
    const ms = phases.reduce((n, p) => n + p.durationMs, 0);

    return Math.round((frames / ms) * 1000);
  }

  return Math.round(phases.reduce((n, p) => n + p.slowFrames * p.frames, 0) / frames);
};

/** Frame-weighted average of a per-frame count of calls to the GPU over the motion phases */
const gpuMotion = (result: BenchResult, value: (p: PhaseResult) => number | undefined): number | undefined => {
  const phases = moving(result).filter((p) => value(p) !== undefined);
  const frames = phases.reduce((n, p) => n + p.frames, 0);

  return frames
    ? Math.round((phases.reduce((n, p) => n + (value(p) ?? 0) * p.frames, 0) / frames) * 10) / 10
    : undefined;
};

/** The worst of a metric over some phases (all the motion phases by default) */
const worst = (
  result: BenchResult,
  value: (p: PhaseResult) => number | undefined,
  names?: string[],
): number | undefined => {
  const values = moving(result)
    .filter((p) => !names || names.includes(p.phase))
    .map(value)
    .filter((v): v is number => v !== undefined);

  return values.length ? Math.max(...values) : undefined;
};

/** The main thread's long tasks over the whole run, where the browser reports them */
const MAIN_THREAD: SummaryLine = {
  label: 'Main thread blocked',
  unit: 'ms',
  higher: false,
  value: (r) =>
    r.phases.length > 0 && r.phases.every((p) => p.longTaskMs !== undefined)
      ? r.phases.reduce((n, p) => n + (p.longTaskMs ?? 0), 0)
      : undefined,
  missing: 'n/a (Chrome only)',
};

const MEMORY: SummaryLine = {
  label: 'JavaScript memory',
  unit: 'MB',
  higher: false,
  value: (r) => r.heapMb,
  missing: 'n/a (Chrome only)',
};

/** JavaScript and WebAssembly in the page and its workers, where the page is cross-origin isolated */
const ALL_MEMORY: SummaryLine = {
  label: 'JavaScript + WebAssembly, workers included',
  unit: 'MB',
  higher: false,
  value: (r) => r.jsMb,
  missing: 'n/a (isolated Chrome page only)',
};

const GPU_MEMORY: SummaryLine = {
  label: 'GPU memory allocated',
  unit: 'MB',
  higher: false,
  value: (r) => r.gpuMb,
  missing: NOT_MEASURED,
};

const FIRST_IMAGE: SummaryLine = {
  label: 'First image',
  unit: 's',
  higher: false,
  value: (r) => seconds(r.firstImageMs),
};

/** The summary of a 3D scene: its flight's and its jump's names in the lines */
const sceneSummary = (scene: SceneName): SummaryLine[] => {
  const { targetName, jumpName } = SCENES[scene];
  const data = { lidar: 'Points', relief: 'Relief' }[scene as string] ?? '3D data';

  return [
    { label: 'Smoothness while moving', unit: 'fps', higher: true, value: (r) => motion(r, 'fps') },
    { label: 'Stutter while moving', unit: '% slow frames', higher: false, value: (r) => motion(r, 'slowFrames') },
    MAIN_THREAD,
    FIRST_IMAGE,
    { label: 'France basemap shown', unit: 's', higher: false, value: (r) => seconds(phase(r, '1')?.groundAfterMs) },
    {
      label: `${targetName[0]?.toUpperCase()}${targetName.slice(1)} complete after the flight`,
      unit: 's',
      higher: false,
      value: (r) => seconds(phase(r, '3')?.idleAfterMs),
    },
    ...(scene === 'relief'
      ? [
          {
            label: `${jumpName} complete (jump)`,
            unit: 's',
            higher: false,
            value: (r: BenchResult) => seconds(phase(r, '7')?.idleAfterMs),
          },
        ]
      : [
          {
            label: `${data} half shown (jump)`,
            unit: 's',
            higher: false,
            value: (r: BenchResult) => seconds(phase(r, '7')?.meshHalfMs),
          },
          {
            label: `${data} complete (jump)`,
            unit: 's',
            higher: false,
            value: (r: BenchResult) => seconds(phase(r, '7')?.meshAfterMs),
          },
        ]),
    MEMORY,
    ALL_MEMORY,
    GPU_MEMORY,
  ];
};

/** The phases of the camera moves where the zoom changes: issue #138's worst hitches */
const ZOOMS = ['3 zoom out', '5 zoom in'];

/** The summary of the camera moves, issue #138's goal in its first lines: p95 ≤ 33 ms, no zoom frame over 100 ms */
const MOVES_SUMMARY: SummaryLine[] = [
  { label: 'Smoothness while moving', unit: 'fps', higher: true, value: (r) => motion(r, 'fps') },
  {
    label: 'Worst frame p95 of a move (goal ≤ 33)',
    unit: 'ms',
    higher: false,
    value: (r) => worst(r, (p) => p.frameP95),
  },
  {
    label: 'Worst frame while zooming (goal ≤ 100)',
    unit: 'ms',
    higher: false,
    value: (r) => worst(r, (p) => p.frameMax, ZOOMS),
  },
  {
    label: 'Hitches while moving',
    unit: 'frames > 50 ms',
    higher: false,
    // An engine that timed out has no phase: no value, not 0
    value: (r) => (moving(r).length ? moving(r).reduce((n, p) => n + (p.over50 ?? 0), 0) : undefined),
  },
  MAIN_THREAD,
  {
    label: 'Basemap shown at the start',
    unit: 's',
    higher: false,
    value: (r) => seconds(phase(r, '1')?.groundAfterMs),
  },
  {
    label: 'Draw calls while moving',
    unit: 'per frame',
    higher: false,
    value: (r) => gpuMotion(r, (p) => p.gpu?.draws),
    missing: NOT_MEASURED,
  },
  {
    label: 'Uploads while moving',
    unit: 'MB per frame',
    higher: false,
    value: (r) => gpuMotion(r, (p) => p.gpu?.uploadMb),
    missing: NOT_MEASURED,
  },
  MEMORY,
  ALL_MEMORY,
  GPU_MEMORY,
];

/** The motion phases of the 3D scenes */
const SCENE_MOTION = ['2', '4', '6'];

const SCENARIOS: Record<Scenario, ScenarioSpec> = {
  tiles3d: {
    title: 'isard vs iTowns vs 3DTilesRendererJS vs CesiumJS',
    description:
      'The same scenario for every engine, one after the other: Géoplateforme ortho on the globe, the Lille photomesh ' +
      '(3D Tiles, same screen-space error), view of France, flight to Lille, orbit, back to France, then a jump to a ' +
      'spot never seen. Two rounds: the first warms the servers and caches, the second (reverse order) is the ' +
      'reference. In green, the best engine on each line. Takes about 10 minutes.',
    engines: ['isard', 'itowns', 'tiles-renderer', 'cesium'],
    motion: SCENE_MOTION,
    summary: sceneSummary('tiles3d'),
    metrics: TILES3D_METRICS,
    warmUp,
  },
  buildings: {
    title: 'Bâtiments 3D: isard vs iTowns vs CesiumJS',
    description:
      "The IGN's Bâtiments 3D (3D Tiles 1.1, untextured) colored by their height to the eaves, over the ortho and " +
      'the relief: view of France, flight to the Opéra, orbit, back to France, then a jump to Montmartre. Same ' +
      'screen-space error (16 px). Two rounds, the second (reverse order) the reference. About 6 minutes.',
    engines: ['isard', 'itowns', 'cesium'],
    motion: SCENE_MOTION,
    summary: sceneSummary('buildings'),
    metrics: TILES3D_METRICS,
    warmUp: async () => {},
  },
  lidar: {
    title: 'LiDAR HD: isard vs iTowns',
    description:
      "One COPC file of the IGN's LiDAR HD (the Île de la Cité's square kilometre, 29 million points) over the ortho " +
      'and the relief: view of France, flight to it, orbit, back to France, then a jump close to Notre-Dame. Same ' +
      'point budget (2 million), size (2 px) and screen-space error. Two rounds, the second the reference. About 6 ' +
      'minutes.',
    engines: ['isard', 'itowns'],
    motion: SCENE_MOTION,
    summary: sceneSummary('lidar'),
    metrics: sceneMetrics('points', 'points'),
    warmUp: async () => {},
  },
  relief: {
    title: 'Relief and orthophotos: isard vs iTowns vs CesiumJS vs Horizon',
    description:
      "The IGN's orthophotos over its relief (RGE ALTI), on the globe: view of France, flight to the Mont Blanc, " +
      'orbit, back to France, then a jump to the Écrins. Two rounds, the second the reference. About 8 minutes.',
    engines: ['isard', 'itowns', 'cesium', 'horizon'],
    motion: SCENE_MOTION,
    summary: sceneSummary('relief'),
    metrics: TILES3D_METRICS,
    warmUp: async () => {},
  },
  moves: {
    title: 'Camera moves: isard vs MapLibre',
    description:
      "Issue #138's camera moves over PLAN IGN grey drawn from its vector tiles (the Géoplateforme's style, flat, no " +
      'hillshade): from Saint-Mandé, a pan, a zoom out to 12, a pan to Paris, a zoom in to 15.5, a rotation, a tilt ' +
      'to 60°, back; the camera set each frame, the calls to the GPU counted (WebGPU for isard, WebGL for MapLibre). The goal: p95 ≤ 33 ms, no frame over 100 ms ' +
      'while zooming. Two rounds, the second (reverse order) the reference. About 2 minutes.',
    engines: ['isard', 'maplibre'],
    motion: ['2', '3', '4', '5', '6', '7', '8'],
    summary: MOVES_SUMMARY,
    metrics: MOVES_METRICS,
    warmUp: async () => {},
  },
};

/** The scenario of the page */
const SPEC = SCENARIOS[scenario()];

const seconds = (ms: number | undefined): number | undefined => {
  return ms === undefined ? undefined : Math.round(ms / 100) / 10;
};

/** Cells of a row, the best one highlighted; engines not run yet show a placeholder */
const cells = (values: (number | undefined | null)[], higher: boolean, missing = 'never'): string => {
  const numbers = values.filter((v): v is number => typeof v === 'number');
  const best = higher ? Math.max(...numbers) : Math.min(...numbers);

  return values
    .map((v) => {
      if (v === null) return '<td class="pending">…</td>';

      return `<td class="${v === best && numbers.length > 1 ? 'best' : ''}">${v ?? missing}</td>`;
    })
    .join('');
};

/** The scenario's engines' names, in its order */
const NAMES = SPEC.engines.map((engine) => ENGINE_NAMES[engine]);

/** Engine columns in a fixed order, null while an engine has not run in this round */
const columns = (results: BenchResult[]): (BenchResult | null)[] => {
  return NAMES.map((name) => results.find((r) => r.engine.startsWith(name)) ?? null);
};

const summaryTable = (results: BenchResult[]): string => {
  const cols = columns(results);
  const head = `<tr><th></th>${cols.map((r, i) => `<th>${r?.engine ?? NAMES[i]}</th>`).join('')}</tr>`;
  const rows = SPEC.summary.map(
    (m) =>
      `<tr><td>${m.label} <span class="unit">${m.unit}</span></td>${cells(
        cols.map((r) => (r ? m.value(r) : null)),
        m.higher,
        m.missing,
      )}</tr>`,
  );

  return `<table class="summary">${head}${rows.join('')}</table>`;
};

const detailTable = (results: BenchResult[]): string => {
  const head = `<tr><th>phase / metric</th>${results.map((r) => `<th>${r.engine}</th>`).join('')}</tr>`;
  const rows = (results[0]?.phases.map((p) => p.phase) ?? []).flatMap((name) =>
    SPEC.metrics.flatMap(([label, higher, metric, missing]) => {
      const values = results.map((r) => {
        const found = r.phases.find((p) => p.phase === name);

        return found ? metric(found) : undefined;
      });

      if (values.every((v) => v === undefined)) return [];

      return [
        `<tr><td>${name}: ${label}</td>${cells(
          values.map((v) => (typeof v === 'number' ? v : undefined)),
          higher,
          missing,
        )}</tr>`,
      ];
    }),
  );

  return `<table>${head}${rows.join('')}</table>`;
};

/**
 * Two rounds: the first one warms the servers (the Lille mesh server takes ~15 s per cold file) and the browser cache,
 * which would otherwise penalize whichever engine runs first; the second one, in reverse order, is the reference.
 */
button.onclick = async () => {
  button.disabled = true;

  const rounds: { title: string; order: readonly Engine[]; results: BenchResult[] }[] = [
    { title: 'Round 2, warm caches (reference)', order: [...SPEC.engines].reverse(), results: [] },
    { title: 'Round 1, cold caches (first visit)', order: SPEC.engines, results: [] },
  ];
  const render = () => {
    output.innerHTML = rounds
      .map((r) => {
        const details =
          r.results.length > 0
            ? `<details><summary>Details per phase</summary>${detailTable(r.results)}</details>`
            : '';

        return `<h2>${r.title}</h2>${summaryTable(r.results)}${details}`;
      })
      .join('');
  };

  render();
  for (const round of [...rounds].reverse()) {
    for (const engine of round.order) {
      status.textContent = `${round.title}: running ${engine}…`;
      round.results.push(await once(engine));
      render();
    }
  }
  await freshFrame();
  status.textContent = 'done';
  button.disabled = false;
  window.benchResults = rounds.map((r) => r.results);
};

// The scenario's title and description, and the link to the other one
element('title', HTMLHeadingElement).textContent = SPEC.title;
element('description', HTMLParagraphElement).textContent = SPEC.description;

// The tables are there from the start, filled in as the engines run
output.innerHTML = ['Round 2, warm caches (reference)', 'Round 1, cold caches (first visit)']
  .map((title) => `<h2>${title}</h2>${summaryTable([])}`)
  .join('');
